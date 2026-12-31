use ash::vk;

use crate::{
    camera::CameraProjection,
    device_context::DeviceContext,
    device_destructible::DeviceDestructible,
    renderer::scene_renderer::SceneRenderer,
    shader_file::include_shader_file,
    simulation::{
        CELL_CAPACITY, PARTICLE_BODY_RADIUS, PARTICLE_POLES_AMOUNT, PARTICLE_TYPE_AMOUNT,
        Simulation,
    },
};

#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
struct PushConstants {
    cell_capacity: u32,

    camera_projection: CameraProjection,

    particle_radius: f32,

    particle_type_amount: u32,
    particle_pole_amount: u32,
}

pub struct ParticleRenderer {
    pipeline: vk::Pipeline,
    pipeline_layout: vk::PipelineLayout,
}

impl ParticleRenderer {
    pub fn new(
        device_context: &DeviceContext,
        fixed_layout: vk::DescriptorSetLayout,
        ping_pong_layout: vk::DescriptorSetLayout,
        color_format: vk::Format,
    ) -> Self {
        let set_layouts = [fixed_layout, ping_pong_layout];
        let push_ranges = [vk::PushConstantRange::default()
            .stage_flags(vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT)
            .size(size_of::<PushConstants>() as u32)
            .offset(0)];

        let pipeline_layout = unsafe {
            device_context
                .logical_device
                .create_pipeline_layout(
                    &vk::PipelineLayoutCreateInfo::default()
                        .set_layouts(&set_layouts)
                        .push_constant_ranges(&push_ranges),
                    None,
                )
                .expect("failed to create the particle renderer pipeline layout")
        };

        let pipeline = SceneRenderer::create_scene_pipeline(
            device_context,
            color_format,
            pipeline_layout,
            include_shader_file!("graphics.draw_particles.vert.spv"),
            include_shader_file!("graphics.draw_particles.frag.spv"),
        );
        Self {
            pipeline,
            pipeline_layout,
        }
    }

    pub fn record(
        &self,
        device: &ash::Device,
        camera_projection: CameraProjection,
        command_buffer: vk::CommandBuffer,
        particle_set: vk::DescriptorSet,
        fixed_set: vk::DescriptorSet,
        simulation: &Simulation,
    ) {
        unsafe {
            let push_constants = PushConstants {
                cell_capacity: CELL_CAPACITY,
                particle_radius: PARTICLE_BODY_RADIUS,

                camera_projection,

                particle_type_amount: PARTICLE_TYPE_AMOUNT,
                particle_pole_amount: PARTICLE_POLES_AMOUNT,
            };
            let push_constants_bytes = bytemuck::bytes_of(&push_constants);

            device.cmd_bind_pipeline(
                command_buffer,
                vk::PipelineBindPoint::GRAPHICS,
                self.pipeline,
            );

            device.cmd_push_constants(
                command_buffer,
                self.pipeline_layout,
                vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT,
                0,
                push_constants_bytes,
            );

            device.cmd_bind_descriptor_sets(
                command_buffer,
                vk::PipelineBindPoint::GRAPHICS,
                self.pipeline_layout,
                0,
                &[fixed_set, particle_set],
                &[],
            );

            device.cmd_draw(command_buffer, 4, simulation.total_capacity, 0, 0);
        }
    }
}

impl DeviceDestructible for ParticleRenderer {
    unsafe fn destroy(self, device: &ash::Device) {
        unsafe {
            device.destroy_pipeline(self.pipeline, None);
            device.destroy_pipeline_layout(self.pipeline_layout, None);
        }
    }
}
