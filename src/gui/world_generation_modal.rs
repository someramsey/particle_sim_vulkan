use crate::{
    gui,
    simulation::{CELL_WIDTH, GRID_CELLS_LIMITS, PARTICLE_TYPE_LIMITS},
    simulator::Simulator,
};

pub struct WorldGenerationModal {
    pub visible: bool,
    world_size: u32,
    particle_count: u32,
    particle_type_count: u32,
}

impl WorldGenerationModal {
    pub fn new() -> Self {
        Self {
            visible: false,
            world_size: 32,
            particle_count: 4096,
            particle_type_count: 2,
        }
    }

    pub fn draw(&mut self, ctx: &egui::Context, simulator: &mut Simulator) {
        if !self.visible {
            return;
        }

        let modal = egui::Modal::new(egui::Id::new("generate_world"))
            .frame(egui::Frame::popup(&ctx.style()).inner_margin(20.0))
            .show(ctx, |ui| {
                ui.heading("Generate World");
                ui.add_space(8.0);

                gui::rounded_number_increment(
                    ui,
                    "Grid Size",
                    &mut self.world_size,
                    GRID_CELLS_LIMITS,
                    4,
                );

                ui.horizontal(|ui| {
                    gui::number_increment(
                        ui,
                        "Particle Count",
                        &mut self.particle_count,
                        0..=u32::MAX,
                        1,
                    );
                    ui.add_space(8.0);
                    Self::density_input(ui, &mut self.particle_count, self.world_size);
                });

                gui::number_increment(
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
                    simulator.generate_world(
                        self.world_size,
                        self.particle_count,
                        self.particle_type_count,
                    );
                    self.visible = false;
                }

                if cancel {
                    self.visible = false;
                }
            });

        if modal.should_close() {
            self.visible = false;
        }

        ctx.input_mut(|i| i.events.retain(|e| !matches!(e, egui::Event::Key { .. })));
    }

    fn density_input(ui: &mut egui::Ui, particle_count: &mut u32, world_size: u32) {
        let world_width = world_size as f64 * CELL_WIDTH as f64;
        let world_area = world_width.powi(2);
        let mut density = *particle_count as f64 / world_area * 100.0;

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
            *particle_count = (density / 100.0 * world_area).round() as u32;
        }
    }
}
