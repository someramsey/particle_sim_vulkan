use std::time::{Duration, Instant};

use crate::app::TimingStats;

const REFRESH_INTERVAL: Duration = Duration::from_millis(100);

struct Snapshot {
    stats: TimingStats,
    timestamp: Instant,
}

pub struct DebugWindow {
    pub visible: bool,
    snapshot: Option<Snapshot>,
}

fn format_time(label: &str, ms: Option<f64>) -> String {
    ms.map_or_else(
        || format!("{label}: Unavailable"),
        |ms| format!("{label}: {ms:.4}ms"),
    )
}

fn format_interval(label: &str, ms: Option<f64>) -> String {
    let time = format_time(label, ms);

    match ms {
        Some(ms) => format!("{time} ({:.0} FPS)", 1000.0 / ms),
        None => time,
    }
}

impl DebugWindow {
    pub fn new() -> Self {
        Self {
            visible: false,
            snapshot: None,
        }
    }

    pub fn draw(&mut self, ctx: &egui::Context, stats: &mut TimingStats) {
        egui::Window::new("Debug")
            .open(&mut self.visible)
            .show(ctx, |ui| {
                let take_snapshot = || Snapshot {
                    stats: stats.clone(),
                    timestamp: Instant::now(),
                };

                let snapshot = self.snapshot.get_or_insert_with(take_snapshot);

                if snapshot.timestamp.elapsed() >= REFRESH_INTERVAL {
                    *snapshot = take_snapshot();
                }

                // wake up when this snapshot expires
                ui.ctx().request_repaint_after(
                    REFRESH_INTERVAL.saturating_sub(snapshot.timestamp.elapsed()),
                );

                Self::contents(ui, &mut snapshot.stats);
            });
    }

    fn contents(ui: &mut egui::Ui, stats: &mut TimingStats) {
        ui.label(format_interval(
            "Compute interval",
            stats.compute_interval_ms,
        ));
        ui.label(format_time("Physics time", stats.physics_ms));

        ui.label(format_interval("Render interval", stats.render_interval_ms));
        ui.label(format_time("Scene render", stats.scene_render_ms));
        ui.label(format_time("Gui render", stats.gui_render_ms));
    }
}
