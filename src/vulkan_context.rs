use ash::{khr, vk};
use std::{io::Cursor, mem::offset_of, os::raw::c_char, println};
use winit::raw_window_handle::{self, WindowHandle};

pub const MAX_FRAME_COUNT_IN_FLIGHT: usize = 3;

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
    surface_format: vk::SurfaceFormatKHR,
    surface_capabilities: vk::SurfaceCapabilitiesKHR,
    swapchain: vk::SwapchainKHR,
    present_image_views: Vec<vk::ImageView>,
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
                .unwrap()[0];

            let surface_capabilities = surface_loader
                .get_physical_device_surface_capabilities(device_context.physical_device, surface)
                .unwrap();

            let mut desired_image_count = surface_capabilities.min_image_count + 1;
            if surface_capabilities.max_image_count > 0
                && desired_image_count > surface_capabilities.max_image_count
            {
                desired_image_count = surface_capabilities.max_image_count;
            }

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

            let present_images = swapchain_loader.get_swapchain_images(swapchain).unwrap();
            let present_image_views: Vec<vk::ImageView> = present_images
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
                swapchain,
                present_image_views,
                surface_capabilities,
                surface_format,
            };
        }
    }
}

pub struct VulkanContext {
    instance: ash::Instance,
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

            VulkanContext { instance }
        }
    }
}

pub fn find_memorytype_index(
    memory_req: &vk::MemoryRequirements,
    memory_prop: &vk::PhysicalDeviceMemoryProperties,
    flags: vk::MemoryPropertyFlags,
) -> Option<u32> {
    memory_prop.memory_types[..memory_prop.memory_type_count as _]
        .iter()
        .enumerate()
        .find(|(index, memory_type)| {
            (1 << index) & memory_req.memory_type_bits != 0
                && memory_type.property_flags & flags == flags
        })
        .map(|(index, _memory_type)| index as _)
}

// pub fn init(
//     &self,
//     instance: ash::Instance,
//     display_handle: raw_window_handle::RawDisplayHandle,
//     window_handle: raw_window_handle::RawWindowHandle,
//     window_width: u32,
//     window_height: u32,
// ) {
//     unsafe {
//         let pool_create_info = vk::CommandPoolCreateInfo::default()
//             .flags(vk::CommandPoolCreateFlags::RESET_COMMAND_BUFFER)
//             .queue_family_index(queue_family_index);

//         let pool = device.create_command_pool(&pool_create_info, None).unwrap();

//         let command_buffer_allocate_info = vk::CommandBufferAllocateInfo::default()
//             .command_buffer_count(2 + MAX_FRAME_COUNT_IN_FLIGHT as u32)
//             .command_pool(pool)
//             .level(vk::CommandBufferLevel::PRIMARY);

//         let command_buffers = device
//             .allocate_command_buffers(&command_buffer_allocate_info)
//             .unwrap();

//         let setup_command_buffer = command_buffers[0];
//         let app_setup_command_buffer = command_buffers[1];
//         let draw_command_buffers = &command_buffers[2..2 + MAX_FRAME_COUNT_IN_FLIGHT];

//         let device_memory_properties =
//             instance.get_physical_device_memory_properties(physical_device);

//         let present_complete_semaphores = [device
//             .create_semaphore(&vk::SemaphoreCreateInfo::default(), None)
//             .unwrap()];

//         let fence_create_info =
//             vk::FenceCreateInfo::default().flags(vk::FenceCreateFlags::SIGNALED);

//         let draw_commands_reuse_fences = [device
//             .create_fence(&fence_create_info, None)
//             .expect("Create fence failed.")];

