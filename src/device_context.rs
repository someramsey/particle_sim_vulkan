use ash::{
    khr,
    vk::{self, QueueFamilyProperties},
};
use std::io::Cursor;

pub struct TimestampSupport {
    pub valid_bits: u32,
    pub period_ns: f32,
}

struct PhysicalDeviceCandidate {
    physical_device: vk::PhysicalDevice,
    properties: vk::PhysicalDeviceProperties,
    memory_properties: vk::PhysicalDeviceMemoryProperties,
    queue_family_index: u32,
    timestamp_support: Option<TimestampSupport>,
}

fn get_required_features<'a>(
    features11: &'a mut vk::PhysicalDeviceVulkan11Features,
    features12: &'a mut vk::PhysicalDeviceVulkan12Features,
    features13: &'a mut vk::PhysicalDeviceVulkan13Features,
) -> impl Iterator<Item = &'a mut vk::Bool32> {
    [
        &mut features11.storage_buffer16_bit_access,
        &mut features11.uniform_and_storage_buffer16_bit_access,
        &mut features12.host_query_reset,
        &mut features12.shader_float16,
        &mut features12.scalar_block_layout,
        &mut features13.synchronization2,
        &mut features13.dynamic_rendering,
        &mut features13.maintenance4,
    ]
    .into_iter()
}

impl PhysicalDeviceCandidate {
    pub fn query(
        instance: &ash::Instance,
        surface_loader: &khr::surface::Instance,
        surface: vk::SurfaceKHR,
        physical_device: vk::PhysicalDevice,
    ) -> Option<Self> {
        if !(Self::device_supports_api_version(instance, physical_device)
            && Self::device_has_swapchain(instance, physical_device)
            && Self::device_supports_features(instance, physical_device))
        {
            return None;
        }

        let usable_families: Vec<(usize, QueueFamilyProperties)> =
            unsafe { instance.get_physical_device_queue_family_properties(physical_device) }
                .into_iter()
                .enumerate()
                .filter(|(index, family)| {
                    let capable = family
                        .queue_flags
                        .contains(vk::QueueFlags::GRAPHICS | vk::QueueFlags::COMPUTE);

                    let supports_surface = Self::queue_family_supports_surface(
                        *index as u32,
                        surface_loader,
                        surface,
                        physical_device,
                    );

                    return capable && supports_surface;
                })
                .collect();

        //prefer a family that supports timestamps
        let &(queue_family_index, family) = usable_families
            .iter()
            .find(|(_, family)| family.timestamp_valid_bits > 0)
            .or(usable_families.first())?;

        let properties = unsafe { instance.get_physical_device_properties(physical_device) };
        let memory_properties =
            unsafe { instance.get_physical_device_memory_properties(physical_device) };

        let timestamp_support = (family.timestamp_valid_bits > 0).then(|| TimestampSupport {
            valid_bits: family.timestamp_valid_bits,
            period_ns: properties.limits.timestamp_period,
        });

        Some(PhysicalDeviceCandidate {
            physical_device,
            properties,
            memory_properties,
            queue_family_index: queue_family_index as u32,
            timestamp_support,
        })
    }

    pub fn device_type_rank(&self) -> u32 {
        match self.properties.device_type {
            vk::PhysicalDeviceType::DISCRETE_GPU => 3,
            vk::PhysicalDeviceType::INTEGRATED_GPU => 2,
            vk::PhysicalDeviceType::VIRTUAL_GPU => 1,
            _ => 0,
        }
    }

    pub fn largest_device_local_heap(&self) -> u64 {
        let memory = &self.memory_properties;
        memory.memory_heaps[..memory.memory_heap_count as usize]
            .iter()
            .filter(|heap| heap.flags.contains(vk::MemoryHeapFlags::DEVICE_LOCAL))
            .map(|heap| heap.size)
            .max()
            .unwrap_or(0)
    }

    fn device_supports_api_version(instance: &ash::Instance, device: vk::PhysicalDevice) -> bool {
        let properties = unsafe { instance.get_physical_device_properties(device) };

        return properties.api_version >= vk::API_VERSION_1_3;
    }

