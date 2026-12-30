use ash::khr;
use glam::{UVec2, Vec2};
use std::{cmp::min, rc::Rc, sync::Arc};
use winit::{
    event::{MouseScrollDelta, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow},
    raw_window_handle::{HasDisplayHandle, HasWindowHandle},
    window::Window,
};

use crate::{
    buffer_manager::BufferManager, camera::Camera, compute::processor::Processor,
    device_context::DeviceContext, device_destructible::DeviceDestructible,
    graphics::renderer::Renderer, gui::Gui, storage::Storage, timing::ticker::Ticker,
    vulkan_context::VulkanContext,
};

const DEFAULT_SIMULATION_FPS: f64 = 480.0;
const DEFAULT_RENDER_FPS: f64 = 120.0;
const GUI_FPS: f64 = 30.0;

#[derive(Clone, Copy, PartialEq)]
pub enum ToolSelection {
    None,
    Repel,
    Attract,
}

#[derive(Clone, Copy)]
pub enum TimeFlow {
    Paused,
    Running,
    Step,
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
    pub camera: Camera,
    pub time_flow: TimeFlow,

    pub panning: bool,
    pub using_tool: bool,

    pub mouse_position: Vec2,
    pub minimized: bool,

    pub tool_position: Vec2,
    pub tool_selection: ToolSelection,
    pub tool_strength: f32,
    pub tool_size: f32,

    pub timing_stats: TimingStats,
}

impl AppState {
    pub fn new() -> Self {
        Self {
            mouse_position: Vec2::ZERO,
            panning: false,
            using_tool: false,
            time_flow: TimeFlow::Paused,
            minimized: false,
            tool_selection: ToolSelection::None,
            tool_strength: 10.0,
            tool_size: 20.0,

            tool_position: Vec2::ZERO,
            camera: Camera::new(),
            timing_stats: TimingStats::new(),
        }
    }
}

#[derive(Copy, Clone)]
pub enum Direction {
    Forward,
    Backward,
}

impl Direction {
    pub fn invert(self) -> Self {
        match self {
            Direction::Forward => Direction::Backward,
            Direction::Backward => Direction::Forward,
        }
    }
}

pub struct App {
    state: AppState,

    renderer: Renderer,
    processor: Processor,
    gui: Gui,

    direction: Direction,

    storage: Storage,
    buffer_manager: BufferManager,
    device_context: DeviceContext,

    vulkan_context: VulkanContext,

    render_ticker: Ticker,
    simulation_ticker: Ticker,
    gui_ticker: Ticker,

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

        let gui = Gui::new(window.clone());

        let instance_extensions = ash_window::enumerate_required_extensions(display_handle)
            .expect("Failed to enumerate required extensions for window surface");

        let vulkan_context = VulkanContext::new(instance_extensions);

        let surface_loader =
            khr::surface::Instance::new(&vulkan_context.entry, &vulkan_context.instance);

        let surface = unsafe {
            ash_window::create_surface(
                &vulkan_context.entry,
                &vulkan_context.instance,
                display_handle,
                window_handle,
                None,
            )
            .expect("Failed to create surface")
        };

        let device_context =
            unsafe { DeviceContext::create(&vulkan_context.instance, &surface_loader, surface) };

        let allocator = unsafe {
            Arc::new(
                vk_mem::Allocator::new(vk_mem::AllocatorCreateInfo::new(
                    &vulkan_context.instance,
                    &device_context.logical_device,
                    device_context.physical_device,
                ))
                .expect("Failed to create allocator"),
            )
        };

        let mut buffer_manager = BufferManager::new(allocator.clone());

        let storage = Storage::new(&device_context, &mut buffer_manager);

        let window_size = window.inner_size();

        let renderer = Renderer::new(
            &vulkan_context.instance,
            &device_context,
            surface_loader,
            surface,
            &storage,
            allocator,
            UVec2::new(window_size.width, window_size.height),
        );

        let processor = Processor::new(&device_context, &storage);

        Self {
            state: AppState::new(),
            gui,
            window,
            device_context,
            buffer_manager,
            storage,
            renderer,
            processor,
            vulkan_context,
            render_ticker: Ticker::new(),
            simulation_ticker: Ticker::new(),
            gui_ticker: Ticker::new(),
            direction: Direction::Forward,
        }
    }

    pub fn window_event(&mut self, event_loop: &ActiveEventLoop, event: WindowEvent) {
        let egui_response = self.gui.handle_event(&event);
        let egui_consumed = egui_response.consumed;

        match event {
            WindowEvent::CloseRequested => event_loop.exit(),

            WindowEvent::Resized(new_size) => {
                let new_window_size = UVec2::new(new_size.width, new_size.height);
                self.renderer.presenter.set_window_size(new_window_size);
                self.state.minimized = new_window_size.x == 0 || new_window_size.y == 0;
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

    fn step_simulation(&mut self) {
        if !self.processor.has_completed_step(&self.device_context) {
            return;
        }

        if self.state.using_tool {
            self.state.tool_position = self
                .renderer
                .screen_to_world(self.state.mouse_position, &self.state.camera);
        }

        let (source_group, target_group) = match self.direction {
            Direction::Forward => (&self.storage.group_a, &self.storage.group_b),
            Direction::Backward => (&self.storage.group_b, &self.storage.group_a),
        };

        self.processor.step(
            &self.device_context,
            &mut self.state,
            &self.storage.migrations,
            &source_group,
            &target_group,
            self.storage.fixed_set,
        );

        self.direction = self.direction.invert();
    }

    fn update_render(&mut self) {
        let particles_set = match self.direction {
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

    pub fn update(&mut self, event_loop: &ActiveEventLoop) {
        if self.gui_ticker.is_due(GUI_FPS) {
            self.gui.run(&mut self.state, &mut self.renderer);
        }

        if self
            .simulation_ticker
            .is_due(self.state.timing_stats.simulation_target_fps)
        {
            match self.state.time_flow {
                TimeFlow::Running => self.step_simulation(),
                TimeFlow::Step => {
                    self.step_simulation();
                    self.state.time_flow = TimeFlow::Paused;
                }
                _ => {}
            }
        }

        if !self.state.minimized
            && self
                .render_ticker
                .is_due(self.state.timing_stats.render_target_fps)
        {
            self.update_render();
        }

        let wake = if self.state.minimized {
            self.simulation_ticker.next_tick()
        } else {
            min(
                self.simulation_ticker.next_tick(),
                self.render_ticker.next_tick(),
            )
        };

        event_loop.set_control_flow(ControlFlow::WaitUntil(wake));
    }

    pub fn destroy(mut self) {
        let device = &self.device_context.logical_device;

        unsafe {
            if let Err(err) = device.device_wait_idle() {
                eprintln!("device_wait_idle failed: {err}");
            }

            self.processor.destroy(device);
            self.renderer.destroy(device);

            self.storage
                .destroy(&self.device_context, &mut self.buffer_manager);
            self.buffer_manager.destroy();
            self.device_context.destroy();

            self.vulkan_context.destroy();
        }
    }
}
