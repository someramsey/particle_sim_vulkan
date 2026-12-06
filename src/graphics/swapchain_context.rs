use ash::{khr, vk};
use glam::Vec2;

use crate::{device_context::DeviceContext, graphics::renderer::COLOR_RANGE};

pub struct SwapchainImageSlot {
    pub image: vk::Image,
    pub image_view: vk::ImageView,
    pub image_index: u32,
    pub render_finished_semaphore: vk::Semaphore,
}

pub struct SwapchainContext {
    pub loader: khr::swapchain::Device,
    pub swapchain: vk::SwapchainKHR,
    pub format: vk::Format,
    pub extent: vk::Extent2D,
    image_slots: Vec<SwapchainImageSlot>,
}

impl SwapchainContext {
    pub fn new(
        instance: &ash::Instance,
        device_context: &DeviceContext,
        surface_loader: &khr::surface::Instance,
        surface: vk::SurfaceKHR,
        window_width: u32,
        window_height: u32,
    ) -> Self {
        unsafe {
            let device = &device_context.logical_device;

            let surface_format = surface_loader
                .get_physical_device_surface_formats(device_context.physical_device, surface)
                .unwrap()[0];

            let capabilities = surface_loader
                .get_physical_device_surface_capabilities(device_context.physical_device, surface)
                .unwrap();

            let wanted_image_count = capabilities.min_image_count + 1;
            let image_count = match capabilities.max_image_count {
                0 => wanted_image_count,
                max => wanted_image_count.min(max),
            };

            let extent = match capabilities.current_extent.width {
                u32::MAX => vk::Extent2D {
                    width: window_width,
                    height: window_height,
                },
                _ => capabilities.current_extent,
            };

            let pre_transform = if capabilities
                .supported_transforms
                .contains(vk::SurfaceTransformFlagsKHR::IDENTITY)
            {
                vk::SurfaceTransformFlagsKHR::IDENTITY
            } else {
                capabilities.current_transform
            };

            let present_mode = surface_loader
                .get_physical_device_surface_present_modes(device_context.physical_device, surface)
                .unwrap()
                .into_iter()
                .find(|&mode| mode == vk::PresentModeKHR::MAILBOX)
                .unwrap_or(vk::PresentModeKHR::FIFO);

            let loader = khr::swapchain::Device::new(instance, device);

            let create_info = vk::SwapchainCreateInfoKHR::default()
                .surface(surface)
                .min_image_count(image_count)
                .image_color_space(surface_format.color_space)
                .image_format(surface_format.format)
                .image_extent(extent)
                .image_usage(vk::ImageUsageFlags::COLOR_ATTACHMENT)
                .image_sharing_mode(vk::SharingMode::EXCLUSIVE)
                .pre_transform(pre_transform)
                .composite_alpha(vk::CompositeAlphaFlagsKHR::OPAQUE)
                .present_mode(present_mode)
                .clipped(true)
                .image_array_layers(1);

            let swapchain = loader.create_swapchain(&create_info, None).unwrap();

            let image_slots = loader
                .get_swapchain_images(swapchain)
                .unwrap()
                .into_iter()
                .enumerate()
                .map(|(index, image)| {
                    let view_info = vk::ImageViewCreateInfo::default()
                        .image(image)
                        .view_type(vk::ImageViewType::TYPE_2D)
                        .format(surface_format.format)
                        .subresource_range(COLOR_RANGE);

                    SwapchainImageSlot {
                        image,
                        image_view: device.create_image_view(&view_info, None).unwrap(),
                        render_finished_semaphore: device
                            .create_semaphore(&vk::SemaphoreCreateInfo::default(), None)
                            .unwrap(),
                        image_index: index as u32,
                    }
                })
                .collect();

            SwapchainContext {
                loader,
                swapchain,
                format: surface_format.format,
                extent,
                image_slots,
            }
        }
    }

    pub fn acquire_image(&self, image_acquired_semaphore: vk::Semaphore) -> &SwapchainImageSlot {
        let (image_index, _suboptimal) = unsafe {
            self.loader
                .acquire_next_image(
                    self.swapchain,
                    u64::MAX,
                    image_acquired_semaphore,
                    vk::Fence::null(),
                )
                .unwrap()
        };

        &self.image_slots[image_index as usize]
    }

    pub fn extent_as_vec2(&self) -> Vec2 {
        Vec2::new(self.extent.width as f32, self.extent.height as f32)
    }

    pub fn aspect_ratio(&self) -> f32 {
        self.extent.width as f32 / self.extent.height as f32
    }

    pub fn destroy(&self, device: &ash::Device) {
        unsafe {
            for slot in &self.image_slots {
                device.destroy_semaphore(slot.render_finished_semaphore, None);
                device.destroy_image_view(slot.image_view, None);
            }
            self.loader.destroy_swapchain(self.swapchain, None);
        }
    }
}
