use ash::{
    khr,
    vk::{self, ImageMemoryBarrier2},
};
use std::{io::Cursor, mem::offset_of, os::raw::c_char, println};
use winit::raw_window_handle::{self, WindowHandle};

pub const MAX_FRAME_COUNT_IN_FLIGHT: u32 = 2;

#[derive(Clone, Debug, Copy)]
struct Vertex {
    pos: [f32; 4],
    color: [f32; 4],
}

struct DeviceContext {
    physical_device: vk::PhysicalDevice,
    logical_device: ash::Device,
    queue_family_index: u32,
    queue: vk::Queue,
}

impl DeviceContext {
    unsafe fn find_supported_queue_family_index_for_physical_device(
        instance: &ash::Instance,
        surface_loader: &khr::surface::Instance,
        surface: vk::SurfaceKHR,
        physical_device: vk::PhysicalDevice,
    ) -> Option<u32> {
        unsafe {
            let families = instance.get_physical_device_queue_family_properties(physical_device);

            for (i, family_properties) in families.iter().enumerate() {
                let has_graphics = family_properties
                    .queue_flags
                    .contains(vk::QueueFlags::GRAPHICS);

                let supports_surface = surface_loader
                    .get_physical_device_surface_support(physical_device, i as u32, surface)
                    .unwrap();

                if has_graphics && supports_surface {
                    return Some(i as u32);
                }
            }

            None
        }
    }

    unsafe fn create_logical_device(
        instance: &ash::Instance,
        queue_family_index: u32,
        queue_priorities: &[f32],
        physical_device: vk::PhysicalDevice,
    ) -> ash::Device {
        unsafe {
            let device_extension_names = [khr::swapchain::NAME.as_ptr()];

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
                .queue_family_index(queue_family_index)
                .queue_priorities(queue_priorities)];

            let device_create_info: vk::DeviceCreateInfo<'_> = vk::DeviceCreateInfo::default()
                .enabled_extension_names(&device_extension_names)
                .queue_create_infos(&queue_infos)
                .push_next(&mut features12)
                .push_next(&mut features13);

            let device = instance
                .create_device(physical_device, &device_create_info, None)
                .unwrap();

            return device;
        }
    }

    unsafe fn create(
        instance: &ash::Instance,
        surface_loader: &khr::surface::Instance,
        surface: vk::SurfaceKHR,
    ) -> DeviceContext {
        unsafe {
            let physical_devices = instance
                .enumerate_physical_devices()
                .expect("Failed to enumerate physical devices");

            //TODO: filter and rank physical devices
            let physical_device = physical_devices[0];

            let physical_device_props = instance.get_physical_device_properties(physical_device);

            // println!(
            //     "device: {}, {:?}",
            //     physical_device_props
            //         .device_name_as_c_str()
            //         .unwrap()
            //         .to_string_lossy(),
            //     physical_device_props.limits.point_size_range
            // );

            let queue_family_index = Self::find_supported_queue_family_index_for_physical_device(
                instance,
                surface_loader,
                surface,
                physical_device,
            )
            .unwrap();

            let queue_priorities = [1.0f32];
            let logical_device = Self::create_logical_device(
                instance,
                queue_family_index,
                &queue_priorities,
                physical_device,
            );

            let queue = logical_device.get_device_queue(queue_family_index, 0);

            return DeviceContext {
                physical_device,
                logical_device,
                queue_family_index,
                queue,
            };
        }
    }
}

struct ImageContext {
    swapchain_loader: khr::swapchain::Device,
    swapchain: vk::SwapchainKHR,
    swapchain_images: Vec<vk::Image>,
    sawpchain_image_views: Vec<vk::ImageView>,
}

