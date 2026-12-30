use ash::vk;
use std::{collections::VecDeque, sync::Arc};

use crate::{
    device_context::DeviceContext,
    device_destructible::DeviceDestructible,
    graphics::renderer::IN_FLIGHT_FRAME_COUNT,
    timing::gpu_timestamper::{GpuTimestamper, TimestampCategoryTicket, TimestampPairTicket},
};

struct EguiFrame {
    primitives: Vec<egui::ClippedPrimitive>,
    pixels_per_point: f32,
}

pub struct EguiRenderer {
    egui_renderer: egui_ash_renderer::Renderer,
    command_pool: vk::CommandPool,

    textures_to_upload: VecDeque<Vec<(egui::TextureId, egui::epaint::ImageDelta)>>,
    textures_to_free: VecDeque<Vec<egui::TextureId>>,
    held_frees: Vec<egui::TextureId>,
    retired_frees: Vec<egui::TextureId>,

    frame: Option<EguiFrame>,
    timing_category: TimestampCategoryTicket,
}

impl EguiRenderer {
    pub fn new(
        device_context: &DeviceContext,
        allocator: Arc<vk_mem::Allocator>,
        color_format: vk::Format,
        timing_category: TimestampCategoryTicket,
    ) -> Self {
        let egui_renderer = egui_ash_renderer::Renderer::with_vk_mem_allocator(
            allocator,
            device_context.logical_device.clone(),
            egui_ash_renderer::DynamicRendering {
                color_attachment_format: color_format,
                depth_attachment_format: None,
            },
            egui_ash_renderer::Options {
                in_flight_frames: IN_FLIGHT_FRAME_COUNT,
                ..Default::default()
            },
        )
        .expect("Failed to create Egui Renderer");

        let command_pool = unsafe {
            let info = vk::CommandPoolCreateInfo::default()
                .flags(vk::CommandPoolCreateFlags::TRANSIENT)
                .queue_family_index(device_context.queue_family_index);

            device_context
                .logical_device
                .create_command_pool(&info, None)
                .expect("failed to create the egui command pool")
        };

        Self {
            egui_renderer,
            command_pool,
            textures_to_upload: VecDeque::new(),
            textures_to_free: VecDeque::new(),
            held_frees: Vec::new(),
            retired_frees: Vec::new(),
            frame: None,
            timing_category,
        }
    }

    pub fn deliver_textures_delta(&mut self, delta: egui::TexturesDelta) {
        self.textures_to_upload.push_back(delta.set);
        self.retired_frees.append(&mut self.held_frees);
        self.held_frees = delta.free;
    }

    pub fn set_frame(&mut self, primitives: Vec<egui::ClippedPrimitive>, pixels_per_point: f32) {
        self.frame.replace(EguiFrame {
            pixels_per_point,
            primitives,
        });
    }

    pub fn sync_egui_textures(&mut self, queue: vk::Queue) {
        while let Some(set) = self.textures_to_upload.pop_front() {
            self.egui_renderer
                .set_textures(queue, self.command_pool, &set)
                .expect("Failed to set egui textures");
        }

        self.textures_to_free
            .push_back(std::mem::take(&mut self.retired_frees));

        while self.textures_to_free.len() > IN_FLIGHT_FRAME_COUNT {
            let old = self
                .textures_to_free
                .pop_front()
                .expect("egui texture queue changed while it was above the inflight frame limit");
            self.egui_renderer
                .free_textures(&old)
                .expect("Failed to free egui textures");
        }
    }

    pub fn render(
        &mut self,
        device: &ash::Device,
        command_buffer: vk::CommandBuffer,
        image_view: vk::ImageView,
        render_area: vk::Rect2D,
        extent: vk::Extent2D,
        timestamper: &GpuTimestamper,
        timestamp_ticket: TimestampPairTicket,
    ) {
        if let Some(frame) = &self.frame {
            unsafe {
                timestamper.record_timestamp_begin(
                    device,
                    command_buffer,
                    timestamp_ticket,
                    self.timing_category,
                );
            }

            unsafe {
                let color_attachments = [vk::RenderingAttachmentInfo::default()
                    .image_view(image_view)
                    .image_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)
                    .load_op(vk::AttachmentLoadOp::LOAD)
                    .store_op(vk::AttachmentStoreOp::STORE)];

                let rendering_info = vk::RenderingInfo::default()
                    .render_area(render_area)
                    .layer_count(1)
                    .color_attachments(&color_attachments);

                device.cmd_begin_rendering(command_buffer, &rendering_info)
            };

            self.egui_renderer
                .cmd_draw(
                    command_buffer,
                    extent,
                    frame.pixels_per_point,
                    &frame.primitives,
                )
                .expect("Failed to record egui draw");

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
    }
}

impl DeviceDestructible for EguiRenderer {
    unsafe fn destroy(self, device: &ash::Device) {
        unsafe { device.destroy_command_pool(self.command_pool, None) };
    }
}
