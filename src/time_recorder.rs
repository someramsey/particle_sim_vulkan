use ash::vk;

use crate::{device_context::DeviceContext, device_destructible::DeviceDestructible};

const SAMPLE_WINDOW: usize = 120;

#[derive(Clone, Copy)]
pub struct TimingCategoryTicket {
    id: u32,
}

// tells which set of query slots belongs to a given command buffer.
#[derive(Clone, Copy)]
pub struct TimestampTicket {
    id: u32,
}

#[derive(Default)]
pub struct TimeRecorderLayout {
    ticket_count: u32,
    category_count: u32,
}

impl TimeRecorderLayout {
    pub fn new() -> Self {
        Self {
            ticket_count: 0,
            category_count: 0,
        }
    }

    pub fn create_timestamp_ticket(&mut self) -> TimestampTicket {
        let ticket = TimestampTicket {
            id: self.ticket_count,
        };
        self.ticket_count += 1;
        ticket
    }

    pub fn create_timing_category_ticket(&mut self) -> TimingCategoryTicket {
        let category = TimingCategoryTicket {
            id: self.category_count,
        };
        self.category_count += 1;
        category
    }
}

#[derive(Clone)]
struct TimingLog {
    samples: [f64; SAMPLE_WINDOW],
    next: usize,
    filled_length: usize,
}

impl TimingLog {
    fn new() -> Self {
        Self {
            samples: [0.0; SAMPLE_WINDOW],
            next: 0,
            filled_length: 0,
        }
    }

    fn push(&mut self, ms: f64) {
        self.samples[self.next] = ms;
        self.next = (self.next + 1) % SAMPLE_WINDOW;
        self.filled_length = (self.filled_length + 1).min(SAMPLE_WINDOW);
    }

    fn average(&self) -> Option<f64> {
        (self.filled_length > 0).then(|| {
            self.samples[..self.filled_length].iter().sum::<f64>() / self.filled_length as f64
        })
    }
}

struct TimeRecorderState {
    query_pool: vk::QueryPool,
    logs: Vec<TimingLog>,
    period_ms: f64,
    timestamp_mask: u64,
}

impl TimeRecorderState {
    fn elapsed_ms_between(&self, start: u64, end: u64) -> f64 {
        (end.wrapping_sub(start) & self.timestamp_mask) as f64 * self.period_ms
    }

    fn slots_per_ticket(&self) -> u32 {
        self.logs.len() as u32 * 2
    }

    fn slot_index_at_ticket(&self, ticket: TimestampTicket) -> u32 {
        ticket.id * self.slots_per_ticket()
    }

    fn slot_index_at_category(
        &self,
        ticket: TimestampTicket,
        category: TimingCategoryTicket,
    ) -> u32 {
        self.slot_index_at_ticket(ticket) + category.id * 2
    }
}

pub struct TimeRecorder(Option<TimeRecorderState>);

impl TimeRecorder {
    pub fn new(layout: TimeRecorderLayout, device_context: &DeviceContext) -> Self {
        let Some(support) = &device_context.timestamp_support else {
            return Self(None);
        };

        let pool_size = layout.ticket_count * layout.category_count * 2;

        if pool_size == 0 {
            return Self(None);
        }

        let info = vk::QueryPoolCreateInfo::default()
            .query_type(vk::QueryType::TIMESTAMP)
            .query_count(pool_size);

        let query_pool = unsafe {
            let pool = device_context
                .logical_device
                .create_query_pool(&info, None)
                .unwrap();

            device_context
                .logical_device
                .reset_query_pool(pool, 0, pool_size);

            pool
        };

        let timestamp_mask = match support.valid_bits {
            64.. => u64::MAX,
            bits => (1u64 << bits) - 1,
        };

        const NANOS_PER_MILLI: f64 = 1.0e6;

        Self(Some(TimeRecorderState {
            query_pool,
            logs: vec![TimingLog::new(); layout.category_count as usize],
            period_ms: support.period_ns as f64 / NANOS_PER_MILLI,
            timestamp_mask,
        }))
    }

    pub fn record_begin(
        &self,
        device: &ash::Device,
        command_buffer: vk::CommandBuffer,
        ticket: TimestampTicket,
        category: TimingCategoryTicket,
    ) {
        let Self(Some(state)) = self else {
            return;
        };

        unsafe {
            device.cmd_write_timestamp2(
                command_buffer,
                vk::PipelineStageFlags2::ALL_COMMANDS,
                state.query_pool,
                state.slot_index_at_category(ticket, category),
            );
        }
    }

    pub fn record_end(
        &self,
        device: &ash::Device,
        command_buffer: vk::CommandBuffer,
        ticket: TimestampTicket,
        category: TimingCategoryTicket,
    ) {
        let Self(Some(state)) = self else {
            return;
        };

        unsafe {
            device.cmd_write_timestamp2(
                command_buffer,
                vk::PipelineStageFlags2::ALL_COMMANDS,
                state.query_pool,
                state.slot_index_at_category(ticket, category) + 1,
            );
        }
    }

    //needs to be called once per CommandBuffer
    pub fn collect(
        &mut self,
        device: &ash::Device,
        command_buffer: vk::CommandBuffer,
        ticket: TimestampTicket,
    ) {
        let Self(Some(state)) = self else {
            return;
        };

        let first_slot = state.slot_index_at_ticket(ticket);
        let mut ticks = vec![0u64; state.slots_per_ticket() as usize];
        let result = unsafe {
            device.get_query_pool_results(
                state.query_pool,
                first_slot,
                &mut ticks,
                vk::QueryResultFlags::TYPE_64,
            )
        };

        if result.is_ok() {
            for (index, pair) in ticks.chunks_exact(2).enumerate() {
                let ms = state.elapsed_ms_between(pair[0], pair[1]);
                state.logs[index].push(ms);
            }
        }

        unsafe {
            device.cmd_reset_query_pool(
                command_buffer,
                state.query_pool,
                first_slot,
                state.slots_per_ticket(),
            );
        }
    }

    pub fn average(&self, category: TimingCategoryTicket) -> Option<f64> {
        let Self(Some(state)) = self else {
            return None;
        };

        state.logs[category.id as usize].average()
    }
}

impl DeviceDestructible for TimeRecorder {
    unsafe fn destroy(self, device: &ash::Device) {
        if let Some(state) = self.0 {
            unsafe { device.destroy_query_pool(state.query_pool, None) };
        }
    }
}
