use ash::vk;
use bytemuck::{Pod, Zeroable};

use crate::{
    buffer_manager::{Buffer, BufferManager},
    device_context::DeviceContext,
    processor::Direction,
};

pub const PARTICLE_VISUAL_SIZE: f32 = 1.0;
pub const INTERACTION_RADIUS: f32 = 12.0;
pub const CELL_SIZE: f32 = 32.0;
pub const CELL_CAPACITY: u32 = 128;
pub const GRID_LENGTH: u32 = 20;
pub const WORLD_SIZE: f32 = GRID_LENGTH as f32 * CELL_SIZE;
pub const TOTAL_CELL_COUNT: u32 = GRID_LENGTH * GRID_LENGTH;
pub const TOTAL_CAPACITY: u32 = TOTAL_CELL_COUNT * CELL_CAPACITY;

const INITIAL_FILL: u32 = CELL_CAPACITY / 4 * 2;

const TOTAL_PARTICLES: u32 = TOTAL_CELL_COUNT * INITIAL_FILL;

#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
struct Particle {
    position: [f32; 2],
    velocity: [f32; 2],
}

fn populate_cells() -> (Vec<Particle>, Vec<u32>) {
    let mut particles = vec![Particle::zeroed(); TOTAL_CAPACITY as usize];
    let counts = vec![INITIAL_FILL; TOTAL_CELL_COUNT as usize];

    for cell_y in 0..GRID_LENGTH {
        for cell_x in 0..GRID_LENGTH {
            let cell_index = cell_y * GRID_LENGTH + cell_x;

            for slot in 0..INITIAL_FILL {
                particles[(cell_index * CELL_CAPACITY + slot) as usize] = Particle {
                    position: [
                        (cell_x as f32 + rand::random_range(0.0..1.0)) * CELL_SIZE,
                        (cell_y as f32 + rand::random_range(0.0..1.0)) * CELL_SIZE,
                    ],
                    velocity: [0.0, 0.0],
                };
            }
        }
    }
    (particles, counts)
}

pub struct Storage {
    pub particles_buffer_a: Buffer,
    pub counts_buffer_a: Buffer,
    pub particles_buffer_b: Buffer,
    pub counts_buffer_b: Buffer,
    pub arrival_counts_buffer: Buffer,

    pub descriptor_set_layout: vk::DescriptorSetLayout,
    pub forwards_set: vk::DescriptorSet,
    pub backwards_set: vk::DescriptorSet,

    pub descriptor_pool: vk::DescriptorPool,
}

