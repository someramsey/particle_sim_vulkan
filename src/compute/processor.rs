use ash::vk;

use crate::{
    app::{AppState, ToolSelection},
    buffer_manager::Buffer,
    compute::{force_tool::ForceTool, physics::Physics, profiler::Profiler},
    device_context::DeviceContext,
    device_destructible::DeviceDestructible,
    simulation::{PingPongGroup, Simulation},
    timing::gpu_timestamper::{GpuTimestamperLayout, TimestampPairTicket},
    vulkan_context::VulkanContext,
};

pub struct Processor {
    command_pool: vk::CommandPool,
    command_buffer: vk::CommandBuffer,
    timestamp_ticket: TimestampPairTicket,
    is_done_fence: vk::Fence,

    profiler: Profiler,

    pub physics: Physics,
    force_tool: ForceTool,
}

impl Processor {
    pub fn new(
        device_context: &DeviceContext,
        fixed_layout: vk::DescriptorSetLayout,
        ping_pong_layout: vk::DescriptorSetLayout,
    ) -> Self {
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
        let physics = Physics::new(
            device_context,
            fixed_layout,
            ping_pong_layout,
            physics_timing_category,
        );

        let force_tool = ForceTool::new(device_context, ping_pong_layout);

        let profiler = Profiler::new(
            device_context,
            gpu_timestamper_layout,
            physics_timing_category,
        );

        Processor {
            command_pool,
            command_buffer,
            is_done_fence,
            profiler,
            timestamp_ticket,
            physics,
            force_tool,
        }
    }

    pub fn has_completed_step(&self, device_context: &DeviceContext) -> bool {
        let device = &device_context.logical_device;

        unsafe {
            device
                .get_fence_status(self.is_done_fence)
                .expect("failed to query the processor fence status")
        }
    }

    //TODO: implement chunking
    pub fn step(
        &mut self,
        device_context: &DeviceContext,
        app_state: &mut AppState,
        simulation: &Simulation,
        source_particles_set: &PingPongGroup,
        target_particles_set: &PingPongGroup,
    ) {
        let device = &device_context.logical_device;

        self.profiler
            .record(device, self.timestamp_ticket, app_state);

        unsafe {
            let info = vk::CommandBufferBeginInfo::default()
                .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT);

            device
                .begin_command_buffer(self.command_buffer, &info)
                .expect("failed to begin the processor command buffer");

            {
                self.profiler.gpu_timestamper.record_reset_slots(
                    device,
                    self.command_buffer,
                    self.timestamp_ticket,
                );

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

                self.prefill(
                    device,
                    &simulation.migrations,
                    &target_particles_set.cell_populations_buffer,
                );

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
                    simulation.fixed_set,
                    source_particles_set.descriptor_set,
                    simulation,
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

                    self.apply_tools(app_state, device, &source_particles_set, simulation);
                }
            }

            device
                .end_command_buffer(self.command_buffer)
                .expect("failed to end processor command buffer");

            let command_buffers = [self.command_buffer];
            let submit_info = vk::SubmitInfo::default().command_buffers(&command_buffers);

            device
                .reset_fences(&[self.is_done_fence])
                .expect("failed to reset the processor fence");

            device
                .queue_submit(device_context.queue, &[submit_info], self.is_done_fence)
                .expect("failed to submit the processor command buffer");
        }
    }

    fn prefill(
        &mut self,
        device: &ash::Device,
        migrations_buffer: &Buffer,
        cell_populations_buffer: &Buffer,
    ) {
        unsafe {
            device.cmd_fill_buffer(
                self.command_buffer,
                cell_populations_buffer.handle,
                0,
                vk::WHOLE_SIZE,
                0,
            );

            device.cmd_fill_buffer(
                self.command_buffer,
                migrations_buffer.handle,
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
        source_group: &PingPongGroup,
        simulation: &Simulation,
    ) {
        let position = app_state.tool_position;
        if position.x < 0.0
            || position.y < 0.0
            || position.x > simulation.grid_width
            || position.y > simulation.grid_width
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
                    simulation,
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
