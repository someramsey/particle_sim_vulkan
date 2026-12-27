use ash::{khr, vk};
use glam::Vec2;
use std::{os::raw::c_char, rc::Rc, sync::Arc};
use winit::{
    event::{MouseScrollDelta, WindowEvent},
    event_loop::ActiveEventLoop,
    raw_window_handle::{HasDisplayHandle, HasWindowHandle},
    window::Window,
};

use crate::{
    buffer_manager::BufferManager,
    camera::Camera,
    compute::processor::{Direction, Processor},
    device_context::DeviceContext,
    device_destructible::DeviceDestructible,
    graphics::renderer::Renderer,
    gui::Gui,
    storage::Storage,
};

#[derive(Clone, Copy, PartialEq)]
pub enum ToolSelection {
    None,
    Repel,
    Attract,
}

pub struct AppState {
    pub camera: Camera,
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
            camera: Camera::new(),
        }
    }
}

pub struct App {
    state: AppState,

    renderer: Renderer,
    processor: Processor,
    gui: Gui,

    storage: Storage,
    buffer_manager: BufferManager,
    device_context: DeviceContext,

    ash_instance: ash::Instance,
    _ash_entry: ash::Entry,

    window: Rc<Window>,
}

const VULKAN_API_VERSION: u32 = vk::make_api_version(0, 1, 3, 0);

fn create_instance(entry: &ash::Entry, enabled_extension_names: &[*const c_char]) -> ash::Instance {
    let app_info = vk::ApplicationInfo::default().api_version(VULKAN_API_VERSION);

    let validation_layers = [c"VK_LAYER_KHRONOS_validation".as_ptr()];
    let layers: &[*const c_char] = if cfg!(debug_assertions) {
        &validation_layers
    } else {
        &[]
    };

    let info = vk::InstanceCreateInfo::default()
        .application_info(&app_info)
        .enabled_layer_names(layers)
        .enabled_extension_names(enabled_extension_names);

    unsafe {
        entry
            .create_instance(&info, None)
            .expect("Failed to create Vulkan instance")
    }
}

impl App {
    pub fn new(window: Window) -> Self {
        let window = Rc::new(window);
        let display_handle = window.display_handle().unwrap().as_raw();
        let window_handle = window.window_handle().unwrap().as_raw();

        let gui = Gui::new(window.clone());

        let entry = unsafe { ash::Entry::load().expect("Failed to load vulkan") };
        let instance_extensions = ash_window::enumerate_required_extensions(display_handle)
            .unwrap()
            .to_vec();

        let ash_instance = create_instance(&entry, &instance_extensions);

        let surface_loader = khr::surface::Instance::new(&entry, &ash_instance);
        let surface = unsafe {
            ash_window::create_surface(&entry, &ash_instance, display_handle, window_handle, None)
                .expect("Failed to create surface")
        };

        let device_context =
            unsafe { DeviceContext::create(&ash_instance, &surface_loader, surface) };

        let allocator = unsafe {
            vk_mem::Allocator::new(vk_mem::AllocatorCreateInfo::new(
                &ash_instance,
                &device_context.logical_device,
                device_context.physical_device,
            ))
            .expect("Failed to create allocator")
        };

        let allocator = Arc::new(allocator);

        let mut buffer_manager = BufferManager::new(allocator.clone());

        let storage = Storage::new(&device_context, &mut buffer_manager);

        let renderer = Renderer::new(
            &ash_instance,
            &device_context,
            surface_loader,
            &storage,
            surface,
            allocator,
            window.inner_size().width,
            window.inner_size().height,
        );

        let processor = Processor::new(&device_context, &storage);

        Self {
            state: AppState::new(),
            gui,
            window,
            ash_instance,
            device_context,
            buffer_manager,
            storage,
            renderer,
            processor,
            _ash_entry: entry,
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

                    self.zoom(self.state.mouse_position, factor);
                }
            }

            WindowEvent::CursorMoved { position, .. } => {
                let old_mouse_position = self.state.mouse_position;
                let new_mouse_position = Vec2::new(position.x as f32, position.y as f32);

                if self.state.panning {
                    self.pan(old_mouse_position, new_mouse_position);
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

    fn zoom(&mut self, mouse_position: Vec2, delta: f32) {
        let before = self
            .renderer
            .screen_to_world(mouse_position, &self.state.camera);

        self.state.camera.zoom_by(delta);

        let after = self
            .renderer
            .screen_to_world(mouse_position, &self.state.camera);

        self.state.camera.pan(before - after);
    }

    fn pan(&mut self, old_mouse_position: Vec2, new_mouse_position: Vec2) {
        let before = self
            .renderer
            .screen_to_world(old_mouse_position, &self.state.camera);
        let after = self
            .renderer
            .screen_to_world(new_mouse_position, &self.state.camera);

        self.state.camera.pan(before - after);
    }

    pub fn update(&mut self) {
        self.gui.run(&mut self.state, &mut self.renderer);

        if self.state.running || self.state.do_step {
            if self.state.using_tool {
                self.state.tool_position = self
                    .renderer
                    .screen_to_world(self.state.mouse_position, &self.state.camera);
            }

            self.processor
                .step(&self.device_context, &self.storage, &mut self.state);

            self.state.do_step = false;
        }

        let particles_set = match self.processor.direction {
            Direction::Forward => self.storage.group_a.descriptor_set,
            Direction::Backward => self.storage.group_b.descriptor_set,
        };

        self.renderer.step(
            &self.device_context,
            particles_set,
            self.storage.fixed_set,
            &mut self.state,
        );
    }

    pub fn destroy(mut self) {
        let device = &self.device_context.logical_device;

        unsafe {
            device.device_wait_idle().unwrap();

            self.processor.destroy(device);
            self.renderer.destroy(device);

            self.storage
                .destroy(&self.device_context, &mut self.buffer_manager);
            self.buffer_manager.destroy();
            self.device_context.destroy();

            self.ash_instance.destroy_instance(None);
        }
    }
}
