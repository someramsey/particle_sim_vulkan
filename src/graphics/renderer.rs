use std::sync::Arc;

use crate::{
    app::AppState,
    camera::Camera,
    device_context::DeviceContext,
    device_destructible::DeviceDestructible,
    graphics::{
        egui_renderer::EguiRenderer,
        frame_in_flight_carousel::FrameInFlightCarousel,
        particle_renderer::ParticleRenderer,
        rect_renderer::RectRenderer,
        swapchain_context::{SwapchainContext, SwapchainImageSlot},
    },
    storage::{GRID_WIDTH, PARTICLE_BODY_RADIUS, Storage},
    time_recorder::{TimeRecorder, TimeRecorderLayout, TimestampTicket, TimingCategoryTicket},
};
use ash::{khr, vk};
use glam::{Vec2, Vec3};
use vk_mem::Allocator;

pub const CLEAR_COLOR: [f32; 4] = [0.07, 0.07, 0.07, 1.0];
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
    pub fn new(position: Vec2, world_to_clip_scale: Vec2) -> Self {
        Self {
            position,
            world_to_clip_scale,
        }
    }
}

pub fn create_scene_pipeline(
    device_context: &DeviceContext,
    color_format: vk::Format,
    pipeline_layout: vk::PipelineLayout,
    vertex_shader_bytes: &[u8],
    fragment_shader_bytes: &[u8],
) -> vk::Pipeline {
    let vert_module = device_context.create_shader_module(vertex_shader_bytes);
    let frag_module = device_context.create_shader_module(fragment_shader_bytes);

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

    let pipeline = device_context.create_graphics_pipeline(create_info);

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

pub struct Renderer {
    surface_loader: khr::surface::Instance,
    surface: vk::SurfaceKHR,
    swapchain_context: SwapchainContext,
    frame_in_flight_carousel: FrameInFlightCarousel,

    particle_renderer: ParticleRenderer,
    rect_renderer: RectRenderer,
    pub egui_renderer: EguiRenderer,

    pub time_recorder: TimeRecorder,
    scene_rendering_timing_category: TimingCategoryTicket,

    viewport_size: Vec2,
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

        let mut time_recorder_layout = TimeRecorderLayout::new();

        let frame_in_flight_carousel =
            FrameInFlightCarousel::new(&device_context, &mut time_recorder_layout);

        let particle_renderer = ParticleRenderer::new(device_context, &swapchain_context, storage);
        let rect_renderer = RectRenderer::new(device_context, &swapchain_context);
        let egui_renderer = EguiRenderer::new(device_context, allocator, swapchain_context.format);

        let scene_rendering_timing_category = time_recorder_layout.create_timing_category_ticket();
        let time_recorder = TimeRecorder::new(time_recorder_layout, device_context);

        let viewport_size = Vec2::new(
            swapchain_context.extent.width as f32,
            swapchain_context.extent.height as f32,
        );

        Renderer {
            surface_loader,
            surface,
            swapchain_context,
            frame_in_flight_carousel,
            time_recorder,
            particle_renderer,
            rect_renderer,
            egui_renderer,
            scene_rendering_timing_category,
            viewport_size,
        }
    }

    //TODO: move to device context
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

    fn render_scene(
        time_recorder: &TimeRecorder,
        scene_rendering_timing_category: TimingCategoryTicket,
        rect_renderer: &RectRenderer,
        particle_renderer: &ParticleRenderer,
        camera_projection: CameraProjection,
        device: &ash::Device,
        command_buffer: vk::CommandBuffer,
        timestamp_ticket: TimestampTicket,
        swapchain_image_slot: &SwapchainImageSlot,
        render_area: vk::Rect2D,
        particle_set: vk::DescriptorSet,
        fixed_set: vk::DescriptorSet,
    ) {
        time_recorder.record_begin(
            device,
            command_buffer,
            timestamp_ticket,
            scene_rendering_timing_category,
        );

        let color_attachments = [vk::RenderingAttachmentInfo::default()
            .image_view(swapchain_image_slot.image_view)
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

        let min = Vec2::new(0.0, 0.0);
        let max = Vec2::new(GRID_WIDTH, GRID_WIDTH);

        let pad = Vec2::new(PARTICLE_BODY_RADIUS, PARTICLE_BODY_RADIUS);

        rect_renderer.record(
            device,
            camera_projection,
            command_buffer,
            min - pad,
            max + pad,
            Vec3::new(0.13, 0.13, 0.13),
        );

        rect_renderer.record(
            device,
            camera_projection,
            command_buffer,
            min,
            max,
            Vec3::new(0.1, 0.1, 0.1),
        );

        particle_renderer.record(
            device,
            camera_projection,
            command_buffer,
            particle_set,
            fixed_set,
        );

        unsafe { device.cmd_end_rendering(command_buffer) };

        time_recorder.record_end(
            device,
            command_buffer,
            timestamp_ticket,
            scene_rendering_timing_category,
        );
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
        app_state: &mut AppState,
    ) {
        let device = &device_context.logical_device;

        let camera_projection = CameraProjection::new(
            app_state.camera.position,
            self.world_to_clip_scale(&app_state.camera),
        );

        let frame = self.frame_in_flight_carousel.next_frame();

        unsafe {
            device
                .wait_for_fences(&[frame.in_flight_fence], true, u64::MAX)
                .unwrap();
        }

        self.egui_renderer.sync_egui_textures(device_context.queue);

        let swapchain_image_slot = self
            .swapchain_context
            .acquire_image(frame.image_acquired_semaphore);

        device_context.begin_command_buffer_once(frame.command_buffer);

        self.time_recorder
            .collect(device, frame.command_buffer, frame.timestamp_ticket);

        app_state.render_ms = self
            .time_recorder
            .average(self.scene_rendering_timing_category);

        Self::transition_to_attachment(device, frame.command_buffer, swapchain_image_slot.image);

        let render_area = vk::Rect2D {
            offset: vk::Offset2D { x: 0, y: 0 },
            extent: self.swapchain_context.extent,
        };

        let viewports = [vk::Viewport::default()
            .width(render_area.extent.width as f32)
            .height(render_area.extent.height as f32)
            .max_depth(1.0)];

        unsafe {
            device.cmd_set_viewport(frame.command_buffer, 0, &viewports);
            device.cmd_set_scissor(frame.command_buffer, 0, &[render_area]);
        }

        Self::render_scene(
            &self.time_recorder,
            self.scene_rendering_timing_category,
            &self.rect_renderer,
            &self.particle_renderer,
            camera_projection,
            device,
            frame.command_buffer,
            frame.timestamp_ticket,
            &swapchain_image_slot,
            render_area,
            particle_set,
            fixed_set,
        );

        Self::barrier_scene_to_egui(device, frame.command_buffer, swapchain_image_slot.image);

        self.egui_renderer.render(
            device,
            frame.command_buffer,
            swapchain_image_slot.image_view,
            render_area,
            self.swapchain_context.extent,
        );

        Self::transition_to_present(device, frame.command_buffer, swapchain_image_slot.image);

        unsafe {
            device.end_command_buffer(frame.command_buffer).unwrap();
        }

        Self::submit_and_present(
            device_context,
            &self.swapchain_context,
            frame.command_buffer,
            frame.image_acquired_semaphore,
            frame.in_flight_fence,
            swapchain_image_slot,
        );
    }

    pub fn aspect_ratio(&self) -> f32 {
        self.viewport_size.x / self.viewport_size.y
    }

    pub fn world_to_clip_scale(&self, camera: &Camera) -> Vec2 {
        Vec2::new(camera.zoom / self.aspect_ratio(), camera.zoom)
    }

    pub fn screen_to_ndc(&self, screen_position: Vec2) -> Vec2 {
        screen_position / self.viewport_size * 2.0 - 1.0
    }

    pub fn ndc_to_world(&self, ndc_position: Vec2, camera: &Camera) -> Vec2 {
        camera.position + ndc_position / self.world_to_clip_scale(camera)
    }

    pub fn screen_to_world(&self, screen_position: Vec2, camera: &Camera) -> Vec2 {
        self.ndc_to_world(self.screen_to_ndc(screen_position), camera)
    }
}

impl DeviceDestructible for Renderer {
    unsafe fn destroy(self, device: &ash::Device) {
        unsafe {
            self.time_recorder.destroy(device);
            self.swapchain_context.destroy(device);
            self.frame_in_flight_carousel.destroy(device);
            self.particle_renderer.destroy(device);
            self.rect_renderer.destroy(device);
            self.egui_renderer.destroy(device);

            self.surface_loader.destroy_surface(self.surface, None);
        }
    }
}
