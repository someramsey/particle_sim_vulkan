use ash::{khr, vk};
use std::{os::raw::c_char, time::Instant};
use winit::raw_window_handle;

use crate::{
    buffer_manager::{Buffer, BufferManager},
    device_context::DeviceContext,
    frame_slot_carousel::FrameSlotCarousel,
    renderer::Renderer,
};

pub const PARTICLE_COUNT: u32 = 2_000;
const WORKGROUP_SIZE: u32 = 64;
const MAX_SIM_DT: f32 = 1.0 / 20.0;
const INTERACTION_RADIUS: f32 = 0.02;
const WORLD_SIZE_X: f32 = 1.0;
const WORLD_SIZE_Y: f32 = 1.0;

#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
struct ComputePushConstants {
    deltatime: f32,
    particle_count: u32,
    interaction_radius: f32,
}

#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
struct Particle {
    position: [f32; 2],
    velocity: [f32; 2],
}

fn populate_particles() -> Vec<Particle> {
    (0..PARTICLE_COUNT)
        .map(|_| Particle {
            position: [
                rand::random_range(0.0..WORLD_SIZE_X),
                rand::random_range(0.0..WORLD_SIZE_Y),
            ],
            velocity: [0.0, 0.0],
        })
        .collect()
}

pub struct Storage {
    pub buffers: Option<[Buffer; 2]>,
    pub descriptor_set_layout: vk::DescriptorSetLayout,
    pub descriptor_pool: vk::DescriptorPool,

    pub descriptor_sets: [vk::DescriptorSet; 2],
}

impl Storage {
    fn repoint_descriptors_to_buffer(
        device: &ash::Device,
        set: vk::DescriptorSet,
        binding: u32,
        buffer: vk::Buffer,
    ) {
        let buffer_info = [vk::DescriptorBufferInfo::default()
            .buffer(buffer)
            .offset(0)
            .range(vk::WHOLE_SIZE)];

        let write = vk::WriteDescriptorSet::default()
            .dst_set(set)
            .dst_binding(binding)
            .descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
            .buffer_info(&buffer_info);

        unsafe { device.update_descriptor_sets(&[write], &[]) };
    }

    fn create(device_context: &DeviceContext, buffer_manager: &mut BufferManager) -> Self {
        let logical_device = &device_context.logical_device;
        let size = PARTICLE_COUNT as u64 * size_of::<Particle>() as u64;

        const INPUT_BINDING: u32 = 0;
        const OUTPUT_BINDING: u32 = 1;

        let bindings = [INPUT_BINDING, OUTPUT_BINDING].map(|binding| {
            vk::DescriptorSetLayoutBinding::default()
                .binding(binding)
                .descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
                .descriptor_count(1)
                .stage_flags(vk::ShaderStageFlags::COMPUTE | vk::ShaderStageFlags::VERTEX)
        });

        let (descriptor_pool, descriptor_set_layout, descriptor_sets) = unsafe {
            let layout = logical_device
                .create_descriptor_set_layout(
                    &vk::DescriptorSetLayoutCreateInfo::default().bindings(&bindings),
                    None,
                )
                .unwrap();

            let pool_sizes = [vk::DescriptorPoolSize::default()
                .ty(vk::DescriptorType::STORAGE_BUFFER)
                .descriptor_count(4)];

            let pool = logical_device
                .create_descriptor_pool(
                    &vk::DescriptorPoolCreateInfo::default()
                        .max_sets(2)
                        .pool_sizes(&pool_sizes),
                    None,
                )
                .unwrap();

            let layouts = [layout, layout];
            let sets: [vk::DescriptorSet; 2] = logical_device
                .allocate_descriptor_sets(
                    &vk::DescriptorSetAllocateInfo::default()
                        .descriptor_pool(pool)
                        .set_layouts(&layouts),
                )
                .unwrap()
                .try_into()
                .unwrap();

            (pool, layout, sets)
        };

        let buffer_a = buffer_manager.create_buffer(
            device_context,
            "A",
            size,
            gpu_allocator::MemoryLocation::GpuOnly,
            vk::BufferUsageFlags::STORAGE_BUFFER | vk::BufferUsageFlags::TRANSFER_DST,
        );

        let buffer_b = buffer_manager.create_buffer(
            device_context,
            "B",
            size,
            gpu_allocator::MemoryLocation::GpuOnly,
            vk::BufferUsageFlags::STORAGE_BUFFER | vk::BufferUsageFlags::TRANSFER_DST,
        );

        let mut staging_buffer = buffer_manager.create_buffer(
            &device_context,
            "Staging",
            size,
            gpu_allocator::MemoryLocation::CpuToGpu,
            vk::BufferUsageFlags::TRANSFER_SRC,
        );

        let particles = populate_particles();
        let particle_bytes: &[u8] = bytemuck::cast_slice(&particles);

        staging_buffer.write_from_slice(particle_bytes);

        Self::upload_staging_buffer(
            device_context,
            buffer_manager,
            &staging_buffer,
            &buffer_a,
            size,
        );

        buffer_manager.destroy_buffer(device_context, staging_buffer);

        let buffers = [buffer_a, buffer_b];

        for i in 0..2 {
            Self::repoint_descriptors_to_buffer(
                logical_device,
                descriptor_sets[i],
                INPUT_BINDING,
                buffers[i].handle,
            );
            Self::repoint_descriptors_to_buffer(
                logical_device,
                descriptor_sets[i],
                OUTPUT_BINDING,
                buffers[1 - i].handle,
            );
        }

        Storage {
            descriptor_pool,
            descriptor_set_layout,
            descriptor_sets,
            buffers: Some(buffers),
        }
    }

