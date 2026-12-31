use std::{
    fs::File,
    io::{Read, Write},
    ops::RangeInclusive,
    path::PathBuf,
};

use anyhow::{Context, bail};
use ash::vk;
use bytemuck::{Pod, Zeroable};
use glam::Vec2;

use crate::{
    buffer_manager::{Buffer, BufferManager, BufferRecipe},
    camera::Camera,
    device_context::DeviceContext,
};

pub const SIM_DELTATIME: f32 = 1.0 / 60.0;

pub const GRID_CELLS_LIMITS: RangeInclusive<u32> = 4..=2048;
pub const PARTICLE_TYPE_LIMITS: RangeInclusive<u32> = 1..=128;

pub const PARTICLE_TYPE_AMOUNT: u32 = 4;
pub const PARTICLE_BODY_RADIUS: f32 = 1.0;
pub const PARTICLE_BODY_REPULSION_STRENGTH: f32 = 100.0;
pub const PARTICLE_BODY_REPULSION_INNER_RANGE: f32 = PARTICLE_BODY_RADIUS - 0.05;
pub const PARTICLE_BODY_REPULSION_OUTER_RANGE: f32 = 2.0 * PARTICLE_BODY_RADIUS;

pub const PARTICLE_POLES_AMOUNT: u32 = 4; //sync with shader
pub const PARTICLE_POLES_FORCE_OUTER_RANGE: f32 = 7.0; //keep below cell width
pub const PARTICLE_POLES_FORCE_INNER_RANGE: f32 = 0.07;

pub const CELL_WIDTH: f32 = PARTICLE_BODY_RADIUS * 12.0;
pub const CELL_CAPACITY: u32 = 96;

const FORCE_MATRIX_SIZE: u32 =
    PARTICLE_TYPE_AMOUNT * PARTICLE_TYPE_AMOUNT * PARTICLE_POLES_AMOUNT * PARTICLE_POLES_AMOUNT;
const WORLD_SAVE_FILE: &str = "particle_sim.save";
const WORLD_SAVE_MAGIC: &[u8; 19] = b"PARTICLESIMULATION\0";
const WORLD_SAVE_VERSION: u32 = 1;

pub struct Simulation {
    pub camera: Camera,
    pub time_flow: TimeFlow,
    pub direction: Direction,

    pub grid_cells: u32,
    pub grid_width: f32,
    pub total_cell_count: u32,
    pub total_capacity: u32,

    pub descriptor_pool: vk::DescriptorPool,

    pub group_a: PingPongGroup,
    pub group_b: PingPongGroup,

    pub fixed_set: vk::DescriptorSet,
    pub migrations: Buffer,
}

#[derive(Copy, Clone)]
pub enum Direction {
    Forward,
    Backward,
}

