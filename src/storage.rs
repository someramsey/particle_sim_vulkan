use ash::vk;
use bytemuck::{Pod, Zeroable};
use glam::Vec2;

use crate::{
    buffer_manager::{Buffer, BufferManager, BufferRecipe},
    device_context::DeviceContext,
};

pub const SIM_DELTATIME: f32 = 1.0 / 60.0;

pub const PARTICLE_TYPE_AMOUNT: u32 = 4;
pub const PARTICLE_BODY_RADIUS: f32 = 1.0; //in world units
pub const PARTICLE_BODY_REPULSION_STRENGTH: f32 = 100.0;
pub const PARTICLE_BODY_REPULSION_INNER_RANGE: f32 = PARTICLE_BODY_RADIUS - 0.05;
pub const PARTICLE_BODY_REPULSION_OUTER_RANGE: f32 = 2.0 * PARTICLE_BODY_RADIUS;

pub const PARTICLE_POLES_AMOUNT: u32 = 4; //must match the shader
pub const PARTICLE_POLES_FORCE_OUTER_RANGE: f32 = 7.0; //should be below cell width
pub const PARTICLE_POLES_FORCE_INNER_RANGE: f32 = 0.07;

pub const CELL_WIDTH: f32 = PARTICLE_BODY_RADIUS * 12.0;
pub const CELL_CAPACITY: u32 = 96; //must match the shader
pub const GRID_CELLS: u32 = 30; //amount of cells for one axis

pub const GRID_WIDTH: f32 = GRID_CELLS as f32 * CELL_WIDTH;
pub const TOTAL_CELL_COUNT: u32 = GRID_CELLS * GRID_CELLS;
pub const TOTAL_CAPACITY: u32 = TOTAL_CELL_COUNT * CELL_CAPACITY;
const _TOTAL_PARTICLES: u32 = TOTAL_CELL_COUNT * INITIAL_FILL;

const INITIAL_FILL: u32 = 15;
const FORCE_MATRIX_SIZE: u32 =
    PARTICLE_TYPE_AMOUNT * PARTICLE_TYPE_AMOUNT * PARTICLE_POLES_AMOUNT * PARTICLE_POLES_AMOUNT;

#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
struct Particle {
    position: [f32; 2],
    velocity: [f32; 2],
    rotation: f32,
    angular_velocity: f32,
    kind: u32,
}

