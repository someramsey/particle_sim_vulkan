use glam::Vec2;

use crate::storage::{GRID_WIDTH, PARTICLE_BODY_RADIUS};

pub struct Camera {
    pub position: Vec2,
    pub zoom: f32,
}

const MAX_ZOOM: f32 = 2.0 / (GRID_WIDTH * 3.0);
const MIN_ZOOM: f32 = 2.0 * PARTICLE_BODY_RADIUS;

const INITIAL_CAMERA_POSITION: Vec2 = Vec2::new(GRID_WIDTH / 2.0, GRID_WIDTH / 2.0);
const INITIAL_ZOOM: f32 = 2.0 / (GRID_WIDTH * 1.2);

impl Camera {
    pub fn new() -> Self {
        Self {
            position: INITIAL_CAMERA_POSITION,
            zoom: INITIAL_ZOOM,
        }
    }

    pub fn zoom_by(&mut self, delta: f32) {
        self.zoom *= delta;
        self.zoom = self.zoom.clamp(MAX_ZOOM, MIN_ZOOM);
    }

    pub fn pan(&mut self, delta: Vec2) {
        self.position += delta;
        self.position = self
            .position
            .clamp(Vec2::ZERO, Vec2::new(GRID_WIDTH, GRID_WIDTH));
    }

    pub fn world_to_clip_scale(&self, aspect_ratio: f32) -> Vec2 {
        Vec2::new(self.zoom / aspect_ratio, self.zoom)
    }
}