impl Storage {
    pub fn output_counts_from_direction(&self, direction: Direction) -> &Buffer {
        match direction {
            Direction::Forward => &self.counts_buffer_b,
            Direction::Backward => &self.counts_buffer_a,
        }
    }
    pub fn create(device_context: &DeviceContext, buffer_manager: &mut BufferManager) -> Self {
        let descriptor_pool_sizes = [vk::DescriptorPoolSize::default()
            .ty(vk::DescriptorType::STORAGE_BUFFER)
            .descriptor_count(10)];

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

        const INPUT_PARTICLES_BINDING: u32 = 0;
        const INPUT_COUNTS_BINDING: u32 = 1;
        const OUTPUT_PARTICLES_BINDING: u32 = 2;
        const OUTPUT_COUNTS_BINDING: u32 = 3;
        const ARRIVAL_COUNTS_BINDING: u32 = 4;

        let base_layout_binding = vk::DescriptorSetLayoutBinding::default()
            .descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
            .descriptor_count(1)
            .stage_flags(vk::ShaderStageFlags::COMPUTE | vk::ShaderStageFlags::VERTEX);

        let bindings = [
            base_layout_binding.binding(INPUT_PARTICLES_BINDING),
            base_layout_binding.binding(INPUT_COUNTS_BINDING),
            base_layout_binding.binding(OUTPUT_PARTICLES_BINDING),
            base_layout_binding.binding(OUTPUT_COUNTS_BINDING),
            base_layout_binding.binding(ARRIVAL_COUNTS_BINDING),
        ];

        let descriptor_set_layout = device_context.create_descriptor_set_layout(
            &vk::DescriptorSetLayoutCreateInfo::default().bindings(&bindings),
        );

        let layouts = [descriptor_set_layout, descriptor_set_layout];
        let [forwards_set, backwards_set] = device_context
            .allocate_descriptor_sets(descriptor_pool, &layouts)
            .try_into()
            .unwrap();

        let particle_buffer_size: u64 = TOTAL_CAPACITY as u64 * size_of::<Particle>() as u64;
        let counts_buffer_size: u64 = TOTAL_CELL_COUNT as u64 * size_of::<u32>() as u64;

        let particles_buffer_a = buffer_manager.create_buffer(
            particle_buffer_size,
            vk::BufferUsageFlags::STORAGE_BUFFER | vk::BufferUsageFlags::TRANSFER_DST,
            vk_mem::AllocationCreateInfo {
                required_flags: vk::MemoryPropertyFlags::DEVICE_LOCAL,
                ..Default::default()
            },
        );

        let counts_buffer_a = buffer_manager.create_buffer(
            counts_buffer_size,
            vk::BufferUsageFlags::STORAGE_BUFFER | vk::BufferUsageFlags::TRANSFER_DST,
            vk_mem::AllocationCreateInfo {
                required_flags: vk::MemoryPropertyFlags::DEVICE_LOCAL,
                ..Default::default()
            },
        );

        let particles_buffer_b = buffer_manager.create_buffer(
            particle_buffer_size,
            vk::BufferUsageFlags::STORAGE_BUFFER | vk::BufferUsageFlags::TRANSFER_DST,
            vk_mem::AllocationCreateInfo {
                required_flags: vk::MemoryPropertyFlags::DEVICE_LOCAL,
                ..Default::default()
            },
        );

        let counts_buffer_b = buffer_manager.create_buffer(
            counts_buffer_size,
            vk::BufferUsageFlags::STORAGE_BUFFER | vk::BufferUsageFlags::TRANSFER_DST,
            vk_mem::AllocationCreateInfo {
                required_flags: vk::MemoryPropertyFlags::DEVICE_LOCAL,
                ..Default::default()
            },
        );

        let arrival_counts_buffer = buffer_manager.create_buffer(
            counts_buffer_size,
            vk::BufferUsageFlags::STORAGE_BUFFER | vk::BufferUsageFlags::TRANSFER_DST,
            vk_mem::AllocationCreateInfo {
                required_flags: vk::MemoryPropertyFlags::DEVICE_LOCAL,
                ..Default::default()
            },
        );

        let init_descriptor_set =
            |descriptor_set: vk::DescriptorSet,
             input_particles_buffer: &Buffer,
             input_counts_buffer: &Buffer,
             output_particles_buffer: &Buffer,
             output_counts_buffer: &Buffer| {
                let base_buffer_info = vk::DescriptorBufferInfo::default()
                    .offset(0)
                    .range(vk::WHOLE_SIZE);

                let base_write_info = vk::WriteDescriptorSet::default()
                    .dst_set(descriptor_set)
                    .descriptor_type(vk::DescriptorType::STORAGE_BUFFER);

                unsafe {
                    device_context.logical_device.update_descriptor_sets(
                        &[
                            base_write_info
                                .dst_binding(INPUT_PARTICLES_BINDING)
                                .buffer_info(&[
                                    base_buffer_info.buffer(input_particles_buffer.handle)
                                ]),
                            base_write_info
                                .dst_binding(INPUT_COUNTS_BINDING)
                                .buffer_info(
                                    &[base_buffer_info.buffer(input_counts_buffer.handle)],
                                ),
                            base_write_info
                                .dst_binding(OUTPUT_PARTICLES_BINDING)
                                .buffer_info(&[
                                    base_buffer_info.buffer(output_particles_buffer.handle)
                                ]),
                            base_write_info
                                .dst_binding(OUTPUT_COUNTS_BINDING)
                                .buffer_info(&[
                                    base_buffer_info.buffer(output_counts_buffer.handle)
                                ]),
                            base_write_info
                                .dst_binding(ARRIVAL_COUNTS_BINDING)
                                .buffer_info(&[
                                    base_buffer_info.buffer(arrival_counts_buffer.handle)
                                ]),
                        ],
                        &[],
                    )
                };
            };

        init_descriptor_set(
            forwards_set,
            &particles_buffer_a,
            &counts_buffer_a,
            &particles_buffer_b,
            &counts_buffer_b,
        );
        init_descriptor_set(
            backwards_set,
            &particles_buffer_b,
            &counts_buffer_b,
            &particles_buffer_a,
            &counts_buffer_a,
        );

        let (particles, counts) = populate_cells();

        let allocation_info = vk_mem::AllocationCreateInfo {
            usage: vk_mem::MemoryUsage::AutoPreferHost,
            flags: vk_mem::AllocationCreateFlags::HOST_ACCESS_SEQUENTIAL_WRITE,
            ..Default::default()
        };

        let mut particle_staging = buffer_manager.create_buffer(
            particle_buffer_size,
            vk::BufferUsageFlags::TRANSFER_SRC,
            allocation_info.clone(),
        );
        let mut counts_staging = buffer_manager.create_buffer(
            counts_buffer_size,
            vk::BufferUsageFlags::TRANSFER_SRC,
            allocation_info.clone(),
        );

        buffer_manager
            .write_to_buffer_from_slice(&mut particle_staging, bytemuck::cast_slice(&particles));
        buffer_manager
            .write_to_buffer_from_slice(&mut counts_staging, bytemuck::cast_slice(&counts));

        Self::upload_staging_buffer(
            device_context,
            &particle_staging,
            &counts_staging,
            &particles_buffer_a,
            &counts_buffer_a,
            particle_buffer_size,
            counts_buffer_size,
        );

        buffer_manager.destroy_buffer(particle_staging);
        buffer_manager.destroy_buffer(counts_staging);

        Storage {
            descriptor_pool,
            arrival_counts_buffer,
            particles_buffer_a,
            counts_buffer_a,
            particles_buffer_b,
            counts_buffer_b,
            descriptor_set_layout,
            forwards_set,
            backwards_set,
        }
    }

