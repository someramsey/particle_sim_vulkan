use anyhow::Result;
use ash::{
    Entry, LoadingError,
    khr::swapchain,
    vk::{self, DeviceCreateInfo},
};
use std::{println, sync::Arc};
use winit::{
    application::ApplicationHandler,
    dpi::PhysicalSize,
    event::WindowEvent,
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    window::{Window, WindowButtons, WindowId},
};

struct App {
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

        self.window = Some(Arc::new(*window));
    }

    fn about_to_wait(&mut self, _: &ActiveEventLoop) {
        // println!("wait");
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        // println!("event");
    }
}

fn main() {
    // let event_loop = EventLoop::new().unwrap();
    // event_loop.set_control_flow(ControlFlow::Poll);
    // event_loop.run_app(&mut App { window: None }).unwrap();

    unsafe {
        let entry = Entry::load().expect("Failed to load");

        let app_info = vk::ApplicationInfo {
            api_version: vk::make_api_version(0, 1, 3, 0),
            ..Default::default()
        };

        let instance_creation_info = vk::InstanceCreateInfo {
            p_application_info: &app_info,
            ..Default::default()
        };

        let instance = entry
            .create_instance(&instance_creation_info, None)
            .expect("Failed to create Vulkan instance");

        let devices = instance
            .enumerate_physical_devices()
            .expect("Failed to enumerate physical devices");

        let physical_device = devices[0];

        let device_props = instance.get_physical_device_properties(physical_device);
        println!(
            "device: {}",
            device_props
                .device_name_as_c_str()
                .unwrap()
                .to_string_lossy()
        );

        // let queue_family_properties =
        //     instance.get_physical_device_queue_family_properties(physical_device);

        // for (i, family) in queue_family_properties.iter().enumerate() {
        //     println!("family: {}, queue count: {}, flags: {:?}", i, family.queue_count, family.queue_flags);
        // }

        let extension_names = [swapchain::NAME.as_ptr()];

        let mut features12 = vk::PhysicalDeviceVulkan12Features::default()
            .descriptor_indexing(true)
            .shader_sampled_image_array_non_uniform_indexing(true)
            .descriptor_binding_variable_descriptor_count(true)
            .runtime_descriptor_array(true)
            .buffer_device_address(true);

        let mut features13 = vk::PhysicalDeviceVulkan13Features::default()
            .synchronization2(true)
            .dynamic_rendering(true);

        let queue_infos = [vk::DeviceQueueCreateInfo::default()
            .queue_family_index(0)
            .queue_priorities(&[1.0])];

        let device_create_info: DeviceCreateInfo<'_> = vk::DeviceCreateInfo::default()
            .enabled_extension_names(&extension_names)
            .queue_create_infos(&queue_infos)
            .push_next(&mut features12)
            .push_next(&mut features13);

        let device = instance
            .create_device(physical_device, &device_create_info, None)
            .unwrap();

        println!("dwadawdad");

        // let available = entry.enumerate_instance_layer_properties().unwrap();

        // available.iter().for_each(|layer| {
        //     println!("{}", layer.layer_name_as_c_str().unwrap().to_string_lossy());
        // });
    }
}
