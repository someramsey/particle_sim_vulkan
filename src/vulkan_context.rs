use ash::{
    khr,
    vk::{
        self, DescriptorSetLayout, Extent2D, ImageMemoryBarrier2, PipelineCreateFlags,
        PipelineLayoutCreateInfo,
    },
};
use std::{ffi::CString, io::Cursor, mem::offset_of, os::raw::c_char, println, sync::Arc};
use winit::raw_window_handle::{self};

#[repr(C)]
#[derive(Copy, Clone)]
struct ShaderParams {
    time: f32,
    aspect: f32,
    _pad: [f32; 2],
}

pub const FRAME_COUNT_IN_FLIGHT: u32 = 2;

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
                .dynamic_rendering(true)
                .shader_demote_to_helper_invocation(true);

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

struct SwapchainImageSlot {
    image: vk::Image,
    image_view: vk::ImageView,
    render_finished_semaphore: vk::Semaphore,
}

struct SwapchainContext {
    swapchain_loader: khr::swapchain::Device,
    swapchain: vk::SwapchainKHR,
    image_slots: Vec<SwapchainImageSlot>,
}

impl SwapchainContext {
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

            // println!("surface format {:?}", surface_format);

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

            let images = swapchain_loader.get_swapchain_images(swapchain).unwrap();
            let image_slots = images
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

                    let image_view = device_context
                        .logical_device
                        .create_image_view(&create_view_info, None)
                        .unwrap();
                    let semaphore_create_info = vk::SemaphoreCreateInfo::default();

                    let render_finished_semaphore = device_context
                        .logical_device
                        .create_semaphore(&semaphore_create_info, None)
                        .unwrap();

                    return SwapchainImageSlot {
                        image,
                        image_view,
                        render_finished_semaphore,
                    };
                })
                .collect();

            return SwapchainContext {
                swapchain_loader,
                swapchain,
                image_slots,
            };
        }
    }
}

struct FrameSlot {
    command_buffer: vk::CommandBuffer,
    in_flight_fence: vk::Fence,
    image_acquired_semaphore: vk::Semaphore, //for waiting on the swapchain image acquire
}

struct FrameSlotManager {
    frame_slots: Vec<FrameSlot>,
    current_frame_slot_index: usize,
}

impl FrameSlotManager {
    pub fn create(device_context: &DeviceContext) -> Self {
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
                .command_buffer_count(FRAME_COUNT_IN_FLIGHT)
                .command_pool(command_pool);

            let command_buffers = device_context
                .logical_device
                .allocate_command_buffers(&command_buffer_allocate_info)
                .unwrap();

            let frame_slots = command_buffers
                .into_iter()
                .map(|command_buffer| {
                    let fence_create_info =
                        vk::FenceCreateInfo::default().flags(vk::FenceCreateFlags::SIGNALED);

                    let in_flight_fence = device_context
                        .logical_device
                        .create_fence(&fence_create_info, None)
                        .unwrap();

                    let semaphore_create_info = vk::SemaphoreCreateInfo::default();

                    let image_acquired_semaphore = device_context
                        .logical_device
                        .create_semaphore(&semaphore_create_info, None)
                        .unwrap();

                    FrameSlot {
                        command_buffer,
                        image_acquired_semaphore,
                        in_flight_fence,
                    }
                })
                .collect();

            return FrameSlotManager {
                frame_slots,
                current_frame_slot_index: 0,
            };
        }
    }

    pub fn next_frame_slot(&mut self) -> &FrameSlot {
        let frame_slot = &self.frame_slots[self.current_frame_slot_index];
        self.current_frame_slot_index =
            (self.current_frame_slot_index + 1) % self.frame_slots.len();
        return frame_slot;
    }
}

struct PipelineContext {
    pipeline_layout: vk::PipelineLayout,
    pipeline: vk::Pipeline,
}

