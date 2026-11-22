use anyhow::Result;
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

struct State {
    simulation: Simulation,
    window: Arc<Window>,
}

struct App {
    state: Option<State>,
}

const WINDOW_WIDTH: u32 = 1280;
const WINDOW_HEIGHT: u32 = 720;

impl App {
    pub fn destroy(self) {
        self.state.unwrap().simulation.destroy();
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
