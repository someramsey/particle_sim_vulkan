use ash::{khr, vk};
use std::io::Cursor;

pub struct DeviceContext {
    pub physical_device: vk::PhysicalDevice,
    pub logical_device: ash::Device,
    pub queue_family_index: u32,
    pub queue: vk::Queue,
}

impl DeviceContext {
    unsafe fn find_queue_family(
        instance: &ash::Instance,
        surface_loader: &khr::surface::Instance,
        surface: vk::SurfaceKHR,
        physical_device: vk::PhysicalDevice,
    ) -> Option<u32> {
        unsafe {
            let families = instance.get_physical_device_queue_family_properties(physical_device);

            for (i, family) in families.iter().enumerate() {
                let has_graphics = family.queue_flags.contains(vk::QueueFlags::GRAPHICS);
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

            let mut features11 =
                vk::PhysicalDeviceVulkan11Features::default().shader_draw_parameters(true);

            let mut features12 = vk::PhysicalDeviceVulkan12Features::default()
                .descriptor_indexing(true)
                .shader_sampled_image_array_non_uniform_indexing(true)
                .descriptor_binding_variable_descriptor_count(true)
                .timeline_semaphore(true)
                .runtime_descriptor_array(true);

            let mut features13 = vk::PhysicalDeviceVulkan13Features::default()
                .synchronization2(true)
                .dynamic_rendering(true)
                .shader_demote_to_helper_invocation(true);

            let queue_infos = [vk::DeviceQueueCreateInfo::default()
                .queue_family_index(queue_family_index)
                .queue_priorities(queue_priorities)];

            let device_create_info = vk::DeviceCreateInfo::default()
                .enabled_extension_names(&device_extension_names)
                .queue_create_infos(&queue_infos)
                .push_next(&mut features11)
                .push_next(&mut features12)
                .push_next(&mut features13);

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
        unsafe {
            let physical_device = instance
                .enumerate_physical_devices()
                .expect("Failed to enumerate physical devices")[0];

            let queue_family_index =
                Self::find_queue_family(instance, surface_loader, surface, physical_device)
                    .expect("No queue family supports graphics and presentation");

            let logical_device = Self::create_logical_device(
                instance,
                queue_family_index,
                &[1.0f32],
                physical_device,
            );

            let queue = logical_device.get_device_queue(queue_family_index, 0);

            DeviceContext {
                physical_device,
                logical_device,
                queue_family_index,
                queue,
            }
        }
    }

    pub fn compile_shader_module(&self, bytes: &[u8]) -> vk::ShaderModule {
        let code = ash::util::read_spv(&mut Cursor::new(bytes)).unwrap();
        let info = vk::ShaderModuleCreateInfo::default().code(&code);

        unsafe {
            self.logical_device
                .create_shader_module(&info, None)
                .unwrap()
        }
    }

    pub fn create_descriptor_set_layout(
        &self,
        info: &vk::DescriptorSetLayoutCreateInfo,
    ) -> vk::DescriptorSetLayout {
        unsafe {
            self.logical_device
                .create_descriptor_set_layout(info, None)
                .unwrap()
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
