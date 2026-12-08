use std::sync::Arc;

use ash::{khr, vk};
use vk_mem::Allocator;

use crate::{
    device_context::DeviceContext,
    graphics::{
        camera::Camera,
        egui_renderer::EguiRenderer,
        frame_slot_carousel::FrameSlotCarousel,
        particle_renderer::ParticleRenderer,
        swapchain_context::{SwapchainContext, SwapchainImageSlot},
    },
    storage::Storage,
    time_recorder::TimeRecorder,
};

pub const CLEAR_COLOR: [f32; 4] = [0.1, 0.1, 0.1, 1.0];
pub const IN_FLIGHT_FRAME_COUNT: usize = 3;

pub const COLOR_RANGE: vk::ImageSubresourceRange = vk::ImageSubresourceRange {
    aspect_mask: vk::ImageAspectFlags::COLOR,
    base_mip_level: 0,
    level_count: 1,
    base_array_layer: 0,
    layer_count: 1,
};

pub struct Renderer {
    surface_loader: khr::surface::Instance,
    surface: vk::SurfaceKHR,
    swapchain_context: SwapchainContext,

    frame_slot_carousel: FrameSlotCarousel,
    pub time_recorder: TimeRecorder,
    pub camera: Camera,

    particle_renderer: ParticleRenderer,
    pub egui_renderer: EguiRenderer,
}

impl Renderer {
    pub fn new(
        instance: &ash::Instance,
        device_context: &DeviceContext,
        surface_loader: khr::surface::Instance,
        storage: &Storage,
        surface: vk::SurfaceKHR,
        allocator: Arc<Allocator>,
        window_width: u32,
        window_height: u32,
    ) -> Self {
        let swapchain_context = SwapchainContext::new(
            instance,
            device_context,
            &surface_loader,
            surface,
            window_width,
            window_height,
        );

        let mut time_recorder = TimeRecorder::new(device_context, IN_FLIGHT_FRAME_COUNT as u32);
        let frame_slot_carousel = FrameSlotCarousel::new(&device_context, &mut time_recorder);

        let egui_renderer = EguiRenderer::new(device_context, allocator, swapchain_context.format);

        let particle_renderer = ParticleRenderer::new(device_context, &swapchain_context, storage);
        let camera = Camera::new(swapchain_context.extent);

        Renderer {
            surface_loader,
            surface,
            swapchain_context,
            frame_slot_carousel,
            camera,
            time_recorder,
            egui_renderer,
            particle_renderer,
        }
    }

    fn image_barrier(
        device: &ash::Device,
        command_buffer: vk::CommandBuffer,
        image: vk::Image,
        layouts: (vk::ImageLayout, vk::ImageLayout),
        src: (vk::PipelineStageFlags2, vk::AccessFlags2),
        dst: (vk::PipelineStageFlags2, vk::AccessFlags2),
    ) {
        let barriers = [vk::ImageMemoryBarrier2::default()
            .src_stage_mask(src.0)
            .src_access_mask(src.1)
            .dst_stage_mask(dst.0)
            .dst_access_mask(dst.1)
            .old_layout(layouts.0)
            .new_layout(layouts.1)
            .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
            .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
            .image(image)
            .subresource_range(COLOR_RANGE)];
        let dependency = vk::DependencyInfo::default().image_memory_barriers(&barriers);

        unsafe { device.cmd_pipeline_barrier2(command_buffer, &dependency) };
    }

