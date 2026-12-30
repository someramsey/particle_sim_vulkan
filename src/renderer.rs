pub mod debug_renderer;
pub mod egui_renderer;
mod frame_in_flight_carousel;
mod particle_renderer;
mod presenter;
mod profiler;
mod rect_renderer;
mod scene_renderer;
mod swapchain_context;

use std::{cell::Cell, sync::Arc};

use crate::{
    app::AppState,
    camera::Camera,
    device_context::DeviceContext,
    device_destructible::DeviceDestructible,
    renderer::{
        egui_renderer::EguiRenderer, frame_in_flight_carousel::FrameInFlightCarousel,
        presenter::Presenter, profiler::Profiler, scene_renderer::SceneRenderer,
        swapchain_context::SwapchainImageHandle,
    },
    storage::Storage,
    timing::gpu_timestamper::GpuTimestamperLayout,
    vulkan_context::VulkanContext,
};
use ash::{khr, vk};
use glam::{UVec2, Vec2};
use vk_mem::Allocator;

pub const IN_FLIGHT_FRAME_COUNT: usize = 3;

pub const COLOR_RANGE: vk::ImageSubresourceRange = vk::ImageSubresourceRange {
    aspect_mask: vk::ImageAspectFlags::COLOR,
    base_mip_level: 0,
    level_count: 1,
    base_array_layer: 0,
    layer_count: 1,
};

#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
pub struct CameraProjection {
    pub position: Vec2,
    pub world_to_clip_scale: Vec2,
}

impl CameraProjection {
    pub fn new(camera: &Camera, aspect_ratio: f32) -> Self {
        Self {
            position: camera.position,
            world_to_clip_scale: camera.world_to_clip_scale(aspect_ratio),
        }
    }
}

pub struct Renderer {
    pub presenter: Presenter,
    frame_in_flight_carousel: Cell<FrameInFlightCarousel>,

    scene_renderer: SceneRenderer,
    pub egui_renderer: EguiRenderer,

    profiler: Profiler,
}

impl Renderer {
    pub fn new(
        instance: &ash::Instance,
        device_context: &DeviceContext,
        surface_loader: khr::surface::Instance,
        surface: vk::SurfaceKHR,
        storage: &Storage,
        allocator: Arc<Allocator>,
        window_size: UVec2,
    ) -> Self {
        let mut gpu_timestamper_layout = GpuTimestamperLayout::new();

        let presenter = Presenter::new(
            instance,
            device_context,
            surface_loader,
            surface,
            window_size,
        );

        let frame_in_flight_carousel =
            FrameInFlightCarousel::new(&device_context, &mut gpu_timestamper_layout);

        let scene_rendering_timing_category = gpu_timestamper_layout.category_ticket();
        let scene_renderer = SceneRenderer::new(
            device_context,
            storage,
            presenter.surface_format.format,
            scene_rendering_timing_category,
        );

        let gui_rendering_timing_category = gpu_timestamper_layout.category_ticket();
        let egui_renderer = EguiRenderer::new(
            device_context,
            allocator,
            presenter.surface_format.format,
            gui_rendering_timing_category,
        );

        let profiler = Profiler::new(
            device_context,
            gpu_timestamper_layout,
            scene_rendering_timing_category,
            gui_rendering_timing_category,
        );

        Renderer {
            presenter,
            frame_in_flight_carousel: Cell::new(frame_in_flight_carousel),
            scene_renderer,
            egui_renderer,
            profiler,
        }
    }

    fn transition_to_attachment(
        device_context: &DeviceContext,
        command_buffer: vk::CommandBuffer,
        image: vk::Image,
    ) {
        VulkanContext::record_image_barrier(
            &device_context.logical_device,
            command_buffer,
            image,
            COLOR_RANGE,
            (
                vk::ImageLayout::UNDEFINED,
                vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL,
            ),
            (
                vk::PipelineStageFlags2::COLOR_ATTACHMENT_OUTPUT,
                vk::AccessFlags2::NONE,
            ),
            (
                vk::PipelineStageFlags2::COLOR_ATTACHMENT_OUTPUT,
                vk::AccessFlags2::COLOR_ATTACHMENT_WRITE,
            ),
        );
    }

    fn barrier_scene_to_egui(
        device_context: &DeviceContext,
        command_buffer: vk::CommandBuffer,
        image: vk::Image,
    ) {
        VulkanContext::record_image_barrier(
            &device_context.logical_device,
            command_buffer,
            image,
            COLOR_RANGE,
            (
                vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL,
                vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL,
            ),
            (
                vk::PipelineStageFlags2::COLOR_ATTACHMENT_OUTPUT,
                vk::AccessFlags2::COLOR_ATTACHMENT_WRITE,
            ),
            (
                vk::PipelineStageFlags2::COLOR_ATTACHMENT_OUTPUT,
                vk::AccessFlags2::COLOR_ATTACHMENT_READ | vk::AccessFlags2::COLOR_ATTACHMENT_WRITE,
            ),
        );
    }

    fn transition_to_present(
        device_context: &DeviceContext,
        command_buffer: vk::CommandBuffer,
        image: vk::Image,
    ) {
        VulkanContext::record_image_barrier(
            &device_context.logical_device,
            command_buffer,
            image,
            COLOR_RANGE,
            (
                vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL,
                vk::ImageLayout::PRESENT_SRC_KHR,
            ),
            (
                vk::PipelineStageFlags2::COLOR_ATTACHMENT_OUTPUT,
                vk::AccessFlags2::COLOR_ATTACHMENT_WRITE,
            ),
            (
                vk::PipelineStageFlags2::BOTTOM_OF_PIPE,
                vk::AccessFlags2::NONE,
            ),
        );
    }