    fn upload_staging_buffer(
        device_context: &DeviceContext,
        buffer_manager: &mut BufferManager,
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

    fn descriptor_set_from_direction(&self, direction: Direction) -> vk::DescriptorSet {
        match direction {
            Direction::Forward => self.descriptor_sets[0],
            Direction::Backward => self.descriptor_sets[1],
        }
    }

    fn destroy(&mut self, device_context: &DeviceContext, buffer_manager: &mut BufferManager) {
        unsafe {
            device_context
                .logical_device
                .destroy_descriptor_pool(self.descriptor_pool, None);
            device_context
                .logical_device
                .destroy_descriptor_set_layout(self.descriptor_set_layout, None);
        }

        for buffer in self.buffers.take().unwrap() {
            buffer_manager.destroy_buffer(device_context, buffer);
        }
    }
}

#[derive(Copy, Clone)]
enum Direction {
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

struct ComputeWorker {
    pipeline: vk::Pipeline,
    pipeline_layout: vk::PipelineLayout,

    command_pool: vk::CommandPool,
    command_buffer: vk::CommandBuffer,
    is_done_fence: vk::Fence,

    direction: Direction,

    last_submit: Instant,
}

impl ComputeWorker {
    fn create(device_context: &DeviceContext, storage: &Storage) -> Self {
        let command_pool =
            device_context.create_command_pool(vk::CommandPoolCreateFlags::RESET_COMMAND_BUFFER);
        let [command_buffer] = device_context
            .allocate_command_buffers(command_pool, 1)
            .try_into()
            .unwrap();

        let is_done_fence = unsafe {
            device_context
                .logical_device
                .create_fence(
                    &vk::FenceCreateInfo::default().flags(vk::FenceCreateFlags::SIGNALED),
                    None,
                )
                .unwrap()
        };

        let (pipeline, pipeline_layout) = Self::create_pipeline(device_context, storage);

        ComputeWorker {
            command_pool,
            command_buffer,
            pipeline,
            pipeline_layout,
            direction: Direction::Forward,
            is_done_fence,
            last_submit: Instant::now(),
        }
    }

    fn create_pipeline(
        device_context: &DeviceContext,
        storage: &Storage,
    ) -> (vk::Pipeline, vk::PipelineLayout) {
        let device = &device_context.logical_device;

        let set_layouts = [storage.descriptor_set_layout];
        let push_ranges = [vk::PushConstantRange::default()
            .stage_flags(vk::ShaderStageFlags::COMPUTE)
            .offset(0)
            .size(size_of::<ComputePushConstants>() as u32)];

        let layout = unsafe {
            device
                .create_pipeline_layout(
                    &vk::PipelineLayoutCreateInfo::default()
                        .set_layouts(&set_layouts)
                        .push_constant_ranges(&push_ranges),
                    None,
                )
                .unwrap()
        };

        let module =
            device_context.compile_shader_module(include_bytes!("../built_shaders/comp.spv"));

        let stage = vk::PipelineShaderStageCreateInfo::default()
            .stage(vk::ShaderStageFlags::COMPUTE)
            .module(module)
            .name(c"main");

        let info = vk::ComputePipelineCreateInfo::default()
            .stage(stage)
            .layout(layout);

        unsafe {
            let pipeline = device
                .create_compute_pipelines(vk::PipelineCache::null(), &[info], None)
                .unwrap()[0];
            device.destroy_shader_module(module, None);
            (pipeline, layout)
        }
    }

    fn delta_time(&self, now: Instant) -> f32 {
        now.duration_since(self.last_submit)
            .as_secs_f32()
            .min(MAX_SIM_DT)
    }

