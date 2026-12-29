use ash::{khr, vk};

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

struct PhysicalDeviceSelectionCandidate {
    device: vk::PhysicalDevice,
    device_properties: vk::PhysicalDeviceProperties,
    device_memory_properties: vk::PhysicalDeviceMemoryProperties,
}

#[derive(Clone, Copy)]
pub struct TimestampSupport {
    pub valid_bits: u32,
    pub period_ns: f32,
}

#[derive(Clone, Copy)]
struct QueueFamilySelectionCandidate {
    queue_family_index: u32,
    timestamp_support: Option<TimestampSupport>,
}

fn select_physical_device_and_queue_family(
    instance: &ash::Instance,
    surface_loader: &khr::surface::Instance,
    surface: vk::SurfaceKHR,
) -> (
    PhysicalDeviceSelectionCandidate,
    QueueFamilySelectionCandidate,
) {
    unsafe { instance.enumerate_physical_devices() }
        .expect("failed to enumerate physical devices")
        .into_iter()
        .filter(|&device| {
            device_supports_api_version(instance, device)
                && device_has_swapchain(instance, device)
                && device_supports_features(instance, device)
        })
        .filter_map(|physical_device| {
            let device = PhysicalDeviceSelectionCandidate {
                device: physical_device,
                device_properties: unsafe {
                    instance.get_physical_device_properties(physical_device)
                },
                device_memory_properties: unsafe {
                    instance.get_physical_device_memory_properties(physical_device)
                },
            };

            let queue_family_selection =
                select_queue_family(instance, surface_loader, surface, &device);

            if let Some(queue_family) = queue_family_selection {
                Some((device, queue_family))
            } else {
                None
            }
        })
        .max_by_key(|(device, _)| (device_type_rank(device), largest_device_local_heap(device)))
        .expect("No suitable GPU found")
}

fn select_queue_family(
    instance: &ash::Instance,
    surface_loader: &khr::surface::Instance,
    surface: vk::SurfaceKHR,
    device: &PhysicalDeviceSelectionCandidate,
) -> Option<QueueFamilySelectionCandidate> {
    let physical_device = device.device;
    let period_ns = device.device_properties.limits.timestamp_period;

    let usable_candidates: Vec<QueueFamilySelectionCandidate> =
        unsafe { instance.get_physical_device_queue_family_properties(physical_device) }
            .into_iter()
            .zip(0u32..)
            .filter(|(family, index)| {
                family
                    .queue_flags
                    .contains(vk::QueueFlags::GRAPHICS | vk::QueueFlags::COMPUTE)
                    && queue_family_supports_surface(
                        *index,
                        surface_loader,
                        surface,
                        physical_device,
                    )
            })
            .map(
                |(family, queue_family_index)| QueueFamilySelectionCandidate {
                    queue_family_index,
                    timestamp_support: (family.timestamp_valid_bits > 0).then(|| {
                        TimestampSupport {
                            valid_bits: family.timestamp_valid_bits,
                            period_ns,
                        }
                    }),
                },
            )
            .collect();

    // prefer a family that supports timestamps
    let preferred = usable_candidates
        .iter()
        .find(|candidate| candidate.timestamp_support.is_some())
        .or(usable_candidates.first())?;

    Some(*preferred)
}

fn device_type_rank(device: &PhysicalDeviceSelectionCandidate) -> u32 {
    match device.device_properties.device_type {
        vk::PhysicalDeviceType::DISCRETE_GPU => 3,
        vk::PhysicalDeviceType::INTEGRATED_GPU => 2,
        vk::PhysicalDeviceType::VIRTUAL_GPU => 1,
        _ => 0,
    }
}

fn largest_device_local_heap(device: &PhysicalDeviceSelectionCandidate) -> u64 {
    let memory = &device.device_memory_properties;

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
    let extension_properties = unsafe { instance.enumerate_device_extension_properties(device) }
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

fn create_logical_device_and_queue(
    instance: &ash::Instance,
    queue_family_index: u32,
    physical_device: vk::PhysicalDevice,
) -> (ash::Device, vk::Queue) {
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

    let device = unsafe {
        instance
            .create_device(physical_device, &device_create_info, None)
            .expect("failed to create the Vulkan logical device")
    };

    let queue = unsafe { device.get_device_queue(queue_family_index, 0) };

    (device, queue)
}

pub struct DeviceContext {
    pub physical_device: vk::PhysicalDevice,
    pub logical_device: ash::Device,
    pub queue_family_index: u32,
    pub timestamp_support: Option<TimestampSupport>,
    pub queue: vk::Queue,
}

impl DeviceContext {
    pub unsafe fn create(
        instance: &ash::Instance,
        surface_loader: &khr::surface::Instance,
        surface: vk::SurfaceKHR,
    ) -> Self {
        let (device_candidate, queue_family_candidate) =
            select_physical_device_and_queue_family(instance, surface_loader, surface);

        let physical_device = device_candidate.device;
        let queue_family_index = queue_family_candidate.queue_family_index;
        let timestamp_support = queue_family_candidate.timestamp_support;

        let (logical_device, queue) =
            create_logical_device_and_queue(instance, queue_family_index, physical_device);

        DeviceContext {
            physical_device,
            logical_device,
            queue_family_index,
            timestamp_support,
            queue,
        }
    }

    pub fn destroy(&self) {
        unsafe { self.logical_device.destroy_device(None) };
    }
}
