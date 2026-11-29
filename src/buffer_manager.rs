use std::sync::Arc;

use ash::vk;
use vk_mem::{Alloc, Allocation, Allocator};

pub struct Buffer {
    pub handle: vk::Buffer,
    pub allocation: Allocation,
}

impl Buffer {}

pub struct BufferManager(Arc<Allocator>);

impl BufferManager {
    pub fn create(allocator: Arc<Allocator>) -> Self {
        BufferManager(allocator)
    }

    pub fn create_buffer(
        &mut self,
        size: u64,
        usage: vk::BufferUsageFlags,
        allocation_create_info: vk_mem::AllocationCreateInfo,
    ) -> Buffer {
        let Self(allocator) = self;

        let buffer_info = vk::BufferCreateInfo::default().usage(usage).size(size);

        let (handle, allocation) =
            unsafe { allocator.create_buffer(&buffer_info, &allocation_create_info) }.unwrap();

        Buffer { handle, allocation }
    }

    pub fn write_to_buffer_from_slice(&self, buffer: &mut Buffer, data: &[u8]) {
        let Self(allocator) = self;

        unsafe {
            let ptr = allocator.map_memory(&mut buffer.allocation).unwrap();
            std::ptr::copy_nonoverlapping(data.as_ptr(), ptr, data.len());
            allocator.unmap_memory(&mut buffer.allocation);
        }
    }

    pub fn destroy_buffer(&mut self, mut buffer: Buffer) {
        let Self(allocator) = self;

        unsafe { allocator.destroy_buffer(buffer.handle, &mut buffer.allocation) };
    }

    pub fn destroy(self) {
        drop(self);
    }
}