impl PipelineContext {
    pub fn create(
        device_context: &DeviceContext,
        window_width: u32,
        window_height: u32,
    ) -> PipelineContext {
        unsafe {
            const VERT_SPV: &[u8] = include_bytes!("../built_shaders/vert.spv");
            const FRAG_SPV: &[u8] = include_bytes!("../built_shaders/frag.spv");

            let vert_code = ash::util::read_spv(&mut Cursor::new(VERT_SPV)).unwrap();
            let vert_shader_info = vk::ShaderModuleCreateInfo::default().code(&vert_code);

            let frag_code = ash::util::read_spv(&mut Cursor::new(FRAG_SPV)).unwrap();
            let frag_shader_info = vk::ShaderModuleCreateInfo::default().code(&frag_code);

            let vert_shader_module = device_context
                .logical_device
                .create_shader_module(&vert_shader_info, None)
                .unwrap();

            let frag_shader_module = device_context
                .logical_device
                .create_shader_module(&frag_shader_info, None)
                .unwrap();

            let push_constant_ranges = [vk::PushConstantRange::default()
                .stage_flags(vk::ShaderStageFlags::VERTEX)
                .offset(0)
                .size(std::mem::size_of::<ShaderParams>() as u32)];

            let pipeline_layout_create_info: PipelineLayoutCreateInfo<'_> =
                PipelineLayoutCreateInfo::default()
                    .set_layouts(&[])
                    .push_constant_ranges(&push_constant_ranges);

            let pipeline_layout = device_context
                .logical_device
                .create_pipeline_layout(&pipeline_layout_create_info, None)
                .unwrap();

            let rasterization = vk::PipelineRasterizationStateCreateInfo::default()
                .polygon_mode(vk::PolygonMode::FILL)
                .cull_mode(vk::CullModeFlags::NONE)
                .front_face(vk::FrontFace::CLOCKWISE)
                .line_width(1.0);

            let multisample = vk::PipelineMultisampleStateCreateInfo::default()
                .rasterization_samples(vk::SampleCountFlags::TYPE_1);

            let pipeline_stage_create_infos = [
                vk::PipelineShaderStageCreateInfo::default()
                    .stage(vk::ShaderStageFlags::VERTEX)
                    .module(vert_shader_module)
                    .name(c"vertexMain"),
                vk::PipelineShaderStageCreateInfo::default()
                    .stage(vk::ShaderStageFlags::FRAGMENT)
                    .module(frag_shader_module)
                    .name(c"fragmentMain"),
            ];

            let viewports = [vk::Viewport::default()
                .width(window_width as f32)
                .height(window_height as f32)
                .max_depth(1.0)];

            let scissors = [vk::Rect2D {
                offset: vk::Offset2D { x: 0, y: 0 },
                extent: vk::Extent2D {
                    width: window_width,
                    height: window_height,
                },
            }];

            let viewport_state = vk::PipelineViewportStateCreateInfo::default()
                .viewports(&viewports)
                .scissors(&scissors);

            let vertex_input_state = vk::PipelineVertexInputStateCreateInfo::default();
            let input_assembly_state = vk::PipelineInputAssemblyStateCreateInfo::default()
                .topology(vk::PrimitiveTopology::TRIANGLE_STRIP);

            let color_formats = [vk::Format::B8G8R8A8_UNORM];
            let mut rendering_info =
                vk::PipelineRenderingCreateInfo::default().color_attachment_formats(&color_formats);

            let blend_attachments = [vk::PipelineColorBlendAttachmentState::default()
                .blend_enable(false)
                .color_write_mask(vk::ColorComponentFlags::RGBA)];

            let color_blend =
                vk::PipelineColorBlendStateCreateInfo::default().attachments(&blend_attachments);

            let pipeline_create_info = vk::GraphicsPipelineCreateInfo::default()
                .layout(pipeline_layout)
                .rasterization_state(&rasterization)
                .flags(PipelineCreateFlags::empty())
                .multisample_state(&multisample)
                .viewport_state(&viewport_state)
                .stages(&pipeline_stage_create_infos)
                .vertex_input_state(&vertex_input_state)
                .input_assembly_state(&input_assembly_state)
                .color_blend_state(&color_blend)
                .push_next(&mut rendering_info);

            let pipeline = device_context
                .logical_device
                .create_graphics_pipelines(vk::PipelineCache::null(), &[pipeline_create_info], None)
                .unwrap()[0];

            return PipelineContext {
                pipeline,
                pipeline_layout,
            };
        }
    }
}

