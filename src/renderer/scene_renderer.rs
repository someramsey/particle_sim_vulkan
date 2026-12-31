use ash::vk;
use glam::{Vec2, Vec3};

use crate::{
    camera::CameraProjection,
    device_context::DeviceContext,
    device_destructible::DeviceDestructible,
    renderer::{
        particle_renderer::ParticleRenderer, rect_renderer::RectRenderer,
        swapchain_context::SwapchainImageHandle,
    },
    simulation::{PARTICLE_BODY_RADIUS, Simulation},
    timing::gpu_timestamper::{GpuTimestamper, TimestampCategoryTicket, TimestampPairTicket},
    vulkan_context::VulkanContext,
};

const CLEAR_COLOR: vk::ClearColorValue = vk::ClearColorValue {
    float32: [0.07, 0.07, 0.07, 1.0],
};
const WORLD_BACKGROUND_COLOR: Vec3 = Vec3::new(0.07, 0.07, 0.07);
const WORLD_BORDER_COLOR: Vec3 = Vec3::new(0.1, 0.1, 0.1);

pub struct SceneRenderer {
    particle_renderer: ParticleRenderer,
    rect_renderer: RectRenderer,
    timing_category: TimestampCategoryTicket,
}

impl SceneRenderer {
    pub fn new(
        device_context: &DeviceContext,
        fixed_layout: vk::DescriptorSetLayout,
        ping_pong_layout: vk::DescriptorSetLayout,
        color_format: vk::Format,
        timing_category: TimestampCategoryTicket,
    ) -> Self {
        let particle_renderer =
            ParticleRenderer::new(device_context, fixed_layout, ping_pong_layout, color_format);
        let rect_renderer = RectRenderer::new(device_context, color_format);

        Self {
            particle_renderer,
            rect_renderer,
            timing_category,
        }
    }

    pub fn record(
        &self,
        device: &ash::Device,
        command_buffer: vk::CommandBuffer,
        swapchain_image_slot: &SwapchainImageHandle,
        camera_projection: CameraProjection,
        render_area: vk::Rect2D,
        particle_set: vk::DescriptorSet,
        fixed_set: vk::DescriptorSet,
        timestamper: &mut GpuTimestamper,
        timestamp_ticket: TimestampPairTicket,
        simulation: &Simulation,
    ) {
        unsafe {
            timestamper.record_timestamp_begin(
                device,
                command_buffer,
                timestamp_ticket,
                self.timing_category,
            );
        }

        let color_attachments = [vk::RenderingAttachmentInfo::default()
            .image_view(swapchain_image_slot.image_view)
            .image_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)
            .load_op(vk::AttachmentLoadOp::CLEAR)
            .clear_value(vk::ClearValue { color: CLEAR_COLOR })
            .store_op(vk::AttachmentStoreOp::STORE)];

        unsafe {
            device.cmd_begin_rendering(
                command_buffer,
                &vk::RenderingInfo::default()
                    .render_area(render_area)
                    .layer_count(1)
                    .color_attachments(&color_attachments),
            );
        }

        let min = Vec2::new(0.0, 0.0);
        let max = Vec2::splat(simulation.grid_width);

        let pad = Vec2::new(PARTICLE_BODY_RADIUS, PARTICLE_BODY_RADIUS);

        self.rect_renderer.record(
            device,
            camera_projection,
            command_buffer,
            min - pad,
            max + pad,
            WORLD_BACKGROUND_COLOR,
        );

        self.rect_renderer.record(
            device,
            camera_projection,
            command_buffer,
            min,
            max,
            WORLD_BORDER_COLOR,
        );

        self.particle_renderer.record(
            device,
            camera_projection,
            command_buffer,
            particle_set,
            fixed_set,
            simulation,
        );

        unsafe { device.cmd_end_rendering(command_buffer) };

        unsafe {
            timestamper.record_timestamp_end(
                device,
                command_buffer,
                timestamp_ticket,
                self.timing_category,
            );
        }
    }

    pub fn create_scene_pipeline(
        device_context: &DeviceContext,
        color_format: vk::Format,
        pipeline_layout: vk::PipelineLayout,
        vertex_shader_bytes: &[u8],
        fragment_shader_bytes: &[u8],
    ) -> vk::Pipeline {
        let vert_module = VulkanContext::create_shader_module(
            &device_context.logical_device,
            vertex_shader_bytes,
        )
        .expect("failed to create shader module");
        let frag_module = VulkanContext::create_shader_module(
            &device_context.logical_device,
            fragment_shader_bytes,
        )
        .expect("failed to create shader module");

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

        let color_formats = [color_format];
        let mut rendering_info =
            vk::PipelineRenderingCreateInfo::default().color_attachment_formats(&color_formats);

        let create_info = vk::GraphicsPipelineCreateInfo::default()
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

        let pipeline =
            VulkanContext::create_graphics_pipeline(&device_context.logical_device, create_info)
                .expect("failed to create the scene graphics pipeline");

        unsafe {
            device_context
                .logical_device
                .destroy_shader_module(vert_module, None);
            device_context
                .logical_device
                .destroy_shader_module(frag_module, None);
        }

        pipeline
    }

    pub fn destroy(self, device: &ash::Device) {
        unsafe {
            self.particle_renderer.destroy(device);
            self.rect_renderer.destroy(device);
        }
    }
}
