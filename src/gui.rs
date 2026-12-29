use std::{
    rc::Rc,
    time::{Duration, Instant},
};

use egui::{Button, Key, KeyboardShortcut, Modifiers};
use egui_winit::EventResponse;
use winit::{event::WindowEvent, window::Window};

use crate::{
    app::{AppState, ToolSelection},
    graphics::renderer::Renderer,
    storage::{GRID_CELLS_LIMITS, GRID_WIDTH, PARTICLE_TYPE_LIMITS},
};

const PLAY_PAUSE: KeyboardShortcut = KeyboardShortcut::new(Modifiers::NONE, Key::Space);
const STEP: KeyboardShortcut = KeyboardShortcut::new(Modifiers::NONE, Key::B);
const LOAD: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::O);
const EXPORT: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::S);

pub struct Gui {
    window: Rc<Window>,
    context: egui::Context,
    state: egui_winit::State,

    dirty: bool,
    repaint_at: Option<Instant>,

    notice: Option<(&'static str, Instant)>,
    show_debug: bool,
    show_generate: bool,
    world_size: u32,
    particle_count: u32,
    particle_type_count: u32,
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
            show_debug: false,
            show_generate: false,
            notice: None,
            world_size: 128,
            particle_count: 1024,
            particle_type_count: 2,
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
        self.world_generation_modal(ctx);
        self.top_bar(ctx);
        self.debug_window(ctx, app_state);
        self.tools(ctx, app_state);
        self.time_controls_tray(ctx, app_state);
        self.notice_pill(ctx);
    }

    fn debug_window(&mut self, ctx: &egui::Context, app_state: &mut AppState) {
        egui::Window::new("Debug")
            .open(&mut self.show_debug)
            .show(ctx, |ui| {
                ui.ctx().request_repaint_after(Duration::from_millis(250));

                let format_time = |label: &str, ms: Option<f64>| {
                    ms.map_or_else(
                        || format!("{label}: Unavailable"),
                        |ms| format!("{label}: {ms:.4}ms"),
                    )
                };

                let format_interval = |label: &str, ms: Option<f64>| {
                    let time = format_time(label, ms);

                    match ms {
                        Some(ms) => format!("{time} ({:.0} FPS)", 1000.0 / ms),
                        None => time,
                    }
                };

                ui.label(format_interval(
                    "Compute interval",
                    app_state.timing_stats.compute_interval_ms,
                ));
                ui.label(format_time(
                    "Physics time",
                    app_state.timing_stats.physics_ms,
                ));

                ui.label(format_interval(
                    "Render interval",
                    app_state.timing_stats.render_interval_ms,
                ));
                ui.label(format_time(
                    "Scene render",
                    app_state.timing_stats.scene_render_ms,
                ));
                ui.label(format_time(
                    "Gui render",
                    app_state.timing_stats.gui_render_ms,
                ));
            });
    }