pub struct Simulation {
    instance: ash::Instance,
    device_context: DeviceContext,
    swapchain_context: SwapchainContext,
    frame_slot_manager: FrameSlotManager,
    pipeline_context: PipelineContext,
    window_width: u32,
    window_height: u32,
    start_time: std::time::Instant,
}

impl Simulation {
    unsafe fn create_instance(
        entry: &ash::Entry,
        enabled_extension_names: &[*const c_char],
    ) -> ash::Instance {
        unsafe {
            let app_info =
                vk::ApplicationInfo::default().api_version(vk::make_api_version(0, 1, 3, 0));

            let layers = [c"VK_LAYER_KHRONOS_validation".as_ptr()];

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
            let entry = ash::Entry::load().expect("Failed to load vulkan");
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

            let swapchain_context = SwapchainContext::create(
                &instance,
                &device_context,
                &surface_loader,
                surface,
                window_width,
                window_height,
            );

            let frame_slot_manager = FrameSlotManager::create(&device_context);

            let pipeline_context =
                PipelineContext::create(&device_context, window_width, window_height);

            Simulation {
                instance,
                device_context,
                swapchain_context,
                frame_slot_manager,
                pipeline_context,
                window_width,
                window_height,
                start_time: std::time::Instant::now(),
            }
        }
    }

    pub fn render(&mut self) {
        unsafe {
            let current_frame_slot = self.frame_slot_manager.next_frame_slot();

            self.device_context
                .logical_device
                .wait_for_fences(&[current_frame_slot.in_flight_fence], true, u64::MAX)
                .unwrap();

            self.device_context
                .logical_device
                .reset_fences(&[current_frame_slot.in_flight_fence])
                .unwrap();

            let command_buffer_begin_info = vk::CommandBufferBeginInfo::default()
                .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT);

            self.device_context
                .logical_device
                .begin_command_buffer(
                    current_frame_slot.command_buffer,
                    &command_buffer_begin_info,
                )
                .unwrap();

            let (image_index, _suboptimal) = self
                .swapchain_context
                .swapchain_loader
                .acquire_next_image(
                    self.swapchain_context.swapchain,
                    u64::MAX,
                    current_frame_slot.image_acquired_semaphore,
                    vk::Fence::null(),
                )
                .unwrap();

            let current_swapchain_image_slot =
                &self.swapchain_context.image_slots[image_index as usize];

            let subresource_range = vk::ImageSubresourceRange {
                aspect_mask: vk::ImageAspectFlags::COLOR,
                base_mip_level: 0,
                level_count: 1,
                base_array_layer: 0,
                layer_count: 1,
            };

            let to_color = vk::ImageMemoryBarrier2::default()
                .src_stage_mask(vk::PipelineStageFlags2::COLOR_ATTACHMENT_OUTPUT)
                .src_access_mask(vk::AccessFlags2::NONE)
                .dst_stage_mask(vk::PipelineStageFlags2::COLOR_ATTACHMENT_OUTPUT)
                .dst_access_mask(vk::AccessFlags2::COLOR_ATTACHMENT_WRITE)
                .old_layout(vk::ImageLayout::UNDEFINED)
                .new_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)
                .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                .image(current_swapchain_image_slot.image)
                .subresource_range(subresource_range);

            let barriers_in = [to_color];

            let dependency_in = vk::DependencyInfo::default().image_memory_barriers(&barriers_in);

            self.device_context
                .logical_device
                .cmd_pipeline_barrier2(current_frame_slot.command_buffer, &dependency_in);