//         let renderpass_attachments = [
//             vk::AttachmentDescription {
//                 format: surface_format.format,
//                 samples: vk::SampleCountFlags::TYPE_1,
//                 load_op: vk::AttachmentLoadOp::CLEAR,
//                 store_op: vk::AttachmentStoreOp::STORE,
//                 final_layout: vk::ImageLayout::PRESENT_SRC_KHR,
//                 ..Default::default()
//             },
//             vk::AttachmentDescription {
//                 format: vk::Format::D16_UNORM,
//                 samples: vk::SampleCountFlags::TYPE_1,
//                 load_op: vk::AttachmentLoadOp::CLEAR,
//                 initial_layout: vk::ImageLayout::DEPTH_STENCIL_ATTACHMENT_OPTIMAL,
//                 final_layout: vk::ImageLayout::DEPTH_STENCIL_ATTACHMENT_OPTIMAL,
//                 ..Default::default()
//             },
//         ];
//         let dependencies = [vk::SubpassDependency {
//             src_subpass: vk::SUBPASS_EXTERNAL,
//             src_stage_mask: vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT,
//             dst_access_mask: vk::AccessFlags::COLOR_ATTACHMENT_READ
//                 | vk::AccessFlags::COLOR_ATTACHMENT_WRITE,
//             dst_stage_mask: vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT,
//             ..Default::default()
//         }];

//         let color_attachment_refs = [vk::AttachmentReference {
//             attachment: 0,
//             layout: vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL,
//         }];

//         let subpass = vk::SubpassDescription::default()
//             .color_attachments(&color_attachment_refs)
//             .pipeline_bind_point(vk::PipelineBindPoint::GRAPHICS);

//         let renderpass_create_info = vk::RenderPassCreateInfo::default()
//             .attachments(&renderpass_attachments)
//             .subpasses(std::slice::from_ref(&subpass))
//             .dependencies(&dependencies);

//         let renderpass = device
//             .create_render_pass(&renderpass_create_info, None)
//             .unwrap();

//         let vertex_input_buffer_info = vk::BufferCreateInfo {
//             size: 3 * size_of::<Vertex>() as u64,
//             usage: vk::BufferUsageFlags::VERTEX_BUFFER,
//             sharing_mode: vk::SharingMode::EXCLUSIVE,
//             ..Default::default()
//         };

//         let vertex_input_buffer = device
//             .create_buffer(&vertex_input_buffer_info, None)
//             .unwrap();

//         let vertex_input_buffer_memory_req =
//             device.get_buffer_memory_requirements(vertex_input_buffer);

//         let vertex_input_buffer_memory_index = find_memorytype_index(
//             &vertex_input_buffer_memory_req,
//             &device_memory_properties,
//             vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT,
//         )
//         .expect("Unable to find suitable memorytype for the vertex buffer.");

//         let vertex_buffer_allocate_info = vk::MemoryAllocateInfo {
//             allocation_size: vertex_input_buffer_memory_req.size,
//             memory_type_index: vertex_input_buffer_memory_index,
//             ..Default::default()
//         };

//         let vertex_input_buffer_memory = device
//             .allocate_memory(&vertex_buffer_allocate_info, None)
//             .unwrap();

//         let vertices = [
//             Vertex {
//                 pos: [-1.0, 1.0, 0.0, 1.0],
//                 color: [0.0, 1.0, 0.0, 1.0],
//             },
//             Vertex {
//                 pos: [1.0, 1.0, 0.0, 1.0],
//                 color: [0.0, 0.0, 1.0, 1.0],
//             },
//             Vertex {
//                 pos: [0.0, -1.0, 0.0, 1.0],
//                 color: [1.0, 0.0, 0.0, 1.0],
//             },
//         ];

//         let vert_ptr = device
//             .map_memory(
//                 vertex_input_buffer_memory,
//                 0,
//                 vertex_input_buffer_memory_req.size,
//                 vk::MemoryMapFlags::empty(),
//             )
//             .unwrap();

//         let mut vert_align = ash::util::Align::new(
//             vert_ptr,
//             align_of::<Vertex>() as u64,
//             vertex_input_buffer_memory_req.size,
//         );

//         vert_align.copy_from_slice(&vertices);

//         device.unmap_memory(vertex_input_buffer_memory);

//         device
//             .bind_buffer_memory(vertex_input_buffer, vertex_input_buffer_memory, 0)
//             .unwrap();

//         const VERT_SPV: &[u8] = include_bytes!("../built_shaders/triangle.vert.spv");
//         const FRAG_SPV: &[u8] = include_bytes!("../built_shaders/triangle.frag.spv");

//         let vert_code = ash::util::read_spv(&mut Cursor::new(VERT_SPV)).unwrap();
//         let vert_shader_info = vk::ShaderModuleCreateInfo::default().code(&vert_code);

