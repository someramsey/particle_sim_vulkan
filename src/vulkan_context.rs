use std::{
    ffi::{CStr, c_char},
    io::Cursor,
};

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

    pub fn record_memory_barrier(
        device: &ash::Device,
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
            device.cmd_pipeline_barrier2(command_buffer, &dependency);
        }
    }

    pub fn record_image_barrier(
        device: &ash::Device,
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
            device.cmd_pipeline_barrier2(command_buffer, &dependency);
        }
    }

    pub fn create_shader_module(
        device: &ash::Device,
        bytes: &[u8],
    ) -> Result<vk::ShaderModule, Box<dyn std::error::Error>> {
        let code = ash::util::read_spv(&mut Cursor::new(bytes))?;
        let info = vk::ShaderModuleCreateInfo::default().code(&code);

        Ok(unsafe { device.create_shader_module(&info, None) }?)
    }

    pub fn create_graphics_pipeline(
        device: &ash::Device,
        create_info: vk::GraphicsPipelineCreateInfo,
    ) -> Result<vk::Pipeline, vk::Result> {
        unsafe {
            device
                .create_graphics_pipelines(vk::PipelineCache::null(), &[create_info], None)
                .map(|pipelines| pipelines[0])
                .map_err(|(_, err)| err)
        }
    }

    pub fn destroy(self) {
        unsafe {
            self.instance.destroy_instance(None);
        }
    }
}