fn populate(
    device_context: &DeviceContext,
    buffer_manager: &mut BufferManager,
    particles_buffer: &Buffer,
    populations_buffer: &Buffer,
    force_matrix_buffer: &Buffer,
    pole_offsets_buffer: &Buffer,
) {
    let mut particles = vec![Particle::zeroed(); TOTAL_CAPACITY as usize];
    let populations = vec![INITIAL_FILL; TOTAL_CELL_COUNT as usize];

    for cell_y in 0..GRID_CELLS {
        for cell_x in 0..GRID_CELLS {
            let cell_index = cell_y * GRID_CELLS + cell_x;

            for slot in 0..INITIAL_FILL {
                particles[(cell_index * CELL_CAPACITY + slot) as usize] = Particle {
                    position: [
                        (cell_x as f32 + rand::random_range(0.0..1.0)) * CELL_WIDTH,
                        (cell_y as f32 + rand::random_range(0.0..1.0)) * CELL_WIDTH,
                    ],
                    velocity: [0.0, 0.0],
                    rotation: 0.0,
                    angular_velocity: 0.0,
                    kind: rand::random_range(0..PARTICLE_TYPE_AMOUNT),
                };
            }
        }
    }

    let force_matrix = {
        let mut matrix: Vec<f32> = vec![0.0; FORCE_MATRIX_SIZE as usize];

        let mut attraction = |type_a, pole_a, type_b, pole_b, strength| {
            matrix[(((type_a * PARTICLE_TYPE_AMOUNT + type_b) * PARTICLE_POLES_AMOUNT + pole_a)
                * PARTICLE_POLES_AMOUNT
                + pole_b) as usize] = strength;
            matrix[(((type_b * PARTICLE_TYPE_AMOUNT + type_a) * PARTICLE_POLES_AMOUNT + pole_b)
                * PARTICLE_POLES_AMOUNT
                + pole_a) as usize] = strength;
        };

        attraction(0, 0, 0, 0, -9.0);
        attraction(0, 0, 0, 2, -9.0);
        attraction(0, 2, 0, 2, -9.0);

        attraction(1, 0, 1, 0, -9.0);
        attraction(1, 0, 1, 2, -9.0);
        attraction(1, 2, 1, 2, -9.0);

        attraction(0, 0, 1, 2, 20.0);
        attraction(0, 2, 1, 0, 20.0);

        matrix
    };

    let pole_offsets: [Vec2; PARTICLE_POLES_AMOUNT as usize] = std::array::from_fn(|k| {
        let angle = std::f32::consts::TAU * k as f32 / PARTICLE_POLES_AMOUNT as f32;
        Vec2::from_angle(angle) * PARTICLE_BODY_RADIUS
    });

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
    let mut force_matrix_staging_buffer =
        buffer_manager.create_buffer::<f32>(&staging_buffer_recipe, force_matrix_buffer.length);
    let mut pole_offsets_staging_buffer =
        buffer_manager.create_buffer::<Vec2>(&staging_buffer_recipe, pole_offsets_buffer.length);

    buffer_manager.write_to_buffer_from_slice(
        &mut particles_staging_buffer,
        bytemuck::cast_slice(&particles),
    );
    buffer_manager.write_to_buffer_from_slice(
        &mut population_staging_buffer,
        bytemuck::cast_slice(&populations),
    );
    buffer_manager.write_to_buffer_from_slice(
        &mut force_matrix_staging_buffer,
        bytemuck::cast_slice(&force_matrix),
    );

    buffer_manager.write_to_buffer_from_slice(
        &mut pole_offsets_staging_buffer,
        bytemuck::cast_slice(&pole_offsets),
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

        device_context.logical_device.cmd_copy_buffer(
            command_buffer,
            force_matrix_staging_buffer.handle,
            force_matrix_buffer.handle,
            &[vk::BufferCopy::default().size(force_matrix_buffer.size)],
        );

        device_context.logical_device.cmd_copy_buffer(
            command_buffer,
            pole_offsets_staging_buffer.handle,
            pole_offsets_buffer.handle,
            &[vk::BufferCopy::default().size(pole_offsets_buffer.size)],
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
    buffer_manager.destroy_buffer(force_matrix_staging_buffer);
    buffer_manager.destroy_buffer(pole_offsets_staging_buffer);
}

pub struct Buffers {
    pub particles_a: Buffer,
    pub particles_b: Buffer,
    pub cell_populations_a: Buffer,
    pub cell_populations_b: Buffer,

    pub migrations: Buffer, //count of particles trying to migrate into the cell
    pub force_matrix: Buffer, //attraction forces of particle pole interactions
    pub poles_offsets: Buffer,
}

impl Buffers {
    pub fn destroy(self, buffer_manager: &mut BufferManager) {
        buffer_manager.destroy_buffer(self.particles_a);
        buffer_manager.destroy_buffer(self.cell_populations_a);
        buffer_manager.destroy_buffer(self.particles_b);
        buffer_manager.destroy_buffer(self.cell_populations_b);
        buffer_manager.destroy_buffer(self.migrations);
        buffer_manager.destroy_buffer(self.force_matrix);
        buffer_manager.destroy_buffer(self.poles_offsets);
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
    pub fn new(device_context: &DeviceContext, buffer_manager: &mut BufferManager) -> Self {
        let gpu_only = vk_mem::AllocationCreateInfo {
            required_flags: vk::MemoryPropertyFlags::DEVICE_LOCAL,
            ..Default::default()
        };

        let storage_buffer_recipe = BufferRecipe {
            usage: vk::BufferUsageFlags::STORAGE_BUFFER | vk::BufferUsageFlags::TRANSFER_DST,
            allocation_info: gpu_only.clone(),
        };

        let uniform_buffer_recipe = BufferRecipe {
            usage: vk::BufferUsageFlags::UNIFORM_BUFFER | vk::BufferUsageFlags::TRANSFER_DST,
            allocation_info: gpu_only.clone(),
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

            force_matrix: buffer_manager
                .create_buffer::<f32>(&storage_buffer_recipe, FORCE_MATRIX_SIZE as u64),

            poles_offsets: buffer_manager
                .create_buffer::<Vec2>(&uniform_buffer_recipe, PARTICLE_POLES_AMOUNT as u64),
        };

        populate(
            device_context,
            buffer_manager,
            &buffers.particles_a,
            &buffers.cell_populations_a,
            &buffers.force_matrix,
            &buffers.poles_offsets,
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
        let base_storage_buffer_binding = vk::DescriptorSetLayoutBinding::default()
            .descriptor_count(1)
            .descriptor_type(vk::DescriptorType::STORAGE_BUFFER);

        let base_uniform_buffer_binding = vk::DescriptorSetLayoutBinding::default()
            .descriptor_count(1)
            .descriptor_type(vk::DescriptorType::UNIFORM_BUFFER);

        let ping_pong = Self::create_descriptor_set_layout(
            device_context,
            std::array::from_fn::<_, 4, _>(|i| {
                base_storage_buffer_binding
                    .stage_flags(vk::ShaderStageFlags::COMPUTE | vk::ShaderStageFlags::VERTEX)
                    .binding(i as u32)
            }),
        );

        let fixed = Self::create_descriptor_set_layout(
            device_context,
            [
                base_storage_buffer_binding
                    .stage_flags(vk::ShaderStageFlags::COMPUTE)
                    .binding(0),
                base_storage_buffer_binding
                    .stage_flags(vk::ShaderStageFlags::COMPUTE)
                    .binding(1),
                base_uniform_buffer_binding
                    .stage_flags(vk::ShaderStageFlags::COMPUTE | vk::ShaderStageFlags::FRAGMENT)
                    .binding(2),
            ],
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
        let descriptor_pool = Self::create_descriptor_pool(device_context, 3, 10, 1);

        let [forwards_set, backwards_set, fixed_set] = device_context
            .allocate_descriptor_sets(
                descriptor_pool,
                &[ping_pong_layout, ping_pong_layout, fixed_layout],
            )
            .try_into()
            .unwrap();

        use vk::DescriptorType as dt;

        Self::write_buffers_onto_descriptor(
            device_context,
            forwards_set,
            &[
                (&buffers.particles_a, dt::STORAGE_BUFFER),
                (&buffers.cell_populations_a, dt::STORAGE_BUFFER),
                (&buffers.particles_b, dt::STORAGE_BUFFER),
                (&buffers.cell_populations_b, dt::STORAGE_BUFFER),
            ],
        );
        Self::write_buffers_onto_descriptor(
            device_context,
            backwards_set,
            &[
                (&buffers.particles_b, dt::STORAGE_BUFFER),
                (&buffers.cell_populations_b, dt::STORAGE_BUFFER),
                (&buffers.particles_a, dt::STORAGE_BUFFER),
                (&buffers.cell_populations_a, dt::STORAGE_BUFFER),
            ],
        );
        Self::write_buffers_onto_descriptor(
            device_context,
            fixed_set,
            &[
                (&buffers.migrations, dt::STORAGE_BUFFER),
                (&buffers.force_matrix, dt::STORAGE_BUFFER),
                (&buffers.poles_offsets, dt::UNIFORM_BUFFER),
            ],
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
        uniform_buffer_count: u32,
    ) -> vk::DescriptorPool {
        let pool_sizes = [
            vk::DescriptorPoolSize::default()
                .ty(vk::DescriptorType::STORAGE_BUFFER)
                .descriptor_count(storage_buffer_count),
            vk::DescriptorPoolSize::default()
                .ty(vk::DescriptorType::UNIFORM_BUFFER)
                .descriptor_count(uniform_buffer_count),
        ];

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

    fn write_buffers_onto_descriptor(
        device_context: &DeviceContext,
        descriptor_set: vk::DescriptorSet,
        buffers: &[(&Buffer, vk::DescriptorType)],
    ) {
        let infos: Vec<_> = buffers
            .into_iter()
            .map(|(buffer, descriptor_type)| {
                let info = [vk::DescriptorBufferInfo::default()
                    .buffer(buffer.handle)
                    .offset(0)
                    .range(vk::WHOLE_SIZE)];

                (info, *descriptor_type)
            })
            .collect();

        let writes: Vec<_> = infos
            .iter()
            .enumerate()
            .map(|(binding, (info, descriptor_type))| {
                vk::WriteDescriptorSet::default()
                    .dst_set(descriptor_set)
                    .dst_binding(binding as u32)
                    .descriptor_type(*descriptor_type)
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