            let color_attachments = [vk::RenderingAttachmentInfo::default()
                .image_view(current_swapchain_image_slot.image_view)
                .image_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)
                .load_op(vk::AttachmentLoadOp::CLEAR)
                .clear_value(vk::ClearValue {
                    color: vk::ClearColorValue {
                        float32: [0.1, 0.1, 0.1, 1.0],
                    },
                })
                .store_op(vk::AttachmentStoreOp::STORE)];

            let rendering_info = vk::RenderingInfo::default()
                .render_area(vk::Rect2D {
                    offset: vk::Offset2D { x: 0, y: 0 },
                    extent: vk::Extent2D {
                        width: self.window_width,
                        height: self.window_height,
                    },
                })
                .layer_count(1)
                .color_attachments(&color_attachments);

            self.device_context
                .logical_device
                .cmd_begin_rendering(current_frame_slot.command_buffer, &rendering_info);

            self.device_context.logical_device.cmd_bind_pipeline(
                current_frame_slot.command_buffer,
                vk::PipelineBindPoint::GRAPHICS,
                self.pipeline_context.pipeline,
            );

            let params = ShaderParams {
                time: self.start_time.elapsed().as_secs_f32(),
                aspect: self.window_width as f32 / self.window_height as f32,
                _pad: [0.0; 2],
            };

            let params_bytes = std::slice::from_raw_parts(
                &params as *const ShaderParams as *const u8,
                std::mem::size_of::<ShaderParams>(),
            );

            self.device_context.logical_device.cmd_push_constants(
                current_frame_slot.command_buffer,
                self.pipeline_context.pipeline_layout,
                vk::ShaderStageFlags::VERTEX,
                0,
                params_bytes,
            );

            self.device_context.logical_device.cmd_draw(
                current_frame_slot.command_buffer,
                4,
                1,
                0,
                0,
            );

            self.device_context
                .logical_device
                .cmd_end_rendering(current_frame_slot.command_buffer);

            let to_present = vk::ImageMemoryBarrier2::default()
                .src_stage_mask(vk::PipelineStageFlags2::COLOR_ATTACHMENT_OUTPUT)
                .src_access_mask(vk::AccessFlags2::COLOR_ATTACHMENT_WRITE)
                .dst_stage_mask(vk::PipelineStageFlags2::BOTTOM_OF_PIPE)
                .dst_access_mask(vk::AccessFlags2::NONE)
                .old_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)
                .new_layout(vk::ImageLayout::PRESENT_SRC_KHR)
                .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                .image(current_swapchain_image_slot.image)
                .subresource_range(subresource_range);

            let barriers_out = [to_present];
            let dependency_out = vk::DependencyInfo::default().image_memory_barriers(&barriers_out);

            self.device_context
                .logical_device
                .cmd_pipeline_barrier2(current_frame_slot.command_buffer, &dependency_out);

            self.device_context
                .logical_device
                .end_command_buffer(current_frame_slot.command_buffer)
                .unwrap();

            let wait_semaphores = [current_frame_slot.image_acquired_semaphore];
            let signal_semaphores = [current_swapchain_image_slot.render_finished_semaphore];
            let stage_flags = [vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT];

            let command_buffers = [current_frame_slot.command_buffer];
            let submit = vk::SubmitInfo::default()
                .wait_semaphores(&wait_semaphores)
                .wait_dst_stage_mask(&stage_flags)
                .command_buffers(&command_buffers)
                .signal_semaphores(&signal_semaphores);

            self.device_context
                .logical_device
                .queue_submit(
                    self.device_context.queue,
                    &[submit],
                    current_frame_slot.in_flight_fence,
                )
                .unwrap();

            let swapchains = [self.swapchain_context.swapchain];
            let image_indices = [image_index];
            let present_info = vk::PresentInfoKHR::default()
                .wait_semaphores(&signal_semaphores)
                .swapchains(&swapchains)
                .image_indices(&image_indices);

            self.swapchain_context
                .swapchain_loader
                .queue_present(self.device_context.queue, &present_info)
                .unwrap();
        }
    }
}