    fn step(&mut self, device_context: &DeviceContext, storage: &Storage) {
        //TODO: implement chunking
        let device = &device_context.logical_device;

        unsafe {
            let is_done = device.get_fence_status(self.is_done_fence).unwrap();
            if is_done {
                device.reset_fences(&[self.is_done_fence]).unwrap();
            } else {
                return;
            }
        };
        let now = Instant::now();

        let push_constants = ComputePushConstants {
            deltatime: self.delta_time(now),
            particle_count: PARTICLE_COUNT,
            interaction_radius: INTERACTION_RADIUS,
        };
        let push_constants_bytes = bytemuck::bytes_of(&push_constants);

        unsafe {
            let info = vk::CommandBufferBeginInfo::default()
                .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT);
            device
                .begin_command_buffer(self.command_buffer, &info)
                .unwrap();

            device.cmd_bind_pipeline(
                self.command_buffer,
                vk::PipelineBindPoint::COMPUTE,
                self.pipeline,
            );
            device.cmd_bind_descriptor_sets(
                self.command_buffer,
                vk::PipelineBindPoint::COMPUTE,
                self.pipeline_layout,
                0,
                &[storage.descriptor_set_from_direction(self.direction)],
                &[],
            );
            device.cmd_push_constants(
                self.command_buffer,
                self.pipeline_layout,
                vk::ShaderStageFlags::COMPUTE,
                0,
                push_constants_bytes,
            );
            device.cmd_dispatch(
                self.command_buffer,
                PARTICLE_COUNT.div_ceil(WORKGROUP_SIZE),
                1,
                1,
            );
            device.end_command_buffer(self.command_buffer).unwrap();

            let command_buffers = [self.command_buffer];
            let submit = vk::SubmitInfo::default().command_buffers(&command_buffers);

            device
                .queue_submit(device_context.queue, &[submit], self.is_done_fence)
                .unwrap();
        }

        self.direction = self.direction.invert();
        self.last_submit = now;
    }

    fn destroy(&self, device: &ash::Device) {
        unsafe {
            device.destroy_fence(self.is_done_fence, None);
            device.destroy_command_pool(self.command_pool, None);
            device.destroy_pipeline(self.pipeline, None);
            device.destroy_pipeline_layout(self.pipeline_layout, None);
        }
    }
}

pub struct Simulation {
    instance: ash::Instance,
    device_context: DeviceContext,

    buffer_manager: BufferManager,

    storage: Storage,
    renderer: Renderer,
    frame_slot_carousel: FrameSlotCarousel, //todo: move into renderer
    compute_worker: ComputeWorker,
}

impl Simulation {
    unsafe fn create_instance(
        entry: &ash::Entry,
        enabled_extension_names: &[*const c_char],
    ) -> ash::Instance {
        unsafe {
            let app_info =
                vk::ApplicationInfo::default().api_version(vk::make_api_version(0, 1, 3, 0));

            let validation_layers = [c"VK_LAYER_KHRONOS_validation".as_ptr()];
            let layers: &[*const c_char] = if cfg!(debug_assertions) {
                &validation_layers
            } else {
                &[]
            };

            let info = vk::InstanceCreateInfo::default()
                .application_info(&app_info)
                .enabled_layer_names(layers)
                .enabled_extension_names(enabled_extension_names);

            entry
                .create_instance(&info, None)
                .expect("Failed to create Vulkan instance")
        }
    }

    pub unsafe fn create(
        display_handle: raw_window_handle::RawDisplayHandle,
        window_handle: raw_window_handle::RawWindowHandle,
        window_width: u32,
        window_height: u32,
    ) -> Self {
        unsafe {
            let entry = ash::Entry::load().expect("Failed to load vulkan");
            let instance_extensions = ash_window::enumerate_required_extensions(display_handle)
                .unwrap()
                .to_vec();

            let instance = Self::create_instance(&entry, &instance_extensions);

            let surface_loader = khr::surface::Instance::new(&entry, &instance);
            let surface =
                ash_window::create_surface(&entry, &instance, display_handle, window_handle, None)
                    .expect("Failed to create surface");

            let device_context = DeviceContext::create(&instance, &surface_loader, surface);

            let mut buffer_manager = BufferManager::create(&instance, &device_context);

            let storage = Storage::create(&device_context, &mut buffer_manager);

            let renderer = Renderer::create(
                &instance,
                &device_context,
                surface_loader,
                &storage,
                surface,
                window_width,
                window_height,
            );

            let frame_slot_carousel = FrameSlotCarousel::create(&device_context);
            let compute_worker = ComputeWorker::create(&device_context, &storage);

            Simulation {
                instance,
                device_context,
                buffer_manager,
                storage,
                renderer,
                frame_slot_carousel,
                compute_worker,
            }
        }
    }

    pub fn step(&mut self) {
        self.compute_worker
            .step(&self.device_context, &self.storage);

        self.renderer.step(
            &self.device_context,
            &mut self.frame_slot_carousel,
            self.storage
                .descriptor_set_from_direction(self.compute_worker.direction.invert()),
        );
    }
}

impl Drop for Simulation {
    fn drop(&mut self) {
        let device = &self.device_context.logical_device;
        unsafe { device.device_wait_idle().unwrap() };

        self.frame_slot_carousel.destroy(device);
        self.compute_worker.destroy(device);
        self.renderer.destroy(device);

        self.storage
            .destroy(&self.device_context, &mut self.buffer_manager);

        self.device_context.destroy();
        unsafe { self.instance.destroy_instance(None) };
    }
}
