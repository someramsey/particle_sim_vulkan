use egui;

use crate::{
    app::{AppState, ToolSelection},
    gui,
};

const HAND_TOOL_SHORTCUT: egui::KeyboardShortcut =
    egui::KeyboardShortcut::new(egui::Modifiers::NONE, egui::Key::Num1);

const ATTRACT_TOOL_SHORTCUT: egui::KeyboardShortcut =
    egui::KeyboardShortcut::new(egui::Modifiers::NONE, egui::Key::Num2);

const REPEL_TOOL_SHORTCUT: egui::KeyboardShortcut =
    egui::KeyboardShortcut::new(egui::Modifiers::NONE, egui::Key::Num3);

pub struct ToolsTray;

impl ToolsTray {
    pub fn new() -> Self {
        Self
    }

    pub fn draw(&self, ctx: &egui::Context, app_state: &mut AppState, grid_width: f32) {
        self.tool_options_tray(ctx, app_state, grid_width);
        self.tool_selection_tray(ctx, app_state);
    }

    fn tool_options_tray(&self, ctx: &egui::Context, app_state: &mut AppState, grid_width: f32) {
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

                    gui::scroll_slider(ui, "Strength", &mut app_state.tool_strength, 50.0);
                    gui::scroll_slider(ui, "Size", &mut app_state.tool_size, grid_width / 2.0);
                });
            });
    }

    fn tool_selection_tray(&self, ctx: &egui::Context, app_state: &mut AppState) {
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
                             shortcut: egui::KeyboardShortcut| {
                                let hint = gui::shortcut_hint(ui.ctx(), name, &shortcut);

                                let button = egui::Button::image(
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
                            egui::include_image!("../../assets/hand.svg"),
                            ToolSelection::None,
                            "Hand",
                            HAND_TOOL_SHORTCUT,
                        );
                        tool_button(
                            egui::include_image!("../../assets/attract.svg"),
                            ToolSelection::Attract,
                            "Attract",
                            ATTRACT_TOOL_SHORTCUT,
                        );
                        tool_button(
                            egui::include_image!("../../assets/repell.svg"),
                            ToolSelection::Repel,
                            "Repel",
                            REPEL_TOOL_SHORTCUT,
                        );
                    });
                });
            });
    }
}
