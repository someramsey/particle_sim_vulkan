use std::ffi::{CStr, c_char};

use ash::vk;

const VULKAN_API_VERSION: u32 = vk::make_api_version(0, 1, 3, 0);

#[cfg(debug_assertions)]
const LAYERS: &[&CStr] = &[c"VK_LAYER_KHRONOS_validation"];
#[cfg(not(debug_assertions))]
const LAYERS: &[&CStr] = &[];

pub struct VulkanContext {
    pub instance: ash::Instance,
    pub entry: ash::Entry,
}

fn enabled_layers(entry: &ash::Entry) -> Vec<*const c_char> {
    let available = unsafe { entry.enumerate_instance_layer_properties() }
        .expect("Failed to enumerate instance layers");

    LAYERS
        .iter()
        .filter(|&&wanted| {
            let found = available
                .iter()
                .any(|layer| layer.layer_name_as_c_str() == Ok(wanted));
            if !found {
                eprintln!("Vulkan layer {wanted:?} is not available");
            }
            found
        })
        .map(|layer| layer.as_ptr())
        .collect()
}

impl VulkanContext {
    pub fn new(instance_extensions: &[*const c_char]) -> Self {
        let entry = unsafe { ash::Entry::load().expect("Failed to load vulkan") };

        let app_info = vk::ApplicationInfo::default().api_version(VULKAN_API_VERSION);
        let layers = enabled_layers(&entry);

        let info = vk::InstanceCreateInfo::default()
            .application_info(&app_info)
            .enabled_layer_names(&layers)
            .enabled_extension_names(instance_extensions);

        let instance = unsafe {
            entry
                .create_instance(&info, None)
                .expect("Failed to create Vulkan instance")
        };

        VulkanContext { instance, entry }
    }

    pub fn destroy(self) {
        unsafe {
            self.instance.destroy_instance(None);
        }
    }
}