impl Direction {
    pub fn invert(self) -> Self {
        match self {
            Direction::Forward => Direction::Backward,
            Direction::Backward => Direction::Forward,
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum TimeFlow {
    Paused,
    Running,
    Step,
}

pub struct PingPongGroup {
    pub particles_buffer: Buffer,
    pub cell_populations_buffer: Buffer,
    pub descriptor_set: vk::DescriptorSet,
}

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
    particles_buffers: [&Buffer; 2],
    populations_buffers: [&Buffer; 2],
    particles: &[Particle],
    populations: &[u32],
    force_matrix_buffer: &Buffer,
    pole_offsets_buffer: &Buffer,
) {
    let force_matrix = {
        let mut matrix: Vec<f32> = vec![-1.0; FORCE_MATRIX_SIZE as usize];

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
    
    let pole_offsets: [Vec2; PARTICLE_POLES_AMOUNT as usize] = std::array::from_fn(|index| {
        let angle = std::f32::consts::TAU * index as f32 / PARTICLE_POLES_AMOUNT as f32;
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

    let mut particles_staging_buffer = buffer_manager
        .create_buffer::<Particle>(&staging_buffer_recipe, particles_buffers[0].length);
    let mut population_staging_buffer =
        buffer_manager.create_buffer::<u32>(&staging_buffer_recipe, populations_buffers[0].length);
    let mut force_matrix_staging_buffer =
        buffer_manager.create_buffer::<f32>(&staging_buffer_recipe, force_matrix_buffer.length);
    let mut pole_offsets_staging_buffer =
        buffer_manager.create_buffer::<Vec2>(&staging_buffer_recipe, pole_offsets_buffer.length);

    buffer_manager.write_to_buffer_from_slice(
        &mut particles_staging_buffer,
        bytemuck::cast_slice(particles),
    );
    buffer_manager.write_to_buffer_from_slice(
        &mut population_staging_buffer,
        bytemuck::cast_slice(populations),
    );
    buffer_manager.write_to_buffer_from_slice(
        &mut force_matrix_staging_buffer,
        bytemuck::cast_slice(&force_matrix),
    );

    buffer_manager.write_to_buffer_from_slice(
        &mut pole_offsets_staging_buffer,
        bytemuck::cast_slice(&pole_offsets),
    );

    let command_pool = unsafe {
        let info = vk::CommandPoolCreateInfo::default()
            .flags(vk::CommandPoolCreateFlags::TRANSIENT)
            .queue_family_index(device_context.queue_family_index);

        device_context
            .logical_device
            .create_command_pool(&info, None)
            .unwrap()
    };

    let [command_buffer] = unsafe {
        let info = vk::CommandBufferAllocateInfo::default()
            .level(vk::CommandBufferLevel::PRIMARY)
            .command_pool(command_pool)
            .command_buffer_count(1);

        device_context
            .logical_device
            .allocate_command_buffers(&info)
            .unwrap()
    }
    .try_into()
    .unwrap();

    unsafe {
        device_context
            .logical_device
            .begin_command_buffer(
                command_buffer,
                &vk::CommandBufferBeginInfo::default()
                    .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT),
            )
            .unwrap();

        for particles_buffer in particles_buffers {
            device_context.logical_device.cmd_copy_buffer(
                command_buffer,
                particles_staging_buffer.handle,
                particles_buffer.handle,
                &[vk::BufferCopy::default().size(particles_buffer.size)],
            );
        }
        for populations_buffer in populations_buffers {
            device_context.logical_device.cmd_copy_buffer(
                command_buffer,
                population_staging_buffer.handle,
                populations_buffer.handle,
                &[vk::BufferCopy::default().size(populations_buffer.size)],
            );
        }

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

        buffer_manager.destroy_buffer(particles_staging_buffer);
        buffer_manager.destroy_buffer(population_staging_buffer);
        buffer_manager.destroy_buffer(force_matrix_staging_buffer);
        buffer_manager.destroy_buffer(pole_offsets_staging_buffer);
    }
}

fn create_particle_data(
    grid_cells: u32,
    particle_count: u32,
    total_cell_count: u32,
    total_capacity: u32,
) -> (Vec<Particle>, Vec<u32>) {
    let particle_count = particle_count.min(total_capacity);
    let mut particles: Vec<Particle> = vec![Particle::zeroed(); total_capacity as usize];
    let mut populations = vec![0; total_cell_count as usize];

    for particle_index in 0..particle_count {
        let cell_index = particle_index % total_cell_count;
        let slot = particle_index / total_cell_count;
        let cell_x = cell_index % grid_cells;
        let cell_y = cell_index / grid_cells;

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
        populations[cell_index as usize] += 1;
    }

    (particles, populations)
}

impl PingPongGroup {
    unsafe fn destroy(self, buffer_manager: &mut BufferManager) {
        unsafe {
            buffer_manager.destroy_buffer(self.particles_buffer);
            buffer_manager.destroy_buffer(self.cell_populations_buffer);
        }
    }
}

struct WorldSnapshot {
    grid_cells: u32,
    particles: Vec<Particle>,
    populations: Vec<u32>,
}

fn world_save_path() -> anyhow::Result<PathBuf> {
    let executable = std::env::current_exe().context("failed to locate the executable")?;
    let directory = executable
        .parent()
        .context("executable path has no parent directory")?;

    Ok(directory.join(WORLD_SAVE_FILE))
}

fn write_world_snapshot(snapshot: &WorldSnapshot) -> anyhow::Result<()> {
    let path = world_save_path()?;
    let mut file = File::create(&path)
        .with_context(|| format!("failed to create world save at {}", path.display()))?;

    write_world_snapshot_to(&mut file, snapshot)
        .with_context(|| format!("failed to write world save at {}", path.display()))
}

fn read_world_snapshot() -> anyhow::Result<Option<WorldSnapshot>> {
    let path = world_save_path()?;
    let mut file = match File::open(&path) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => {
            return Err(error)
                .with_context(|| format!("failed to open world save at {}", path.display()));
        }
    };

    let file_size = file
        .metadata()
        .with_context(|| format!("failed to inspect world save at {}", path.display()))?
        .len();

    read_world_snapshot_from(&mut file, file_size).map(Some)
}

fn write_world_snapshot_to(
    writer: &mut impl Write,
    snapshot: &WorldSnapshot,
) -> anyhow::Result<()> {
    writer.write_all(WORLD_SAVE_MAGIC)?;
    writer.write_all(&WORLD_SAVE_VERSION.to_le_bytes())?;
    writer.write_all(&snapshot.grid_cells.to_le_bytes())?;
    writer.write_all(bytemuck::cast_slice(&snapshot.particles))?;
    writer.write_all(bytemuck::cast_slice(&snapshot.populations))?;
    Ok(())
}

fn read_world_snapshot_from(
    reader: &mut impl Read,
    file_size: u64,
) -> anyhow::Result<WorldSnapshot> {
    let mut magic = [0; WORLD_SAVE_MAGIC.len()];
    reader
        .read_exact(&mut magic)
        .context("world save header is truncated")?;
    if &magic != WORLD_SAVE_MAGIC {
        bail!("world save has an invalid signature");
    }

    let mut version_bytes = [0; size_of::<u32>()];
    reader
        .read_exact(&mut version_bytes)
        .context("world save version is missing")?;
    let version = u32::from_le_bytes(version_bytes);
    if version != WORLD_SAVE_VERSION {
        bail!("unsupported world save version: {version}");
    }

    let mut grid_cells_bytes = [0; size_of::<u32>()];
    reader
        .read_exact(&mut grid_cells_bytes)
        .context("world save grid size is missing")?;
    let grid_cells = u32::from_le_bytes(grid_cells_bytes);
    if !GRID_CELLS_LIMITS.contains(&grid_cells) {
        bail!("world save grid size is out of range: {grid_cells}");
    }

    let total_cell_count = grid_cells * grid_cells;
    let total_capacity = total_cell_count * CELL_CAPACITY;
    let expected_size = (WORLD_SAVE_MAGIC.len() + 2 * size_of::<u32>()) as u64
        + total_capacity as u64 * size_of::<Particle>() as u64
        + total_cell_count as u64 * size_of::<u32>() as u64;
    if file_size != expected_size {
        bail!("world save payload has an invalid size");
    }

    let mut particles: Vec<Particle> = vec![Particle::zeroed(); total_capacity as usize];
    reader
        .read_exact(bytemuck::cast_slice_mut(&mut particles))
        .context("world save particle data is truncated")?;

    let mut populations: Vec<u32> = vec![0; total_cell_count as usize];
    reader
        .read_exact(bytemuck::cast_slice_mut(&mut populations))
        .context("world save cell data is truncated")?;

    if populations.iter().any(|&count| count > CELL_CAPACITY) {
        bail!("world save contains a cell over capacity");
    }

    Ok(WorldSnapshot {
        grid_cells,
        particles,
        populations,
    })
}

fn read_device_buffer<T: Pod + Zeroable>(
    device_context: &DeviceContext,
    buffer_manager: &mut BufferManager,
    source: &Buffer,
) -> anyhow::Result<Vec<T>> {
    let readback_recipe = BufferRecipe {
        usage: vk::BufferUsageFlags::TRANSFER_DST,
        allocation_info: vk_mem::AllocationCreateInfo {
            usage: vk_mem::MemoryUsage::AutoPreferHost,
            flags: vk_mem::AllocationCreateFlags::HOST_ACCESS_RANDOM,
            ..Default::default()
        },
    };
    let mut readback_buffer = buffer_manager.create_buffer::<T>(&readback_recipe, source.length);
    let device = &device_context.logical_device;
    let command_pool = match unsafe {
        device.create_command_pool(
            &vk::CommandPoolCreateInfo::default()
                .flags(vk::CommandPoolCreateFlags::TRANSIENT)
                .queue_family_index(device_context.queue_family_index),
            None,
        )
    } {
        Ok(pool) => pool,
        Err(error) => {
            unsafe { buffer_manager.destroy_buffer(readback_buffer) };
            return Err(anyhow::anyhow!(
                "failed to create readback command pool: {error}"
            ));
        }
    };

    let command_buffer = match unsafe {
        device.allocate_command_buffers(
            &vk::CommandBufferAllocateInfo::default()
                .level(vk::CommandBufferLevel::PRIMARY)
                .command_pool(command_pool)
                .command_buffer_count(1),
        )
    } {
        Ok(buffers) => buffers[0],
        Err(error) => {
            unsafe {
                device.destroy_command_pool(command_pool, None);
                buffer_manager.destroy_buffer(readback_buffer);
            }
            return Err(anyhow::anyhow!(
                "failed to allocate readback command buffer: {error}"
            ));
        }
    };

    let result = unsafe {
        let record_result = (|| {
            device
                .begin_command_buffer(
                    command_buffer,
                    &vk::CommandBufferBeginInfo::default()
                        .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT),
                )
                .map_err(|error| {
                    anyhow::anyhow!("failed to begin readback command buffer: {error}")
                })?;

            let barriers = [vk::BufferMemoryBarrier2::default()
                .src_stage_mask(
                    vk::PipelineStageFlags2::COMPUTE_SHADER | vk::PipelineStageFlags2::TRANSFER,
                )
                .src_access_mask(
                    vk::AccessFlags2::SHADER_STORAGE_WRITE | vk::AccessFlags2::TRANSFER_WRITE,
                )
                .dst_stage_mask(vk::PipelineStageFlags2::TRANSFER)
                .dst_access_mask(vk::AccessFlags2::TRANSFER_READ)
                .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                .buffer(source.handle)
                .offset(0)
                .size(vk::WHOLE_SIZE)];
            let dependency = vk::DependencyInfo::default().buffer_memory_barriers(&barriers);
            device.cmd_pipeline_barrier2(command_buffer, &dependency);

            device.cmd_copy_buffer(
                command_buffer,
                source.handle,
                readback_buffer.handle,
                &[vk::BufferCopy::default().size(source.size)],
            );

            let host_barriers = [vk::BufferMemoryBarrier2::default()
                .src_stage_mask(vk::PipelineStageFlags2::TRANSFER)
                .src_access_mask(vk::AccessFlags2::TRANSFER_WRITE)
                .dst_stage_mask(vk::PipelineStageFlags2::HOST)
                .dst_access_mask(vk::AccessFlags2::HOST_READ)
                .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                .buffer(readback_buffer.handle)
                .offset(0)
                .size(vk::WHOLE_SIZE)];
            let dependency = vk::DependencyInfo::default().buffer_memory_barriers(&host_barriers);
            device.cmd_pipeline_barrier2(command_buffer, &dependency);

            device.end_command_buffer(command_buffer).map_err(|error| {
                anyhow::anyhow!("failed to end readback command buffer: {error}")
            })?;

            let command_buffers = [command_buffer];
            let submit = [vk::SubmitInfo::default().command_buffers(&command_buffers)];
            device
                .queue_submit(device_context.queue, &submit, vk::Fence::null())
                .map_err(|error| {
                    anyhow::anyhow!("failed to submit readback command buffer: {error}")
                })?;
            device
                .queue_wait_idle(device_context.queue)
                .map_err(|error| anyhow::anyhow!("failed waiting for readback: {error}"))?;

            Ok(())
        })();

        device.destroy_command_pool(command_pool, None);
        record_result
    };

    if let Err(error) = result {
        unsafe { buffer_manager.destroy_buffer(readback_buffer) };
        return Err(error);
    }

    let values = buffer_manager.read_buffer_to_vec(&mut readback_buffer);
    unsafe { buffer_manager.destroy_buffer(readback_buffer) };
    values
}

impl Simulation {
    pub fn create_shared_resources(
        device_context: &DeviceContext,
        buffer_manager: &mut BufferManager,
    ) -> (
        vk::DescriptorSetLayout,
        vk::DescriptorSetLayout,
        Buffer,
        Buffer,
    ) {
        let gpu_only = vk_mem::AllocationCreateInfo {
            required_flags: vk::MemoryPropertyFlags::DEVICE_LOCAL,
            ..Default::default()
        };
        let storage_buffer_recipe = BufferRecipe {
            usage: vk::BufferUsageFlags::STORAGE_BUFFER
                | vk::BufferUsageFlags::TRANSFER_DST
                | vk::BufferUsageFlags::TRANSFER_SRC,
            allocation_info: gpu_only.clone(),
        };
        let uniform_buffer_recipe = BufferRecipe {
            usage: vk::BufferUsageFlags::UNIFORM_BUFFER | vk::BufferUsageFlags::TRANSFER_DST,
            allocation_info: gpu_only,
        };
        let force_matrix =
            buffer_manager.create_buffer::<f32>(&storage_buffer_recipe, FORCE_MATRIX_SIZE as u64);
        let poles_offsets = buffer_manager
            .create_buffer::<Vec2>(&uniform_buffer_recipe, PARTICLE_POLES_AMOUNT as u64);
        let (ping_pong_layout, fixed_layout) = Self::create_set_layouts(device_context);

        (ping_pong_layout, fixed_layout, force_matrix, poles_offsets)
    }

    pub fn new(
        device_context: &DeviceContext,
        buffer_manager: &mut BufferManager,
        ping_pong_layout: vk::DescriptorSetLayout,
        fixed_layout: vk::DescriptorSetLayout,
        force_matrix: &Buffer,
        poles_offsets: &Buffer,
        grid_cells: u32,
        particle_count: u32,
        time_flow: TimeFlow,
    ) -> Self {
        let total_cell_count = grid_cells * grid_cells;
        let total_capacity = total_cell_count * CELL_CAPACITY;
        let (particles, populations) =
            create_particle_data(grid_cells, particle_count, total_cell_count, total_capacity);

        Self::from_particle_data(
            device_context,
            buffer_manager,
            ping_pong_layout,
            fixed_layout,
            force_matrix,
            poles_offsets,
            grid_cells,
            &particles,
            &populations,
            time_flow,
        )
    }

    fn from_particle_data(
        device_context: &DeviceContext,
        buffer_manager: &mut BufferManager,
        ping_pong_layout: vk::DescriptorSetLayout,
        fixed_layout: vk::DescriptorSetLayout,
        force_matrix: &Buffer,
        poles_offsets: &Buffer,
        grid_cells: u32,
        particles: &[Particle],
        populations: &[u32],
        time_flow: TimeFlow,
    ) -> Self {
        let grid_width = grid_cells as f32 * CELL_WIDTH;
        let total_cell_count = grid_cells * grid_cells;
        let total_capacity = total_cell_count * CELL_CAPACITY;

        let gpu_only = vk_mem::AllocationCreateInfo {
            required_flags: vk::MemoryPropertyFlags::DEVICE_LOCAL,
            ..Default::default()
        };

        let storage_buffer_recipe = BufferRecipe {
            usage: vk::BufferUsageFlags::STORAGE_BUFFER
                | vk::BufferUsageFlags::TRANSFER_DST
                | vk::BufferUsageFlags::TRANSFER_SRC,
            allocation_info: gpu_only.clone(),
        };

        let (descriptor_pool, migrations, group_a, group_b, fixed_set) =
            Self::create_world_resources(
                device_context,
                buffer_manager,
                &storage_buffer_recipe,
                ping_pong_layout,
                fixed_layout,
                force_matrix,
                poles_offsets,
                total_cell_count,
                total_capacity,
            );

        populate(
            device_context,
            buffer_manager,
            [&group_a.particles_buffer, &group_b.particles_buffer],
            [
                &group_a.cell_populations_buffer,
                &group_b.cell_populations_buffer,
            ],
            particles,
            populations,
            force_matrix,
            poles_offsets,
        );

        Simulation {
            camera: Camera::new(grid_width),
            time_flow,
            direction: Direction::Forward,
            grid_cells,
            grid_width,
            total_cell_count,
            total_capacity,

            descriptor_pool,

            group_a,
            group_b,

            fixed_set,
            migrations,
        }
    }

    pub fn generate_world(
        device_context: &DeviceContext,
        buffer_manager: &mut BufferManager,
        ping_pong_layout: vk::DescriptorSetLayout,
        fixed_layout: vk::DescriptorSetLayout,
        force_matrix: &Buffer,
        poles_offsets: &Buffer,
        grid_cells: u32,
        particle_count: u32,
    ) -> Self {
        Self::new(
            device_context,
            buffer_manager,
            ping_pong_layout,
            fixed_layout,
            force_matrix,
            poles_offsets,
            grid_cells,
            particle_count,
            TimeFlow::Paused,
        )
    }

    pub fn save_world(
        &self,
        device_context: &DeviceContext,
        buffer_manager: &mut BufferManager,
    ) -> anyhow::Result<()> {
        unsafe {
            device_context
                .logical_device
                .device_wait_idle()
                .context("failed to idle the device before saving the world")?;
        }

        let active_group = match self.direction {
            Direction::Forward => &self.group_a,
            Direction::Backward => &self.group_b,
        };
        let particles = read_device_buffer::<Particle>(
            device_context,
            buffer_manager,
            &active_group.particles_buffer,
        )?;
        let populations = read_device_buffer::<u32>(
            device_context,
            buffer_manager,
            &active_group.cell_populations_buffer,
        )?;

        write_world_snapshot(&WorldSnapshot {
            grid_cells: self.grid_cells,
            particles,
            populations,
        })
    }

    pub fn load_world(
        device_context: &DeviceContext,
        buffer_manager: &mut BufferManager,
        ping_pong_layout: vk::DescriptorSetLayout,
        fixed_layout: vk::DescriptorSetLayout,
        force_matrix: &Buffer,
        poles_offsets: &Buffer,
    ) -> anyhow::Result<Option<Self>> {
        let Some(snapshot) = read_world_snapshot()? else {
            return Ok(None);
        };

        let simulation = Self::from_particle_data(
            device_context,
            buffer_manager,
            ping_pong_layout,
            fixed_layout,
            force_matrix,
            poles_offsets,
            snapshot.grid_cells,
            &snapshot.particles,
            &snapshot.populations,
            TimeFlow::Paused,
        );

        Ok(Some(simulation))
    }

    pub fn destroy(self, device_context: &DeviceContext, buffer_manager: &mut BufferManager) {
        unsafe {
            self.group_a.destroy(buffer_manager);
            self.group_b.destroy(buffer_manager);
            buffer_manager.destroy_buffer(self.migrations);
            device_context
                .logical_device
                .destroy_descriptor_pool(self.descriptor_pool, None);
        }
    }

    fn create_world_resources(
        device_context: &DeviceContext,
        buffer_manager: &mut BufferManager,
        storage_buffer_recipe: &BufferRecipe,
        ping_pong_layout: vk::DescriptorSetLayout,
        fixed_layout: vk::DescriptorSetLayout,
        force_matrix: &Buffer,
        poles_offsets: &Buffer,
        total_cell_count: u32,
        total_capacity: u32,
    ) -> (
        vk::DescriptorPool,
        Buffer,
        PingPongGroup,
        PingPongGroup,
        vk::DescriptorSet,
    ) {
        let migrations =
            buffer_manager.create_buffer::<u32>(storage_buffer_recipe, total_cell_count as u64);
        let descriptor_pool = Self::create_descriptor_pool(device_context, 3, 10, 1);

        let [group_a_set, group_b_set, fixed_set] = unsafe {
            device_context
                .logical_device
                .allocate_descriptor_sets(
                    &vk::DescriptorSetAllocateInfo::default()
                        .descriptor_pool(descriptor_pool)
                        .set_layouts(&[ping_pong_layout, ping_pong_layout, fixed_layout]),
                )
                .expect("failed to allocate particle pingpong descriptor sets")
        }
        .try_into()
        .unwrap();

        let (group_a, group_b) = Self::create_ping_pong_groups(
            device_context,
            buffer_manager,
            storage_buffer_recipe,
            group_a_set,
            group_b_set,
            total_cell_count,
            total_capacity,
        );

        Self::write_buffers_onto_descriptor(
            device_context,
            fixed_set,
            &[
                (&migrations, vk::DescriptorType::STORAGE_BUFFER),
                (force_matrix, vk::DescriptorType::STORAGE_BUFFER),
                (poles_offsets, vk::DescriptorType::UNIFORM_BUFFER),
            ],
        );

        (descriptor_pool, migrations, group_a, group_b, fixed_set)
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

    fn create_ping_pong_groups(
        device_context: &DeviceContext,
        buffer_manager: &mut BufferManager,
        storage_buffer_recipe: &BufferRecipe,
        group_a_set: vk::DescriptorSet,
        group_b_set: vk::DescriptorSet,
        total_cell_count: u32,
        total_capacity: u32,
    ) -> (PingPongGroup, PingPongGroup) {
        let group_a_particles_buffer =
            buffer_manager.create_buffer::<Particle>(storage_buffer_recipe, total_capacity as u64);
        let group_a_cell_populations_buffer =
            buffer_manager.create_buffer::<u32>(storage_buffer_recipe, total_cell_count as u64);
        let group_b_particles_buffer =
            buffer_manager.create_buffer::<Particle>(storage_buffer_recipe, total_capacity as u64);
        let group_b_cell_populations_buffer =
            buffer_manager.create_buffer::<u32>(storage_buffer_recipe, total_cell_count as u64);

        use vk::DescriptorType as dt;

        Self::write_buffers_onto_descriptor(
            device_context,
            group_a_set,
            &[
                (&group_a_particles_buffer, dt::STORAGE_BUFFER),
                (&group_a_cell_populations_buffer, dt::STORAGE_BUFFER),
                (&group_b_particles_buffer, dt::STORAGE_BUFFER),
                (&group_b_cell_populations_buffer, dt::STORAGE_BUFFER),
            ],
        );
        Self::write_buffers_onto_descriptor(
            device_context,
            group_b_set,
            &[
                (&group_b_particles_buffer, dt::STORAGE_BUFFER),
                (&group_b_cell_populations_buffer, dt::STORAGE_BUFFER),
                (&group_a_particles_buffer, dt::STORAGE_BUFFER),
                (&group_a_cell_populations_buffer, dt::STORAGE_BUFFER),
            ],
        );

        (
            PingPongGroup {
                particles_buffer: group_a_particles_buffer,
                cell_populations_buffer: group_a_cell_populations_buffer,
                descriptor_set: group_a_set,
            },
            PingPongGroup {
                particles_buffer: group_b_particles_buffer,
                cell_populations_buffer: group_b_cell_populations_buffer,
                descriptor_set: group_b_set,
            },
        )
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
                .expect("failed to create descriptor set layout")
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
                .expect("failed to create descriptor pool")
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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_world_has_empty_particle_and_cell_data() {
        let (particles, populations) = create_particle_data(4, 0, 16, 16 * CELL_CAPACITY);

        assert!(populations.iter().all(|&count| count == 0));
        assert!(particles.iter().all(|particle| {
            particle.position == [0.0; 2]
                && particle.velocity == [0.0; 2]
                && particle.rotation == 0.0
                && particle.angular_velocity == 0.0
                && particle.kind == 0
        }));
    }

    #[test]
    fn generated_particle_count_is_clamped_to_world_capacity() {
        let total_capacity = 16 * CELL_CAPACITY;
        let (_, populations) = create_particle_data(4, total_capacity + 1, 16, total_capacity);

        assert_eq!(populations.iter().sum::<u32>(), total_capacity);
        assert!(populations.iter().all(|&count| count <= CELL_CAPACITY));
    }

    #[test]
    fn world_snapshot_round_trips_grid_and_simulation_data() {
        let total_cell_count = 16;
        let total_capacity = total_cell_count * CELL_CAPACITY;
        let (particles, populations) =
            create_particle_data(4, 20, total_cell_count, total_capacity);
        let snapshot = WorldSnapshot {
            grid_cells: 4,
            particles,
            populations,
        };
        let mut bytes = Vec::new();

        write_world_snapshot_to(&mut bytes, &snapshot).unwrap();
        let loaded =
            read_world_snapshot_from(&mut std::io::Cursor::new(&bytes), bytes.len() as u64)
                .unwrap();

        assert_eq!(loaded.grid_cells, snapshot.grid_cells);
        assert_eq!(loaded.populations, snapshot.populations);
        assert_eq!(
            bytemuck::cast_slice::<Particle, u8>(&loaded.particles),
            bytemuck::cast_slice::<Particle, u8>(&snapshot.particles)
        );
    }
}
