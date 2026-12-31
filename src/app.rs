use glam::Vec2;
use std::{cmp::min, rc::Rc};
use winit::{
    event::{MouseScrollDelta, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow},
    raw_window_handle::{HasDisplayHandle, HasWindowHandle},
    window::Window,
};

use crate::{gui::Gui, simulator::Simulator, timing::ticker::Ticker};

const DEFAULT_SIMULATION_FPS: f64 = 480.0;
const DEFAULT_RENDER_FPS: f64 = 120.0;
const GUI_FPS: f64 = 30.0;

#[derive(Clone, Copy, PartialEq)]
pub enum ToolSelection {
    None,
    Repel,
    Attract,
}

#[derive(Clone)]
pub struct TimingStats {
    pub render_target_fps: f64,
    pub simulation_target_fps: f64,

    pub compute_interval_ms: Option<f64>,
    pub physics_ms: Option<f64>,

    pub render_interval_ms: Option<f64>,
    pub scene_render_ms: Option<f64>,
    pub gui_render_ms: Option<f64>,
}

impl TimingStats {
    pub fn new() -> Self {
        Self {
            render_target_fps: DEFAULT_RENDER_FPS,
            simulation_target_fps: DEFAULT_SIMULATION_FPS,
            compute_interval_ms: None,
            physics_ms: None,
            render_interval_ms: None,
            scene_render_ms: None,
            gui_render_ms: None,
        }
    }
}

pub struct AppState {
    pub is_in_modal: bool,
    pub panning: bool,
    pub using_tool: bool,

    pub mouse_position: Vec2,
    pub minimized: bool,

    pub tool_selection: ToolSelection,
    pub tool_position: Vec2,
    pub tool_strength: f32,
    pub tool_size: f32,

    pub timing_stats: TimingStats,
}

impl AppState {
    pub fn new() -> Self {
        Self {
            is_in_modal: false,
            mouse_position: Vec2::ZERO,
            panning: false,
            using_tool: false,
            minimized: false,
            tool_selection: ToolSelection::None,
            tool_strength: 10.0,
            tool_size: 20.0,

            tool_position: Vec2::ZERO,
            timing_stats: TimingStats::new(),
        }
    }
}

pub struct App {
    state: AppState,
    simulator: Simulator,
    gui: Gui,

    gui_ticker: Ticker,
    renderer_ticker: Ticker,
    processor_ticker: Ticker,

    window: Rc<Window>,
}

impl App {
    pub fn new(window: Window) -> Self {
        let window = Rc::new(window);
        let display_handle = window
            .display_handle()
            .expect("window must provide a display handle")
            .as_raw();
        let window_handle = window
            .window_handle()
            .expect("window must provide a window handle")
            .as_raw();
        let window_size = window.inner_size();

        let gui = Gui::new(window.clone());

        let simulator = Simulator::new(display_handle, window_handle, window_size);

        Self {
            state: AppState::new(),
            simulator,
            gui,
            gui_ticker: Ticker::new(),
            processor_ticker: Ticker::new(),
            renderer_ticker: Ticker::new(),
            window,
        }
    }

    pub fn window_event(&mut self, event_loop: &ActiveEventLoop, event: WindowEvent) {
        let egui_response = self.gui.handle_event(&event);
        let egui_consumed = egui_response.consumed;

        match event {
            WindowEvent::CloseRequested => event_loop.exit(),

            WindowEvent::Resized(new_size) => {
                self.simulator.renderer.presenter.set_window_size(new_size);
                self.state.minimized = new_size.width == 0 || new_size.height == 0;
            }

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

                    self.simulator.zoom(self.state.mouse_position, factor);
                }
            }

            WindowEvent::CursorMoved { position, .. } => {
                let old_mouse_position = self.state.mouse_position;
                let new_mouse_position = Vec2::new(position.x as f32, position.y as f32);

                if self.state.panning {
                    self.simulator.pan(old_mouse_position, new_mouse_position);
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
            _ => {}
        }
    }

    pub fn update(&mut self, event_loop: &ActiveEventLoop) {
        if self.gui_ticker.is_due(GUI_FPS) {
            self.gui.run(&mut self.state, &mut self.simulator);
        }

        if self
            .processor_ticker
            .is_due(self.state.timing_stats.simulation_target_fps)
        {
            self.simulator.advance(&mut self.state);
        }

        if self
            .renderer_ticker
            .is_due(self.state.timing_stats.render_target_fps)
            && !self.state.minimized
        {
            self.simulator.render(&mut self.state);
        }

        let wake = if self.state.minimized {
            self.processor_ticker.next_tick()
        } else {
            min(
                self.processor_ticker.next_tick(),
                self.renderer_ticker.next_tick(),
            )
        };

        event_loop.set_control_flow(ControlFlow::WaitUntil(wake));
    }

    pub fn destroy(self) {
        self.simulator.destroy();
    }
}
