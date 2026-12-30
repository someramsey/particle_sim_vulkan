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
    scene_rendering: GpuTimingCategory<RollingAverage>,
    gui_rendering: GpuTimingCategory<RollingAverage>,

    pub gpu_timestamper: GpuTimestamper,
}

impl Profiler {
    pub fn new(
        device_context: &DeviceContext,
        timestamper_layout: GpuTimestamperLayout,
        particles_rendering_ticket: TimestampCategoryTicket,
        gui_rendering_ticket: TimestampCategoryTicket,
    ) -> Self {
        let frame_time_sampler = TimeSampler::new(SampleWindowAverage::new());

        let scene_rendering =
            GpuTimingCategory::new(RollingAverage::new(), particles_rendering_ticket);
        let gui_rendering = GpuTimingCategory::new(RollingAverage::new(), gui_rendering_ticket);

        let gpu_timestamper = GpuTimestamper::new(timestamper_layout, device_context);

        Self {
            gpu_timestamper,
            scene_rendering,
            gui_rendering,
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

        app_state.timing_stats.scene_render_ms = self.scene_rendering.record(&self.gpu_timestamper);
        app_state.timing_stats.gui_render_ms = self.gui_rendering.record(&self.gpu_timestamper);

        app_state.timing_stats.render_interval_ms = self.frame_time_sampler.record();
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