    fn upload_staging_buffer(
        device_context: &DeviceContext,
        particles_staging_buffer: &Buffer,
        counts_staging_buffer: &Buffer,
        particles_buffer_a: &Buffer,
        counts_buffer_a: &Buffer,
        particles_buffer_size: u64,
        counts_buffer_size: u64,
    ) {
        unsafe {
            let command_pool =
                device_context.create_command_pool(vk::CommandPoolCreateFlags::TRANSIENT);

            let command_buffer = device_context.allocate_command_buffers(command_pool, 1)[0];

            device_context
                .logical_device
                .begin_command_buffer(
                    command_buffer,
                    &vk::CommandBufferBeginInfo::default()
                        .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT),
                )
                .unwrap();

            device_context.logical_device.cmd_copy_buffer(
                command_buffer,
                particles_staging_buffer.handle,
                particles_buffer_a.handle,
                &[vk::BufferCopy::default().size(particles_buffer_size)],
            );
            device_context.logical_device.cmd_copy_buffer(
                command_buffer,
                counts_staging_buffer.handle,
                counts_buffer_a.handle,
                &[vk::BufferCopy::default().size(counts_buffer_size)],
            );

            device_context
                .logical_device
                .end_command_buffer(command_buffer)
                .unwrap();

            device_context
                .logical_device
                .queue_submit(
                    device_context.queue,
                    &[vk::SubmitInfo::default().command_buffers(&[command_buffer])],
                    vk::Fence::null(),
                )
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
        buffer_manager.destroy_buffer(self.particles_buffer_a);
        buffer_manager.destroy_buffer(self.counts_buffer_a);
        buffer_manager.destroy_buffer(self.particles_buffer_b);
        buffer_manager.destroy_buffer(self.counts_buffer_b);
        buffer_manager.destroy_buffer(self.arrival_counts_buffer);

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
