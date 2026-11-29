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
mod debug_renderer;
mod device_context;
mod frame_slot_carousel;
mod renderer;
mod simulation;
mod storage;
mod swapchain_context;
mod time_recorder;

pub struct EguiFrame {
    pub textures_delta: egui::TexturesDelta,
    pub primitives: Vec<egui::ClippedPrimitive>,
    pub pixels_per_point: f32,
}

struct State {
    simulation: Simulation,
    window: Arc<Window>,
    egui_state: egui_winit::State,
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

        let window = Arc::new(
            event_loop
                .create_window(attrs)
                .expect("Failed to create window"),
        );

        let simulation = Simulation::create(
            event_loop.display_handle().unwrap().as_raw(),
            window.window_handle().unwrap().as_raw(),
            WINDOW_WIDTH,
            WINDOW_HEIGHT,
        );

        let egui_context = egui::Context::default();
        let egui_state = egui_winit::State::new(
            egui_context.clone(),
            egui_context.viewport_id(),
            window.as_ref(),
            Some(window.scale_factor() as f32),
            None,
            None,
        );

        self.state = Some(State {
            simulation,
            window,
            egui_state,
            mouse_position: Vec2::default(),
            panning: false,
        });
    }

    fn suspended(&mut self, event_loop: &ActiveEventLoop) {}

    fn about_to_wait(&mut self, _: &ActiveEventLoop) {
        let Some(State {
            simulation,
            window,
            egui_state,
            ..
        }) = &mut self.state
        else {
            return;
        };

        let egui_context = egui_state.egui_ctx().clone();
        let input = egui_state.take_egui_input(window);

        let egui::FullOutput {
            platform_output,
            textures_delta,
            shapes,
            pixels_per_point,
            ..
        } = egui_context.run(input, |ctx| {
            egui::Window::new("Debug").show(ctx, |ui| {
                ui.label("test");
            });
        });

        egui_state.handle_platform_output(window, platform_output);
        let primitives = egui_context.tessellate(shapes, pixels_per_point);

        simulation.step(EguiFrame {
            textures_delta,
            primitives,
            pixels_per_point,
        });
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        let Some(state) = &mut self.state else {
            return;
        };

        let egui_response = state.egui_state.on_window_event(&state.window, &event);
        let egui_consumed = egui_response.consumed;

        match event {
            WindowEvent::CloseRequested => event_loop.exit(),

            WindowEvent::MouseWheel { delta, .. } => {
                if !egui_consumed {
                    let renderer = &mut state.simulation.renderer;
                    let before = renderer.screen_to_world(state.mouse_position);

                    renderer.camera_zoom *= match delta {
                        winit::event::MouseScrollDelta::LineDelta(_, y) => 1.0 + y * 0.1,
                        winit::event::MouseScrollDelta::PixelDelta(pos) => {
                            1.0 + (pos.y as f32) * 0.001
                        }
                    };

                    let after = renderer.screen_to_world(state.mouse_position);
                    renderer.camera_position += before - after;
                }
            }

            WindowEvent::CursorMoved { position, .. } => {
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
                state: element_state,
                button: winit::event::MouseButton::Left,
                ..
            } => match element_state {
                winit::event::ElementState::Pressed => state.panning = !egui_consumed,
                winit::event::ElementState::Released => state.panning = false,
            },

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
