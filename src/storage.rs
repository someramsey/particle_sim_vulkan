use ash::vk;

use crate::{
    buffer_manager::{Buffer, BufferManager},
    compute_worker::{Direction, PARTICLE_COUNT},
    device_context::DeviceContext,
};

#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
struct Particle {
    position: [f32; 2],
    velocity: [f32; 2],
}

fn populate_particles() -> Vec<Particle> {
    (0..PARTICLE_COUNT)
        .map(|_| Particle {
            position: [rand::random_range(0.0..1.0), rand::random_range(0.0..1.0)],
            velocity: [0.0, 0.0],
        })
        .collect()
}

pub struct Storage {
    pub buffer_a: Buffer,
    pub buffer_b: Buffer,

    pub descriptor_set_layout: vk::DescriptorSetLayout,
    pub forwards_set: vk::DescriptorSet,
    pub backwards_set: vk::DescriptorSet,

    pub descriptor_pool: vk::DescriptorPool,
}

impl Storage {
    pub fn create(device_context: &DeviceContext, buffer_manager: &mut BufferManager) -> Self {
        let descriptor_pool_sizes = [vk::DescriptorPoolSize::default()
            .ty(vk::DescriptorType::STORAGE_BUFFER)
            .descriptor_count(4)];

        let descriptor_pool = unsafe {
            device_context
                .logical_device
                .create_descriptor_pool(
                    &vk::DescriptorPoolCreateInfo::default()
                        .max_sets(2)
                        .pool_sizes(&descriptor_pool_sizes),
                    None,
                )
                .unwrap()
        };

        const INPUT_BINDING: u32 = 0;
        const OUTPUT_BINDING: u32 = 1;

        let base_layout_binding = vk::DescriptorSetLayoutBinding::default()
            .descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
            .descriptor_count(1)
            .stage_flags(vk::ShaderStageFlags::COMPUTE | vk::ShaderStageFlags::VERTEX);

        let bindings = [
            base_layout_binding.binding(INPUT_BINDING),
            base_layout_binding.binding(OUTPUT_BINDING),
        ];

        let descriptor_set_layout = device_context.create_descriptor_set_layout(
            &vk::DescriptorSetLayoutCreateInfo::default().bindings(&bindings),
        );

        let layouts = [descriptor_set_layout, descriptor_set_layout];
        let [forwards_set, backwards_set] = device_context
            .allocate_descriptor_sets(descriptor_pool, &layouts)
            .try_into()
            .unwrap();

        let buffer_size = PARTICLE_COUNT as u64 * size_of::<Particle>() as u64;

        let buffer_a = buffer_manager.create_buffer(
            device_context,
            "A",
            buffer_size,
            gpu_allocator::MemoryLocation::GpuOnly,
            vk::BufferUsageFlags::STORAGE_BUFFER | vk::BufferUsageFlags::TRANSFER_DST,
        );

        let buffer_b = buffer_manager.create_buffer(
            device_context,
            "B",
            buffer_size,
            gpu_allocator::MemoryLocation::GpuOnly,
            vk::BufferUsageFlags::STORAGE_BUFFER | vk::BufferUsageFlags::TRANSFER_DST,
        );

        let init_descriptor_set =
            |descriptor_set: vk::DescriptorSet, input_buffer: &Buffer, output_buffer: &Buffer| {
                let base_buffer_info = vk::DescriptorBufferInfo::default()
                    .offset(0)
                    .range(vk::WHOLE_SIZE);

                let input_buffer_info = [base_buffer_info.clone().buffer(input_buffer.handle)];
                let output_buffer_info = [base_buffer_info.clone().buffer(output_buffer.handle)];

                let base_info = vk::WriteDescriptorSet::default()
                    .dst_set(descriptor_set)
                    .descriptor_type(vk::DescriptorType::STORAGE_BUFFER);

                let input_binding_write_info = base_info
                    .clone()
                    .dst_binding(INPUT_BINDING)
                    .buffer_info(&input_buffer_info);

                let output_binding_write_info = base_info
                    .clone()
                    .dst_binding(OUTPUT_BINDING)
                    .buffer_info(&output_buffer_info);

                unsafe {
                    device_context.logical_device.update_descriptor_sets(
                        &[input_binding_write_info, output_binding_write_info],
                        &[],
                    )
                };
            };

        init_descriptor_set(forwards_set, &buffer_a, &buffer_b);
        init_descriptor_set(backwards_set, &buffer_b, &buffer_a);

        {
            let mut staging_buffer = buffer_manager.create_buffer(
                &device_context,
                "Staging",
                buffer_size,
                gpu_allocator::MemoryLocation::CpuToGpu,
                vk::BufferUsageFlags::TRANSFER_SRC,
            );

            let particles = populate_particles();
            let particle_bytes: &[u8] = bytemuck::cast_slice(&particles);

            staging_buffer.write_from_slice(particle_bytes);

            Self::upload_staging_buffer(device_context, &staging_buffer, &buffer_a, buffer_size);

            buffer_manager.destroy_buffer(device_context, staging_buffer);
        }

        Storage {
            descriptor_pool,

            buffer_a,
            buffer_b,
            descriptor_set_layout,
            forwards_set,
            backwards_set,
        }
    }

    fn upload_staging_buffer(
        device_context: &DeviceContext,
        staging_buffer: &Buffer,
        buffer_a: &Buffer,
        size: u64,
    ) {
        let command_pool =
            device_context.create_command_pool(vk::CommandPoolCreateFlags::TRANSIENT);

        let command_buffer = device_context.allocate_command_buffers(command_pool, 1)[0];

        let info = vk::CommandBufferBeginInfo::default()
            .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT);

        unsafe {
            device_context
                .logical_device
                .begin_command_buffer(command_buffer, &info)
                .unwrap();

            let regions = [vk::BufferCopy::default().size(size)];

            device_context.logical_device.cmd_copy_buffer(
                command_buffer,
                staging_buffer.handle,
                buffer_a.handle,
                &regions,
            );

            device_context
                .logical_device
                .end_command_buffer(command_buffer)
                .unwrap();

            let command_buffers = [command_buffer];
            let submit = vk::SubmitInfo::default().command_buffers(&command_buffers);

            device_context
                .logical_device
                .queue_submit(device_context.queue, &[submit], vk::Fence::null())
                .unwrap();

            device_context
                .logical_device
                .queue_wait_idle(device_context.queue)
                .unwrap();

            device_context
                .logical_device
                .destroy_command_pool(command_pool, None);
        }
    }

    pub fn descriptor_set_from_direction(&self, direction: Direction) -> vk::DescriptorSet {
        match direction {
            Direction::Forward => self.forwards_set,
            Direction::Backward => self.backwards_set,
        }
    }

    pub fn destroy(self, device_context: &DeviceContext, buffer_manager: &mut BufferManager) {
        buffer_manager.destroy_buffer(device_context, self.buffer_a);
        buffer_manager.destroy_buffer(device_context, self.buffer_b);

        unsafe {
            device_context
                .logical_device
                .destroy_descriptor_set_layout(self.descriptor_set_layout, None);

            device_context
                .logical_device
                .destroy_descriptor_pool(self.descriptor_pool, None);
        }
    }
}
