use glam::Vec2;
use std::rc::Rc;
use winit::{
    event::{ElementState, KeyEvent, MouseScrollDelta, WindowEvent},
    event_loop::ActiveEventLoop,
    keyboard::{KeyCode, PhysicalKey},
    raw_window_handle::{HasDisplayHandle, HasWindowHandle},
    window::Window,
};

use crate::{compute::processor::Direction, gui::Gui, simulation::Simulation};

pub enum ToolSelection {
    None,
    Repel,
    Attract,
}

pub struct AppState {
    pub running: bool,
    pub panning: bool,
    pub using_tool: bool,
    pub do_step: bool,
    pub mouse_position: Vec2,

    pub tool_position: Vec2,
    pub tool_selection: ToolSelection,
    pub tool_strength: f32,
    pub tool_size: f32,

    pub physics_ms: Option<f64>,
    pub render_ms: Option<f64>,
}

impl AppState {
    pub fn new() -> Self {
        Self {
            mouse_position: Vec2::ZERO,
            panning: false,
            using_tool: false,
            running: false,
            tool_selection: ToolSelection::None,
            tool_strength: 10.0,
            tool_size: 20.0,
            physics_ms: None,
            render_ms: None,
            do_step: false,
            tool_position: Vec2::ZERO,
        }
    }
}

pub struct App {
    simulation: Simulation,
    gui: Gui,
    state: AppState,

    window: Rc<Window>,
}

impl App {
    pub fn new(event_loop: &ActiveEventLoop, window: Window) -> Self {
        let simulation = Simulation::new(
            event_loop.display_handle().unwrap().as_raw(),
            window.window_handle().unwrap().as_raw(),
            window.inner_size().width,
            window.inner_size().height,
        );

        let window = Rc::new(window);
        let gui = Gui::new(window.clone());

        Self {
            simulation,
            gui,
            window,
            state: AppState::new(),
        }
    }

    pub fn window_event(&mut self, event_loop: &ActiveEventLoop, event: WindowEvent) {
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

                    self.simulation.zoom(self.state.mouse_position, factor);
                }
            }

            WindowEvent::CursorMoved { position, .. } => {
                let old_mouse_position = self.state.mouse_position;
                let new_mouse_position = Vec2::new(position.x as f32, position.y as f32);

                if self.state.panning {
                    self.simulation.pan(old_mouse_position, new_mouse_position);
                }

                self.state.mouse_position = new_mouse_position;
            }

            WindowEvent::MouseInput {
                state: element_state,
                button: winit::event::MouseButton::Right,
                ..
            } => match element_state {
                winit::event::ElementState::Pressed => self.state.panning = !egui_consumed,
                winit::event::ElementState::Released => self.state.panning = false,
            },

            WindowEvent::MouseInput {
                state: element_state,
                button: winit::event::MouseButton::Left,
                ..
            } => match element_state {
                winit::event::ElementState::Pressed => self.state.using_tool = !egui_consumed,
                winit::event::ElementState::Released => self.state.using_tool = false,
            },

            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        state: ElementState::Pressed,
                        physical_key: PhysicalKey::Code(keycode),
                        ..
                    },
                ..
            } => match keycode {
                KeyCode::Space => self.state.running = !self.state.running,
                KeyCode::KeyB => self.state.do_step = true,
                KeyCode::Digit1 => self.state.tool_selection = ToolSelection::None,
                KeyCode::Digit2 => self.state.tool_selection = ToolSelection::Attract,
                KeyCode::Digit3 => self.state.tool_selection = ToolSelection::Repel,
                _ => {}
            },

            _ => {}
        }
    }

    pub fn update(&mut self) {
        self.gui.run(&mut self.state, &mut self.simulation.renderer);

        if self.state.running || self.state.do_step {
            if self.state.using_tool {
                self.state.tool_position = self
                    .simulation
                    .renderer
                    .camera
                    .screen_to_world(self.state.mouse_position);
            }

            self.simulation.processor.step(
                &self.simulation.device_context,
                &self.simulation.storage,
                &mut self.state,
            );

            self.state.do_step = false;
        }

        let particles_set = match self.simulation.processor.direction {
            Direction::Forward => self.simulation.storage.group_a.descriptor_set,
            Direction::Backward => self.simulation.storage.group_b.descriptor_set,
        };

        self.simulation.renderer.step(
            &self.simulation.device_context,
            particles_set,
            self.simulation.storage.fixed_set,
            &mut self.state,
        );
    }

    pub fn destroy(self) {
        self.simulation.destroy();
    }
}

// let force: Option<Force> = if self.state.using_tool {
//     let radius = self.state.tool_size;

//     let position = self
//         .simulation
//         .renderer
//         .camera
//         .screen_to_world(self.state.mouse_position);

//     if position.x > 0.0
//         || position.y > 0.0
//         || position.x < GRID_WIDTH
//         || position.y < GRID_WIDTH
//     {
//         match self.state.tool_selection {
//             ToolSelection::Attract => Some(Force {
//                 position,
//                 radius,
//                 strength: self.state.tool_strength,
//             }),
//             ToolSelection::Repel => Some(Force {
//                 position,
//                 radius,
//                 strength: -self.state.tool_strength,
//             }),
//             ToolSelection::None => None,
//         }
//     } else {
//         None
//     }
// } else {
//     None
// };
