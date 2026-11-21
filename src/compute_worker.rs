use std::time::Instant;

use ash::vk;

use crate::{device_context::DeviceContext, simulation::Storage};

const MAX_SIM_DT: f32 = 1.0 / 20.0;
const WORKGROUP_SIZE: u32 = 64;
pub const PARTICLE_COUNT: u32 = 2_000;
pub const INTERACTION_RADIUS: f32 = 0.02;

#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
struct ComputePushConstants {
    deltatime: f32,
    particle_count: u32,
    interaction_radius: f32,
}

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

pub struct ComputeWorker {
    pub pipeline: vk::Pipeline,
    pub pipeline_layout: vk::PipelineLayout,

    pub command_pool: vk::CommandPool,
    pub command_buffer: vk::CommandBuffer,
    pub is_done_fence: vk::Fence,

    pub direction: Direction,

    pub last_submit: Instant,
}

impl ComputeWorker {
    pub fn create(device_context: &DeviceContext, storage: &Storage) -> Self {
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

        let (pipeline, pipeline_layout) = Self::create_pipeline(device_context, storage);

        ComputeWorker {
            command_pool,
            command_buffer,
            pipeline,
            pipeline_layout,
            direction: Direction::Forward,
            is_done_fence,
            last_submit: Instant::now(),
        }
    }

    fn create_pipeline(
        device_context: &DeviceContext,
        storage: &Storage,
    ) -> (vk::Pipeline, vk::PipelineLayout) {
        let device = &device_context.logical_device;

        let set_layouts = [storage.descriptor_set_layout];
        let push_ranges = [vk::PushConstantRange::default()
            .stage_flags(vk::ShaderStageFlags::COMPUTE)
            .offset(0)
            .size(size_of::<ComputePushConstants>() as u32)];

        let layout = unsafe {
            device
                .create_pipeline_layout(
                    &vk::PipelineLayoutCreateInfo::default()
                        .set_layouts(&set_layouts)
                        .push_constant_ranges(&push_ranges),
                    None,
                )
                .unwrap()
        };

        let module =
            device_context.compile_shader_module(include_bytes!("../built_shaders/comp.spv"));

        let stage = vk::PipelineShaderStageCreateInfo::default()
            .stage(vk::ShaderStageFlags::COMPUTE)
            .module(module)
            .name(c"main");

        let info = vk::ComputePipelineCreateInfo::default()
            .stage(stage)
            .layout(layout);

        unsafe {
            let pipeline = device
                .create_compute_pipelines(vk::PipelineCache::null(), &[info], None)
                .unwrap()[0];
            device.destroy_shader_module(module, None);
            (pipeline, layout)
        }
    }

    fn delta_time(&self, now: Instant) -> f32 {
        now.duration_since(self.last_submit)
            .as_secs_f32()
            .min(MAX_SIM_DT)
    }

    pub fn step(&mut self, device_context: &DeviceContext, storage: &Storage) {
        //TODO: implement chunking
        let device = &device_context.logical_device;

        unsafe {
            let is_done = device.get_fence_status(self.is_done_fence).unwrap();
            if is_done {
                device.reset_fences(&[self.is_done_fence]).unwrap();
            } else {
                return;
            }
        };
        let now = Instant::now();

        let push_constants = ComputePushConstants {
            deltatime: self.delta_time(now),
            particle_count: PARTICLE_COUNT,
            interaction_radius: INTERACTION_RADIUS,
        };
        let push_constants_bytes = bytemuck::bytes_of(&push_constants);

        unsafe {
            let info = vk::CommandBufferBeginInfo::default()
                .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT);
            device
                .begin_command_buffer(self.command_buffer, &info)
                .unwrap();

            device.cmd_bind_pipeline(
                self.command_buffer,
                vk::PipelineBindPoint::COMPUTE,
                self.pipeline,
            );
            device.cmd_bind_descriptor_sets(
                self.command_buffer,
                vk::PipelineBindPoint::COMPUTE,
                self.pipeline_layout,
                0,
                &[storage.descriptor_set_from_direction(self.direction)],
                &[],
            );
            device.cmd_push_constants(
                self.command_buffer,
                self.pipeline_layout,
                vk::ShaderStageFlags::COMPUTE,
                0,
                push_constants_bytes,
            );
            device.cmd_dispatch(
                self.command_buffer,
                PARTICLE_COUNT.div_ceil(WORKGROUP_SIZE),
                1,
                1,
            );
            device.end_command_buffer(self.command_buffer).unwrap();

            let command_buffers = [self.command_buffer];
            let submit = vk::SubmitInfo::default().command_buffers(&command_buffers);

            device
                .queue_submit(device_context.queue, &[submit], self.is_done_fence)
                .unwrap();
        }

        self.direction = self.direction.invert();
        self.last_submit = now;
    }

    pub fn destroy(&self, device: &ash::Device) {
        unsafe {
            device.destroy_fence(self.is_done_fence, None);
            device.destroy_command_pool(self.command_pool, None);
            device.destroy_pipeline(self.pipeline, None);
            device.destroy_pipeline_layout(self.pipeline_layout, None);
        }
    }
}
