use ash::vk;

use crate::{
    device_context::DeviceContext,
    device_destructible::DeviceDestructible,
    graphics::renderer::IN_FLIGHT_FRAME_COUNT,
    timing::gpu_timestamper::{GpuTimestamperLayout, TimestampPairTicket},
};

pub struct FrameInFlight {
    pub command_buffer: vk::CommandBuffer,
    pub in_flight_fence: vk::Fence,
    pub image_acquired_semaphore: vk::Semaphore,
    pub timestamp_ticket: TimestampPairTicket,
}

pub struct FrameInFlightCarousel {
    command_pool: vk::CommandPool,
    frame_slots: [FrameInFlight; IN_FLIGHT_FRAME_COUNT],
    frame_slot_index_counter: usize,
}

impl FrameInFlightCarousel {
    pub fn new(
        device_context: &DeviceContext,
        gpu_timestamper_layout: &mut GpuTimestamperLayout,
    ) -> Self {
        let command_pool = unsafe {
            let info = vk::CommandPoolCreateInfo::default()
                .flags(vk::CommandPoolCreateFlags::RESET_COMMAND_BUFFER)
                .queue_family_index(device_context.queue_family_index);

            device_context
                .logical_device
                .create_command_pool(&info, None)
                .expect("failed to create the renderer command pool")
        };

        let command_buffers: [vk::CommandBuffer; IN_FLIGHT_FRAME_COUNT] = unsafe {
            let info = vk::CommandBufferAllocateInfo::default()
                .level(vk::CommandBufferLevel::PRIMARY)
                .command_pool(command_pool)
                .command_buffer_count(IN_FLIGHT_FRAME_COUNT as u32);

            device_context
                .logical_device
                .allocate_command_buffers(&info)
                .expect("failed to allocate renderer command buffers")
        }
        .try_into()
        .unwrap();

        let frame_slots = command_buffers.map(|command_buffer| {
            let in_flight_fence = unsafe {
                device_context
                    .logical_device
                    .create_fence(
                        &vk::FenceCreateInfo::default().flags(vk::FenceCreateFlags::SIGNALED),
                        None,
                    )
                    .expect("failed to create renderer fence")
            };

            let image_acquired_semaphore = unsafe {
                device_context
                    .logical_device
                    .create_semaphore(&vk::SemaphoreCreateInfo::default(), None)
                    .expect("failed to create image acquired semaphore")
            };
            let timestamp_ticket = gpu_timestamper_layout.timestamp_ticket();

            FrameInFlight {
                command_buffer,
                in_flight_fence,
                image_acquired_semaphore,
                timestamp_ticket,
            }
        });

        FrameInFlightCarousel {
            frame_slots,
            command_pool,
            frame_slot_index_counter: 0,
        }
    }

    pub fn next_frame<'a>(&'a mut self) -> &'a FrameInFlight {
        let frame_index = self.frame_slot_index_counter;
        self.frame_slot_index_counter = (frame_index + 1) % IN_FLIGHT_FRAME_COUNT;

        &mut self.frame_slots[frame_index]
    }
}

impl DeviceDestructible for FrameInFlightCarousel {
    unsafe fn destroy(self, device: &ash::Device) {
        unsafe {
            let fences = self.frame_slots.each_ref().map(|slot| slot.in_flight_fence);
            device
                .wait_for_fences(&fences, true, u64::MAX)
                .expect("failed to wait for inflight fences during destruction");

            for slot in self.frame_slots {
                device.destroy_fence(slot.in_flight_fence, None);
                device.destroy_semaphore(slot.image_acquired_semaphore, None);
            }

            device.destroy_command_pool(self.command_pool, None);
        }
    }
}
