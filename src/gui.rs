use std::{collections::VecDeque, rc::Rc, sync::Arc};

use ash::vk;
use egui_winit::EventResponse;
use winit::{event::WindowEvent, window::Window};

use crate::{
    device_context::DeviceContext, renderer::IN_FLIGHT_FRAME_COUNT, simulation::Simulation,
};

pub struct EguiRenderer {
    egui_renderer: egui_ash_renderer::Renderer,
    egui_command_pool: vk::CommandPool,
    textures_to_free: VecDeque<Vec<egui::TextureId>>,
}

impl EguiRenderer {
    pub fn create(
        device_context: &DeviceContext,
        allocator: Arc<vk_mem::Allocator>,
        color_format: vk::Format,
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

        let egui_command_pool =
            device_context.create_command_pool(vk::CommandPoolCreateFlags::TRANSIENT);

        Self {
            egui_renderer,
            egui_command_pool,
            textures_to_free: VecDeque::new(),
        }
    }

    pub fn sync_egui_textures(
        &mut self,
        device_context: &DeviceContext,
        textures_delta: egui::TexturesDelta,
    ) {
        self.egui_renderer
            .set_textures(
                device_context.queue,
                self.egui_command_pool,
                &textures_delta.set,
            )
            .expect("Failed to set egui textures");

        self.textures_to_free.push_back(textures_delta.free);

        if self.textures_to_free.len() > IN_FLIGHT_FRAME_COUNT {
            let old = self.textures_to_free.pop_front().unwrap();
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
        pixels_per_point: f32,
        primitives: Vec<egui::ClippedPrimitive>,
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

        unsafe { device.cmd_begin_rendering(command_buffer, &rendering_info) };

        self.egui_renderer
            .cmd_draw(command_buffer, extent, pixels_per_point, &primitives)
            .expect("Failed to record egui draw");

        unsafe { device.cmd_end_rendering(command_buffer) };
    }

    pub fn destroy(self, device: &ash::Device) {
        unsafe { device.destroy_command_pool(self.egui_command_pool, None) };
    }
}

pub struct EguiFrame {
    pub textures_delta: egui::TexturesDelta,
    pub primitives: Vec<egui::ClippedPrimitive>,
    pub pixels_per_point: f32,
}

pub struct Gui {
    window: Rc<Window>,
    context: egui::Context,
    egui_state: egui_winit::State,
}

impl Gui {
    pub fn create(window: Rc<Window>) -> Self {
        let context = egui::Context::default();
        let egui_state: egui_winit::State = egui_winit::State::new(
            context.clone(),
            context.viewport_id(),
            &window,
            Some(window.scale_factor() as f32),
            None,
            None,
        );

        Self {
            window,
            context,
            egui_state,
        }
    }

    pub fn step(&mut self, simulation: &mut Simulation) -> EguiFrame {
        let input = self.egui_state.take_egui_input(&self.window);

        let output = self.context.run(input, |ctx| self.build(ctx, simulation));

        self.egui_state
            .handle_platform_output(&self.window, output.platform_output);

        let primitives = self
            .context
            .tessellate(output.shapes, output.pixels_per_point);

        EguiFrame {
            textures_delta: output.textures_delta,
            pixels_per_point: output.pixels_per_point,
            primitives,
        }
    }

    pub fn handle_event(&mut self, event: &WindowEvent) -> EventResponse {
        self.egui_state.on_window_event(&self.window, event)
    }

    fn build(&self, ctx: &egui::Context, simulation: &mut Simulation) {
        egui::Window::new("Debug").show(ctx, |ui| {
            let (physics_ms, render_ms) = simulation.stats();

            let format_time = |label: &str, ms: Option<f64>| {
                ms.map_or_else(
                    || format!("{label}: Unavailable"),
                    |ms| format!("{label}: {ms:.4}ms"),
                )
            };

            ui.label(format_time("Physics time", physics_ms));
            ui.label(format_time("Render time", render_ms));
        });
    }
}
