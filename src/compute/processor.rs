use ash::vk;

use crate::{
    app::{AppState, ToolSelection},
    compute::{force_tool::ForceTool, physics::Physics, profiler::Profiler},
    device_context::DeviceContext,
    device_destructible::DeviceDestructible,
    storage::{Storage, GRID_WIDTH},
    timing::gpu_timestamper::{GpuTimestamperLayout, TimestampPairTicket},
    vulkan_context::VulkanContext,
};

#[derive(Copy, Clone)]
pub enum Direction {
    Forward,
    Backward,
}

impl Direction {
    pub fn invert(self) -> Self {
        match self {
            Direction::Forward => Direction::Backward,
            Direction::Backward => Direction::Forward,
        }
    }
}

pub struct Processor {
    command_pool: vk::CommandPool,
    command_buffer: vk::CommandBuffer,
    timestamp_ticket: TimestampPairTicket,
    is_done_fence: vk::Fence,

    step_in_flight: bool,
    profiler: Profiler,

    pub direction: Direction,

    pub physics: Physics,
    force_tool: ForceTool,
}

impl Processor {
    pub fn new(device_context: &DeviceContext, storage: &Storage) -> Self {
        let command_pool = unsafe {
            let info = vk::CommandPoolCreateInfo::default()
                .flags(vk::CommandPoolCreateFlags::RESET_COMMAND_BUFFER)
                .queue_family_index(device_context.queue_family_index);

            device_context
                .logical_device
                .create_command_pool(&info, None)
                .expect("failed to create the compute command pool")
        };

        let [command_buffer] = unsafe {
            let info = vk::CommandBufferAllocateInfo::default()
                .level(vk::CommandBufferLevel::PRIMARY)
                .command_pool(command_pool)
                .command_buffer_count(1 as u32);

            device_context
                .logical_device
                .allocate_command_buffers(&info)
                .expect("failed to allocate processor command buffers")
        }
        .try_into()
        .unwrap();

        let is_done_fence = unsafe {
            device_context
                .logical_device
                .create_fence(
                    &vk::FenceCreateInfo::default().flags(vk::FenceCreateFlags::SIGNALED),
                    None,
                )
                .expect("failed to create the processor fence")
        };

        let mut gpu_timestamper_layout = GpuTimestamperLayout::new();
        let timestamp_ticket = gpu_timestamper_layout.timestamp_ticket();

        let physics_timing_category = gpu_timestamper_layout.category_ticket();
        let physics = Physics::new(device_context, storage, physics_timing_category);

        let force_tool = ForceTool::new(device_context, storage);

        let profiler = Profiler::new(
            device_context,
            gpu_timestamper_layout,
            physics_timing_category,
        );

        Processor {
            command_pool,
            command_buffer,
            is_done_fence,
            direction: Direction::Forward,
            step_in_flight: false,
            profiler,
            timestamp_ticket,
            physics,
            force_tool,
        }
    }

