use std::sync::Arc;

use ash::vk;
use vk_mem::{Alloc, Allocation, Allocator};

pub struct Buffer {
    pub size: u64,
    pub length: u64,
    pub handle: vk::Buffer,
    pub allocation: Allocation,
}

pub struct BufferRecipe {
    pub usage: vk::BufferUsageFlags,
    pub allocation_info: vk_mem::AllocationCreateInfo,
}

pub struct BufferManager(Arc<Allocator>);

impl BufferManager {
    pub fn new(allocator: Arc<Allocator>) -> Self {
        BufferManager(allocator)
    }

    pub fn create_buffer<T>(&mut self, recipe: &BufferRecipe, length: u64) -> Buffer {
        let Self(allocator) = self;

        let size = length * size_of::<T>() as u64;
        let buffer_info = vk::BufferCreateInfo::default()
            .usage(recipe.usage)
            .size(size);

        let (handle, allocation) = unsafe {
            allocator
                .create_buffer(&buffer_info, &recipe.allocation_info)
                .expect("failed to create buffer")
        };

        Buffer {
            handle,
            allocation,
            size,
            length,
        }
    }

    pub fn write_to_buffer_from_slice(&self, buffer: &mut Buffer, data: &[u8]) {
        let Self(allocator) = self;

        unsafe {
            let ptr = allocator
                .map_memory(&mut buffer.allocation)
                .expect("failed to map buffer memory");
            std::ptr::copy_nonoverlapping(data.as_ptr(), ptr, data.len());
            allocator.unmap_memory(&mut buffer.allocation);
        }
    }

    pub unsafe fn destroy_buffer(&mut self, mut buffer: Buffer) {
        let Self(allocator) = self;

        unsafe { allocator.destroy_buffer(buffer.handle, &mut buffer.allocation) };
    }

    pub fn destroy(self) {
        drop(self);
    }
}
