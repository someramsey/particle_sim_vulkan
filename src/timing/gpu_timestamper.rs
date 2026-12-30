use ash::vk;

use crate::{
    device_context::DeviceContext, device_destructible::DeviceDestructible,
    timing::average::Average,
};

#[derive(Clone, Copy)]
pub struct TimestampCategoryTicket {
    id: u32,
}

// tells which set of query slots belongs to a given command buffer.
#[derive(Clone, Copy)]
pub struct TimestampPairTicket {
    id: u32,
}

#[derive(Default)]
pub struct GpuTimestamperLayout {
    ticket_count: u32,
    category_count: u32,
}
pub struct GpuTimingCategory<TAverage: Average> {
    pub average: TAverage,
    pub ticket: TimestampCategoryTicket,
}

impl<T: Average> GpuTimingCategory<T> {
    pub fn new(average: T, ticket: TimestampCategoryTicket) -> Self {
        Self { average, ticket }
    }

    pub fn record(&mut self, gpu_timestamper: &GpuTimestamper) -> Option<f64> {
        gpu_timestamper
            .retrieve(self.ticket)
            .map(|sample| self.average.next(sample))
    }
}

impl GpuTimestamperLayout {
    pub fn new() -> Self {
        Self {
            ticket_count: 0,
            category_count: 0,
        }
    }

    pub fn timestamp_ticket(&mut self) -> TimestampPairTicket {
        let ticket = TimestampPairTicket {
            id: self.ticket_count,
        };
        self.ticket_count += 1;
        ticket
    }

    pub fn category_ticket(&mut self) -> TimestampCategoryTicket {
        let category = TimestampCategoryTicket {
            id: self.category_count,
        };
        self.category_count += 1;
        category
    }
}

struct GpuTimestamperState {
    query_pool: vk::QueryPool,
    durations_ms: Vec<Option<f64>>,
    period_ms: f64,
    timestamp_mask: u64,
}

impl GpuTimestamperState {
    fn elapsed_ms_between(&self, start: u64, end: u64) -> f64 {
        (end.wrapping_sub(start) & self.timestamp_mask) as f64 * self.period_ms
    }

    fn slots_per_ticket(&self) -> u32 {
        self.durations_ms.len() as u32 * 2
    }

    fn slot_index_at_ticket(&self, ticket: TimestampPairTicket) -> u32 {
        ticket.id * self.slots_per_ticket()
    }

    fn slot_index_at_category(
        &self,
        ticket: TimestampPairTicket,
        category: TimestampCategoryTicket,
    ) -> u32 {
        self.slot_index_at_ticket(ticket) + category.id * 2
    }
}

pub struct GpuTimestamper(Option<GpuTimestamperState>);

impl GpuTimestamper {
    pub fn new(layout: GpuTimestamperLayout, device_context: &DeviceContext) -> Self {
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
                .expect("failed to create the GPU timestamp query pool");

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

        Self(Some(GpuTimestamperState {
            query_pool,
            durations_ms: vec![None; layout.category_count as usize],
            period_ms: support.period_ns as f64 / NANOS_PER_MILLI,
            timestamp_mask,
        }))
    }

    pub unsafe fn record_timestamp_begin(
        &self,
        device: &ash::Device,
        command_buffer: vk::CommandBuffer,
        ticket: TimestampPairTicket,
        category: TimestampCategoryTicket,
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

    pub unsafe fn record_timestamp_end(
        &self,
        device: &ash::Device,
        command_buffer: vk::CommandBuffer,
        ticket: TimestampPairTicket,
        category: TimestampCategoryTicket,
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
    pub unsafe fn collect(&mut self, device: &ash::Device, ticket: TimestampPairTicket) {
        let Self(Some(state)) = self else {
            return;
        };

        let mut data = vec![[0u64; 2]; state.slots_per_ticket() as usize];
        let result = unsafe {
            device.get_query_pool_results(
                state.query_pool,
                state.slot_index_at_ticket(ticket),
                &mut data,
                vk::QueryResultFlags::TYPE_64 | vk::QueryResultFlags::WITH_AVAILABILITY,
            )
        };

        state.durations_ms.fill(None);

        if matches!(result, Ok(()) | Err(vk::Result::NOT_READY)) {
            for (index, pair) in data.chunks_exact(2).enumerate() {
                let ([start, start_ready], [end, end_ready]) = (pair[0], pair[1]);

                if start_ready != 0 && end_ready != 0 {
                    state.durations_ms[index] = Some(state.elapsed_ms_between(start, end));
                }
            }
        }
    }

    pub unsafe fn record_reset_slots(
        &self,
        device: &ash::Device,
        command_buffer: vk::CommandBuffer,
        ticket: TimestampPairTicket,
    ) {
        let Self(Some(state)) = self else {
            return;
        };

        unsafe {
            device.cmd_reset_query_pool(
                command_buffer,
                state.query_pool,
                state.slot_index_at_ticket(ticket),
                state.slots_per_ticket(),
            );
        }
    }

    pub fn retrieve(&self, category: TimestampCategoryTicket) -> Option<f64> {
        let Self(Some(state)) = self else {
            return None;
        };

        state.durations_ms[category.id as usize]
    }
}

impl DeviceDestructible for GpuTimestamper {
    unsafe fn destroy(self, device: &ash::Device) {
        if let Some(state) = self.0 {
            unsafe { device.destroy_query_pool(state.query_pool, None) };
        }
    }
}
