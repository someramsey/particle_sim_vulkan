use std::mem::offset_of;

use ash::vk;

use crate::{
    device_context::DeviceContext,
    shader_file::include_shader_file,
    storage::{CELL_CAPACITY, Storage},
};

#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
pub struct PushConstants {
    pub deltatime: f32,

    pub particle_type_amount: u32,
    pub particle_pole_amount: u32,

    pub pole_forces_outer_range: f32,
    pub pole_forces_inner_range: f32,
    pub body_radius: f32,
    pub body_repulsion_strength: f32,
    pub body_repulsion_falloff_scale: f32,
    pub body_repulsion_falloff_offset: f32,

    pub cell_width: f32,
    pub grid_width: f32,
    pub grid_cells: u32,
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
}

impl Physics {
    pub fn new(device_context: &DeviceContext, storage: &Storage) -> Self {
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
            .layout(pipeline_layout);

        let pipeline = unsafe {
            device
                .create_compute_pipelines(vk::PipelineCache::null(), &[info], None)
                .unwrap()[0]
        };

        unsafe {
            device.destroy_shader_module(module, None);
        }

        Self {
            pipeline,
            pipeline_layout,
        }
    }

    pub fn record(&self, device: &ash::Device, command_buffer: vk::CommandBuffer) {}

    pub fn destroy(self, device: &ash::Device) {
        unsafe {
            device.destroy_pipeline(self.pipeline, None);
            device.destroy_pipeline_layout(self.pipeline_layout, None);
        }
    }
}