//         let frag_code = ash::util::read_spv(&mut Cursor::new(FRAG_SPV)).unwrap();
//         let frag_shader_info = vk::ShaderModuleCreateInfo::default().code(&frag_code);

//         let vert_shader_module = device
//             .create_shader_module(&vert_shader_info, None)
//             .expect("Vertex shader module error");

//         let frag_shader_module = device
//             .create_shader_module(&frag_shader_info, None)
//             .expect("Fragment shader module error");

//         let layout_create_info = vk::PipelineLayoutCreateInfo::default();

//         let pipeline_layout = device
//             .create_pipeline_layout(&layout_create_info, None)
//             .unwrap();

//         let shader_entry_name = c"main";
//         let shader_stage_create_infos = [
//             vk::PipelineShaderStageCreateInfo {
//                 module: vert_shader_module,
//                 p_name: shader_entry_name.as_ptr(),
//                 stage: vk::ShaderStageFlags::VERTEX,
//                 ..Default::default()
//             },
//             vk::PipelineShaderStageCreateInfo {
//                 s_type: vk::StructureType::PIPELINE_SHADER_STAGE_CREATE_INFO,
//                 module: frag_shader_module,
//                 p_name: shader_entry_name.as_ptr(),
//                 stage: vk::ShaderStageFlags::FRAGMENT,
//                 ..Default::default()
//             },
//         ];

//         let vertex_input_binding_descriptions = [vk::VertexInputBindingDescription {
//             binding: 0,
//             stride: size_of::<Vertex>() as u32,
//             input_rate: vk::VertexInputRate::VERTEX,
//         }];

//         let vertex_input_attribute_descriptions = [
//             vk::VertexInputAttributeDescription {
//                 location: 0,
//                 binding: 0,
//                 format: vk::Format::R32G32B32A32_SFLOAT,
//                 offset: offset_of!(Vertex, pos) as u32,
//             },
//             vk::VertexInputAttributeDescription {
//                 location: 1,
//                 binding: 0,
//                 format: vk::Format::R32G32B32A32_SFLOAT,
//                 offset: offset_of!(Vertex, color) as u32,
//             },
//         ];

//         let vertex_input_state_info = vk::PipelineVertexInputStateCreateInfo::default()
//             .vertex_attribute_descriptions(&vertex_input_attribute_descriptions)
//             .vertex_binding_descriptions(&vertex_input_binding_descriptions);
//         let vertex_input_assembly_state_info = vk::PipelineInputAssemblyStateCreateInfo {
//             topology: vk::PrimitiveTopology::TRIANGLE_LIST,
//             ..Default::default()
//         };

//         let viewports = [vk::Viewport {
//             x: 0.0,
//             y: 0.0,
//             width: surface_resolution.width as f32,
//             height: surface_resolution.height as f32,
//             min_depth: 0.0,
//             max_depth: 1.0,
//         }];

//         let scissors = [surface_resolution.into()];

//         let viewport_state_info = vk::PipelineViewportStateCreateInfo::default()
//             .scissors(&scissors)
//             .viewports(&viewports);

//         let rasterization_info = vk::PipelineRasterizationStateCreateInfo {
//             front_face: vk::FrontFace::COUNTER_CLOCKWISE,
//             line_width: 1.0,
//             polygon_mode: vk::PolygonMode::FILL,
//             ..Default::default()
//         };
//         let multisample_state_info = vk::PipelineMultisampleStateCreateInfo {
//             rasterization_samples: vk::SampleCountFlags::TYPE_1,
//             ..Default::default()
//         };
//         let noop_stencil_state = vk::StencilOpState {
//             fail_op: vk::StencilOp::KEEP,
//             pass_op: vk::StencilOp::KEEP,
//             depth_fail_op: vk::StencilOp::KEEP,
//             compare_op: vk::CompareOp::ALWAYS,
//             ..Default::default()
//         };
//         let depth_state_info = vk::PipelineDepthStencilStateCreateInfo {
//             depth_test_enable: 1,
//             depth_write_enable: 1,
//             depth_compare_op: vk::CompareOp::LESS_OR_EQUAL,
//             front: noop_stencil_state,
//             back: noop_stencil_state,
//             max_depth_bounds: 1.0,
//             ..Default::default()
//         };
//         let color_blend_attachment_states = [vk::PipelineColorBlendAttachmentState {
//             blend_enable: 0,
//             src_color_blend_factor: vk::BlendFactor::SRC_COLOR,
//             dst_color_blend_factor: vk::BlendFactor::ONE_MINUS_DST_COLOR,
//             color_blend_op: vk::BlendOp::ADD,
//             src_alpha_blend_factor: vk::BlendFactor::ZERO,
//             dst_alpha_blend_factor: vk::BlendFactor::ZERO,
//             alpha_blend_op: vk::BlendOp::ADD,
//             color_write_mask: vk::ColorComponentFlags::RGBA,
//         }];
//         let color_blend_state = vk::PipelineColorBlendStateCreateInfo::default()
//             .logic_op(vk::LogicOp::CLEAR)
//             .attachments(&color_blend_attachment_states);

