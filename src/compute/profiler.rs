use ash::vk;

use crate::{
    app::AppState,
    device_context::DeviceContext,
    device_destructible::DeviceDestructible,
    timing::{
        cpu_time_sampler::TimeSampler,
        gpu_timestamper::{
            GpuTimestamper, GpuTimestamperLayout, GpuTimingCategory, TimestampCategoryTicket,
            TimestampPairTicket,
        },
        rolling_average::RollingAverage,
        window_average::SampleWindowAverage,
    },
};

pub struct Profiler {
    frame_time_sampler: TimeSampler<SampleWindowAverage>,
    physics_category: GpuTimingCategory<RollingAverage>,

    pub gpu_timestamper: GpuTimestamper,
}

impl Profiler {
    pub fn new(
        device_context: &DeviceContext,
        gpu_timestamper_layout: GpuTimestamperLayout,
        physics_ticket: TimestampCategoryTicket,
    ) -> Self {
        let frame_time_sampler = TimeSampler::new(SampleWindowAverage::new());

        let physics_category = GpuTimingCategory::new(RollingAverage::new(), physics_ticket);

        let gpu_timestamper = GpuTimestamper::new(gpu_timestamper_layout, device_context);

        Self {
            gpu_timestamper,
            physics_category,
            frame_time_sampler,
        }
    }

    pub fn record(
        &mut self,
        device: &ash::Device,
        timestamp_ticket: TimestampPairTicket,
        app_state: &mut AppState,
    ) {
        unsafe {
            self.gpu_timestamper.collect(device, timestamp_ticket);
        }

        app_state.timing_stats.physics_ms = self.physics_category.record(&self.gpu_timestamper);

        app_state.timing_stats.compute_interval_ms = self.frame_time_sampler.record();
    }

    pub unsafe fn reset_timestamper(
        &mut self,
        device: &ash::Device,
        command_buffer: vk::CommandBuffer,
        timestamp_ticket: TimestampPairTicket,
    ) {
        unsafe {
            self.gpu_timestamper
                .record_reset_slots(device, command_buffer, timestamp_ticket);
        }
    }

    pub unsafe fn destroy(self, device: &ash::Device) {
        unsafe {
            self.gpu_timestamper.destroy(device);
        }
    }
}
