use ash::vk;

use crate::device_context::{DeviceContext, TimestampSupport};

const TIMER_COUNT: u32 = 2;
const WINDOW: usize = 120;

pub struct Timer {
    pool_slot: u32,
    written: bool,
    samples: [f64; WINDOW],
    next: usize,
    length: usize,
}

impl Timer {
    fn push(&mut self, ms: f64) {
        self.samples[self.next] = ms;
        self.next = (self.next + 1) % WINDOW;
        self.length = (self.length + 1).min(WINDOW);
    }

    pub fn average(&self) -> Option<f64> {
        (self.length > 0)
            .then(|| self.samples[..self.length].iter().sum::<f64>() / self.length as f64)
    }
}

pub struct TimerManager {
    timestamp_support: TimestampSupport,
    timestamp_mask: u64,
    query_pool: vk::QueryPool,
    timer_amount: u32,
}

impl TimerManager {
    pub fn create(device_context: &DeviceContext, timestamp_support: TimestampSupport) -> Self {
        let info = vk::QueryPoolCreateInfo::default()
            .query_type(vk::QueryType::TIMESTAMP)
            .query_count(TIMER_COUNT * 2);

        let query_pool = unsafe {
            device_context
                .logical_device
                .create_query_pool(&info, None)
                .unwrap()
        };

        let timestamp_mask = match timestamp_support.valid_bits {
            64.. => u64::MAX,
            bits => (1u64 << bits) - 1,
        };

        Self {
            timestamp_support,
            timestamp_mask,
            query_pool,
            timer_amount: 0,
        }
    }

    pub fn create_timer(&mut self) -> Timer {
        let index = self.timer_amount;
        assert!(index < TIMER_COUNT, "timer pool exhausted");
        self.timer_amount += 1;

        Timer {
            pool_slot: index * 2,
            written: false,
            samples: [0.0; WINDOW],
            next: 0,
            length: 0,
        }
    }

    pub fn start_timer(
        &self,
        device: &ash::Device,
        command_buffer: vk::CommandBuffer,
        timer: &mut Timer,
    ) {
        if timer.written {
            let mut ticks = [0u64; 2];

            let result = unsafe {
                device.get_query_pool_results(
                    self.query_pool,
                    timer.pool_slot,
                    &mut ticks,
                    vk::QueryResultFlags::TYPE_64,
                )
            };

            if result.is_ok() {
                let elapsed = ticks[1].wrapping_sub(ticks[0]) & self.timestamp_mask;
                timer.push(elapsed as f64 * self.timestamp_support.period_ns as f64 / 1.0e6);
            }
        }

        unsafe {
            device.cmd_reset_query_pool(command_buffer, self.query_pool, timer.pool_slot, 2);
            device.cmd_write_timestamp2(
                command_buffer,
                vk::PipelineStageFlags2::ALL_COMMANDS,
                self.query_pool,
                timer.pool_slot,
            );
        }
    }

    pub fn end_timer(
        &self,
        device: &ash::Device,
        command_buffer: vk::CommandBuffer,
        timer: &mut Timer,
    ) {
        unsafe {
            device.cmd_write_timestamp2(
                command_buffer,
                vk::PipelineStageFlags2::ALL_COMMANDS,
                self.query_pool,
                timer.pool_slot + 1,
            );
        }

        timer.written = true;
    }

    pub fn destroy(self, device: &ash::Device) {
        unsafe { device.destroy_query_pool(self.query_pool, None) };
    }
}
