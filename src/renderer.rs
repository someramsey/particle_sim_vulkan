use std::{collections::VecDeque, sync::Arc};

use ash::{khr, vk};
use glam::Vec2;
use vk_mem::Allocator;

use crate::{
    EguiFrame, debug_renderer,
    device_context::DeviceContext,
    frame_slot_carousel::FrameSlotCarousel,
    storage::{
        CELL_CAPACITY, CELL_SIZE, GRID_LENGTH, PARTICLE_VISUAL_SIZE, Storage, TOTAL_CAPACITY,
        WORLD_SIZE,
    },
    swapchain_context::SwapchainContext,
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

#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
struct GraphicsPushConstants {
    aspect_ratio: f32,
    world_size: f32,
    cell_capacity: u32,
    particle_radius: f32,
    camera_position: Vec2,
    camera_zoom: f32,
}

pub struct Renderer {
    surface_loader: khr::surface::Instance,
    surface: vk::SurfaceKHR,
    swapchain: SwapchainContext,

    pipeline: vk::Pipeline,
    pipeline_layout: vk::PipelineLayout,
    frame_slot_carousel: FrameSlotCarousel,
    time_recorder: TimeRecorder,

    egui_renderer: egui_ash_renderer::Renderer,
    egui_command_pool: vk::CommandPool,
    textures_to_free: VecDeque<Vec<egui::TextureId>>,

    pub camera_position: Vec2,
    pub camera_zoom: f32,
}

impl Renderer {
    pub fn create(
        instance: &ash::Instance,
        device_context: &DeviceContext,
        surface_loader: khr::surface::Instance,
        storage: &Storage,
        surface: vk::SurfaceKHR,
        allocator: Arc<Allocator>,
        window_width: u32,
        window_height: u32,
    ) -> Self {
        let swapchain = SwapchainContext::create(
            instance,
            device_context,
            &surface_loader,
            surface,
            window_width,
            window_height,
        );

        let mut time_recorder = TimeRecorder::create(device_context, IN_FLIGHT_FRAME_COUNT as u32);
        let frame_slot_carousel = FrameSlotCarousel::create(&device_context, &mut time_recorder);

        let (pipeline, pipeline_layout) =
            Self::create_pipeline(device_context, swapchain.format, storage);

        let egui_renderer = egui_ash_renderer::Renderer::with_vk_mem_allocator(
            allocator,
            device_context.logical_device.clone(),
            egui_ash_renderer::DynamicRendering {
                color_attachment_format: swapchain.format,
                depth_attachment_format: None,
            },
            egui_ash_renderer::Options {
                in_flight_frames: IN_FLIGHT_FRAME_COUNT,
                ..Default::default()
            },
        )
        .expect("Failed to create Egui Renderer");

        let egui_command_pool =
            device_context.create_command_pool(vk::CommandPoolCreateFlags::TRANSIENT);

        Renderer {
            surface_loader,
            surface,
            swapchain,
            pipeline,
            pipeline_layout,
            time_recorder,
            frame_slot_carousel,
            egui_renderer,
            egui_command_pool,
            textures_to_free: VecDeque::new(),
            camera_position: Vec2::default(),
            camera_zoom: 0.01,
        }
    }

    fn create_pipeline(
        device_context: &DeviceContext,
        color_format: vk::Format,
        particle_storage: &Storage,
    ) -> (vk::Pipeline, vk::PipelineLayout) {
        let device = &device_context.logical_device;

        let set_layouts = [particle_storage.descriptor_set_layout];
        let push_ranges = [vk::PushConstantRange::default()
            .stage_flags(vk::ShaderStageFlags::VERTEX)
            .offset(0)
            .size(size_of::<GraphicsPushConstants>() as u32)];

        let layout = unsafe {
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
            device_context.compile_shader_module(include_bytes!("../built_shaders/vert.spv"));
        let frag_module =
            device_context.compile_shader_module(include_bytes!("../built_shaders/frag.spv"));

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

        let info = vk::GraphicsPipelineCreateInfo::default()
            .layout(layout)
            .stages(&stages)
            .vertex_input_state(&vertex_input)
            .input_assembly_state(&input_assembly)
            .viewport_state(&viewport)
            .rasterization_state(&rasterization)
            .multisample_state(&multisample)
            .color_blend_state(&color_blend)
            .dynamic_state(&dynamic)
            .push_next(&mut rendering_info);

        unsafe {
            let pipeline = device
                .create_graphics_pipelines(vk::PipelineCache::null(), &[info], None)
                .unwrap()[0];
            device.destroy_shader_module(vert_module, None);
            device.destroy_shader_module(frag_module, None);
            (pipeline, layout)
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

    pub fn step(
        &mut self,
        device_context: &DeviceContext,
        particle_set: vk::DescriptorSet,
        egui_frame: EguiFrame,
    ) {
        let current_frame_slot = self.frame_slot_carousel.get_next_slot();

        let EguiFrame {
            textures_delta: egui::TexturesDelta { set, free },
            primitives,
            pixels_per_point,
        } = egui_frame;

        unsafe {
            device_context
                .logical_device
                .wait_for_fences(&[current_frame_slot.in_flight_fence], true, u64::MAX)
                .unwrap()
        };

        unsafe {
            device_context
                .logical_device
                .reset_fences(&[current_frame_slot.in_flight_fence])
                .unwrap()
        };

        self.egui_renderer
            .set_textures(device_context.queue, self.egui_command_pool, &set)
            .expect("Failed to set egui textures");

        self.textures_to_free.push_back(free);
        if self.textures_to_free.len() > IN_FLIGHT_FRAME_COUNT {
            let old = self.textures_to_free.pop_front().unwrap();
            self.egui_renderer
                .free_textures(&old)
                .expect("Failed to free egui textures");
        }

        unsafe {
            let info = vk::CommandBufferBeginInfo::default()
                .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT);
            device_context
                .logical_device
                .begin_command_buffer(current_frame_slot.command_buffer, &info)
                .unwrap();
        }

        let swapchain_image_slot = self
            .swapchain
            .acquire_image(current_frame_slot.image_acquired_semaphore);

        Self::image_barrier(
            &device_context.logical_device,
            current_frame_slot.command_buffer,
            swapchain_image_slot.image,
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

        let render_area = vk::Rect2D {
            offset: vk::Offset2D { x: 0, y: 0 },
            extent: self.swapchain.extent,
        };

        let rendering_info = vk::RenderingInfo::default()
            .render_area(render_area)
            .layer_count(1)
            .color_attachments(&color_attachments);

        let viewports = [vk::Viewport::default()
            .width(self.swapchain.extent.width as f32)
            .height(self.swapchain.extent.height as f32)
            .max_depth(1.0)];

        let push_constants = GraphicsPushConstants {
            cell_capacity: CELL_CAPACITY,
            particle_radius: PARTICLE_VISUAL_SIZE,
            world_size: WORLD_SIZE,
            camera_position: self.camera_position,
            camera_zoom: self.camera_zoom,
            aspect_ratio: self.swapchain.aspect_ratio(),
        };
        let push_constants_bytes = bytemuck::bytes_of(&push_constants);

        unsafe {
            let device = &device_context.logical_device;

            device.cmd_bind_pipeline(
                current_frame_slot.command_buffer,
                vk::PipelineBindPoint::GRAPHICS,
                self.pipeline,
            );
            device.cmd_set_viewport(current_frame_slot.command_buffer, 0, &viewports);
            device.cmd_set_scissor(current_frame_slot.command_buffer, 0, &[render_area]);
            device.cmd_bind_descriptor_sets(
                current_frame_slot.command_buffer,
                vk::PipelineBindPoint::GRAPHICS,
                self.pipeline_layout,
                0,
                &[particle_set],
                &[],
            );
            device.cmd_push_constants(
                current_frame_slot.command_buffer,
                self.pipeline_layout,
                vk::ShaderStageFlags::VERTEX,
                0,
                push_constants_bytes,
            );

            self.time_recorder.begin_timing(
                device_context,
                current_frame_slot.command_buffer,
                current_frame_slot.timestamp_ticket,
            );

            device.cmd_begin_rendering(current_frame_slot.command_buffer, &rendering_info);
            device.cmd_draw(current_frame_slot.command_buffer, 4, TOTAL_CAPACITY, 0, 0);
            device.cmd_end_rendering(current_frame_slot.command_buffer);

            // debug_renderer::draw(
            //     device_context,
            //     current_frame_slot.command_buffer,
            //     swapchain_image_slot.image_view,
            //     self.swapchain.format,
            //     &viewports,
            //     render_area,
            //     self.camera_position,
            //     self.camera_zoom,
            //     self.swapchain.aspect_ratio(),
            //     Vec2::ZERO,
            //     Vec2::splat(CELL_SIZE),
            // );

            let egui_attachments = [vk::RenderingAttachmentInfo::default()
                .image_view(swapchain_image_slot.image_view)
                .image_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)
                .load_op(vk::AttachmentLoadOp::LOAD)
                .store_op(vk::AttachmentStoreOp::STORE)];

            let egui_rendering_info = vk::RenderingInfo::default()
                .render_area(render_area)
                .layer_count(1)
                .color_attachments(&egui_attachments);

            device.cmd_begin_rendering(current_frame_slot.command_buffer, &egui_rendering_info);
            self.egui_renderer
                .cmd_draw(
                    current_frame_slot.command_buffer,
                    self.swapchain.extent,
                    pixels_per_point,
                    &primitives,
                )
                .expect("Failed to record egui draw");
            device.cmd_end_rendering(current_frame_slot.command_buffer);

            Self::image_barrier(
                &device_context.logical_device,
                current_frame_slot.command_buffer,
                swapchain_image_slot.image,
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

        self.time_recorder.end_timing(
            device_context,
            current_frame_slot.command_buffer,
            current_frame_slot.timestamp_ticket,
        );

        unsafe {
            device_context
                .logical_device
                .end_command_buffer(current_frame_slot.command_buffer)
                .unwrap()
        };

        let wait_semaphores = [current_frame_slot.image_acquired_semaphore];
        let wait_stages = [vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT];
        let command_buffers = [current_frame_slot.command_buffer];
        let signal_semaphores = [swapchain_image_slot.render_finished_semaphore];

        unsafe {
            let submit = vk::SubmitInfo::default()
                .wait_semaphores(&wait_semaphores)
                .wait_dst_stage_mask(&wait_stages)
                .command_buffers(&command_buffers)
                .signal_semaphores(&signal_semaphores);

            device_context
                .logical_device
                .queue_submit(
                    device_context.queue,
                    &[submit],
                    current_frame_slot.in_flight_fence,
                )
                .unwrap();

            let swapchains = [self.swapchain.swapchain];
            let image_indices = [swapchain_image_slot.image_index];

            let present_info = vk::PresentInfoKHR::default()
                .wait_semaphores(&signal_semaphores)
                .swapchains(&swapchains)
                .image_indices(&image_indices);

            self.swapchain
                .loader
                .queue_present(device_context.queue, &present_info)
                .unwrap();
        }
    }

    pub fn screen_to_world(&self, screen_position: Vec2) -> Vec2 {
        let half_size = self.swapchain.extent_as_vec2() * 0.5;
        let ndc = screen_position / half_size - 1.0;

        let world_scale = Vec2::new(self.swapchain.aspect_ratio(), 1.0);

        self.camera_position + (ndc * world_scale) / self.camera_zoom
    }

    pub fn destroy(self, device: &ash::Device) {
        self.time_recorder.destroy(device);
        self.swapchain.destroy(device);
        self.frame_slot_carousel.destroy(device);

        unsafe {
            self.surface_loader.destroy_surface(self.surface, None);
            device.destroy_command_pool(self.egui_command_pool, None);
            device.destroy_pipeline(self.pipeline, None);
            device.destroy_pipeline_layout(self.pipeline_layout, None);
        }
    }
}
