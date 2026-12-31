mod debug_window;
pub mod time_controls_tray;
mod tools;
mod world_generation_modal;

use std::{rc::Rc, time::Instant};

use egui;
use egui_winit::EventResponse;
use winit::{event::WindowEvent, window::Window};

use crate::{
    app::AppState,
    gui::{
        debug_window::DebugWindow, time_controls_tray::TimeControlsTray, tools::ToolsTray,
        world_generation_modal::WorldGenerationModal,
    },
    simulation::TimeFlow,
    simulator::Simulator,
};

const LOAD_SHORTCUT: egui::KeyboardShortcut =
    egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::O);
const SAVE_SHORTCUT: egui::KeyboardShortcut =
    egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::S);

pub struct Gui {
    window: Rc<Window>,
    context: egui::Context,
    state: egui_winit::State,

    dirty: bool,
    repaint_at: Option<Instant>,

    debug_window: DebugWindow,
    time_controls_tray: TimeControlsTray,
    tools_tray: ToolsTray,

    world_generation_modal: WorldGenerationModal,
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
            debug_window: DebugWindow::new(),
            time_controls_tray: TimeControlsTray::new(),
            tools_tray: ToolsTray::new(),
            world_generation_modal: WorldGenerationModal::new(),
        }
    }

    pub fn run(&mut self, app_state: &mut AppState, simulator: &mut Simulator) {
        let due = self.repaint_at.is_some_and(|t| Instant::now() >= t);

        if !self.dirty && !due {
            return;
        }

        let input = self.state.take_egui_input(&self.window);
        let context = self.context.clone();
        let output = context.run(input, |ctx| {
            self.draw(ctx, app_state, simulator, simulator.simulation.grid_width);
        });

        self.state
            .handle_platform_output(&self.window, output.platform_output);

        let primitives = self
            .context
            .tessellate(output.shapes, output.pixels_per_point);

        simulator
            .renderer
            .egui_renderer
            .deliver_textures_delta(output.textures_delta);

        simulator
            .renderer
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

    fn draw(
        &mut self,
        ctx: &egui::Context,
        app_state: &mut AppState,
        simulator: &mut Simulator,
        grid_width: f32,
    ) {
        self.world_generation_modal.draw(ctx, simulator);

        self.top_bar(ctx, simulator);
        self.debug_window.draw(ctx, &mut app_state.timing_stats);
        self.time_controls_tray
            .draw(ctx, app_state, &mut simulator.simulation.time_flow);
        self.tools_tray.draw(ctx, app_state, grid_width);

        app_state.is_in_modal = self.world_generation_modal.visible;
    }

    fn top_bar(&mut self, ctx: &egui::Context, simulator: &mut Simulator) {
        egui::TopBottomPanel::top("top_bar").show(ctx, |ui| {
            egui::MenuBar::new().ui(ui, |ui| {
                ui.spacing_mut().button_padding = egui::vec2(10.0, 6.0);
                ui.spacing_mut().item_spacing.x = 4.0;

                ui.menu_button("World", |ui| {
                    ui.set_min_width(160.0);
                    ui.spacing_mut().button_padding = egui::vec2(5.0, 4.0);

                    let mut shortcut_button = |text: &str, shortcut: &egui::KeyboardShortcut| {
                        let clicked = ui
                            .button(text)
                            .on_hover_text(ctx.format_shortcut(shortcut))
                            .clicked();

                        let shortcut_used = shortcut_pressed(ctx, shortcut);

                        clicked || shortcut_used
                    };

                    if shortcut_button("Load", &LOAD_SHORTCUT) {
                        simulator.load_world();
                    }
                    if shortcut_button("Save", &SAVE_SHORTCUT) {
                        simulator.save_world();
                    }

                    if ui.button("Generate").clicked() {
                        self.world_generation_modal.visible = true;
                        simulator.simulation.time_flow = TimeFlow::Paused;
                    }
                });

                if ui.button("Settings").clicked() {}
                ui.toggle_value(&mut self.debug_window.visible, "Debug");
            });
        });
    }
}

fn shortcut_hint(ctx: &egui::Context, name: &str, shortcut: &egui::KeyboardShortcut) -> String {
    return format!("{name} ({})", ctx.format_shortcut(shortcut));
}

fn shortcut_pressed(ctx: &egui::Context, shortcut: &egui::KeyboardShortcut) -> bool {
    !ctx.wants_keyboard_input() && ctx.input_mut(|i| i.consume_shortcut(shortcut))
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
