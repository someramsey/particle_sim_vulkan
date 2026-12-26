use std::mem::offset_of;

use ash::vk;

use crate::{
    buffer_manager::Buffer,
    device_context::DeviceContext,
    device_destructible::DeviceDestructible,
    shader_file::include_shader_file,
    storage::{
        CELL_CAPACITY, CELL_WIDTH, GRID_CELLS, GRID_WIDTH, PARTICLE_BODY_RADIUS,
        PARTICLE_BODY_REPULSION_INNER_RANGE, PARTICLE_BODY_REPULSION_OUTER_RANGE,
        PARTICLE_BODY_REPULSION_STRENGTH, PARTICLE_POLES_AMOUNT, PARTICLE_POLES_FORCE_INNER_RANGE,
        PARTICLE_POLES_FORCE_OUTER_RANGE, PARTICLE_TYPE_AMOUNT, SIM_DELTATIME, Storage,
    },
    time_recorder::{TimeRecorder, TimeRecorderLayout, TimestampTicket, TimingCategoryTicket},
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

pub struct Physics {
    pub pipeline: vk::Pipeline,
    pub pipeline_layout: vk::PipelineLayout,
    pub timing_category: TimingCategoryTicket,
}

impl Physics {
    pub fn new(
        device_context: &DeviceContext,
        time_recorder_layout: &mut TimeRecorderLayout,
        storage: &Storage,
    ) -> Self {
        let device = &device_context.logical_device;

        let set_layouts = [storage.fixed_layout, storage.ping_pong_layout];
        let push_ranges = [vk::PushConstantRange::default()
            .stage_flags(vk::ShaderStageFlags::COMPUTE)
            .offset(0)
            .size(size_of::<PushConstants>() as u32)];

        let pipeline_layout = unsafe {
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
            device_context.create_shader_module(include_shader_file!("compute.physics.comp.spv"));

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
            .layout(pipeline_layout);

        let pipeline = unsafe {
            device
                .create_compute_pipelines(vk::PipelineCache::null(), &[info], None)
                .unwrap()[0]
        };

        unsafe {
            device.destroy_shader_module(module, None);
        }

        let timing_category = time_recorder_layout.create_timing_category_ticket();

        Self {
            pipeline,
            pipeline_layout,
            timing_category,
        }
    }

    pub fn record(
        &self,
        device_context: &DeviceContext,
        command_buffer: vk::CommandBuffer,
        time_recorder: &mut TimeRecorder,
        timestamp_ticket: TimestampTicket,
        fixed_set: vk::DescriptorSet,
        ping_pong_set: vk::DescriptorSet,
        target_cell_populations_buffer: &Buffer,
        storage: &Storage,
    ) {
        let device = &device_context.logical_device;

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
            time_recorder.record_begin(
                device,
                command_buffer,
                timestamp_ticket,
                self.timing_category,
            );

            device_context.memory_barrier(
                command_buffer,
                (
                    vk::PipelineStageFlags2::COMPUTE_SHADER
                        | vk::PipelineStageFlags2::VERTEX_SHADER,
                    vk::AccessFlags2::SHADER_STORAGE_READ | vk::AccessFlags2::SHADER_STORAGE_WRITE,
                ),
                (
                    vk::PipelineStageFlags2::TRANSFER,
                    vk::AccessFlags2::TRANSFER_WRITE,
                ),
            );

            device.cmd_fill_buffer(
                command_buffer,
                target_cell_populations_buffer.handle,
                0,
                vk::WHOLE_SIZE,
                0,
            );
            device.cmd_fill_buffer(
                command_buffer,
                storage.migrations.handle,
                0,
                vk::WHOLE_SIZE,
                0,
            );

            device_context.memory_barrier(
                command_buffer,
                (
                    vk::PipelineStageFlags2::TRANSFER | vk::PipelineStageFlags2::COMPUTE_SHADER,
                    vk::AccessFlags2::TRANSFER_WRITE | vk::AccessFlags2::SHADER_STORAGE_WRITE,
                ),
                (
                    vk::PipelineStageFlags2::COMPUTE_SHADER,
                    vk::AccessFlags2::SHADER_STORAGE_READ | vk::AccessFlags2::SHADER_STORAGE_WRITE,
                ),
            );

            device.cmd_bind_pipeline(
                command_buffer,
                vk::PipelineBindPoint::COMPUTE,
                self.pipeline,
            );

            device.cmd_bind_descriptor_sets(
                command_buffer,
                vk::PipelineBindPoint::COMPUTE,
                self.pipeline_layout,
                0,
                &[fixed_set, ping_pong_set],
                &[],
            );

            device.cmd_push_constants(
                command_buffer,
                self.pipeline_layout,
                vk::ShaderStageFlags::COMPUTE,
                0,
                push_constants_bytes,
            );

            device.cmd_dispatch(command_buffer, GRID_CELLS * GRID_CELLS, 1, 1);

            time_recorder.record_end(
                device,
                command_buffer,
                timestamp_ticket,
                self.timing_category,
            );
        }
    }
}

impl DeviceDestructible for Physics {
    unsafe fn destroy(self, device: &ash::Device) {
        unsafe {
            device.destroy_pipeline(self.pipeline, None);
            device.destroy_pipeline_layout(self.pipeline_layout, None);
        }
    }
}
