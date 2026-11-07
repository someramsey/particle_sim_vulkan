use anyhow::Result;
use std::{io::Cursor, mem::offset_of, println, sync::Arc};
use winit::{
    application::ApplicationHandler,
    dpi::PhysicalSize,
    event::WindowEvent,
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    raw_window_handle::{HasDisplayHandle, HasWindowHandle},
    window::{Window, WindowButtons, WindowId},
};

use crate::vulkan_context::VulkanContext;

mod vulkan_context;

struct App {
    first: bool,
    vulkan_context: VulkanContext,
    window: Option<Arc<Window>>,
}

const WINDOW_WIDTH: u32 = 1280;
const WINDOW_HEIGHT: u32 = 720;

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        let attrs = Window::default_attributes()
            .with_title("particles")
            .with_inner_size(PhysicalSize::new(WINDOW_WIDTH, WINDOW_HEIGHT))
            .with_resizable(false)
            .with_enabled_buttons(WindowButtons::CLOSE);

        let window = Box::new(
            event_loop
                .create_window(attrs)
                .expect("Failed to create window"),
        );

        unsafe {
            VulkanContext::create(
                event_loop.display_handle().unwrap().as_raw(),
                window.window_handle().unwrap().as_raw(), 
                WINDOW_WIDTH,
                WINDOW_HEIGHT,
            );
        }

        self.window = Some(Arc::new(*window));
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if self.first {
            return;
        }
        self.first = true;

        let window = self.window.as_ref().unwrap();
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            _ => {}
        }
    }
}

fn main() {
    let event_loop = EventLoop::new().unwrap();
    event_loop.set_control_flow(ControlFlow::Poll);
    event_loop
        .run_app(&mut App {
            first: false,
            vulkan_context: VulkanContext::new(),
            window: None,
        })
        .unwrap();
}
