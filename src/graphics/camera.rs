use ash::vk;
use glam::Vec2;

use crate::storage::{GRID_WIDTH, PARTICLE_BODY_RADIUS};

pub struct Camera {
    viewport_size: Vec2,
    position: Vec2,
    zoom: f32,
}

const INITIAL_POSITION: Vec2 = Vec2::new(GRID_WIDTH / 2.0, GRID_WIDTH / 2.0);
const INITIAL_ZOOM: f32 = 2.0 / (GRID_WIDTH * 1.1);
const MAX_ZOOM: f32 = 2.0 / (GRID_WIDTH * 3.0);

impl Camera {
    pub fn new(extent: vk::Extent2D) -> Self {
        Self {
            viewport_size: Vec2::new(extent.width as f32, extent.height as f32),
            position: INITIAL_POSITION,
            zoom: INITIAL_ZOOM,
        }
    }

    pub fn world_to_clip_scale(&self) -> Vec2 {
        Vec2::new(self.zoom / self.aspect_ratio(), self.zoom)
    }

    pub fn aspect_ratio(&self) -> f32 {
        self.viewport_size.x / self.viewport_size.y
    }

    pub fn screen_to_ndc(&self, screen_position: Vec2) -> Vec2 {
        screen_position / self.viewport_size * 2.0 - 1.0
    }

    pub fn ndc_to_world(&self, ndc_position: Vec2) -> Vec2 {
        self.position + ndc_position / self.world_to_clip_scale()
    }

    pub fn screen_to_world(&self, screen_position: Vec2) -> Vec2 {
        self.ndc_to_world(self.screen_to_ndc(screen_position))
    }

    pub fn projection(&self) -> CameraProjection {
        CameraProjection {
            position: self.position,
            world_to_clip_scale: self.world_to_clip_scale(),
        }
    }

    pub fn zoom_by(&mut self, delta: f32) {
        self.zoom *= delta;
        self.zoom = self.zoom.clamp(MAX_ZOOM, PARTICLE_BODY_RADIUS);
    }

    pub fn pan(&mut self, delta: Vec2) {
        self.position += delta;
        self.position = self
            .position
            .clamp(Vec2::ZERO, Vec2::new(GRID_WIDTH, GRID_WIDTH));
    }
}

#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
pub struct CameraProjection {
    pub position: Vec2,
    pub world_to_clip_scale: Vec2,
}
