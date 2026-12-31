use glam::Vec2;

use crate::simulation::PARTICLE_BODY_RADIUS;

pub struct Camera {
    pub position: Vec2,
    pub zoom: f32,
}

const MIN_ZOOM: f32 = 2.0 * PARTICLE_BODY_RADIUS;

impl Camera {
    pub fn new(grid_width: f32) -> Self {
        Self {
            position: Vec2::splat(grid_width / 2.0),
            zoom: 2.0 / (grid_width * 1.2),
        }
    }

    pub fn zoom_by(&mut self, delta: f32, grid_width: f32) {
        self.zoom *= delta;
        self.zoom = self.zoom.clamp(2.0 / (grid_width * 3.0), MIN_ZOOM);
    }

    pub fn pan(&mut self, delta: Vec2, grid_width: f32) {
        self.position += delta;
        self.position = self.position.clamp(Vec2::ZERO, Vec2::splat(grid_width));
    }

    pub fn world_to_clip_scale(&self, aspect_ratio: f32) -> Vec2 {
        Vec2::new(self.zoom / aspect_ratio, self.zoom)
    }

    pub fn projection(&self, aspect_ratio: f32) -> CameraProjection {
        CameraProjection {
            position: self.position,
            world_to_clip_scale: self.world_to_clip_scale(aspect_ratio),
        }
    }
}

#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
pub struct CameraProjection {
    pub position: Vec2,
    pub world_to_clip_scale: Vec2,
}