    fn transition_to_attachment(
        device: &ash::Device,
        command_buffer: vk::CommandBuffer,
        image: vk::Image,
    ) {
        Self::image_barrier(
            device,
            command_buffer,
            image,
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
        device: &ash::Device,
        command_buffer: vk::CommandBuffer,
        image: vk::Image,
    ) {
        Self::image_barrier(
            device,
            command_buffer,
            image,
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
        device: &ash::Device,
        command_buffer: vk::CommandBuffer,
        image: vk::Image,
    ) {
        Self::image_barrier(
            device,
            command_buffer,
            image,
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

    fn begin_scene_rendering(
        device: &ash::Device,
        command_buffer: vk::CommandBuffer,
        image_view: vk::ImageView,
        render_area: vk::Rect2D,
    ) {
        let color_attachments = [vk::RenderingAttachmentInfo::default()
            .image_view(image_view)
            .image_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)
            .load_op(vk::AttachmentLoadOp::CLEAR)
            .clear_value(vk::ClearValue {
                color: vk::ClearColorValue {
                    float32: CLEAR_COLOR,
                },
            })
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
    }

    fn submit_and_present(
        device_context: &DeviceContext,
        swapchain_context: &SwapchainContext,
        command_buffer: vk::CommandBuffer,
        image_acquired_semaphore: vk::Semaphore,
        in_flight_fence: vk::Fence,
        image_slot: &SwapchainImageSlot,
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

        let swapchains = [swapchain_context.swapchain];
        let image_indices = [image_slot.image_index];

        let present_info = vk::PresentInfoKHR::default()
            .wait_semaphores(&signal_semaphores)
            .swapchains(&swapchains)
            .image_indices(&image_indices);

        unsafe {
            let device = &device_context.logical_device;

            // Reset only now, so a failed acquire earlier can't leave the fence unsignaled.
            device.reset_fences(&[in_flight_fence]).unwrap();
            device
                .queue_submit(device_context.queue, &[submit], in_flight_fence)
                .unwrap();

            swapchain_context
                .loader
                .queue_present(device_context.queue, &present_info)
                .unwrap();
        }
    }

    pub fn step(
        &mut self,
        device_context: &DeviceContext,
        particle_set: vk::DescriptorSet,
        fixed_set: vk::DescriptorSet,
    ) {
        let frame_slot = self.frame_slot_carousel.get_next_slot();

        let device = &device_context.logical_device;
        let command_buffer = frame_slot.command_buffer;

        device_context.wait_for_fence(frame_slot.in_flight_fence);

        self.egui_renderer.sync_egui_textures(device_context.queue);

        let image_slot = self
            .swapchain_context
            .acquire_image(frame_slot.image_acquired_semaphore);

        let render_area = vk::Rect2D {
            offset: vk::Offset2D { x: 0, y: 0 },
            extent: self.swapchain_context.extent,
        };

        device_context.begin_command_buffer(command_buffer);

        self.time_recorder
            .collect(device, command_buffer, frame_slot.timestamp_ticket);

        Self::transition_to_attachment(device, command_buffer, image_slot.image);

        let viewports = [vk::Viewport::default()
            .width(render_area.extent.width as f32)
            .height(render_area.extent.height as f32)
            .max_depth(1.0)];

        unsafe {
            device.cmd_set_viewport(command_buffer, 0, &viewports);
            device.cmd_set_scissor(command_buffer, 0, &[render_area]);
        }

        self.time_recorder
            .record_begin(device, command_buffer, frame_slot.timestamp_ticket);

        Self::begin_scene_rendering(device, command_buffer, image_slot.image_view, render_area);

        self.particle_renderer.record(
            device,
            &self.camera,
            command_buffer,
            particle_set,
            fixed_set,
        );

        unsafe { device.cmd_end_rendering(command_buffer) };

        self.time_recorder
            .record_end(device, command_buffer, frame_slot.timestamp_ticket);

        Self::barrier_scene_to_egui(device, command_buffer, image_slot.image);

        self.egui_renderer.render(
            device,
            command_buffer,
            image_slot.image_view,
            render_area,
            self.swapchain_context.extent,
        );

        Self::transition_to_present(device, command_buffer, image_slot.image);

        unsafe { device.end_command_buffer(command_buffer).unwrap() };

        Self::submit_and_present(
            device_context,
            &self.swapchain_context,
            command_buffer,
            frame_slot.image_acquired_semaphore,
            frame_slot.in_flight_fence,
            image_slot,
        );
    }

    pub fn destroy(self, device: &ash::Device) {
        self.time_recorder.destroy(device);
        self.swapchain_context.destroy(device);
        self.frame_slot_carousel.destroy(device);
        self.egui_renderer.destroy(device);
        self.particle_renderer.destroy(device);

        unsafe {
            self.surface_loader.destroy_surface(self.surface, None);
        }
    }
}
