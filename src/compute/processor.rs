use ash::vk;
use std::mem::offset_of;

use crate::{
    compute::force_tool::{Force, ForceTool},
    device_context::DeviceContext,
    shader_file::include_shader_file,
    storage::{
        CELL_CAPACITY, CELL_WIDTH, GRID_CELLS, GRID_WIDTH, PARTICLE_BODY_RADIUS,
        PARTICLE_BODY_REPULSION_INNER_RANGE, PARTICLE_BODY_REPULSION_OUTER_RANGE,
        PARTICLE_BODY_REPULSION_STRENGTH, PARTICLE_POLES_AMOUNT, PARTICLE_POLES_FORCE_INNER_RANGE,
        PARTICLE_POLES_FORCE_OUTER_RANGE, PARTICLE_TYPE_AMOUNT, SIM_DELTATIME, Storage,
    },
    time_recorder::{TimeRecorder, TimestampTicket},
};

#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
struct PushConstants {
    deltatime: f32,

    particle_type_amount: u32,
    particle_pole_amount: u32,

    pole_forces_outer_range: f32,
    pole_forces_inner_range: f32,
    body_radius: f32,
    body_repulsion_strength: f32,
    body_repulsion_falloff_scale: f32,
    body_repulsion_falloff_offset: f32,

    cell_width: f32,
    grid_width: f32,
    grid_cells: u32,
}

#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
struct SpecializationConstants {
    cell_capacity: u32,
}