impl ImageContext {
    pub fn create(
        instance: &ash::Instance,
        device_context: &DeviceContext,
        surface_loader: &ash::khr::surface::Instance,
        surface: vk::SurfaceKHR,
        window_width: u32,
        window_height: u32,
    ) -> Self {
        unsafe {
            let surface_format = surface_loader
                .get_physical_device_surface_formats(device_context.physical_device, surface)
                .unwrap()[0]; //TODO: prioritize B8G8R8A8_SRGB

            println!("surface format {:?}", surface_format);

            let surface_capabilities = surface_loader
                .get_physical_device_surface_capabilities(device_context.physical_device, surface)
                .unwrap();

            let min_image_count = surface_capabilities.min_image_count + 1;
            let desired_image_count = match surface_capabilities.max_image_count {
                0 => min_image_count,
                max => min_image_count.min(max),
            };

            let surface_resolution = match surface_capabilities.current_extent.width {
                u32::MAX => vk::Extent2D {
                    width: window_width,
                    height: window_height,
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

            let present_modes = surface_loader
                .get_physical_device_surface_present_modes(device_context.physical_device, surface)
                .unwrap();

            let present_mode = present_modes
                .iter()
                .cloned()
                .find(|&mode| mode == vk::PresentModeKHR::MAILBOX)
                .unwrap_or(vk::PresentModeKHR::FIFO);

            let swapchain_loader =
                khr::swapchain::Device::new(&instance, &device_context.logical_device);

            let swapchain_create_info = vk::SwapchainCreateInfoKHR::default()
                .surface(surface)
                .min_image_count(desired_image_count)
                .image_color_space(surface_format.color_space)
                .image_format(surface_format.format)
                .image_extent(surface_resolution)
                .image_usage(vk::ImageUsageFlags::COLOR_ATTACHMENT)
                .image_sharing_mode(vk::SharingMode::EXCLUSIVE)
                .pre_transform(pre_transform)
                .composite_alpha(vk::CompositeAlphaFlagsKHR::OPAQUE)
                .present_mode(present_mode)
                .clipped(true)
                .image_array_layers(1);

            let swapchain = swapchain_loader
                .create_swapchain(&swapchain_create_info, None)
                .unwrap();

            let swapchain_images = swapchain_loader.get_swapchain_images(swapchain).unwrap();
            let sawpchain_image_views: Vec<vk::ImageView> = swapchain_images
                .iter()
                .map(|&image| {
                    let create_view_info = vk::ImageViewCreateInfo::default()
                        .view_type(vk::ImageViewType::TYPE_2D)
                        .format(surface_format.format)
                        .components(vk::ComponentMapping {
                            r: vk::ComponentSwizzle::R,
                            g: vk::ComponentSwizzle::G,
                            b: vk::ComponentSwizzle::B,
                            a: vk::ComponentSwizzle::A,
                        })
                        .subresource_range(vk::ImageSubresourceRange {
                            aspect_mask: vk::ImageAspectFlags::COLOR,
                            base_mip_level: 0,
                            level_count: 1,
                            base_array_layer: 0,
                            layer_count: 1,
                        })
                        .image(image);

                    device_context
                        .logical_device
                        .create_image_view(&create_view_info, None)
                        .unwrap()
                })
                .collect();

            return ImageContext {
                swapchain_loader,
                swapchain,
                swapchain_images,
                sawpchain_image_views,
            };
        }
    }
}

struct FrameContext {
    command_pool: vk::CommandPool,
    command_buffers: Vec<vk::CommandBuffer>,
    fences: Vec<vk::Fence>,
    image_available_semaphores: Vec<vk::Semaphore>,
    render_finished_semaphores: Vec<vk::Semaphore>,
}

impl FrameContext {
    pub fn create(
        instance: &ash::Instance,
        device_context: &DeviceContext,
        image_context: &ImageContext,
    ) -> Self {
        unsafe {
            let pool_create_info = vk::CommandPoolCreateInfo::default()
                .flags(vk::CommandPoolCreateFlags::RESET_COMMAND_BUFFER)
                .queue_family_index(device_context.queue_family_index);

            let command_pool: vk::CommandPool = device_context
                .logical_device
                .create_command_pool(&pool_create_info, None)
                .unwrap();

            let command_buffer_allocate_info = vk::CommandBufferAllocateInfo::default()
                .level(vk::CommandBufferLevel::PRIMARY)
                .command_buffer_count(MAX_FRAME_COUNT_IN_FLIGHT)
                .command_pool(command_pool);

            let command_buffers = device_context
                .logical_device
                .allocate_command_buffers(&command_buffer_allocate_info)
                .unwrap();

            let fence_create_info =
                vk::FenceCreateInfo::default().flags(vk::FenceCreateFlags::SIGNALED);

            let fences: Vec<vk::Fence> = (0..MAX_FRAME_COUNT_IN_FLIGHT)
                .map(|_| {
                    device_context
                        .logical_device
                        .create_fence(&fence_create_info, None)
                        .unwrap()
                })
                .collect();

            let semaphore_create_info = vk::SemaphoreCreateInfo::default();

            let image_available_semaphores: Vec<vk::Semaphore> = (0..MAX_FRAME_COUNT_IN_FLIGHT)
                .map(|_| {
                    device_context
                        .logical_device
                        .create_semaphore(&semaphore_create_info, None)
                        .unwrap()
                })
                .collect();

            let render_finished_semaphores: Vec<vk::Semaphore> =
                (0..image_context.sawpchain_image_views.len())
                    .map(|_| {
                        device_context
                            .logical_device
                            .create_semaphore(&semaphore_create_info, None)
                            .unwrap()
                    })
                    .collect();

            return FrameContext {
                command_pool,
                command_buffers,
                fences,
                image_available_semaphores,
                render_finished_semaphores,
            };
        }
    }
}

pub struct VulkanContext {
    instance: ash::Instance,
    device_context: DeviceContext,
    image_context: ImageContext,
    frame_context: FrameContext,
}

impl VulkanContext {
    unsafe fn create_instance(
        entry: &ash::Entry,
        enabled_extension_names: &[*const c_char],
    ) -> ash::Instance {
        unsafe {
            let layers = [c"VK_LAYER_KHRONOS_validation".as_ptr()];

            let app_info =
                vk::ApplicationInfo::default().api_version(vk::make_api_version(0, 1, 3, 0));

            let instance_creation_info = vk::InstanceCreateInfo::default()
                .application_info(&app_info)
                .enabled_layer_names(&layers)
                .enabled_extension_names(&enabled_extension_names);

            let instance = entry
                .create_instance(&instance_creation_info, None)
                .expect("Failed to create Vulkan instance");

            return instance;
        }
    }

    pub unsafe fn create(
        display_handle: raw_window_handle::RawDisplayHandle,
        window_handle: raw_window_handle::RawWindowHandle,
        window_width: u32,
        window_height: u32,
    ) -> Self {
        unsafe {
            let entry = ash::Entry::load().expect("Failed to load");
            let instance_extension_names =
                ash_window::enumerate_required_extensions(display_handle)
                    .unwrap()
                    .to_vec();

            let instance = Self::create_instance(&entry, &instance_extension_names);

            let surface_loader = ash::khr::surface::Instance::new(&entry, &instance);

            let surface =
                ash_window::create_surface(&entry, &instance, display_handle, window_handle, None)
                    .expect("Failed to create surface");

            let device_context = DeviceContext::create(&instance, &surface_loader, surface);

            let image_context = ImageContext::create(
                &instance,
                &device_context,
                &surface_loader,
                surface,
                window_width,
                window_height,
            );

            let frame_context = FrameContext::create(&instance, &device_context, &image_context);

            device_context
                .logical_device
                .wait_for_fences(&[frame_context.fences[0]], true, u64::MAX)
                .unwrap();

            device_context
                .logical_device
                .reset_fences(&[frame_context.fences[0]])
                .unwrap();

            let (image_index, _suboptimal) = image_context
                .swapchain_loader
                .acquire_next_image(
                    image_context.swapchain,
                    u64::MAX,
                    frame_context.image_available_semaphores[0],
                    vk::Fence::null(),
                )
                .unwrap();

            device_context
                .logical_device
                .reset_command_buffer(
                    frame_context.command_buffers[0],
                    vk::CommandBufferResetFlags::RELEASE_RESOURCES,
                )
                .unwrap();

            let command_buffer_begin_info = vk::CommandBufferBeginInfo::default()
                .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT);

            device_context
                .logical_device
                .begin_command_buffer(frame_context.command_buffers[0], &command_buffer_begin_info)
                .unwrap();

            let command_buffer = frame_context.command_buffers[0];

            let image = image_context.swapchain_images[image_index as usize];
            let view = image_context.sawpchain_image_views[image_index as usize];
            let extent = vk::Extent2D {
                width: window_width,
                height: window_height,
            };
            let subresource_range = vk::ImageSubresourceRange {
                aspect_mask: vk::ImageAspectFlags::COLOR,
                base_mip_level: 0,
                level_count: 1,
                base_array_layer: 0,
                layer_count: 1,
            };

            let to_color = vk::ImageMemoryBarrier2::default()
                .src_stage_mask(vk::PipelineStageFlags2::TOP_OF_PIPE)
                .src_access_mask(vk::AccessFlags2::NONE)
                .dst_stage_mask(vk::PipelineStageFlags2::COLOR_ATTACHMENT_OUTPUT)
                .dst_access_mask(vk::AccessFlags2::COLOR_ATTACHMENT_WRITE)
                .old_layout(vk::ImageLayout::UNDEFINED)
                .new_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)
                .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                .image(image)
                .subresource_range(subresource_range);

            let barriers_in = [to_color];

            let dependency_in = vk::DependencyInfo::default().image_memory_barriers(&barriers_in);

            device_context
                .logical_device
                .cmd_pipeline_barrier2(command_buffer, &dependency_in);

            let color_attachments = [vk::RenderingAttachmentInfo::default()
                .image_view(view)
                .image_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)
                .load_op(vk::AttachmentLoadOp::CLEAR)
                .store_op(vk::AttachmentStoreOp::STORE)
                .clear_value(vk::ClearValue {
                    color: vk::ClearColorValue {
                        float32: [1.0, 0.0, 0.0, 1.0],
                    },
                })];
            let rendering_info = vk::RenderingInfo::default()
                .render_area(vk::Rect2D {
                    offset: vk::Offset2D { x: 0, y: 0 },
                    extent,
                })
                .layer_count(1)
                .color_attachments(&color_attachments);

            device_context
                .logical_device
                .cmd_begin_rendering(command_buffer, &rendering_info);
            device_context
                .logical_device
                .cmd_end_rendering(command_buffer);

            let to_present = vk::ImageMemoryBarrier2::default()
                .src_stage_mask(vk::PipelineStageFlags2::COLOR_ATTACHMENT_OUTPUT)
                .src_access_mask(vk::AccessFlags2::COLOR_ATTACHMENT_WRITE)
                .dst_stage_mask(vk::PipelineStageFlags2::BOTTOM_OF_PIPE)
                .dst_access_mask(vk::AccessFlags2::NONE)
                .old_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)
                .new_layout(vk::ImageLayout::PRESENT_SRC_KHR)
                .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                .image(image)
                .subresource_range(subresource_range);

