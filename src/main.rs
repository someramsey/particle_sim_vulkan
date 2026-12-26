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

struct State {
    simulation: Simulation,
    gui: Gui,
    window: Rc<Window>,

    mouse_position: Vec2,
    panning: bool,
    using_tool: bool,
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

        let window = Rc::new(
            event_loop
                .create_window(attrs)
                .expect("Failed to create window"),
        );

        let simulation = Simulation::new(
            event_loop.display_handle().unwrap().as_raw(),
            window.window_handle().unwrap().as_raw(),
            WINDOW_WIDTH,
            WINDOW_HEIGHT,
        );

        let gui = Gui::new(window.clone());

        self.state = Some(State {
            simulation,
            gui,
            window,
            mouse_position: Vec2::default(),
            panning: false,
            using_tool: false,
        });
    }

    fn about_to_wait(&mut self, _: &ActiveEventLoop) {
        let Some(app_state) = &mut self.state else {
            return;
        };

        app_state.gui.run(&mut app_state.simulation);

        if app_state.using_tool {
            match app_state.gui.tool_selection {
                ToolSelection::Attract => {
                    app_state.simulation.use_force(
                        app_state.mouse_position,
                        app_state.gui.tool_size,
                        app_state.gui.tool_strength,
                    );
                }
                ToolSelection::Repel => {
                    app_state.simulation.use_force(
                        app_state.mouse_position,
                        app_state.gui.tool_size,
                        -app_state.gui.tool_strength,
                    );
                }
                ToolSelection::None => {}
            }
        }

        app_state.simulation.run();
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        let Some(app_state) = &mut self.state else {
            return;
        };

        let egui_response = app_state.gui.handle_event(&event);
        let egui_consumed = egui_response.consumed;

        match event {
            WindowEvent::CloseRequested => event_loop.exit(),

            WindowEvent::MouseWheel { delta, .. } => {
                if !egui_consumed {
                    let scroll = match delta {
                        MouseScrollDelta::LineDelta(_, y) => y * 0.1,
                        MouseScrollDelta::PixelDelta(pos) => {
                            (pos.y / app_state.window.scale_factor()) as f32 * 0.002
                        }
                    };

                    app_state
                        .simulation
                        .zoom(app_state.mouse_position, scroll.exp());
                }
            }

            WindowEvent::CursorMoved { position, .. } => {
                let old_mouse_position = app_state.mouse_position;
                let new_mouse_position = Vec2::new(position.x as f32, position.y as f32);

                if app_state.panning {
                    app_state
                        .simulation
                        .pan(old_mouse_position, new_mouse_position);
                }

                app_state.mouse_position = new_mouse_position;
            }

            WindowEvent::MouseInput {
                state: element_state,
                button: winit::event::MouseButton::Right,
                ..
            } => match element_state {
                winit::event::ElementState::Pressed => app_state.panning = !egui_consumed,
                winit::event::ElementState::Released => app_state.panning = false,
            },

            WindowEvent::MouseInput {
                state: element_state,
                button: winit::event::MouseButton::Left,
                ..
            } => match element_state {
                winit::event::ElementState::Pressed => app_state.using_tool = !egui_consumed,
                winit::event::ElementState::Released => app_state.using_tool = false,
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
                app_state.simulation.running = !app_state.simulation.running;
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
