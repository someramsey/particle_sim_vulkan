use ash::vk;
use glam::{Vec2, Vec3};

use crate::{
    device_context::DeviceContext,
    device_destructible::DeviceDestructible,
    graphics::{
        camera::{Camera, CameraProjection},
        renderer,
        swapchain_context::SwapchainContext,
    },
    shader_file::include_shader_file,
};

#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
struct PushConstants {
    camera_projection: CameraProjection,
    min_corner: Vec2,
    max_corner: Vec2,
    color: Vec3,
}

pub struct RectRenderer {
    pipeline: vk::Pipeline,
    pipeline_layout: vk::PipelineLayout,
}

impl RectRenderer {
    pub fn new(device_context: &DeviceContext, swapchain_context: &SwapchainContext) -> Self {
        let device = &device_context.logical_device;

        let push_ranges = [vk::PushConstantRange::default()
            .stage_flags(vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT)
            .offset(0)
            .size(size_of::<PushConstants>() as u32)];

        let pipeline_layout = unsafe {
            device
                .create_pipeline_layout(
                    &vk::PipelineLayoutCreateInfo::default().push_constant_ranges(&push_ranges),
                    None,
                )
                .unwrap()
        };

        let pipeline = renderer::create_scene_pipeline(
            device_context,
            swapchain_context.format,
            pipeline_layout,
            include_shader_file!("graphics.draw_rect.vert.spv"),
            include_shader_file!("graphics.draw_rect.frag.spv"),
        );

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
        min_corner: Vec2,
        max_corner: Vec2,
        color: Vec3,
    ) {
        let push_constants = PushConstants {
            camera_projection: camera.projection(),
            min_corner,
            max_corner,
            color,
        };

        unsafe {
            device.cmd_bind_pipeline(
                command_buffer,
                vk::PipelineBindPoint::GRAPHICS,
                self.pipeline,
            );

            device.cmd_push_constants(
                command_buffer,
                self.pipeline_layout,
                vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT,
                0,
                bytemuck::bytes_of(&push_constants),
            );

            device.cmd_draw(command_buffer, 4, 1, 0, 0);
        }
    }
}

impl DeviceDestructible for RectRenderer {
    unsafe fn destroy(self, device: &ash::Device) {
        unsafe {
            device.destroy_pipeline(self.pipeline, None);
            device.destroy_pipeline_layout(self.pipeline_layout, None);
        }
    }
}