    fn submit_and_present(
        device_context: &DeviceContext,
        presenter: &mut Presenter,
        command_buffer: vk::CommandBuffer,
        image_acquired_semaphore: vk::Semaphore,
        in_flight_fence: vk::Fence,
        image_slot: SwapchainImageHandle,
    ) {
        let wait_semaphores = [image_acquired_semaphore];
        let wait_stages = [vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT];
        let command_buffers = [command_buffer];
        let signal_semaphores = [image_slot.render_finished_semaphore];

        let submit = vk::SubmitInfo::default()
            .wait_semaphores(&wait_semaphores)
            .wait_dst_stage_mask(&wait_stages)
            .command_buffers(&command_buffers)
            .signal_semaphores(&signal_semaphores);

        let swapchains = [presenter.swapchain_context.swapchain];
        let image_indices = [image_slot.image_index];

        let present_info = vk::PresentInfoKHR::default()
            .wait_semaphores(&signal_semaphores)
            .swapchains(&swapchains)
            .image_indices(&image_indices);

        unsafe {
            let device = &device_context.logical_device;

            device
                .reset_fences(&[in_flight_fence])
                .expect("failed to reset the renderer fence");
            device
                .queue_submit(device_context.queue, &[submit], in_flight_fence)
                .expect("failed to submit the renderer command buffer");

            presenter.present(device_context.queue, &present_info);
        }
    }

    pub fn step(
        &mut self,
        device_context: &DeviceContext,
        particle_set: vk::DescriptorSet,
        fixed_set: vk::DescriptorSet,
        app_state: &mut AppState,
    ) {
        let device = &device_context.logical_device;

        let frame = self.frame_in_flight_carousel.get_mut().next_frame();

        unsafe {
            device
                .wait_for_fences(&[frame.in_flight_fence], true, u64::MAX)
                .expect("failed to wait for the renderer fence");
        }

        self.egui_renderer.sync_egui_textures(device_context.queue);

        self.profiler
            .record(device, frame.timestamp_ticket, app_state);

        let Some(swapchain_image_slot) = (unsafe {
            self.presenter
                .acquire_image(device_context, frame.image_acquired_semaphore)
        }) else {
            return;
        };

        let camera_projection =
            CameraProjection::new(&app_state.camera, self.presenter.aspect_ratio());

        unsafe {
            device
                .begin_command_buffer(
                    frame.command_buffer,
                    &vk::CommandBufferBeginInfo::default()
                        .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT),
                )
                .expect("failed to begin the renderer command buffer");
        }

        unsafe {
            self.profiler.gpu_timestamper.record_reset_slots(
                device,
                frame.command_buffer,
                frame.timestamp_ticket,
            );
        }

        Self::transition_to_attachment(
            device_context,
            frame.command_buffer,
            swapchain_image_slot.image,
        );

        let render_area = vk::Rect2D {
            offset: vk::Offset2D { x: 0, y: 0 },
            extent: self.presenter.swapchain_context.extent,
        };

        let viewports = [vk::Viewport::default()
            .width(render_area.extent.width as f32)
            .height(render_area.extent.height as f32)
            .max_depth(1.0)];

        unsafe {
            device.cmd_set_viewport(frame.command_buffer, 0, &viewports);
            device.cmd_set_scissor(frame.command_buffer, 0, &[render_area]);
        }

        self.scene_renderer.record(
            device,
            frame.command_buffer,
            &swapchain_image_slot,
            camera_projection,
            render_area,
            particle_set,
            fixed_set,
            &mut self.profiler.gpu_timestamper,
            frame.timestamp_ticket,
        );

        Self::barrier_scene_to_egui(
            device_context,
            frame.command_buffer,
            swapchain_image_slot.image,
        );

        self.egui_renderer.render(
            device,
            frame.command_buffer,
            swapchain_image_slot.image_view,
            render_area,
            self.presenter.swapchain_context.extent,
            &self.profiler.gpu_timestamper,
            frame.timestamp_ticket,
        );

        Self::transition_to_present(
            device_context,
            frame.command_buffer,
            swapchain_image_slot.image,
        );

        unsafe {
            device
                .end_command_buffer(frame.command_buffer)
                .expect("failed to end the renderer command buffer");
        }

        Self::submit_and_present(
            device_context,
            &mut self.presenter,
            frame.command_buffer,
            frame.image_acquired_semaphore,
            frame.in_flight_fence,
            swapchain_image_slot,
        );
    }

    pub fn screen_to_ndc(&self, screen_position: Vec2) -> Vec2 {
        screen_position / self.presenter.screen_size * 2.0 - 1.0
    }

    pub fn ndc_to_world(&self, ndc_position: Vec2, camera: &Camera) -> Vec2 {
        camera.position + ndc_position / camera.world_to_clip_scale(self.presenter.aspect_ratio())
    }

    pub fn screen_to_world(&self, screen_position: Vec2, camera: &Camera) -> Vec2 {
        self.ndc_to_world(self.screen_to_ndc(screen_position), camera)
    }
}

impl DeviceDestructible for Renderer {
    unsafe fn destroy(self, device: &ash::Device) {
        unsafe {
            self.profiler.destroy(device);
            self.presenter.destroy(device);
            self.frame_in_flight_carousel.into_inner().destroy(device);
            self.scene_renderer.destroy(device);
            self.egui_renderer.destroy(device);
        }
    }
}
