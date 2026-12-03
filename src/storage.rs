use ash::vk;
use bytemuck::{Pod, Zeroable};

use crate::{
    buffer_manager::{Buffer, BufferManager, BufferRecipe}, device_context::DeviceContext, processor::Direction,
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

fn populate(
    device_context: &DeviceContext,
    buffer_manager: &mut BufferManager,
    particles_buffer: &Buffer,
    populations_buffer: &Buffer,
) {
    let mut particles = vec![Particle::zeroed(); TOTAL_CAPACITY as usize];
    let populations = vec![INITIAL_FILL; TOTAL_CELL_COUNT as usize];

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

    let staging_buffer_recipe = BufferRecipe {
        usage: vk::BufferUsageFlags::TRANSFER_SRC,
        allocation_info: vk_mem::AllocationCreateInfo {
            usage: vk_mem::MemoryUsage::AutoPreferHost,
            flags: vk_mem::AllocationCreateFlags::HOST_ACCESS_SEQUENTIAL_WRITE,
            ..Default::default()
        },
    };

    let mut particles_staging_buffer =
        buffer_manager.create_buffer::<Particle>(&staging_buffer_recipe, particles_buffer.length);
    let mut population_staging_buffer =
        buffer_manager.create_buffer::<u32>(&staging_buffer_recipe, populations_buffer.length);

    buffer_manager.write_to_buffer_from_slice(
        &mut particles_staging_buffer,
        bytemuck::cast_slice(&particles),
    );
    buffer_manager.write_to_buffer_from_slice(
        &mut population_staging_buffer,
        bytemuck::cast_slice(&populations),
    );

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
            particles_buffer.handle,
            &[vk::BufferCopy::default().size(particles_buffer.size)],
        );
        device_context.logical_device.cmd_copy_buffer(
            command_buffer,
            population_staging_buffer.handle,
            populations_buffer.handle,
            &[vk::BufferCopy::default().size(populations_buffer.size)],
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

    buffer_manager.destroy_buffer(particles_staging_buffer);
    buffer_manager.destroy_buffer(population_staging_buffer);
}

pub struct Buffers {
    pub particles_a: Buffer,
    pub particles_b: Buffer,
    pub cell_populations_a: Buffer,
    pub cell_populations_b: Buffer,

    pub migrations: Buffer,
}

impl Buffers {
    pub fn destroy(self, buffer_manager: &mut BufferManager) {
        buffer_manager.destroy_buffer(self.particles_a);
        buffer_manager.destroy_buffer(self.cell_populations_a);
        buffer_manager.destroy_buffer(self.particles_b);
        buffer_manager.destroy_buffer(self.cell_populations_b);
        buffer_manager.destroy_buffer(self.migrations);
    }
}

pub struct Storage {
    pub buffers: Buffers,

    pub fixed_layout: vk::DescriptorSetLayout,
    pub fixed_set: vk::DescriptorSet,

    pub ping_pong_layout: vk::DescriptorSetLayout,
    pub forwards_set: vk::DescriptorSet,
    pub backwards_set: vk::DescriptorSet,

    pub descriptor_pool: vk::DescriptorPool,
}

impl Storage {
    pub fn create(device_context: &DeviceContext, buffer_manager: &mut BufferManager) -> Self {
        let storage_buffer_recipe = BufferRecipe {
            usage: vk::BufferUsageFlags::STORAGE_BUFFER | vk::BufferUsageFlags::TRANSFER_DST,
            allocation_info: vk_mem::AllocationCreateInfo {
                required_flags: vk::MemoryPropertyFlags::DEVICE_LOCAL,
                ..Default::default()
            },
        };

        let buffers = Buffers {
            particles_a: buffer_manager
                .create_buffer::<Particle>(&storage_buffer_recipe, TOTAL_CAPACITY as u64),
            particles_b: buffer_manager
                .create_buffer::<Particle>(&storage_buffer_recipe, TOTAL_CAPACITY as u64),

            cell_populations_a: buffer_manager
                .create_buffer::<u32>(&storage_buffer_recipe, TOTAL_CELL_COUNT as u64),
            cell_populations_b: buffer_manager
                .create_buffer::<u32>(&storage_buffer_recipe, TOTAL_CELL_COUNT as u64),

            migrations: buffer_manager
                .create_buffer::<u32>(&storage_buffer_recipe, TOTAL_CELL_COUNT as u64),
        };

        populate(
            device_context,
            buffer_manager,
            &buffers.particles_a,
            &buffers.cell_populations_a,
        );

        let (ping_pong_layout, fixed_layout) = Self::create_set_layouts(device_context);

        let (descriptor_pool, forwards_set, backwards_set, fixed_set) =
            Self::create_sets(device_context, ping_pong_layout, fixed_layout, &buffers);

        Storage {
            descriptor_pool,
            buffers,

            ping_pong_layout,
            forwards_set,
            backwards_set,

            fixed_layout,
            fixed_set,
        }
    }

    fn create_set_layouts(
        device_context: &DeviceContext,
    ) -> (vk::DescriptorSetLayout, vk::DescriptorSetLayout) {
        let storage_buffer_binding = vk::DescriptorSetLayoutBinding::default()
            .descriptor_count(1)
            .descriptor_type(vk::DescriptorType::STORAGE_BUFFER);

        let ping_pong = Self::create_descriptor_set_layout(
            device_context,
            std::array::from_fn::<_, 4, _>(|i| {
                storage_buffer_binding
                    .stage_flags(vk::ShaderStageFlags::COMPUTE | vk::ShaderStageFlags::VERTEX)
                    .binding(i as u32)
            }),
        );

        let fixed = Self::create_descriptor_set_layout(
            device_context,
            std::array::from_fn::<_, 2, _>(|i| {
                storage_buffer_binding
                    .stage_flags(vk::ShaderStageFlags::COMPUTE)
                    .binding(i as u32)
            }),
        );

        (ping_pong, fixed)
    }

    fn create_sets(
        device_context: &DeviceContext,
        ping_pong_layout: vk::DescriptorSetLayout,
        fixed_layout: vk::DescriptorSetLayout,
        buffers: &Buffers,
    ) -> (
        vk::DescriptorPool,
        vk::DescriptorSet,
        vk::DescriptorSet,
        vk::DescriptorSet,
    ) {
        let descriptor_pool = Self::create_descriptor_pool(device_context, 3, 10);

        let [forwards_set, backwards_set, fixed_set] = device_context
            .allocate_descriptor_sets(
                descriptor_pool,
                &[ping_pong_layout, ping_pong_layout, fixed_layout],
            )
            .try_into()
            .unwrap();

        Self::write_storage_buffers(
            device_context,
            forwards_set,
            &[
                &buffers.particles_a,
                &buffers.cell_populations_a,
                &buffers.particles_b,
                &buffers.cell_populations_b,
            ],
        );
        Self::write_storage_buffers(
            device_context,
            backwards_set,
            &[
                &buffers.particles_b,
                &buffers.cell_populations_b,
                &buffers.particles_a,
                &buffers.cell_populations_a,
            ],
        );
        Self::write_storage_buffers(
            device_context,
            fixed_set,
            &[&buffers.migrations],
        );

        (descriptor_pool, forwards_set, backwards_set, fixed_set)
    }

    fn create_descriptor_set_layout<const N: usize>(
        device_context: &DeviceContext,
        bindings: [vk::DescriptorSetLayoutBinding; N],
    ) -> vk::DescriptorSetLayout {
        unsafe {
            let create_info = vk::DescriptorSetLayoutCreateInfo::default().bindings(&bindings);

            device_context
                .logical_device
                .create_descriptor_set_layout(&create_info, None)
                .unwrap()
        }
    }

    fn create_descriptor_pool(
        device_context: &DeviceContext,
        max_sets: u32,
        storage_buffer_count: u32,
    ) -> vk::DescriptorPool {
        let pool_sizes = [vk::DescriptorPoolSize::default()
            .ty(vk::DescriptorType::STORAGE_BUFFER)
            .descriptor_count(storage_buffer_count)];

        unsafe {
            device_context
                .logical_device
                .create_descriptor_pool(
                    &vk::DescriptorPoolCreateInfo::default()
                        .max_sets(max_sets)
                        .pool_sizes(&pool_sizes),
                    None,
                )
                .unwrap()
        }
    }

    fn write_storage_buffers(
        device_context: &DeviceContext,
        descriptor_set: vk::DescriptorSet,
        buffers: &[&Buffer],
    ) {
        let infos: Vec<_> = buffers
            .iter()
            .map(|buffer| {
                [vk::DescriptorBufferInfo::default()
                    .buffer(buffer.handle)
                    .offset(0)
                    .range(vk::WHOLE_SIZE)]
            })
            .collect();

        let writes: Vec<_> = infos
            .iter()
            .enumerate()
            .map(|(binding, info)| {
                vk::WriteDescriptorSet::default()
                    .dst_set(descriptor_set)
                    .dst_binding(binding as u32)
                    .descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
                    .buffer_info(info)
            })
            .collect();

        unsafe {
            device_context
                .logical_device
                .update_descriptor_sets(&writes, &[]);
        }
    }

    pub fn destroy(self, device_context: &DeviceContext, buffer_manager: &mut BufferManager) {
        self.buffers.destroy(buffer_manager);

        unsafe {
            device_context
                .logical_device
                .destroy_descriptor_set_layout(self.ping_pong_layout, None);

            device_context
                .logical_device
                .destroy_descriptor_set_layout(self.fixed_layout, None);

            device_context
                .logical_device
                .destroy_descriptor_pool(self.descriptor_pool, None);
        }
    }
}
