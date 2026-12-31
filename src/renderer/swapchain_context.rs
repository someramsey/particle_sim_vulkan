use ash::{khr, prelude::VkResult, vk};

use crate::{device_context::DeviceContext, renderer::COLOR_RANGE};

#[derive(Copy, Clone)]
pub struct SwapchainImageHandle {
    pub image: vk::Image,
    pub image_view: vk::ImageView,
    pub image_index: u32,
    pub render_finished_semaphore: vk::Semaphore,
}

pub struct SwapchainContext {
    pub swapchain: vk::SwapchainKHR,
    pub extent: vk::Extent2D,
    image_slots: Vec<SwapchainImageHandle>,
}

impl SwapchainContext {
    pub unsafe fn new(
        device_context: &DeviceContext,
        swapchain_functions: &khr::swapchain::Device,
        surface: vk::SurfaceKHR,
        surface_capabilities: &vk::SurfaceCapabilitiesKHR,
        surface_format: vk::SurfaceFormatKHR,
        present_mode: vk::PresentModeKHR,
        window_size: winit::dpi::PhysicalSize<u32>,
        old_swapchain: Option<vk::SwapchainKHR>,
    ) -> Self {
        let wanted_image_count = surface_capabilities.min_image_count + 1;
        let image_count = match surface_capabilities.max_image_count {
            0 => wanted_image_count,
            max => wanted_image_count.min(max),
        };

        let extent = match surface_capabilities.current_extent.width {
            u32::MAX => vk::Extent2D {
                width: window_size.width,
                height: window_size.height,
            },
            _ => surface_capabilities.current_extent,
        };

        let pre_transform = if surface_capabilities
            .supported_transforms
            .contains(vk::SurfaceTransformFlagsKHR::IDENTITY)
        {
            vk::SurfaceTransformFlagsKHR::IDENTITY
        } else {
            surface_capabilities.current_transform
        };

        let mut create_info = vk::SwapchainCreateInfoKHR::default()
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

        if let Some(old_swapchain) = old_swapchain {
            create_info = create_info.old_swapchain(old_swapchain);
        }

        let swapchain = unsafe {
            swapchain_functions
                .create_swapchain(&create_info, None)
                .expect("failed to create the vulkan swapchain")
        };

        unsafe {
            let image_slots = swapchain_functions
                .get_swapchain_images(swapchain)
                .expect("failed to retrieve swapchain images")
                .into_iter()
                .enumerate()
                .map(|(index, image)| {
                    let view_info = vk::ImageViewCreateInfo::default()
                        .image(image)
                        .view_type(vk::ImageViewType::TYPE_2D)
                        .format(surface_format.format)
                        .subresource_range(COLOR_RANGE);

                    SwapchainImageHandle {
                        image,
                        image_view: device_context
                            .logical_device
                            .create_image_view(&view_info, None)
                            .expect("failed to create swapchain image view"),
                        render_finished_semaphore: device_context
                            .logical_device
                            .create_semaphore(&vk::SemaphoreCreateInfo::default(), None)
                            .expect("failed to create render finished semaphore"),
                        image_index: index as u32,
                    }
                })
                .collect();

            SwapchainContext {
                swapchain,
                image_slots,
                extent,
            }
        }
    }

    pub unsafe fn acquire_image(
        &self,
        swapchain_functions: &khr::swapchain::Device,
        image_acquired_semaphore: vk::Semaphore,
    ) -> VkResult<(SwapchainImageHandle, bool)> {
        let (image_index, suboptimal) = unsafe {
            swapchain_functions.acquire_next_image(
                self.swapchain,
                u64::MAX,
                image_acquired_semaphore,
                vk::Fence::null(),
            )
        }?;

        Ok((self.image_slots[image_index as usize], suboptimal))
    }

    pub unsafe fn destroy(
        &self,
        device: &ash::Device,
        swapchain_functions: &khr::swapchain::Device,
    ) {
        unsafe {
            for slot in &self.image_slots {
                device.destroy_semaphore(slot.render_finished_semaphore, None);
                device.destroy_image_view(slot.image_view, None);
            }

            swapchain_functions.destroy_swapchain(self.swapchain, None);
        }
    }
}
