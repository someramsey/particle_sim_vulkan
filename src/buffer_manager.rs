use ash::vk;
use gpu_allocator::vulkan as gpua_vk;

use crate::device_context::DeviceContext;

pub struct Buffer {
    pub handle: vk::Buffer,
    pub allocation: gpua_vk::Allocation,
}

impl Buffer {
    pub fn write_from_slice(&mut self, data: &[u8]) {
        let slice = self
            .allocation
            .mapped_slice_mut()
            .expect("buffer is not host visible");

        slice[..data.len()].copy_from_slice(data);
    }
}

pub struct BufferManager(gpua_vk::Allocator);

impl BufferManager {
    pub fn create(instance: &ash::Instance, device_context: &DeviceContext) -> Self {
        let allocator = gpua_vk::Allocator::new(&gpua_vk::AllocatorCreateDesc {
            instance: instance.clone(),
            device: device_context.logical_device.clone(),
            physical_device: device_context.physical_device,
            buffer_device_address: false,
            debug_settings: Default::default(),
            allocation_sizes: Default::default(),
        })
        .unwrap();

        BufferManager(allocator)
    }

    pub fn create_buffer(
        &mut self,
        device_context: &DeviceContext,
        name: &str,
        size: u64,
        location: gpu_allocator::MemoryLocation,
        usage: vk::BufferUsageFlags,
    ) -> Buffer {
        let Self(allocator) = self;

        let handle = unsafe {
            device_context
                .logical_device
                .create_buffer(
                    &vk::BufferCreateInfo::default().usage(usage).size(size),
                    None,
                )
                .unwrap()
        };

        let memory_requirements = unsafe {
            device_context
                .logical_device
                .get_buffer_memory_requirements(handle)
        };

        let allocation = allocator
            .allocate(&gpua_vk::AllocationCreateDesc {
                name,
                linear: true,
                requirements: memory_requirements,
                location,
                allocation_scheme: gpua_vk::AllocationScheme::GpuAllocatorManaged,
            })
            .unwrap();

        unsafe {
            device_context
                .logical_device
                .bind_buffer_memory(handle, allocation.memory(), allocation.offset())
                .unwrap()
        };

        Buffer { handle, allocation }
    }

    pub fn destroy_buffer(&mut self, device_context: &DeviceContext, buffer: Buffer) {
        let Self(allocator) = self;

        unsafe {
            device_context
                .logical_device
                .destroy_buffer(buffer.handle, None)
        };

        allocator.free(buffer.allocation).unwrap();
    }

    pub fn destroy(self) {
        drop(self);
    }
}