    fn device_has_swapchain(instance: &ash::Instance, device: vk::PhysicalDevice) -> bool {
        let extension_properties =
            unsafe { instance.enumerate_device_extension_properties(device) }
                .expect("failed to enumerate device extensions");

        return extension_properties
            .iter()
            .filter_map(|properties| properties.extension_name_as_c_str().ok())
            .any(|name| name == khr::swapchain::NAME);
    }

    fn device_supports_features(instance: &ash::Instance, device: vk::PhysicalDevice) -> bool {
        let mut features11 = vk::PhysicalDeviceVulkan11Features::default();
        let mut features12 = vk::PhysicalDeviceVulkan12Features::default();
        let mut features13 = vk::PhysicalDeviceVulkan13Features::default();

        let mut query = vk::PhysicalDeviceFeatures2::default()
            .push_next(&mut features11)
            .push_next(&mut features12)
            .push_next(&mut features13);

        unsafe { instance.get_physical_device_features2(device, &mut query) };

        get_required_features(&mut features11, &mut features12, &mut features13)
            .all(|feature| *feature == vk::TRUE)
    }

    fn queue_family_supports_surface(
        family_index: u32,
        surface_loader: &khr::surface::Instance,
        surface: vk::SurfaceKHR,
        device: vk::PhysicalDevice,
    ) -> bool {
        unsafe { surface_loader.get_physical_device_surface_support(device, family_index, surface) }
            .expect("failed to get device surface support")
    }
}

pub struct DeviceContext {
    pub physical_device: vk::PhysicalDevice,
    pub logical_device: ash::Device,
    pub queue_family_index: u32,
    pub timestamp_support: Option<TimestampSupport>,
    pub queue: vk::Queue,
}

impl DeviceContext {
    fn create_logical_device(
        instance: &ash::Instance,
        queue_family_index: u32,
        physical_device: vk::PhysicalDevice,
    ) -> ash::Device {
        let device_extension_names = [khr::swapchain::NAME.as_ptr()];

        let mut features11 = vk::PhysicalDeviceVulkan11Features::default();
        let mut features12 = vk::PhysicalDeviceVulkan12Features::default();
        let mut features13 = vk::PhysicalDeviceVulkan13Features::default();

        for feature in get_required_features(&mut features11, &mut features12, &mut features13) {
            *feature = vk::TRUE;
        }

        let queue_infos = [vk::DeviceQueueCreateInfo::default()
            .queue_family_index(queue_family_index)
            .queue_priorities(&[1.0])];

        let device_create_info = vk::DeviceCreateInfo::default()
            .enabled_extension_names(&device_extension_names)
            .queue_create_infos(&queue_infos)
            .push_next(&mut features11)
            .push_next(&mut features12)
            .push_next(&mut features13);

        unsafe {
            instance
                .create_device(physical_device, &device_create_info, None)
                .unwrap()
        }
    }

    pub unsafe fn create(
        instance: &ash::Instance,
        surface_loader: &khr::surface::Instance,
        surface: vk::SurfaceKHR,
    ) -> Self {
        let candidates: Vec<PhysicalDeviceCandidate> =
            unsafe { instance.enumerate_physical_devices() }
                .expect("failed to enumerate physical devices")
                .into_iter()
                .filter_map(|device| {
                    PhysicalDeviceCandidate::query(instance, surface_loader, surface, device)
                })
                .collect();

        let best_candidate = candidates
            .into_iter()
            .max_by_key(|candidate| {
                (
                    candidate.device_type_rank(),
                    candidate.largest_device_local_heap(),
                )
            })
            .expect("No suitable GPU found");

        let PhysicalDeviceCandidate {
            physical_device,
            queue_family_index,
            timestamp_support,
            ..
        } = best_candidate;

        let logical_device =
            Self::create_logical_device(instance, queue_family_index, physical_device);

        let queue = unsafe { logical_device.get_device_queue(queue_family_index, 0) };

        DeviceContext {
            physical_device,
            logical_device,
            queue_family_index,
            timestamp_support,
            queue,
        }
    }

