use ash::vk;

use crate::{
    device_context::DeviceContext,
    device_destructible::DeviceDestructible,
    graphics::renderer::IN_FLIGHT_FRAME_COUNT,
    time_recorder::{TimeRecorderLayout, TimestampTicket},
};

pub struct FrameInFlight {
    pub command_buffer: vk::CommandBuffer,
    pub in_flight_fence: vk::Fence,
    pub image_acquired_semaphore: vk::Semaphore,
    pub timestamp_ticket: TimestampTicket,
}

pub struct FrameInFlightCarousel {
    command_pool: vk::CommandPool,
    frame_slots: [FrameInFlight; IN_FLIGHT_FRAME_COUNT],
    frame_slot_index_counter: usize,
}

impl FrameInFlightCarousel {
    pub fn new(
        device_context: &DeviceContext,
        time_recorder_layout: &mut TimeRecorderLayout,
    ) -> Self {
        let command_pool =
            device_context.create_command_pool(vk::CommandPoolCreateFlags::RESET_COMMAND_BUFFER);

        let command_buffers: [vk::CommandBuffer; IN_FLIGHT_FRAME_COUNT] = device_context
            .allocate_command_buffers(command_pool, IN_FLIGHT_FRAME_COUNT as u32)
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
                    .unwrap()
            };

            let image_acquired_semaphore = unsafe {
                device_context
                    .logical_device
                    .create_semaphore(&vk::SemaphoreCreateInfo::default(), None)
                    .unwrap()
            };
            let timestamp_ticket = time_recorder_layout.create_timestamp_ticket();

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
            device.wait_for_fences(&fences, true, u64::MAX).unwrap();

            for slot in self.frame_slots {
                device.destroy_fence(slot.in_flight_fence, None);
                device.destroy_semaphore(slot.image_acquired_semaphore, None);
            }

            device.destroy_command_pool(self.command_pool, None);
        }
    }
}
