use std::sync::Arc;

use anyhow::{Context, Result, bail};
use ash::vk;
use bytemuck::{Pod, Zeroable};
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

    pub fn read_buffer_to_vec<T: Pod + Zeroable>(&self, buffer: &mut Buffer) -> Result<Vec<T>> {
        let expected_size = buffer
            .length
            .checked_mul(size_of::<T>() as u64)
            .context("readback buffer size overflow")?;
        if expected_size != buffer.size {
            bail!("readback buffer size does not match its element type");
        }

        let element_count = usize::try_from(buffer.length)
            .context("readback buffer length does not fit in memory")?;
        let Self(allocator) = self;
        let values = unsafe {
            let ptr = allocator
                .map_memory(&mut buffer.allocation)
                .context("failed to map readback buffer")?;

            if let Err(error) = allocator.invalidate_allocation(&buffer.allocation, 0, buffer.size)
            {
                allocator.unmap_memory(&mut buffer.allocation);
                return Err(error).context("failed to invalidate readback buffer");
            }

            let mut values = vec![T::zeroed(); element_count];
            std::ptr::copy_nonoverlapping(ptr.cast::<T>(), values.as_mut_ptr(), element_count);
            allocator.unmap_memory(&mut buffer.allocation);
            values
        };

        Ok(values)
    }

    pub unsafe fn destroy_buffer(&mut self, mut buffer: Buffer) {
        let Self(allocator) = self;

        unsafe { allocator.destroy_buffer(buffer.handle, &mut buffer.allocation) };
    }

    pub fn destroy(self) {
        drop(self);
    }
}
