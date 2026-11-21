use ash::{khr, vk};
use std::os::raw::c_char;
use winit::raw_window_handle;

use crate::{
    buffer_manager::{Buffer, BufferManager},
    compute_worker::{ComputeWorker, Direction, PARTICLE_COUNT},
    device_context::DeviceContext,
    frame_slot_carousel::FrameSlotCarousel,
    renderer::Renderer,
};

const WORLD_SIZE_X: f32 = 1.0;
const WORLD_SIZE_Y: f32 = 1.0;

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
    pub buffer_a: Buffer,
    pub buffer_b: Buffer,
    pub descriptor_set_layout: vk::DescriptorSetLayout,
    pub descriptor_pool: vk::DescriptorPool,

    pub descriptor_sets: [vk::DescriptorSet; 2],
}

impl Storage {
    fn point_descriptors_to_buffer(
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

    pub fn create(device_context: &DeviceContext, buffer_manager: &mut BufferManager) -> Self {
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

            let layout = logical_device
                .create_descriptor_set_layout(
                    &vk::DescriptorSetLayoutCreateInfo::default().bindings(&bindings),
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
                    logical_device.update_descriptor_sets(
                        &[input_binding_write_info, output_binding_write_info],
                        &[],
                    )
                };
            };

        init_descriptor_set(descriptor_sets[0], &buffer_a, &buffer_b);
        init_descriptor_set(descriptor_sets[1], &buffer_b, &buffer_a);

        {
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

            Self::upload_staging_buffer(device_context, &staging_buffer, &buffer_a, size);

            buffer_manager.destroy_buffer(device_context, staging_buffer);
        }

        Storage {
            descriptor_pool,
            descriptor_set_layout,
            descriptor_sets,
            buffer_a,
            buffer_b,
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
            Direction::Forward => self.descriptor_sets[0],
            Direction::Backward => self.descriptor_sets[1],
        }
    }

    pub fn destroy(self, device_context: &DeviceContext, buffer_manager: &mut BufferManager) {
        unsafe {
            device_context
                .logical_device
                .destroy_descriptor_pool(self.descriptor_pool, None);
            device_context
                .logical_device
                .destroy_descriptor_set_layout(self.descriptor_set_layout, None);
        }

        buffer_manager.destroy_buffer(device_context, self.buffer_a);
        buffer_manager.destroy_buffer(device_context, self.buffer_b);
    }
}

pub struct Simulation {
    frame_slot_carousel: FrameSlotCarousel, //todo: move into renderer
    renderer: Renderer,
    compute_worker: ComputeWorker,
    storage: Storage,
    buffer_manager: BufferManager,
    device_context: DeviceContext,
    entry: ash::Entry,
    instance: ash::Instance,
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
                entry,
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

    pub fn destroy(mut self) {
        let device = &self.device_context.logical_device;
        unsafe { device.device_wait_idle().unwrap() };

        self.frame_slot_carousel.destroy(device);
        self.compute_worker.destroy(device);
        self.renderer.destroy(device);
        self.storage
            .destroy(&self.device_context, &mut self.buffer_manager);

        drop(self.buffer_manager);

        self.device_context.destroy();
        unsafe { self.instance.destroy_instance(None) };
    }
}
