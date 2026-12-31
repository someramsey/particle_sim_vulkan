mod app;
mod buffer_manager;
mod camera;
mod compute;
mod device_context;
mod device_destructible;
mod gui;
mod renderer;
mod shader_file;
mod simulation;
mod simulator;
mod timing;
mod vulkan_context;

use winit::{
    application::ApplicationHandler,
    dpi::PhysicalSize,
    event::WindowEvent,
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    window::{Window, WindowId},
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
                .with_inner_size(PhysicalSize::new(WINDOW_WIDTH, WINDOW_HEIGHT));

            let window = event_loop
                .create_window(attrs)
                .expect("Failed to create window");

            let app = App::new(window);

            *self = Self::Running(app);
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        if let Self::Running(app) = self {
            app.window_event(event_loop, event);
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if let Self::Running(app) = self {
            app.update(event_loop);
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

    let event_loop = EventLoop::new().expect("failed to create the window event loop");
    event_loop.set_control_flow(ControlFlow::Poll);
    event_loop
        .run_app(&mut runner)
        .expect("window event loop terminated with an error");
}
