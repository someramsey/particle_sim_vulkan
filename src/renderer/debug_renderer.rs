#![allow(unused)]

use ash::vk;
use glam::Vec2;

use crate::{
    device_context::DeviceContext, shader_file::include_shader_file, vulkan_context::VulkanContext,
};

#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
struct PushConstants {
    color: [f32; 4],
    points: [Vec2; 4],
}

struct Resources {
    pipeline: vk::Pipeline,
    layout: vk::PipelineLayout,
    color_format: vk::Format,
}

static mut RESOURCES: Option<Resources> = None;

fn ensure_init(device_context: &DeviceContext, color_format: vk::Format) {
    let device = &device_context.logical_device;

    let slot: &mut Option<Resources> = unsafe { &mut *std::ptr::addr_of_mut!(RESOURCES) };

    let stale = slot
        .as_ref()
        .map_or(true, |r| r.color_format != color_format);

    if stale {
        if let Some(old) = slot.take() {
            unsafe { old.destroy(device) };
        }
        *slot = Some(Resources::create(device_context, color_format));
    }
}

pub fn draw(
    device_context: &DeviceContext,
    command_buffer: vk::CommandBuffer,
    image_view: vk::ImageView,
    color_format: vk::Format,
    viewports: &[vk::Viewport],
    render_area: vk::Rect2D,
    camera_position: Vec2,
    camera_zoom: f32,
    aspect_ratio: f32,
    color: [f32; 4],
    from: Vec2,
    to: Vec2,
) {
    ensure_init(device_context, color_format);

    let slot: &Option<Resources> = unsafe { &*std::ptr::addr_of!(RESOURCES) };

    slot.as_ref()
        .unwrap()
        .render(
            &device_context.logical_device,
            command_buffer,
            image_view,
            viewports,
            render_area,
            camera_position,
            camera_zoom,
            aspect_ratio,
            color,
            from,
            to,
        );
}

impl Resources {
    fn create(device_context: &DeviceContext, color_format: vk::Format) -> Self {
        let device = &device_context.logical_device;

        let push_ranges = [vk::PushConstantRange::default()
            .stage_flags(vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT)
            .offset(0)
            .size(size_of::<PushConstants>() as u32)];

        let layout = unsafe {
            device
                .create_pipeline_layout(
                    &vk::PipelineLayoutCreateInfo::default().push_constant_ranges(&push_ranges),
                    None,
                )
                .unwrap()
        };

        let vert_module = VulkanContext::create_shader_module(
            device,
            include_shader_file!("debug.debug.vert.spv"),
        )
        .unwrap();

        let frag_module = VulkanContext::create_shader_module(
            device,
            include_shader_file!("debug.debug.frag.spv"),
        )
        .unwrap();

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

        let viewport_state = vk::PipelineViewportStateCreateInfo::default()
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

        let info = vk::GraphicsPipelineCreateInfo::default()
            .layout(layout)
            .stages(&stages)
            .vertex_input_state(&vertex_input)
            .input_assembly_state(&input_assembly)
            .viewport_state(&viewport_state)
            .rasterization_state(&rasterization)
            .multisample_state(&multisample)
            .color_blend_state(&color_blend)
            .dynamic_state(&dynamic)
            .push_next(&mut rendering_info);

        let pipeline = unsafe {
            let p = device
                .create_graphics_pipelines(vk::PipelineCache::null(), &[info], None)
                .unwrap()[0];
            device.destroy_shader_module(vert_module, None);
            device.destroy_shader_module(frag_module, None);
            p
        };

        Resources {
            pipeline,
            layout,
            color_format,
        }
    }

    fn render(
        &self,
        device: &ash::Device,
        command_buffer: vk::CommandBuffer,
        image_view: vk::ImageView,
        viewports: &[vk::Viewport],
        render_area: vk::Rect2D,
        camera_position: Vec2,
        camera_zoom: f32,
        aspect_ratio: f32,
        color: [f32; 4],
        from: Vec2,
        to: Vec2,
    ) {
        let color_attachments = [vk::RenderingAttachmentInfo::default()
            .image_view(image_view)
            .image_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)
            .load_op(vk::AttachmentLoadOp::LOAD)
            .store_op(vk::AttachmentStoreOp::STORE)];

        let rendering_info = vk::RenderingInfo::default()
            .render_area(render_area)
            .layer_count(1)
            .color_attachments(&color_attachments);

        let world_to_ndc = |world: Vec2| -> Vec2 {
            let d = (world - camera_position) * camera_zoom;
            Vec2::new(d.x / aspect_ratio, d.y)
        };

        let push_constants = PushConstants {
            color,
            points: [
                world_to_ndc(Vec2::new(from.x, from.y)),
                world_to_ndc(Vec2::new(to.x, from.y)),
                world_to_ndc(Vec2::new(from.x, to.y)),
                world_to_ndc(Vec2::new(to.x, to.y)),
            ],
        };
        let push_constant_bytes = bytemuck::bytes_of(&push_constants);

        unsafe {
            device.cmd_bind_pipeline(
                command_buffer,
                vk::PipelineBindPoint::GRAPHICS,
                self.pipeline,
            );
            device.cmd_set_viewport(command_buffer, 0, viewports);
            device.cmd_set_scissor(command_buffer, 0, &[render_area]);
            device.cmd_push_constants(
                command_buffer,
                self.layout,
                vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT,
                0,
                push_constant_bytes,
            );
            device.cmd_begin_rendering(command_buffer, &rendering_info);
            device.cmd_draw(command_buffer, 4, 1, 0, 0);
            device.cmd_end_rendering(command_buffer);
        }
    }

    unsafe fn destroy(&self, device: &ash::Device) {
        unsafe {
            device.destroy_pipeline(self.pipeline, None);
            device.destroy_pipeline_layout(self.layout, None);
        }
    }
}
