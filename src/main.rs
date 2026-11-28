use anyhow::Result;
use glam::Vec2;
use std::{
    io::Cursor,
    mem::offset_of,
    println,
    sync::Arc,
    time::{Duration, Instant},
};
use winit::{
    application::ApplicationHandler,
    dpi::PhysicalSize,
    event::WindowEvent,
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    raw_window_handle::{HasDisplayHandle, HasWindowHandle},
    window::{Window, WindowButtons, WindowId},
};

use crate::simulation::Simulation;

mod buffer_manager;
mod compute_worker;
mod device_context;
mod frame_slot_carousel;
mod renderer;
mod simulation;
mod storage;
mod swapchain_context; 
mod debug_renderer;
mod timer_manager;

struct State {
    simulation: Simulation,
    window: Arc<Window>,
    panning: bool,
    mouse_position: Vec2,
}

struct App {
    state: Option<State>,
}

const WINDOW_WIDTH: u32 = 1280;
const WINDOW_HEIGHT: u32 = 720;

impl State {
    pub fn destroy(self) {
        self.simulation.destroy();
    }
}

impl App {
    pub fn destroy(self) {
        if let Some(state) = self.state {
            state.destroy();
        }
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        let attrs = Window::default_attributes()
            .with_title("particles")
            .with_inner_size(PhysicalSize::new(WINDOW_WIDTH, WINDOW_HEIGHT))
            .with_resizable(false)
            .with_enabled_buttons(WindowButtons::CLOSE);

        let window = event_loop
            .create_window(attrs)
            .expect("Failed to create window");

        unsafe {
            let vulkan_context = Simulation::create(
                event_loop.display_handle().unwrap().as_raw(),
                window.window_handle().unwrap().as_raw(),
                WINDOW_WIDTH,
                WINDOW_HEIGHT,
            );

            self.state = Some(State {
                simulation: vulkan_context,
                window: Arc::new(window),
                mouse_position: Vec2::default(),
                panning: false,
            });
        }
    }

    fn suspended(&mut self, event_loop: &ActiveEventLoop) {}

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if let Some(graphics) = &mut self.state {
            graphics.simulation.step();
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::MouseWheel {
                device_id: _,
                delta,
                ..
            } => {
                let Some(state) = &mut self.state else {
                    return;
                };

                let renderer = &mut state.simulation.renderer;

                let before = renderer.screen_to_world(state.mouse_position);

                renderer.camera_zoom *= match delta {
                    winit::event::MouseScrollDelta::LineDelta(_, y) => 1.0 + y * 0.1,
                    winit::event::MouseScrollDelta::PixelDelta(pos) => 1.0 + (pos.y as f32) * 0.001,
                };

                let after = renderer.screen_to_world(state.mouse_position);

                renderer.camera_position += before - after;
            }

            WindowEvent::CursorMoved {
                device_id: _,
                position,
            } => {
                let Some(state) = &mut self.state else {
                    return;
                };

                let new_mouse_position = Vec2::new(position.x as f32, position.y as f32);

                if state.panning {
                    let renderer = &mut state.simulation.renderer;
                    let before = renderer.screen_to_world(state.mouse_position);
                    let after = renderer.screen_to_world(new_mouse_position);

                    renderer.camera_position += before - after;
                }

                state.mouse_position = new_mouse_position;
            }

            WindowEvent::MouseInput {
                device_id: _,
                state,
                button,
                ..
            } => {
                let Some(app_state) = &mut self.state else {
                    return;
                };

                if button == winit::event::MouseButton::Left {
                    app_state.panning = state == winit::event::ElementState::Pressed;
                }
            }
            _ => {}
        }
    }
}

fn main() {
    let mut app = App { state: None };

    let event_loop = EventLoop::new().unwrap();
    event_loop.set_control_flow(ControlFlow::Poll);
    event_loop.run_app(&mut app).unwrap();

    app.destroy();
}