    //TODO: implement chunking
    pub fn step(
        &mut self,
        device_context: &DeviceContext,
        storage: &Storage,
        app_state: &mut AppState,
    ) {
        let device = &device_context.logical_device;

        unsafe {
            let is_done = device
                .get_fence_status(self.is_done_fence)
                .expect("failed to query the processor fence status");

            if is_done {
                device
                    .reset_fences(&[self.is_done_fence])
                    .expect("failed to reset the processor fence");
            } else {
                return;
            }
        };

        if self.step_in_flight {
            self.direction = self.direction.invert();
        }

        self.profiler
            .record(device, self.timestamp_ticket, app_state);

        unsafe {
            let info = vk::CommandBufferBeginInfo::default()
                .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT);

            device
                .begin_command_buffer(self.command_buffer, &info)
                .expect("failed to begin the processor command buffer");
            {
                self.profiler
                    .reset_timestamper(device, self.command_buffer, self.timestamp_ticket);

                let (source_group, target_group) = match self.direction {
                    Direction::Forward => (&storage.group_a, &storage.group_b),
                    Direction::Backward => (&storage.group_b, &storage.group_a),
                };

                VulkanContext::record_memory_barrier(
                    device,
                    self.command_buffer,
                    (
                        vk::PipelineStageFlags2::COMPUTE_SHADER
                            | vk::PipelineStageFlags2::VERTEX_SHADER,
                        vk::AccessFlags2::SHADER_STORAGE_READ
                            | vk::AccessFlags2::SHADER_STORAGE_WRITE,
                    ),
                    (
                        vk::PipelineStageFlags2::TRANSFER,
                        vk::AccessFlags2::TRANSFER_WRITE,
                    ),
                );

                self.prefill(storage, device, target_group);

                VulkanContext::record_memory_barrier(
                    device,
                    self.command_buffer,
                    (
                        vk::PipelineStageFlags2::TRANSFER | vk::PipelineStageFlags2::COMPUTE_SHADER,
                        vk::AccessFlags2::TRANSFER_WRITE | vk::AccessFlags2::SHADER_STORAGE_WRITE,
                    ),
                    (
                        vk::PipelineStageFlags2::COMPUTE_SHADER,
                        vk::AccessFlags2::SHADER_STORAGE_READ
                            | vk::AccessFlags2::SHADER_STORAGE_WRITE,
                    ),
                );

                self.physics.record(
                    device_context,
                    self.command_buffer,
                    &mut self.profiler.gpu_timestamper,
                    self.timestamp_ticket,
                    storage.fixed_set,
                    source_group.descriptor_set,
                );

                if app_state.using_tool {
                    VulkanContext::record_memory_barrier(
                        device,
                        self.command_buffer,
                        (
                            vk::PipelineStageFlags2::COMPUTE_SHADER,
                            vk::AccessFlags2::SHADER_STORAGE_WRITE,
                        ),
                        (
                            vk::PipelineStageFlags2::COMPUTE_SHADER,
                            vk::AccessFlags2::SHADER_STORAGE_READ
                                | vk::AccessFlags2::SHADER_STORAGE_WRITE,
                        ),
                    );

                    self.apply_tools(app_state, device, source_group);
                }
            }

            device
                .end_command_buffer(self.command_buffer)
                .expect("failed to end processor command buffer");

            let command_buffers = [self.command_buffer];
            let submit = vk::SubmitInfo::default().command_buffers(&command_buffers);
            device
                .queue_submit(device_context.queue, &[submit], self.is_done_fence)
                .expect("failed to submit the processor command buffer");
        }

        self.step_in_flight = true;
    }

    fn prefill(
        &mut self,
        storage: &Storage,
        device: &ash::Device,
        target_group: &crate::storage::PingPongGroup,
    ) {
        unsafe {
            device.cmd_fill_buffer(
                self.command_buffer,
                target_group.cell_populations_buffer.handle,
                0,
                vk::WHOLE_SIZE,
                0,
            );

            device.cmd_fill_buffer(
                self.command_buffer,
                storage.migrations.handle,
                0,
                vk::WHOLE_SIZE,
                0,
            );
        }
    }

    fn apply_tools(
        &mut self,
        app_state: &mut AppState,
        device: &ash::Device,
        source_group: &crate::storage::PingPongGroup,
    ) {
        let position = app_state.tool_position;
        if position.x < 0.0
            || position.y < 0.0
            || position.x > GRID_WIDTH
            || position.y > GRID_WIDTH
        {
            return;
        }

        match app_state.tool_selection {
            ToolSelection::Attract | ToolSelection::Repel => {
                let force = app_state.tool_strength
                    * (if matches!(app_state.tool_selection, ToolSelection::Attract) {
                        1.0
                    } else {
                        -1.0
                    });

                self.force_tool.record(
                    device,
                    self.command_buffer,
                    source_group.descriptor_set,
                    position,
                    force,
                    app_state.tool_size,
                );
            }

            _ => {}
        }
    }
}

impl DeviceDestructible for Processor {
    unsafe fn destroy(self, device: &ash::Device) {
        unsafe {
            self.force_tool.destroy(device);
            self.physics.destroy(device);
            self.profiler.destroy(device);

            device.destroy_fence(self.is_done_fence, None);
            device.destroy_command_pool(self.command_pool, None);
        }
    }
}
