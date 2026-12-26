use std::rc::Rc;

use egui_winit::EventResponse;
use winit::{event::WindowEvent, window::Window};

use crate::{simulation::Simulation, storage::GRID_WIDTH};

pub enum ToolSelection {
    None,
    Repel,
    Attract,
}

pub struct Gui {
    window: Rc<Window>,
    context: egui::Context,
    egui_state: egui_winit::State,

    pub tool_selection: ToolSelection,
    pub tool_strength: f32,
    pub tool_size: f32,
}

impl Gui {
    pub fn new(window: Rc<Window>) -> Self {
        let context = egui::Context::default();

        context.set_theme(egui::Theme::Dark);
        egui_extras::install_image_loaders(&context);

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
            tool_strength: 10.0,
            tool_size: 20.0,
            tool_selection: ToolSelection::None,
        }
    }

    pub fn run(&mut self, simulation: &mut Simulation) {
        let input = self.egui_state.take_egui_input(&self.window);
        let context = self.context.clone();
        let output = context.run(input, |ctx| self.build(ctx, simulation));

        self.egui_state
            .handle_platform_output(&self.window, output.platform_output);

        let primitives = self
            .context
            .tessellate(output.shapes, output.pixels_per_point);

        simulation
            .renderer
            .egui_renderer
            .deliver_textures_delta(output.textures_delta);

        simulation
            .renderer
            .egui_renderer
            .set_frame(primitives, output.pixels_per_point);
    }

    pub fn handle_event(&mut self, event: &WindowEvent) -> EventResponse {
        self.egui_state.on_window_event(&self.window, event)
    }

    fn build(&mut self, ctx: &egui::Context, simulation: &mut Simulation) {
        self.debug_window(ctx, simulation);
        self.time_controls_tray(ctx, simulation);
        self.tools_tray(ctx);
    }

    fn debug_window(&mut self, ctx: &egui::Context, simulation: &mut Simulation) {
        egui::Window::new("Debug").show(ctx, |ui| {
            let physics_ms = simulation
                .processor
                .time_recorder
                .average(simulation.processor.physics.timing_category);

            let render_ms = simulation
                .renderer
                .time_recorder
                .average(simulation.renderer.scene_rendering_timing_category);

            let format_time = |label: &str, ms: Option<f64>| {
                ms.map_or_else(
                    || format!("{label}: Unavailable"),
                    |ms| format!("{label}: {ms:.4}ms"),
                )
            };

            ui.label(format_time("Physics time", physics_ms));
            ui.label(format_time("Render time", render_ms));

            ui.add(egui::Slider::new(&mut self.tool_strength, 0.0..=50.0));
            ui.add(egui::Slider::new(
                &mut self.tool_size,
                0.0..=(GRID_WIDTH / 2.0),
            ));
        });
    }

    fn time_controls_tray(&self, ctx: &egui::Context, simulation: &mut Simulation) {
        egui::Area::new(egui::Id::new("time_controls"))
            .anchor(egui::Align2::CENTER_BOTTOM, [0.0, -10.0])
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let running = simulation.running;

                        let icon = |s: &str| egui::RichText::new(s).size(24.0);

                        if ui
                            .add_enabled(!running, egui::Button::new(icon("⏵")))
                            .clicked()
                        {
                            simulation.running = true;
                        }
                        if ui
                            .add_enabled(running, egui::Button::new(icon("⏸")))
                            .clicked()
                        {
                            simulation.running = false;
                        }
                        if ui
                            .add_enabled(!running, egui::Button::new(icon("⏭")))
                            .clicked()
                        {
                            simulation.step();
                        }
                    });
                });
            });
    }

    fn tools_tray(&mut self, ctx: &egui::Context) {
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
                                .selected(matches!(self.tool_selection, ToolSelection::None)),
                            )
                            .clicked()
                        {
                            self.tool_selection = ToolSelection::None;
                        }

                        if ui
                            .add(
                                egui::Button::image(
                                    egui::Image::new(egui::include_image!("../assets/attract.svg"))
                                        .fit_to_exact_size(egui::vec2(24.0, 24.0)),
                                )
                                .selected(matches!(self.tool_selection, ToolSelection::Attract)),
                            )
                            .clicked()
                        {
                            self.tool_selection = ToolSelection::Attract;
                        }

                        if ui
                            .add(
                                egui::Button::image(
                                    egui::Image::new(egui::include_image!("../assets/repell.svg"))
                                        .fit_to_exact_size(egui::vec2(24.0, 24.0)),
                                )
                                .selected(matches!(self.tool_selection, ToolSelection::Repel)),
                            )
                            .clicked()
                        {
                            self.tool_selection = ToolSelection::Repel;
                        }
                    });
                });
            });
    }
}
