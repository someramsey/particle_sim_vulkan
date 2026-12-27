mod buffer_manager;

mod app;
mod camera;
mod compute;
mod device_context;
mod device_destructible;
mod graphics;
mod gui;
mod shader_file;
mod simulation;
mod storage;
mod time_recorder;

use winit::{
    application::ApplicationHandler,
    dpi::PhysicalSize,
    event::WindowEvent,
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    window::{Window, WindowButtons, WindowId},
};

use crate::app::App;

enum Runner {
    Uninitialized,
    Running(App),
}

impl ApplicationHandler for Runner {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if let Self::Uninitialized = self {
            const WINDOW_WIDTH: u32 = 1280;
            const WINDOW_HEIGHT: u32 = 720;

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
