use std::mem::offset_of;

use ash::vk;
use glam::Vec2;

use crate::{
    device_context::DeviceContext,
    device_destructible::DeviceDestructible,
    shader_file::include_shader_file,
    simulation::{CELL_CAPACITY, CELL_WIDTH, SIM_DELTATIME, Simulation},
    vulkan_context::VulkanContext,
};

#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
struct PushConstants {
    deltatime: f32,

    click_position: Vec2,
    radius: f32,
    force: f32,

    cell_reach: i32,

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

pub struct ForceTool {
    pipeline: vk::Pipeline,
    pipeline_layout: vk::PipelineLayout,
}

impl ForceTool {
    pub fn new(device_context: &DeviceContext, ping_pong_layout: vk::DescriptorSetLayout) -> Self {
        let device = &device_context.logical_device;

        let set_layouts = [ping_pong_layout];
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
                .expect("failed to create the force tool pipeline layout")
        };

        let module = VulkanContext::create_shader_module(
            device,
            include_shader_file!("compute.force_tool.comp.spv"),
        )
        .expect("failed to create the force tool shader module");

        let specialization_constants = SpecializationConstants {
            cell_capacity: CELL_CAPACITY,
        };

        let specialization_info = vk::SpecializationInfo::default()
            .data(bytemuck::bytes_of(&specialization_constants))
            .map_entries(&SPECIALIZATION_MAP);

        let stage = vk::PipelineShaderStageCreateInfo::default()
            .stage(vk::ShaderStageFlags::COMPUTE)
            .module(module)
            .specialization_info(&specialization_info)
            .name(c"main");

        let info = vk::ComputePipelineCreateInfo::default()
            .stage(stage)
            .layout(pipeline_layout);

        let pipeline = unsafe {
            device
                .create_compute_pipelines(vk::PipelineCache::null(), &[info], None)
                .expect("failed to create the force tool compute pipeline")[0]
        };

        unsafe {
            device.destroy_shader_module(module, None);
        }

        Self {
            pipeline,
            pipeline_layout,
        }
    }

    pub fn record(
        &self,
        device: &ash::Device,
        command_buffer: vk::CommandBuffer,
        ping_pong_set: vk::DescriptorSet,
        position: Vec2,
        force: f32,
        radius: f32,
        simulation: &Simulation,
    ) {
        let cell_reach = (radius / CELL_WIDTH).ceil() as i32;

        let push_constants = PushConstants {
            deltatime: SIM_DELTATIME,

            click_position: position,
            radius,
            force,

            cell_width: CELL_WIDTH,
            grid_width: simulation.grid_width,
            grid_cells: simulation.grid_cells,

            cell_reach,
        };

        let push_constants_bytes = bytemuck::bytes_of(&push_constants);

        unsafe {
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
                &[ping_pong_set],
                &[],
            );

            device.cmd_push_constants(
                command_buffer,
                self.pipeline_layout,
                vk::ShaderStageFlags::COMPUTE,
                0,
                push_constants_bytes,
            );

            let span = (2 * cell_reach + 1) as u32;

            device.cmd_dispatch(command_buffer, span * span, 1, 1);
        };
    }
}

impl DeviceDestructible for ForceTool {
    unsafe fn destroy(self, device: &ash::Device) {
        unsafe {
            device.destroy_pipeline(self.pipeline, None);
            device.destroy_pipeline_layout(self.pipeline_layout, None);
        }
    }
}
