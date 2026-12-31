use ash::{khr, vk};

use glam::Vec2;

use crate::{
    device_context::DeviceContext,
    device_destructible::DeviceDestructible,
    renderer::swapchain_context::{SwapchainContext, SwapchainImageHandle},
};

pub struct Presenter {
    pub surface_format: vk::SurfaceFormatKHR,
    present_mode: vk::PresentModeKHR,

    pub screen_size: Vec2,
    window_size: winit::dpi::PhysicalSize<u32>,

    pub swapchain_context: SwapchainContext,
    surface: vk::SurfaceKHR,

    swapchain_functions: khr::swapchain::Device,
    surface_functions: khr::surface::Instance,

    needs_recreate: bool,
}

impl Presenter {
    pub fn new(
        instance: &ash::Instance,
        device_context: &DeviceContext,
        surface_functions: khr::surface::Instance,
        surface: vk::SurfaceKHR,
        window_size: winit::dpi::PhysicalSize<u32>,
    ) -> Self {
        let swapchain_functions =
            khr::swapchain::Device::new(instance, &device_context.logical_device);

        let formats = unsafe {
            surface_functions
                .get_physical_device_surface_formats(device_context.physical_device, surface)
                .expect("Failed to get surface formats")
        };

        let surface_format = [vk::Format::B8G8R8A8_UNORM, vk::Format::R8G8B8A8_UNORM]
            .into_iter()
            .find_map(|wanted| {
                formats.iter().copied().find(|current| {
                    current.color_space == vk::ColorSpaceKHR::SRGB_NONLINEAR
                        && current.format == wanted
                })
            })
            .expect("No supported UNORM surface format");

        let surface_capabilities = unsafe {
            surface_functions
                .get_physical_device_surface_capabilities(device_context.physical_device, surface)
                .expect("Failed to get surface capabilities")
        };

        let present_mode = unsafe {
            surface_functions
                .get_physical_device_surface_present_modes(device_context.physical_device, surface)
                .expect("Failed to get surface present modes")
        }
        .into_iter()
        .find(|&mode| mode == vk::PresentModeKHR::MAILBOX)
        .unwrap_or(vk::PresentModeKHR::FIFO);

        let swapchain_context = unsafe {
            SwapchainContext::new(
                device_context,
                &swapchain_functions,
                surface,
                &surface_capabilities,
                surface_format,
                present_mode,
                window_size,
                None,
            )
        };

        let screen_size = Vec2::new(
            swapchain_context.extent.width as f32,
            swapchain_context.extent.height as f32,
        );

        Presenter {
            surface_format,
            present_mode,
            swapchain_context,
            surface,
            surface_functions,
            swapchain_functions,
            window_size,
            screen_size,
            needs_recreate: false,
        }
    }

    pub unsafe fn acquire_image(
        &mut self,
        device_context: &DeviceContext,
        image_acquired_semaphore: vk::Semaphore,
    ) -> Option<SwapchainImageHandle> {
        if self.needs_recreate {
            self.recreate_swapchain(device_context);

            if self.needs_recreate {
                return None;
            }
        }

        unsafe {
            match self
                .swapchain_context
                .acquire_image(&self.swapchain_functions, image_acquired_semaphore)
            {
                Ok((slot, suboptimal)) => {
                    self.needs_recreate |= suboptimal;
                    Some(slot)
                }
                Err(vk::Result::ERROR_OUT_OF_DATE_KHR) => {
                    self.needs_recreate = true;
                    None
                }
                Err(error) => panic!("Failed to acquire image: {error}"),
            }
        }
    }

    pub unsafe fn present(&mut self, queue: vk::Queue, present_info: &vk::PresentInfoKHR) {
        match unsafe { self.swapchain_functions.queue_present(queue, present_info) } {
            Ok(false) => {}
            Ok(true) | Err(vk::Result::ERROR_OUT_OF_DATE_KHR) => self.needs_recreate = true,
            Err(error) => panic!("Failed to present: {error}"),
        }
    }

    pub fn set_window_size(&mut self, new_window_size: winit::dpi::PhysicalSize<u32>) {
        if new_window_size != self.window_size {
            self.window_size = new_window_size;
            self.needs_recreate = true;
        }
    }

    pub fn aspect_ratio(&self) -> f32 {
        self.screen_size.x / self.screen_size.y
    }

    fn recreate_swapchain(&mut self, device_context: &DeviceContext) {
        let surface_capabilities = unsafe {
            self.surface_functions
                .get_physical_device_surface_capabilities(
                    device_context.physical_device,
                    self.surface,
                )
                .expect("failed to query surface capabilities")
        };

        let current_extent = surface_capabilities.current_extent;

        if self.window_size.width == 0
            || self.window_size.height == 0
            || current_extent.width == 0
            || current_extent.height == 0
        {
            return;
        }

        unsafe {
            device_context
                .logical_device
                .device_wait_idle()
                .expect("failed to idle the vulkan device before recreating the swapchain");
        }

        let new_swapchain = unsafe {
            SwapchainContext::new(
                device_context,
                &self.swapchain_functions,
                self.surface,
                &surface_capabilities,
                self.surface_format,
                self.present_mode,
                self.window_size,
                Some(self.swapchain_context.swapchain),
            )
        };

        let new_screen_size = Vec2::new(
            new_swapchain.extent.width as f32,
            new_swapchain.extent.height as f32,
        );

        let old_swapchain = std::mem::replace(&mut self.swapchain_context, new_swapchain);

        unsafe {
            old_swapchain.destroy(&device_context.logical_device, &self.swapchain_functions);
        }

        self.screen_size = new_screen_size;
        self.needs_recreate = false;
    }
}

impl DeviceDestructible for Presenter {
    unsafe fn destroy(self, device: &ash::Device) {
        unsafe {
            self.swapchain_context
                .destroy(device, &self.swapchain_functions);
            self.surface_functions.destroy_surface(self.surface, None);
        }
    }
}
