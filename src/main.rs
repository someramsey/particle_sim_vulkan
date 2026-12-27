mod buffer_manager;

mod compute;
mod device_context;
mod graphics;
mod gui;
mod shader_file;
mod simulation;
mod storage;
mod time_recorder;

mod device_destructible;

use glam::Vec2;
use std::rc::Rc;
use winit::{
    application::ApplicationHandler,
    dpi::PhysicalSize,
    event::{ElementState, KeyEvent, MouseScrollDelta, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    keyboard::{KeyCode, PhysicalKey},
    raw_window_handle::{HasDisplayHandle, HasWindowHandle},
    window::{Window, WindowButtons, WindowId},
};

use crate::{
    gui::{Gui, ToolSelection},
    simulation::Simulation,
};

const WINDOW_WIDTH: u32 = 1280;
const WINDOW_HEIGHT: u32 = 720;

struct App {
    simulation: Simulation,
    gui: Gui,
    window: Rc<Window>,

    mouse_position: Vec2,
    panning: bool,
    using_tool: bool,
}

impl App {
    pub fn new(event_loop: &ActiveEventLoop, window: Window) -> Self {
        let simulation = Simulation::new(
            event_loop.display_handle().unwrap().as_raw(),
            window.window_handle().unwrap().as_raw(),
            WINDOW_WIDTH,
            WINDOW_HEIGHT,
        );

        let window = Rc::new(window);
        let gui = Gui::new(window.clone());

        Self {
            simulation,
            gui,
            window,
            mouse_position: Vec2::default(),
            panning: false,
            using_tool: false,
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, event: WindowEvent) {
        let egui_response = self.gui.handle_event(&event);
        let egui_consumed = egui_response.consumed;

        match event {
            WindowEvent::CloseRequested => event_loop.exit(),

            WindowEvent::MouseWheel { delta, .. } => {
                if !egui_consumed {
                    const ZOOM_PER_NOTCH: f32 = 1.1;
                    const PIXELS_PER_NOTCH: f32 = 50.0;

                    let notches = match delta {
                        MouseScrollDelta::LineDelta(_, y) => y,
                        MouseScrollDelta::PixelDelta(pos) => {
                            (pos.y / self.window.scale_factor()) as f32 / PIXELS_PER_NOTCH
                        }
                    };

                    let factor = ZOOM_PER_NOTCH.powf(notches);

                    self.simulation.zoom(self.mouse_position, factor);
                }
            }

            WindowEvent::CursorMoved { position, .. } => {
                let old_mouse_position = self.mouse_position;
                let new_mouse_position = Vec2::new(position.x as f32, position.y as f32);

                if self.panning {
                    self.simulation.pan(old_mouse_position, new_mouse_position);
                }

                self.mouse_position = new_mouse_position;
            }

            WindowEvent::MouseInput {
                state: element_state,
                button: winit::event::MouseButton::Right,
                ..
            } => match element_state {
                winit::event::ElementState::Pressed => self.panning = !egui_consumed,
                winit::event::ElementState::Released => self.panning = false,
            },

            WindowEvent::MouseInput {
                state: element_state,
                button: winit::event::MouseButton::Left,
                ..
            } => match element_state {
                winit::event::ElementState::Pressed => self.using_tool = !egui_consumed,
                winit::event::ElementState::Released => self.using_tool = false,
            },

            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        physical_key: PhysicalKey::Code(KeyCode::Space),
                        state: ElementState::Pressed,
                        ..
                    },
                ..
            } => {
                self.simulation.running = !self.simulation.running;
            }

            _ => {}
        }
    }

    fn update(&mut self) {
        self.gui.run(&mut self.simulation);

        if self.using_tool {
            match self.gui.tool_selection {
                ToolSelection::Attract => {
                    self.simulation.use_force(
                        self.mouse_position,
                        self.gui.tool_size,
                        self.gui.tool_strength,
                    );
                }
                ToolSelection::Repel => {
                    self.simulation.use_force(
                        self.mouse_position,
                        self.gui.tool_size,
                        -self.gui.tool_strength,
                    );
                }
                ToolSelection::None => {}
            }
        }

        self.simulation.run();
    }

    pub fn destroy(self) {
        self.simulation.destroy();
    }
}

enum Runner {
    Uninitialized,
    Running(App),
}

impl ApplicationHandler for Runner {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if let Self::Uninitialized = self {
            let attrs = Window::default_attributes()
                .with_title("particles")
                .with_inner_size(PhysicalSize::new(WINDOW_WIDTH, WINDOW_HEIGHT))
                .with_resizable(false)
                .with_enabled_buttons(WindowButtons::CLOSE);

            let window = event_loop
                .create_window(attrs)
                .expect("Failed to create window");

            let app = App::new(event_loop, window);

            *self = Self::Running(app);
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        if let Self::Running(app) = self {
            app.window_event(event_loop, event);
        }
    }

    fn about_to_wait(&mut self, _: &ActiveEventLoop) {
        if let Self::Running(app) = self {
            app.update();
        }
    }

    fn exiting(&mut self, _: &ActiveEventLoop) {
        if let Self::Running(app) = std::mem::replace(self, Self::Uninitialized) {
            app.destroy();
        }
    }
}

fn main() {
    let mut runner = Runner::Uninitialized;

    let event_loop = EventLoop::new().unwrap();
    event_loop.set_control_flow(ControlFlow::Poll);
    event_loop.run_app(&mut runner).unwrap();
}