    fn time_controls_tray(&mut self, ctx: &egui::Context, app_state: &mut AppState) {
        let mut action = None;

        egui::Area::new(egui::Id::new("time_controls"))
            .anchor(egui::Align2::CENTER_BOTTOM, [0.0, -10.0])
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let running = app_state.running;

                        let mut button =
                            |enabled: bool,
                             text: &str,
                             action_hint: &str,
                             shortcut: KeyboardShortcut| {
                                let hint = shortcut_hint(ui.ctx(), action_hint, &shortcut);
                                let label = egui::RichText::new(text).size(24.0);

                                let clicked = ui
                                    .add_enabled(enabled, Button::new(label))
                                    .on_hover_text(hint)
                                    .clicked();

                                let pressed = enabled
                                    && !ui.ctx().wants_keyboard_input()
                                    && ui.input_mut(|i| i.consume_shortcut(&shortcut));

                                clicked || pressed
                            };

                        if button(!running, "⏵", "Resume", PLAY_PAUSE) {
                            app_state.running = true;
                            action = Some("Resumed");
                        }

                        if button(running, "⏸", "Pause", PLAY_PAUSE) {
                            app_state.running = false;
                            action = Some("Paused");
                        }

                        if button(!running, "⏭", "Step", STEP) {
                            app_state.do_step = true;
                            action = Some("Stepped");
                        }
                    });
                });
            });

        if let Some(text) = action {
            self.notice = Some((text, Instant::now()));
            ctx.request_repaint();
        }
    }

    fn notice_pill(&self, ctx: &egui::Context) {
        const FADE: f32 = 2.2;

        let Some((text, at)) = self.notice else {
            return;
        };

        let opacity = 1.0 - at.elapsed().as_secs_f32() / FADE;
        if opacity <= 0.0 {
            return;
        }

        ctx.request_repaint();

        egui::Area::new(egui::Id::new("notice"))
            .anchor(egui::Align2::CENTER_BOTTOM, [0.0, -60.0])
            .interactable(false)
            .fade_in(false)
            .show(ctx, |ui| {
                ui.set_opacity(opacity);

                egui::Frame::popup(ui.style())
                    .inner_margin(8.0)
                    .show(ui, |ui| {
                        ui.add(egui::Label::new(text).extend());
                    });
            });
    }

    fn tools(&mut self, ctx: &egui::Context, app_state: &mut AppState) {
        self.tool_options_tray(ctx, app_state);
        self.tools_tray(ctx, app_state);
    }

    fn tool_options_tray(&mut self, ctx: &egui::Context, app_state: &mut AppState) {
        if !matches!(
            app_state.tool_selection,
            ToolSelection::Attract | ToolSelection::Repel
        ) {
            return;
        }

        egui::Area::new(egui::Id::new("tool_options"))
            .anchor(egui::Align2::RIGHT_BOTTOM, [-65.0, -10.0])
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.label(egui::RichText::new("Tool Options").size(16.0));

                    ui.add_space(5.0);

                    scroll_slider(ui, "Strength", &mut app_state.tool_strength, 50.0);
                    scroll_slider(ui, "Size", &mut app_state.tool_size, GRID_WIDTH / 2.0);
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

                        let mut tool_button =
                            |image: egui::ImageSource<'static>,
                             tool: ToolSelection,
                             name: &str,
                             shortcut: KeyboardShortcut| {
                                let hint = shortcut_hint(ui.ctx(), name, &shortcut);

                                let button = Button::image(
                                    egui::Image::new(image)
                                        .fit_to_exact_size(egui::vec2(24.0, 24.0)),
                                )
                                .selected(app_state.tool_selection == tool);

                                let clicked = ui.add(button).on_hover_text(hint).clicked();
                                let pressed = !ui.ctx().wants_keyboard_input()
                                    && ui.input_mut(|i| i.consume_shortcut(&shortcut));

                                if clicked || pressed {
                                    app_state.tool_selection = tool;
                                    ui.ctx().request_repaint();
                                }
                            };

                        tool_button(
                            egui::include_image!("../assets/hand.svg"),
                            ToolSelection::None,
                            "Hand",
                            KeyboardShortcut::new(Modifiers::NONE, Key::Num1),
                        );
                        tool_button(
                            egui::include_image!("../assets/attract.svg"),
                            ToolSelection::Attract,
                            "Attract",
                            KeyboardShortcut::new(Modifiers::NONE, Key::Num2),
                        );
                        tool_button(
                            egui::include_image!("../assets/repell.svg"),
                            ToolSelection::Repel,
                            "Repel",
                            KeyboardShortcut::new(Modifiers::NONE, Key::Num3),
                        );
                    });
                });
            });
    }

    fn top_bar(&mut self, ctx: &egui::Context) {
        let mut load = ctx.input_mut(|i| i.consume_shortcut(&LOAD));
        let mut export = ctx.input_mut(|i| i.consume_shortcut(&EXPORT));

        egui::TopBottomPanel::top("top_bar").show(ctx, |ui| {
            egui::MenuBar::new().ui(ui, |ui| {
                ui.spacing_mut().button_padding = egui::vec2(10.0, 6.0);
                ui.spacing_mut().item_spacing.x = 4.0;

                ui.menu_button("World", |ui| {
                    ui.set_min_width(160.0);
                    ui.spacing_mut().button_padding = egui::vec2(5.0, 4.0);

                    let mut item = |text: &str, shortcut: &KeyboardShortcut| {
                        let hint = ui.ctx().format_shortcut(shortcut);
                        ui.add(Button::new(text).shortcut_text(hint)).clicked()
                    };

                    load |= item("Load", &LOAD);
                    export |= item("Export", &EXPORT);

                    if ui.button("Generate").clicked() {
                        self.show_generate = true;
                    }
                });

                if ui.button("Settings").clicked() {}
                ui.toggle_value(&mut self.show_debug, "Debug");
            });
        });

        // TODO: implement load and export
    }

    fn density_input(ui: &mut egui::Ui, particle_count: &mut u32, world_size: u32) {
        let cells = (world_size as f64).powi(2);
        let mut density = *particle_count as f64 / cells * 100.0;

        ui.label("Density");

        let response = ui.add(
            egui::DragValue::new(&mut density)
                .range(0.0..=100.0)
                .speed(0.5)
                .max_decimals(2)
                .suffix("%")
                .update_while_editing(false),
        );

        if response.changed() {
            *particle_count = (density / 100.0 * cells).round() as u32;
        }
    }

    fn world_generation_modal(&mut self, ctx: &egui::Context) {
        if !self.show_generate {
            return;
        }

        let modal = egui::Modal::new(egui::Id::new("generate_world"))
            .frame(egui::Frame::popup(&ctx.style()).inner_margin(20.0))
            .show(ctx, |ui| {
                ui.heading("Generate World");
                ui.add_space(8.0);

                rounded_number_increment(
                    ui,
                    "Grid Size",
                    &mut self.world_size,
                    GRID_CELLS_LIMITS,
                    4,
                );

                ui.horizontal(|ui| {
                    number_increment(
                        ui,
                        "Particle Count",
                        &mut self.particle_count,
                        0..=u32::MAX,
                        1,
                    );
                    ui.add_space(8.0);
                    Self::density_input(ui, &mut self.particle_count, self.world_size);
                });

                number_increment(
                    ui,
                    "Particle Types",
                    &mut self.particle_type_count,
                    PARTICLE_TYPE_LIMITS,
                    1,
                );

                ui.add_space(8.0);
                ui.spacing_mut().button_padding = egui::vec2(10.0, 5.0);

                let (generate, cancel) = egui::Sides::new().show(
                    ui,
                    |ui| ui.button("Generate").clicked(),
                    |ui| ui.button("Cancel").clicked(),
                );

                if generate {
                } else if cancel {
                    self.show_generate = false;
                }
            });

        if modal.should_close() {
            self.show_generate = false;
        }

        ctx.input_mut(|i| i.events.retain(|e| !matches!(e, egui::Event::Key { .. })));
    }
}

