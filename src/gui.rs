use std::{
    rc::Rc,
    time::{Duration, Instant},
};

use egui_winit::EventResponse;
use winit::{event::WindowEvent, window::Window};

use crate::{
    app::{AppState, ToolSelection},
    graphics::renderer::Renderer,
    storage::GRID_WIDTH,
};

pub struct Gui {
    window: Rc<Window>,
    context: egui::Context,
    state: egui_winit::State,

    dirty: bool,
    repaint_at: Option<Instant>,
}

impl Gui {
    pub fn new(window: Rc<Window>) -> Self {
        let context = egui::Context::default();

        context.set_theme(egui::Theme::Dark);
        egui_extras::install_image_loaders(&context);

        let state: egui_winit::State = egui_winit::State::new(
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
            state,
            dirty: true,
            repaint_at: None,
        }
    }

    pub fn run(&mut self, app_state: &mut AppState, renderer: &mut Renderer) {
        let due = self.repaint_at.is_some_and(|t| Instant::now() >= t);

        if !self.dirty && !due {
            return;
        }

        let input = self.state.take_egui_input(&self.window);
        let context = self.context.clone();
        let output = context.run(input, |ctx| self.build(ctx, app_state));

        self.state
            .handle_platform_output(&self.window, output.platform_output);

        let primitives = self
            .context
            .tessellate(output.shapes, output.pixels_per_point);

        renderer
            .egui_renderer
            .deliver_textures_delta(output.textures_delta);

        renderer
            .egui_renderer
            .set_frame(primitives, output.pixels_per_point);

        self.dirty = false;
        self.repaint_at = output
            .viewport_output
            .get(&egui::ViewportId::ROOT)
            .and_then(|v| Instant::now().checked_add(v.repaint_delay));
    }

    pub fn handle_event(&mut self, event: &WindowEvent) -> EventResponse {
        let response = self.state.on_window_event(&self.window, event);
        self.dirty |= response.repaint;
        response
    }

    fn build(&mut self, ctx: &egui::Context, app_state: &mut AppState) {
        self.debug_window(ctx, app_state);
        self.time_controls_tray(ctx, app_state);
        self.tools_tray(ctx, app_state);
    }

    fn debug_window(&mut self, ctx: &egui::Context, app_state: &mut AppState) {
        egui::Window::new("Debug").show(ctx, |ui| {
            ui.ctx().request_repaint_after(Duration::from_millis(250));

            let format_time = |label: &str, ms: Option<f64>| {
                ms.map_or_else(
                    || format!("{label}: Unavailable"),
                    |ms| format!("{label}: {ms:.4}ms"),
                )
            };

            ui.label(format_time("Physics time", app_state.physics_ms));
            ui.label(format_time("Render time", app_state.render_ms));

            ui.add(egui::Slider::new(&mut app_state.tool_strength, 0.0..=50.0));
            ui.add(egui::Slider::new(
                &mut app_state.tool_size,
                0.0..=(GRID_WIDTH / 2.0),
            ));
        });
    }

    fn time_controls_tray(&self, ctx: &egui::Context, app_state: &mut AppState) {
        egui::Area::new(egui::Id::new("time_controls"))
            .anchor(egui::Align2::CENTER_BOTTOM, [0.0, -10.0])
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let running = app_state.running;

                        let icon = |s: &str| egui::RichText::new(s).size(24.0);

                        if ui
                            .add_enabled(!running, egui::Button::new(icon("⏵")))
                            .clicked()
                        {
                            app_state.running = true;
                        }
                        if ui
                            .add_enabled(running, egui::Button::new(icon("⏸")))
                            .clicked()
                        {
                            app_state.running = false;
                        }
                        if ui
                            .add_enabled(!running, egui::Button::new(icon("⏭")))
                            .clicked()
                        {
                            app_state.do_step = true;
                        }
                    });
                });
            });
    }

    fn tools_tray(&mut self, ctx: &egui::Context, app_state: &mut AppState) {
        egui::Area::new(egui::Id::new("tools"))
            .anchor(egui::Align2::RIGHT_BOTTOM, [-10.0, -10.0])
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.vertical(|ui| {
                        ui.spacing_mut().button_padding = egui::vec2(4.0, 4.0);

                        if ui
                            .add(
                                egui::Button::image(
                                    egui::Image::new(egui::include_image!("../assets/hand.svg"))
                                        .fit_to_exact_size(egui::vec2(24.0, 24.0)),
                                )
                                .selected(matches!(app_state.tool_selection, ToolSelection::None)),
                            )
                            .clicked()
                        {
                            app_state.tool_selection = ToolSelection::None;
                        }

                        if ui
                            .add(
                                egui::Button::image(
                                    egui::Image::new(egui::include_image!("../assets/attract.svg"))
                                        .fit_to_exact_size(egui::vec2(24.0, 24.0)),
                                )
                                .selected(matches!(
                                    app_state.tool_selection,
                                    ToolSelection::Attract
                                )),
                            )
                            .clicked()
                        {
                            app_state.tool_selection = ToolSelection::Attract;
                        }

                        if ui
                            .add(
                                egui::Button::image(
                                    egui::Image::new(egui::include_image!("../assets/repell.svg"))
                                        .fit_to_exact_size(egui::vec2(24.0, 24.0)),
                                )
                                .selected(matches!(app_state.tool_selection, ToolSelection::Repel)),
                            )
                            .clicked()
                        {
                            app_state.tool_selection = ToolSelection::Repel;
                        }
                    });
                });
            });
    }
}
