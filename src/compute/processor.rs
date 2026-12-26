use ash::vk;

use crate::{
    compute::{
        force_tool::{Force, ForceTool},
        physics::Physics,
    },
    device_context::DeviceContext,
    device_destructible::DeviceDestructible,
    storage::Storage,
    time_recorder::{TimeRecorder, TimeRecorderLayout, TimestampTicket},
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
    is_done_fence: vk::Fence,

    step_in_flight: bool,

    pub time_recorder: TimeRecorder,
    timestamp_ticket: TimestampTicket,

    pub direction: Direction,

    pub physics: Physics,
    force_tool: ForceTool,
}

impl Processor {
    pub fn new(device_context: &DeviceContext, storage: &Storage) -> Self {
        let command_pool =
            device_context.create_command_pool(vk::CommandPoolCreateFlags::RESET_COMMAND_BUFFER);
        let [command_buffer] = device_context
            .allocate_command_buffers(command_pool, 1)
            .try_into()
            .unwrap();

        let is_done_fence = unsafe {
            device_context
                .logical_device
                .create_fence(
                    &vk::FenceCreateInfo::default().flags(vk::FenceCreateFlags::SIGNALED),
                    None,
                )
                .unwrap()
        };

        let mut time_recorder_layout = TimeRecorderLayout::new();
        let timestamp_ticket = time_recorder_layout.create_timestamp_ticket();

        let physics = Physics::new(device_context, &mut time_recorder_layout, storage);
        let force_tool = ForceTool::new(device_context, storage);

        let time_recorder = TimeRecorder::new(time_recorder_layout, device_context);

        Processor {
            command_pool,
            command_buffer,
            is_done_fence,
            direction: Direction::Forward,
            step_in_flight: false,
            time_recorder,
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
        force: Option<Force>,
    ) {
        let device = &device_context.logical_device;

        unsafe {
            let is_done = device.get_fence_status(self.is_done_fence).unwrap();
            if is_done {
                device.reset_fences(&[self.is_done_fence]).unwrap();
            } else {
                return;
            }
        };

        if self.step_in_flight {
            self.direction = self.direction.invert();
        }

        unsafe {
            let info = vk::CommandBufferBeginInfo::default()
                .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT);

            device
                .begin_command_buffer(self.command_buffer, &info)
                .unwrap();
            {
                self.time_recorder
                    .collect(device, self.command_buffer, self.timestamp_ticket);

                let (source_group, target_group) = match self.direction {
                    Direction::Forward => (&storage.group_a, &storage.group_b),
                    Direction::Backward => (&storage.group_b, &storage.group_a),
                };

                self.physics.record(
                    device_context,
                    self.command_buffer,
                    &mut self.time_recorder,
                    self.timestamp_ticket,
                    storage.fixed_set,
                    source_group.descriptor_set,
                    &target_group.cell_populations_buffer,
                    storage,
                );

                device_context.memory_barrier(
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

                if let Some(force) = force {
                    self.force_tool.record(
                        device,
                        self.command_buffer,
                        source_group.descriptor_set,
                        force,
                    );
                }
            }

            device.end_command_buffer(self.command_buffer).unwrap();

            let command_buffers = [self.command_buffer];
            let submit = vk::SubmitInfo::default().command_buffers(&command_buffers);
            device
                .queue_submit(device_context.queue, &[submit], self.is_done_fence)
                .unwrap();
        }

        self.step_in_flight = true;
    }
}

impl DeviceDestructible for Processor {
    unsafe fn destroy(self, device: &ash::Device) {
        unsafe {
            self.force_tool.destroy(device);
            self.physics.destroy(device);
            self.time_recorder.destroy(device);

            device.destroy_fence(self.is_done_fence, None);
            device.destroy_command_pool(self.command_pool, None);
        }
    }
}