fn shortcut_hint(ctx: &egui::Context, name: &str, shortcut: &KeyboardShortcut) -> String {
    return format!("{name} ({})", ctx.format_shortcut(shortcut));
}

fn scroll_slider(ui: &mut egui::Ui, label: &str, value: &mut f32, max: f32) {
    ui.label(label);

    let slider = ui.add(egui::Slider::new(value, 0.0..=max));

    if slider.hovered() {
        let notches: f32 = ui.input(|i| {
            i.events
                .iter()
                .filter_map(|event| match event {
                    egui::Event::MouseWheel { delta, .. } if delta.y != 0.0 => {
                        Some(delta.y.signum())
                    }
                    _ => None,
                })
                .sum()
        });

        if notches != 0.0 {
            *value = (value.round() + notches).clamp(0.0, max);
        }
    }
}

fn rounded_number_increment(
    ui: &mut egui::Ui,
    label: &str,
    value: &mut u32,
    range: std::ops::RangeInclusive<u32>,
    step: u32,
) {
    number_increment(ui, label, value, range, step);

    *value = ((*value as f64 / step as f64).round() as u32)
        .max(1)
        .saturating_mul(step);
}

fn number_increment(
    ui: &mut egui::Ui,
    label: &str,
    value: &mut u32,
    range: std::ops::RangeInclusive<u32>,
    increment: u32,
) {
    ui.horizontal(|ui| {
        ui.label(label);

        ui.add_space(4.0);
        ui.spacing_mut().item_spacing.x = 2.0;

        if ui.button(egui::RichText::new("⏷").size(12.0)).clicked() {
            *value = value.saturating_sub(increment);
        }

        ui.add(
            egui::DragValue::new(value)
                .speed(increment as f64)
                .range(range)
                .update_while_editing(false),
        );

        if ui.button(egui::RichText::new("⏶").size(12.0)).clicked() {
            *value = value.saturating_add(increment);
        }
    });
}