            let barriers_out = [to_present];
            let dependency_out = vk::DependencyInfo::default().image_memory_barriers(&barriers_out);

            device_context
                .logical_device
                .cmd_pipeline_barrier2(command_buffer, &dependency_out);

            device_context
                .logical_device
                .end_command_buffer(command_buffer)
                .unwrap();

            let semaphores = [frame_context.image_available_semaphores[0]];
            let stage_flags = [vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT];
            let signal_semaphores =
                [frame_context.render_finished_semaphores[image_index as usize]];

            let command_buffers = [command_buffer];
            let submit = vk::SubmitInfo::default()
                .wait_semaphores(&semaphores)
                .wait_dst_stage_mask(&stage_flags)
                .command_buffers(&command_buffers)
                .signal_semaphores(&signal_semaphores);
            device_context
                .logical_device
                .queue_submit(device_context.queue, &[submit], frame_context.fences[0])
                .unwrap();

            let swapchains = [image_context.swapchain];
            let image_indices = [image_index];
            let present_info = vk::PresentInfoKHR::default()
                .wait_semaphores(&signal_semaphores)
                .swapchains(&swapchains)
                .image_indices(&image_indices);
            image_context
                .swapchain_loader
                .queue_present(device_context.queue, &present_info)
                .unwrap();

            device_context.logical_device.device_wait_idle().unwrap();

            VulkanContext {
                instance,
                device_context,
                image_context,
                frame_context,
            }
        }
    }
}
