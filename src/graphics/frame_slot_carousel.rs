use std::cell::Cell;

use ash::vk;

use crate::{
    device_context::DeviceContext,
    device_destructible::DeviceDestructible,
    graphics::renderer::IN_FLIGHT_FRAME_COUNT,
    time_recorder::{TimeRecorderLayout, TimestampTicket},
};

pub struct FrameSlot {
    pub command_buffer: vk::CommandBuffer,
    pub in_flight_fence: vk::Fence,
    pub image_acquired_semaphore: vk::Semaphore,
    pub timestamp_ticket: TimestampTicket,
}

pub struct FrameSlotCarousel {
    pub slots: Vec<FrameSlot>,
    command_pool: vk::CommandPool,
    slot_index_counter: Cell<usize>,
}

impl FrameSlotCarousel {
    pub fn new(
        device_context: &DeviceContext,
        time_recorder_layout: &mut TimeRecorderLayout,
    ) -> Self {
        let command_pool =
            device_context.create_command_pool(vk::CommandPoolCreateFlags::RESET_COMMAND_BUFFER);

        let slots = device_context
            .allocate_command_buffers(command_pool, IN_FLIGHT_FRAME_COUNT as u32)
            .into_iter()
            .map(|command_buffer| {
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

                FrameSlot {
                    command_buffer,
                    in_flight_fence,
                    image_acquired_semaphore,
                    timestamp_ticket: time_recorder_layout.create_timestamp_ticket(),
                }
            })
            .collect();

        FrameSlotCarousel {
            slots,
            command_pool,
            slot_index_counter: Cell::new(0),
        }
    }

    pub fn get_next_slot(&self) -> &FrameSlot {
        let slot_index = self.slot_index_counter.get();

        self.slot_index_counter
            .set((slot_index + 1) % self.slots.len());

        &self.slots[slot_index]
    }
}

impl DeviceDestructible for FrameSlotCarousel {
    unsafe fn destroy(self, device: &ash::Device) {
        unsafe {
            for slot in self.slots {
                device.destroy_fence(slot.in_flight_fence, None);
                device.destroy_semaphore(slot.image_acquired_semaphore, None);
            }

            device.destroy_command_pool(self.command_pool, None);
        }
    }
}
