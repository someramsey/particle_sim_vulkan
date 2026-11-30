use ash::vk;

use crate::device_context::DeviceContext;

const WINDOW: usize = 120;

#[derive(Clone, Copy)]
pub struct TimestampTicket {
    pool_slot: u32,
}

struct TimingHistory {
    samples: [f64; WINDOW],
    next: usize,
    length: usize,
}

impl TimingHistory {
    fn new() -> Self {
        Self {
            samples: [0.0; WINDOW],
            next: 0,
            length: 0,
        }
    }

    fn push(&mut self, ms: f64) {
        self.samples[self.next] = ms;
        self.next = (self.next + 1) % WINDOW;
        self.length = (self.length + 1).min(WINDOW);
    }

    fn average(&self) -> Option<f64> {
        (self.length > 0)
            .then(|| self.samples[..self.length].iter().sum::<f64>() / self.length as f64)
    }
}

struct TimeRecorderState {
    query_pool: vk::QueryPool,
    pool_size: u32,

    history: TimingHistory,

    period_ms: f64,
    timestamp_mask: u64,
    timer_amount: u32,
}

impl TimeRecorderState {
    fn elapsed_ms(&self, start: u64, end: u64) -> f64 {
        (end.wrapping_sub(start) & self.timestamp_mask) as f64 * self.period_ms
    }

    fn record(&mut self, device: &ash::Device, pool_slot: u32) {
        let mut ticks = [0u64; 2];
        let result = unsafe {
            device.get_query_pool_results(
                self.query_pool,
                pool_slot,
                &mut ticks,
                vk::QueryResultFlags::TYPE_64,
            )
        };

        if result.is_ok() {
            self.history.push(self.elapsed_ms(ticks[0], ticks[1]));
        }
    }
}

pub struct TimeRecorder(Option<TimeRecorderState>);

impl TimeRecorder {
    pub fn create(device_context: &DeviceContext, timer_amount: u32) -> Self {
        let Some(support) = &device_context.timestamp_support else {
            return Self(None);
        };

        let info: vk::QueryPoolCreateInfo<'_> = vk::QueryPoolCreateInfo::default()
            .query_type(vk::QueryType::TIMESTAMP)
            .query_count(timer_amount * 2);

        let query_pool = unsafe {
            let pool = device_context
                .logical_device
                .create_query_pool(&info, None)
                .unwrap();

            device_context
                .logical_device
                .reset_query_pool(pool, 0, timer_amount * 2);

            pool
        };

        let timestamp_mask = match support.valid_bits {
            64.. => u64::MAX,
            bits => (1u64 << bits) - 1,
        };

        const NANOS_PER_MILLI: f64 = 1.0e6;

        Self(Some(TimeRecorderState {
            query_pool,
            pool_size: timer_amount,
            history: TimingHistory::new(),
            period_ms: support.period_ns as f64 / NANOS_PER_MILLI,
            timestamp_mask,
            timer_amount: 0,
        }))
    }

    pub fn create_timestamp_ticket(&mut self) -> TimestampTicket {
        let Some(state) = &mut self.0 else {
            return TimestampTicket { pool_slot: 0 };
        };

        let index = state.timer_amount;
        assert!(index < state.pool_size, "timer pool exhausted");
        state.timer_amount += 1;

        TimestampTicket {
            pool_slot: index * 2,
        }
    }

    pub fn mark_begin_time(
        &mut self,
        device_context: &DeviceContext,
        command_buffer: vk::CommandBuffer,
        ticket: TimestampTicket,
    ) {
        let Self(Some(state)) = self else {
            return;
        };

        unsafe {
            device_context.logical_device.cmd_reset_query_pool(
                command_buffer,
                state.query_pool,
                ticket.pool_slot,
                2,
            );
            device_context.logical_device.cmd_write_timestamp2(
                command_buffer,
                vk::PipelineStageFlags2::ALL_COMMANDS,
                state.query_pool,
                ticket.pool_slot,
            );
        }
    }

    pub fn mark_end_time(
        &self,
        device_context: &DeviceContext,
        command_buffer: vk::CommandBuffer,
        ticket: TimestampTicket,
    ) {
        let Self(Some(state)) = self else {
            return;
        };

        unsafe {
            device_context.logical_device.cmd_write_timestamp2(
                command_buffer,
                vk::PipelineStageFlags2::ALL_COMMANDS,
                state.query_pool,
                ticket.pool_slot + 1,
            );
        }
    }

    pub fn record(&mut self, device_context: &DeviceContext, ticket: TimestampTicket) {
        let Self(Some(state)) = self else {
            return;
        };

        state.record(&device_context.logical_device, ticket.pool_slot);
    }

    pub fn average(&self) -> Option<f64> {
        if let Self(Some(state)) = self {
            state.history.average()
        } else {
            None
        }
    }

    pub fn destroy(self, device: &ash::Device) {
        if let Some(state) = self.0 {
            unsafe { device.destroy_query_pool(state.query_pool, None) };
        }
    }
}
