use std::time::Instant;

use crate::{app::AppState, gui, simulation::TimeFlow};

const PLAY_PAUSE_SHORTCUT: egui::KeyboardShortcut =
    egui::KeyboardShortcut::new(egui::Modifiers::NONE, egui::Key::Space);
const STEP_SHORTCUT: egui::KeyboardShortcut =
    egui::KeyboardShortcut::new(egui::Modifiers::NONE, egui::Key::B);

const PILL_FADE: f32 = 2.2;

pub struct TimeControlsTray {
    last_action: Option<(TimeFlow, Instant)>,
}

impl TimeControlsTray {
    pub fn new() -> Self {
        Self { last_action: None }
    }

    pub fn draw(&mut self, ctx: &egui::Context, app_state: &AppState, time_flow: &mut TimeFlow) {
        egui::Area::new(egui::Id::new("time_controls"))
            .anchor(egui::Align2::CENTER_BOTTOM, [0.0, -10.0])
            .show(ctx, |ui| {
                ui.vertical_centered(|ui| {
                    self.notice_pill(ui);
                    self.mode_selection_tray(ui, app_state, time_flow);
                });
            });
    }

    fn mode_selection_tray(
        &mut self,
        ui: &mut egui::Ui,
        app_state: &AppState,
        time_flow: &mut TimeFlow,
    ) {
        egui::Frame::popup(ui.style()).show(ui, |ui| {
            ui.horizontal(|ui| {
                let running = matches!(time_flow, TimeFlow::Running);

                if self.mode_selection_button(ui, !running, "⏵", "Resume", PLAY_PAUSE_SHORTCUT) {
                    self.select_mode(app_state, time_flow, TimeFlow::Running);
                }

                if self.mode_selection_button(ui, running, "⏸", "Pause", PLAY_PAUSE_SHORTCUT) {
                    self.select_mode(app_state, time_flow, TimeFlow::Paused);
                }

                if self.mode_selection_button(ui, !running, "⏭", "Step", STEP_SHORTCUT) {
                    self.select_mode(app_state, time_flow, TimeFlow::Step);
                }
            })
        });
    }

    fn mode_selection_button(
        &mut self,
        ui: &mut egui::Ui,
        enabled: bool,
        text: &str,
        action_hint: &str,
        shortcut: egui::KeyboardShortcut,
    ) -> bool {
        let hint = gui::shortcut_hint(ui.ctx(), action_hint, &shortcut);
        let label = egui::RichText::new(text).size(24.0);

        let clicked = ui
            .add_enabled(enabled, egui::Button::new(label))
            .on_hover_text(hint)
            .clicked();

        let shortcut_pressed = enabled && gui::shortcut_pressed(ui.ctx(), &shortcut);

        clicked || shortcut_pressed
    }

    fn select_mode(
        &mut self,
        app_state: &AppState,
        current_time_flow: &mut TimeFlow,
        new_time_flow: TimeFlow,
    ) {
        if *current_time_flow != new_time_flow && !app_state.is_in_modal {
            *current_time_flow = new_time_flow;
            self.last_action = Some((new_time_flow, Instant::now()));
        }
    }

    fn notice_pill(&self, ui: &mut egui::Ui) {
        let Some((action, at)) = self.last_action else {
            return;
        };

        let opacity = 1.0 - at.elapsed().as_secs_f32() / PILL_FADE;
        if opacity <= 0.0 {
            return;
        }

        let text = match action {
            TimeFlow::Running => "Resumed",
            TimeFlow::Paused => "Paused",
            TimeFlow::Step => "Stepped",
        };

        ui.ctx().request_repaint();

        ui.scope(|ui| {
            ui.set_opacity(opacity);
            egui::Frame::popup(ui.style())
                .inner_margin(8.0)
                .show(ui, |ui| ui.add(egui::Label::new(text).extend()));
        });
    }
}