//         let dynamic_state = [vk::DynamicState::VIEWPORT, vk::DynamicState::SCISSOR];
//         let dynamic_state_info =
//             vk::PipelineDynamicStateCreateInfo::default().dynamic_states(&dynamic_state);

//         let graphic_pipeline_info = vk::GraphicsPipelineCreateInfo::default()
//             .stages(&shader_stage_create_infos)
//             .vertex_input_state(&vertex_input_state_info)
//             .input_assembly_state(&vertex_input_assembly_state_info)
//             .viewport_state(&viewport_state_info)
//             .rasterization_state(&rasterization_info)
//             .multisample_state(&multisample_state_info)
//             .depth_stencil_state(&depth_state_info)
//             .color_blend_state(&color_blend_state)
//             .dynamic_state(&dynamic_state_info)
//             .layout(pipeline_layout)
//             .render_pass(renderpass);

//         let graphics_pipelines = device
//             .create_graphics_pipelines(
//                 vk::PipelineCache::null(),
//                 &[graphic_pipeline_info],
//                 None,
//             )
//             .expect("Unable to create graphics pipeline");

//         let graphic_pipeline = graphics_pipelines[0];

//         let framebuffers: Vec<vk::Framebuffer> = present_image_views
//             .iter()
//             .map(|&present_image_view| {
//                 let framebuffer_attachments = [present_image_view];
//                 let frame_buffer_create_info = vk::FramebufferCreateInfo::default()
//                     .render_pass(renderpass)
//                     .attachments(&framebuffer_attachments)
//                     .width(surface_resolution.width)
//                     .height(surface_resolution.height)
//                     .layers(1);

//                 device
//                     .create_framebuffer(&frame_buffer_create_info, None)
//                     .unwrap()
//             })
//             .collect();

//         {
//             let frame_index = 0;

//             let present_complete_semaphore =
//                 present_complete_semaphores[frame_index % MAX_FRAME_COUNT_IN_FLIGHT];
//             let draw_commands_reuse_fence =
//                 draw_commands_reuse_fences[frame_index % MAX_FRAME_COUNT_IN_FLIGHT];
//             let draw_command_buffer =
//                 draw_command_buffers[frame_index % MAX_FRAME_COUNT_IN_FLIGHT];

//             let (present_index, _) = swapchain_loader
//                 .acquire_next_image(
//                     swapchain,
//                     u64::MAX,
//                     present_complete_semaphore,
//                     vk::Fence::null(),
//                 )
//                 .unwrap();

//             let clear_values = [
//                 vk::ClearValue {
//                     color: vk::ClearColorValue {
//                         float32: [0.0, 0.0, 0.0, 0.0],
//                     },
//                 },
//                 vk::ClearValue {
//                     depth_stencil: vk::ClearDepthStencilValue {
//                         depth: 1.0,
//                         stencil: 0,
//                     },
//                 },
//             ];

//             let render_pass_begin_info = vk::RenderPassBeginInfo::default()
//                 .render_pass(renderpass)
//                 .framebuffer(framebuffers[present_index as usize])
//                 .render_area(surface_resolution.into())
//                 .clear_values(&clear_values);
//         }
//     }
// }
