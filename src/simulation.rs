use ash::{khr, vk};
use std::os::raw::c_char;
use winit::raw_window_handle;

use crate::{
    buffer_manager::BufferManager, compute_worker::ComputeWorker, device_context::DeviceContext,
    frame_slot_carousel::FrameSlotCarousel, renderer::Renderer, storage::Storage,
};

pub struct Simulation {
    frame_slot_carousel: FrameSlotCarousel, //todo: move into renderer
    renderer: Renderer,
    compute_worker: ComputeWorker,
    storage: Storage,
    buffer_manager: BufferManager,
    device_context: DeviceContext,
    instance: ash::Instance,
    _entry: ash::Entry,
}

impl Simulation {
    unsafe fn create_instance(
        entry: &ash::Entry,
        enabled_extension_names: &[*const c_char],
    ) -> ash::Instance {
        unsafe {
            let app_info =
                vk::ApplicationInfo::default().api_version(vk::make_api_version(0, 1, 3, 0));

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

            entry
                .create_instance(&info, None)
                .expect("Failed to create Vulkan instance")
        }
    }

    pub unsafe fn create(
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

            let mut buffer_manager = BufferManager::create(&instance, &device_context);

            let storage = Storage::create(&device_context, &mut buffer_manager);

            let renderer = Renderer::create(
                &instance,
                &device_context,
                surface_loader,
                &storage,
                surface,
                window_width,
                window_height,
            );

            let frame_slot_carousel = FrameSlotCarousel::create(&device_context);
            let compute_worker = ComputeWorker::create(&device_context, &storage);

            Simulation {
                instance,
                _entry: entry,
                device_context,
                buffer_manager,
                storage,
                renderer,
                frame_slot_carousel,
                compute_worker,
            }
        }
    }

    pub fn step(&mut self) {
        self.compute_worker
            .step(&self.device_context, &self.storage);

        self.renderer.step(
            &self.device_context,
            &mut self.frame_slot_carousel,
            self.storage
                .descriptor_set_from_direction(self.compute_worker.direction.invert()),
        );
    }

    pub fn destroy(mut self) {
        let device = &self.device_context.logical_device;
        unsafe { device.device_wait_idle().unwrap() };

        self.frame_slot_carousel.destroy(device);
        self.compute_worker.destroy(device);
        self.renderer.destroy(device);
        self.storage
            .destroy(&self.device_context, &mut self.buffer_manager);

        drop(self.buffer_manager);

        self.device_context.destroy();
        unsafe { self.instance.destroy_instance(None) };
    }
}
