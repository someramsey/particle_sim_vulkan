use ash::vk;
use glam::Vec2;

use crate::{
    device_context::DeviceContext,
    graphics::{
        camera::{Camera, CameraProjection},
        frame_slot_carousel::FrameSlot,
        renderer::CLEAR_COLOR,
        swapchain_context::{SwapchainContext, SwapchainImageSlot},
    },
    shader::shader,
    storage::{
        CELL_CAPACITY, PARTICLE_BODY_RADIUS, PARTICLE_POLES_AMOUNT, PARTICLE_TYPE_AMOUNT, Storage,
        TOTAL_CAPACITY,
    },
};

#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
struct PushConstants {
    cell_capacity: u32,

    camera_projection: CameraProjection,

    particle_radius: f32,

    particle_type_amount: u32,
    particle_pole_amount: u32,
}

pub struct ParticleRenderer {
    pipeline: vk::Pipeline,
    pipeline_layout: vk::PipelineLayout,
}

impl ParticleRenderer {
    pub fn new(
        device_context: &DeviceContext,
        swapchain_context: &SwapchainContext,
        storage: &Storage,
    ) -> Self {
        let device = &device_context.logical_device;

        let set_layouts = [storage.fixed_layout, storage.ping_pong_layout];
        let push_ranges = [vk::PushConstantRange::default()
            .stage_flags(vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT)
            .offset(0)
            .size(size_of::<PushConstants>() as u32)];

        let pipeline_layout = unsafe {
            device_context
                .logical_device
                .create_pipeline_layout(
                    &vk::PipelineLayoutCreateInfo::default()
                        .set_layouts(&set_layouts)
                        .push_constant_ranges(&push_ranges),
                    None,
                )
                .unwrap()
        };

        let vert_module =
            device_context.create_shader_module(shader!("graphics.draw_particles.vertexMain.spv"));
        let frag_module = device_context
            .create_shader_module(shader!("graphics.draw_particles.fragmentMain.spv"));

        let stages = [
            vk::PipelineShaderStageCreateInfo::default()
                .stage(vk::ShaderStageFlags::VERTEX)
                .module(vert_module)
                .name(c"main"),
            vk::PipelineShaderStageCreateInfo::default()
                .stage(vk::ShaderStageFlags::FRAGMENT)
                .module(frag_module)
                .name(c"main"),
        ];

        let vertex_input = vk::PipelineVertexInputStateCreateInfo::default();
        let input_assembly = vk::PipelineInputAssemblyStateCreateInfo::default()
            .topology(vk::PrimitiveTopology::TRIANGLE_STRIP);

        let viewport = vk::PipelineViewportStateCreateInfo::default()
            .viewport_count(1)
            .scissor_count(1);
        let dynamic_states = [vk::DynamicState::VIEWPORT, vk::DynamicState::SCISSOR];
        let dynamic = vk::PipelineDynamicStateCreateInfo::default().dynamic_states(&dynamic_states);

        let rasterization = vk::PipelineRasterizationStateCreateInfo::default()
            .polygon_mode(vk::PolygonMode::FILL)
            .cull_mode(vk::CullModeFlags::NONE)
            .front_face(vk::FrontFace::CLOCKWISE)
            .line_width(1.0);

        let multisample = vk::PipelineMultisampleStateCreateInfo::default()
            .rasterization_samples(vk::SampleCountFlags::TYPE_1);

        let blend_attachments = [vk::PipelineColorBlendAttachmentState::default()
            .blend_enable(false)
            .color_write_mask(vk::ColorComponentFlags::RGBA)];
        let color_blend =
            vk::PipelineColorBlendStateCreateInfo::default().attachments(&blend_attachments);

        let color_formats = [swapchain_context.format];
        let mut rendering_info =
            vk::PipelineRenderingCreateInfo::default().color_attachment_formats(&color_formats);

        let info = vk::GraphicsPipelineCreateInfo::default()
            .layout(pipeline_layout)
            .stages(&stages)
            .vertex_input_state(&vertex_input)
            .input_assembly_state(&input_assembly)
            .viewport_state(&viewport)
            .rasterization_state(&rasterization)
            .multisample_state(&multisample)
            .color_blend_state(&color_blend)
            .dynamic_state(&dynamic)
            .push_next(&mut rendering_info);

        let pipeline = unsafe {
            device
                .create_graphics_pipelines(vk::PipelineCache::null(), &[info], None)
                .unwrap()[0]
        };

        unsafe {
            device.destroy_shader_module(vert_module, None);
            device.destroy_shader_module(frag_module, None);
        }

        Self {
            pipeline,
            pipeline_layout,
        }
    }

    
    pub fn record(
        &self,
        device: &ash::Device,
        camera: &Camera,
        command_buffer: vk::CommandBuffer,
        particle_set: vk::DescriptorSet,
        fixed_set: vk::DescriptorSet,
    ) {
        unsafe {
            let push_constants = PushConstants {
                cell_capacity: CELL_CAPACITY,
                particle_radius: PARTICLE_BODY_RADIUS,

                camera_projection: camera.projection(),

                particle_type_amount: PARTICLE_TYPE_AMOUNT,
                particle_pole_amount: PARTICLE_POLES_AMOUNT,
            };
            let push_constants_bytes = bytemuck::bytes_of(&push_constants);

            device.cmd_bind_pipeline(
                command_buffer,
                vk::PipelineBindPoint::GRAPHICS,
                self.pipeline,
            );

            device.cmd_bind_descriptor_sets(
                command_buffer,
                vk::PipelineBindPoint::GRAPHICS,
                self.pipeline_layout,
                0,
                &[fixed_set, particle_set],
                &[],
            );
            device.cmd_push_constants(
                command_buffer,
                self.pipeline_layout,
                vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT,
                0,
                push_constants_bytes,
            );

            device.cmd_draw(command_buffer, 4, TOTAL_CAPACITY, 0, 0);
        }
    }

    pub fn destroy(self, device: &ash::Device) {
        unsafe {
            device.destroy_pipeline(self.pipeline, None);
            device.destroy_pipeline_layout(self.pipeline_layout, None);
        }
    }
}