    pub fn create_shader_module(&self, bytes: &[u8]) -> vk::ShaderModule {
        let code = ash::util::read_spv(&mut Cursor::new(bytes)).unwrap();
        let info = vk::ShaderModuleCreateInfo::default().code(&code);

        unsafe {
            self.logical_device
                .create_shader_module(&info, None)
                .unwrap()
        }
    }

    pub fn create_graphics_pipeline(
        &self,
        create_info: vk::GraphicsPipelineCreateInfo,
    ) -> vk::Pipeline {
        unsafe {
            self.logical_device
                .create_graphics_pipelines(vk::PipelineCache::null(), &[create_info], None)
                .unwrap()[0]
        }
    }

    pub fn begin_command_buffer_once(&self, command_buffer: vk::CommandBuffer) {
        unsafe {
            self.logical_device
                .begin_command_buffer(
                    command_buffer,
                    &vk::CommandBufferBeginInfo::default()
                        .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT),
                )
                .unwrap();
        }
    }

    pub fn allocate_descriptor_sets(
        &self,
        descriptor_pool: vk::DescriptorPool,
        layouts: &[vk::DescriptorSetLayout],
    ) -> Vec<vk::DescriptorSet> {
        unsafe {
            self.logical_device
                .allocate_descriptor_sets(
                    &vk::DescriptorSetAllocateInfo::default()
                        .descriptor_pool(descriptor_pool)
                        .set_layouts(&layouts),
                )
                .unwrap()
        }
    }

    pub fn create_command_pool(&self, flags: vk::CommandPoolCreateFlags) -> vk::CommandPool {
        let info = vk::CommandPoolCreateInfo::default()
            .flags(flags)
            .queue_family_index(self.queue_family_index);

        unsafe {
            self.logical_device
                .create_command_pool(&info, None)
                .unwrap()
        }
    }

    pub fn memory_barrier(
        &self,
        command_buffer: vk::CommandBuffer,
        src: (vk::PipelineStageFlags2, vk::AccessFlags2),
        dst: (vk::PipelineStageFlags2, vk::AccessFlags2),
    ) {
        let barriers = [vk::MemoryBarrier2::default()
            .src_stage_mask(src.0)
            .src_access_mask(src.1)
            .dst_stage_mask(dst.0)
            .dst_access_mask(dst.1)];
        let dependency = vk::DependencyInfo::default().memory_barriers(&barriers);

        unsafe {
            self.logical_device
                .cmd_pipeline_barrier2(command_buffer, &dependency);
        }
    }

    pub fn image_barrier(
        &self,
        command_buffer: vk::CommandBuffer,
        image: vk::Image,
        subresource_range: vk::ImageSubresourceRange,
        layouts: (vk::ImageLayout, vk::ImageLayout),
        src: (vk::PipelineStageFlags2, vk::AccessFlags2),
        dst: (vk::PipelineStageFlags2, vk::AccessFlags2),
    ) {
        let barriers = [vk::ImageMemoryBarrier2::default()
            .src_stage_mask(src.0)
            .src_access_mask(src.1)
            .dst_stage_mask(dst.0)
            .dst_access_mask(dst.1)
            .old_layout(layouts.0)
            .new_layout(layouts.1)
            .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
            .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
            .image(image)
            .subresource_range(subresource_range)];

        let dependency = vk::DependencyInfo::default().image_memory_barriers(&barriers);

        unsafe {
            self.logical_device
                .cmd_pipeline_barrier2(command_buffer, &dependency);
        }
    }

    pub fn allocate_command_buffers(
        &self,
        pool: vk::CommandPool,
        count: u32,
    ) -> Vec<vk::CommandBuffer> {
        let info = vk::CommandBufferAllocateInfo::default()
            .level(vk::CommandBufferLevel::PRIMARY)
            .command_pool(pool)
            .command_buffer_count(count);

        unsafe { self.logical_device.allocate_command_buffers(&info).unwrap() }
    }

    pub fn destroy(&self) {
        unsafe { self.logical_device.destroy_device(None) };
    }
}
