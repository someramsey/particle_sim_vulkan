use ash::{khr, vk};
use glam::Vec2;
use std::{os::raw::c_char, sync::Arc};
use winit::raw_window_handle;

use crate::{
    buffer_manager::BufferManager,
    compute::{
        force_tool::Force,
        processor::{Direction, Processor},
    },
    device_context::DeviceContext,
    device_destructible::DeviceDestructible,
    graphics::renderer::Renderer,
    storage::{GRID_WIDTH, Storage},
};

pub struct Simulation {
    pub running: bool,
    pub force: Option<Force>,

    pub renderer: Renderer,
    pub processor: Processor,
    storage: Storage,
    buffer_manager: BufferManager,
    device_context: DeviceContext,
    instance: ash::Instance,
    _entry: ash::Entry,
}

impl Simulation {
    pub fn new(
        display_handle: raw_window_handle::RawDisplayHandle,
        window_handle: raw_window_handle::RawWindowHandle,
        window_width: u32,
        window_height: u32,
    ) -> Self {
        unsafe {
            let entry = ash::Entry::load().expect("Failed to load vulkan");
            let instance_extensions = ash_window::enumerate_required_extensions(display_handle)
                .unwrap()
                .to_vec();

            let instance = Self::create_instance(&entry, &instance_extensions);

            let surface_loader = khr::surface::Instance::new(&entry, &instance);
            let surface =
                ash_window::create_surface(&entry, &instance, display_handle, window_handle, None)
                    .expect("Failed to create surface");

            let device_context = DeviceContext::create(&instance, &surface_loader, surface);

            let allocator = Arc::new(
                vk_mem::Allocator::new(vk_mem::AllocatorCreateInfo::new(
                    &instance,
                    &device_context.logical_device,
                    device_context.physical_device,
                ))
                .expect("Failed to create allocator"),
            );

            let mut buffer_manager = BufferManager::new(allocator.clone());

            let storage = Storage::new(&device_context, &mut buffer_manager);

            let renderer = Renderer::new(
                &instance,
                &device_context,
                surface_loader,
                &storage,
                surface,
                allocator,
                window_width,
                window_height,
            );

            let processor = Processor::new(&device_context, &storage);

            Simulation {
                instance,
                device_context,
                buffer_manager,
                storage,
                renderer,
                processor,
                _entry: entry,
                running: false,
                force: None,
            }
        }
    }

    fn create_instance(
        entry: &ash::Entry,
        enabled_extension_names: &[*const c_char],
    ) -> ash::Instance {
        let app_info = vk::ApplicationInfo::default().api_version(vk::make_api_version(0, 1, 3, 0));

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

    pub fn run(&mut self) {
        if self.running {
            self.step();
        }

        let particles_set = match self.processor.direction {
            Direction::Forward => self.storage.group_a.descriptor_set,
            Direction::Backward => self.storage.group_b.descriptor_set,
        };

        self.renderer
            .step(&self.device_context, particles_set, self.storage.fixed_set);
    }

    pub fn step(&mut self) {
        self.processor
            .step(&self.device_context, &self.storage, self.force.take());
    }

    pub fn zoom(&mut self, mouse_position: Vec2, delta: f32) {
        let before = self.renderer.camera.screen_to_world(mouse_position);

        self.renderer.camera.zoom_by(delta);

        let after = self.renderer.camera.screen_to_world(mouse_position);

        self.renderer.camera.pan(before - after);
    }

    pub fn pan(&mut self, old_mouse_position: Vec2, new_mouse_position: Vec2) {
        let before = self.renderer.camera.screen_to_world(old_mouse_position);
        let after = self.renderer.camera.screen_to_world(new_mouse_position);

        self.renderer.camera.pan(before - after);
    }

    pub fn use_force(&mut self, mouse_position: Vec2, radius: f32, strength: f32) {
        let position = self.renderer.camera.screen_to_world(mouse_position);

        if position.x < 0.0
            || position.y < 0.0
            || position.x > GRID_WIDTH
            || position.y > GRID_WIDTH
        {
            return;
        }

        self.force.replace(Force {
            position,
            radius,
            strength,
        });
    }

    pub fn destroy(mut self) {
        unsafe {
            let device = &self.device_context.logical_device;

            device.device_wait_idle().unwrap();

            self.processor.destroy(device);
            self.renderer.destroy(device);
            self.storage
                .destroy(&self.device_context, &mut self.buffer_manager);

            self.buffer_manager.destroy();
            self.device_context.destroy();
            self.instance.destroy_instance(None)
        };
    }
}
