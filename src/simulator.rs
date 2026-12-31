use crate::{
    app::AppState,
    buffer_manager::{Buffer, BufferManager},
    compute::processor::Processor,
    device_context::DeviceContext,
    device_destructible::DeviceDestructible,
    renderer::Renderer,
    simulation::{Direction, Simulation, TimeFlow},
    vulkan_context::VulkanContext,
};
use ash::{khr, vk};
use glam::Vec2;
use std::sync::Arc;
use winit::raw_window_handle;

pub struct Simulator {
    pub simulation: Simulation,
    pub renderer: Renderer,
    processor: Processor,

    ping_pong_layout: vk::DescriptorSetLayout,
    fixed_layout: vk::DescriptorSetLayout,
    force_matrix: Buffer,
    poles_offsets: Buffer,
    buffer_manager: BufferManager,
    device_context: DeviceContext,
    vulkan_context: VulkanContext,
}

impl Simulator {
    pub fn new(
        display_handle: raw_window_handle::RawDisplayHandle,
        window_handle: raw_window_handle::RawWindowHandle,
        window_size: winit::dpi::PhysicalSize<u32>,
    ) -> Self {
        let instance_extensions = ash_window::enumerate_required_extensions(display_handle)
            .expect("Failed to enumerate required extensions for window surface");

        let vulkan_context = VulkanContext::new(instance_extensions);

        let surface_loader =
            khr::surface::Instance::new(&vulkan_context.entry, &vulkan_context.instance);

        let surface = unsafe {
            ash_window::create_surface(
                &vulkan_context.entry,
                &vulkan_context.instance,
                display_handle,
                window_handle,
                None,
            )
            .expect("Failed to create surface")
        };

        let device_context =
            unsafe { DeviceContext::create(&vulkan_context.instance, &surface_loader, surface) };

        let allocator = unsafe {
            Arc::new(
                vk_mem::Allocator::new(vk_mem::AllocatorCreateInfo::new(
                    &vulkan_context.instance,
                    &device_context.logical_device,
                    device_context.physical_device,
                ))
                .expect("Failed to create allocator"),
            )
        };

        let mut buffer_manager = BufferManager::new(allocator.clone());
        let (ping_pong_layout, fixed_layout, force_matrix, poles_offsets) =
            Simulation::create_shared_resources(&device_context, &mut buffer_manager);
        let simulation = Simulation::new(
            &device_context,
            &mut buffer_manager,
            ping_pong_layout,
            fixed_layout,
            &force_matrix,
            &poles_offsets,
            30,
            0,
            TimeFlow::Running,
        );

        let renderer = Renderer::new(
            &vulkan_context.instance,
            &device_context,
            surface_loader,
            surface,
            fixed_layout,
            ping_pong_layout,
            allocator,
            window_size,
        );

        let processor = Processor::new(&device_context, fixed_layout, ping_pong_layout);

        Self {
            simulation,
            device_context,
            buffer_manager,
            ping_pong_layout,
            fixed_layout,
            force_matrix,
            poles_offsets,
            vulkan_context,
            processor,
            renderer,
        }
    }

    fn step_simulation(&mut self, app_state: &mut AppState) {
        if !self.processor.has_completed_step(&self.device_context) {
            return;
        }

        if app_state.using_tool {
            app_state.tool_position = self
                .renderer
                .screen_to_world(app_state.mouse_position, &self.simulation.camera);
        }

        let (source_group, target_group) = match self.simulation.direction {
            Direction::Forward => (&self.simulation.group_a, &self.simulation.group_b),
            Direction::Backward => (&self.simulation.group_b, &self.simulation.group_a),
        };

        self.processor.step(
            &self.device_context,
            app_state,
            &self.simulation,
            source_group,
            target_group,
        );

        self.simulation.direction = self.simulation.direction.invert();
    }

    pub fn advance(&mut self, app_state: &mut AppState) {
        match self.simulation.time_flow {
            TimeFlow::Running => self.step_simulation(app_state),
            TimeFlow::Step => {
                self.step_simulation(app_state);
                self.simulation.time_flow = TimeFlow::Paused;
            }
            _ => {}
        }
    }

    pub fn render(&mut self, app_state: &mut AppState) {
        let particles_set = match self.simulation.direction {
            Direction::Forward => self.simulation.group_a.descriptor_set,
            Direction::Backward => self.simulation.group_b.descriptor_set,
        };

        self.renderer.step(
            &self.device_context,
            particles_set,
            self.simulation.fixed_set,
            app_state,
            &self.simulation,
            &self.simulation.camera,
        );
    }

    pub fn zoom(&mut self, mouse_position: Vec2, delta: f32) {
        let before = self
            .renderer
            .screen_to_world(mouse_position, &self.simulation.camera);

        self.simulation
            .camera
            .zoom_by(delta, self.simulation.grid_width);

        let after = self
            .renderer
            .screen_to_world(mouse_position, &self.simulation.camera);

        self.simulation
            .camera
            .pan(before - after, self.simulation.grid_width);
    }

    pub fn pan(&mut self, old_mouse_position: Vec2, new_mouse_position: Vec2) {
        let before = self
            .renderer
            .screen_to_world(old_mouse_position, &self.simulation.camera);
        let after = self
            .renderer
            .screen_to_world(new_mouse_position, &self.simulation.camera);

        self.simulation
            .camera
            .pan(before - after, self.simulation.grid_width);
    }

    pub fn generate_world(
        &mut self,
        world_size: u32,
        particle_count: u32,
        _particle_type_count: u32,
    ) {
        let replacement = Simulation::generate_world(
            &self.device_context,
            &mut self.buffer_manager,
            self.ping_pong_layout,
            self.fixed_layout,
            &self.force_matrix,
            &self.poles_offsets,
            world_size,
            particle_count,
        );
        self.replace_simulation(replacement);
    }

    pub fn load_world(&mut self) {
        match Simulation::load_world(
            &self.device_context,
            &mut self.buffer_manager,
            self.ping_pong_layout,
            self.fixed_layout,
            &self.force_matrix,
            &self.poles_offsets,
        ) {
            Ok(Some(replacement)) => self.replace_simulation(replacement),
            Ok(None) => {}
            Err(error) => eprintln!("failed to load world: {error:#}"),
        }
    }

    pub fn save_world(&mut self) {
        if let Err(error) = self
            .simulation
            .save_world(&self.device_context, &mut self.buffer_manager)
        {
            eprintln!("failed to save world: {error:#}");
        }
    }

    fn replace_simulation(&mut self, replacement: Simulation) {
        unsafe {
            self.device_context
                .logical_device
                .device_wait_idle()
                .expect("failed to idle the device before replacing the simulation");
        }

        let old_simulation = std::mem::replace(&mut self.simulation, replacement);
        old_simulation.destroy(&self.device_context, &mut self.buffer_manager);
    }

    pub fn destroy(mut self) {
        let device = &self.device_context.logical_device;

        unsafe {
            if let Err(err) = device.device_wait_idle() {
                eprintln!("device_wait_idle failed: {err}");
            }

            self.processor.destroy(device);
            self.renderer.destroy(device);
            self.simulation
                .destroy(&self.device_context, &mut self.buffer_manager);

            self.buffer_manager.destroy_buffer(self.force_matrix);
            self.buffer_manager.destroy_buffer(self.poles_offsets);
            device.destroy_descriptor_set_layout(self.ping_pong_layout, None);
            device.destroy_descriptor_set_layout(self.fixed_layout, None);

            self.buffer_manager.destroy();
            self.device_context.destroy();
            self.vulkan_context.destroy();
        }
    }
}