const SPECIALIZATION_MAP: [vk::SpecializationMapEntry; 1] = [vk::SpecializationMapEntry {
    constant_id: 0,
    offset: offset_of!(SpecializationConstants, cell_capacity) as u32,
    size: size_of::<u32>(),
}];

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
    pipeline: vk::Pipeline,
    pipeline_layout: vk::PipelineLayout,

    command_pool: vk::CommandPool,
    command_buffer: vk::CommandBuffer,
    is_done_fence: vk::Fence,

    step_in_flight: bool,

    pub time_recorder: TimeRecorder,
    timestamp_ticket: TimestampTicket,

    pub direction: Direction,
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

        let (pipeline, pipeline_layout) = Self::create_pipeline(device_context, storage);

        let mut time_recorder = TimeRecorder::new(device_context, 1);
        let timestamp_ticket = time_recorder.create_timestamp_ticket();

        let force_tool = ForceTool::new(device_context, storage);

        Processor {
            command_pool,
            command_buffer,
            pipeline,
            pipeline_layout,
            direction: Direction::Forward,
            is_done_fence,
            step_in_flight: false,
            time_recorder,
            timestamp_ticket,
            force_tool,
        }
    }

    fn create_pipeline(
        device_context: &DeviceContext,
        storage: &Storage,
    ) -> (vk::Pipeline, vk::PipelineLayout) {
        let device = &device_context.logical_device;

        let set_layouts = [storage.fixed_layout, storage.ping_pong_layout];
        let push_ranges = [vk::PushConstantRange::default()
            .stage_flags(vk::ShaderStageFlags::COMPUTE)
            .offset(0)
            .size(size_of::<PushConstants>() as u32)];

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
            device_context.create_shader_module(include_shader_file!("compute.physics.main.spv"));

        let specialization_constants = SpecializationConstants {
            cell_capacity: CELL_CAPACITY,
        };

        let specialization_info = &vk::SpecializationInfo::default()
            .data(bytemuck::bytes_of(&specialization_constants))
            .map_entries(&SPECIALIZATION_MAP);

        let stage = vk::PipelineShaderStageCreateInfo::default()
            .stage(vk::ShaderStageFlags::COMPUTE)
            .module(module)
            .specialization_info(specialization_info)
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

        const BODY_REPULSION_FALLOFF_SCALE: f32 = 1.0
            / ((PARTICLE_BODY_REPULSION_OUTER_RANGE * PARTICLE_BODY_REPULSION_OUTER_RANGE)
                - (PARTICLE_BODY_REPULSION_INNER_RANGE * PARTICLE_BODY_REPULSION_INNER_RANGE));

        const BODY_REPULSION_FALLOFF_OFFSET: f32 = (PARTICLE_BODY_REPULSION_OUTER_RANGE
            * PARTICLE_BODY_REPULSION_OUTER_RANGE)
            * BODY_REPULSION_FALLOFF_SCALE;

        let push_constants = PushConstants {
            deltatime: SIM_DELTATIME,

            particle_type_amount: PARTICLE_TYPE_AMOUNT,
            particle_pole_amount: PARTICLE_POLES_AMOUNT,

            pole_forces_outer_range: PARTICLE_POLES_FORCE_OUTER_RANGE,

            pole_forces_inner_range: PARTICLE_POLES_FORCE_INNER_RANGE,

            body_radius: PARTICLE_BODY_RADIUS,
            body_repulsion_strength: PARTICLE_BODY_REPULSION_STRENGTH,
            body_repulsion_falloff_scale: BODY_REPULSION_FALLOFF_SCALE,
            body_repulsion_falloff_offset: BODY_REPULSION_FALLOFF_OFFSET,
            cell_width: CELL_WIDTH,
            grid_width: GRID_WIDTH,
            grid_cells: GRID_CELLS,
        };
        let push_constants_bytes = bytemuck::bytes_of(&push_constants);

        unsafe {
            let info = vk::CommandBufferBeginInfo::default()
                .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT);

            device
                .begin_command_buffer(self.command_buffer, &info)
                .unwrap();

            self.time_recorder
                .collect(device, self.command_buffer, self.timestamp_ticket);

            self.time_recorder
                .record_begin(device, self.command_buffer, self.timestamp_ticket);

            let before_fill = [vk::MemoryBarrier2::default()
                .src_stage_mask(
                    vk::PipelineStageFlags2::COMPUTE_SHADER
                        | vk::PipelineStageFlags2::VERTEX_SHADER,
                )
                .src_access_mask(
                    vk::AccessFlags2::SHADER_STORAGE_READ | vk::AccessFlags2::SHADER_STORAGE_WRITE,
                )
                .dst_stage_mask(vk::PipelineStageFlags2::TRANSFER)
                .dst_access_mask(vk::AccessFlags2::TRANSFER_WRITE)];
            device.cmd_pipeline_barrier2(
                self.command_buffer,
                &vk::DependencyInfo::default().memory_barriers(&before_fill),
            );

            let target_cell_populations_buffer = match self.direction {
                Direction::Forward => &storage.buffers.cell_populations_b,
                Direction::Backward => &storage.buffers.cell_populations_a,
            };

            device.cmd_fill_buffer(
                self.command_buffer,
                target_cell_populations_buffer.handle,
                0,
                vk::WHOLE_SIZE,
                0,
            );
            device.cmd_fill_buffer(
                self.command_buffer,
                storage.buffers.migrations.handle,
                0,
                vk::WHOLE_SIZE,
                0,
            );

            let before_dispatch = [vk::MemoryBarrier2::default()
                .src_stage_mask(
                    vk::PipelineStageFlags2::TRANSFER | vk::PipelineStageFlags2::COMPUTE_SHADER,
                )
                .src_access_mask(
                    vk::AccessFlags2::TRANSFER_WRITE | vk::AccessFlags2::SHADER_STORAGE_WRITE,
                )
                .dst_stage_mask(vk::PipelineStageFlags2::COMPUTE_SHADER)
                .dst_access_mask(
                    vk::AccessFlags2::SHADER_STORAGE_READ | vk::AccessFlags2::SHADER_STORAGE_WRITE,
                )];
            device.cmd_pipeline_barrier2(
                self.command_buffer,
                &vk::DependencyInfo::default().memory_barriers(&before_dispatch),
            );

            device.cmd_bind_pipeline(
                self.command_buffer,
                vk::PipelineBindPoint::COMPUTE,
                self.pipeline,
            );

            let ping_pong_set = match self.direction {
                Direction::Forward => storage.forwards_set,
                Direction::Backward => storage.backwards_set,
            };

            device.cmd_bind_descriptor_sets(
                self.command_buffer,
                vk::PipelineBindPoint::COMPUTE,
                self.pipeline_layout,
                0,
                &[storage.fixed_set, ping_pong_set],
                &[],
            );
            device.cmd_push_constants(
                self.command_buffer,
                self.pipeline_layout,
                vk::ShaderStageFlags::COMPUTE,
                0,
                push_constants_bytes,
            );
            device.cmd_dispatch(self.command_buffer, GRID_CELLS * GRID_CELLS, 1, 1);

            self.time_recorder
                .record_end(device, self.command_buffer, self.timestamp_ticket);

            let before_force_tool = [vk::MemoryBarrier2::default()
                .src_stage_mask(vk::PipelineStageFlags2::COMPUTE_SHADER)
                .src_access_mask(vk::AccessFlags2::SHADER_STORAGE_WRITE)
                .dst_stage_mask(vk::PipelineStageFlags2::COMPUTE_SHADER)
                .dst_access_mask(
                    vk::AccessFlags2::SHADER_STORAGE_READ | vk::AccessFlags2::SHADER_STORAGE_WRITE,
                )];
            device.cmd_pipeline_barrier2(
                self.command_buffer,
                &vk::DependencyInfo::default().memory_barriers(&before_force_tool),
            );

            if let Some(force) = force {
                self.force_tool
                    .record(device, self.command_buffer, ping_pong_set, force);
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

    pub fn destroy(self, device: &ash::Device) {
        self.time_recorder.destroy(device);
        self.force_tool.destroy(device);

        unsafe {
            device.destroy_fence(self.is_done_fence, None);
            device.destroy_command_pool(self.command_pool, None);
            device.destroy_pipeline(self.pipeline, None);
            device.destroy_pipeline_layout(self.pipeline_layout, None);
        }
    }
}
