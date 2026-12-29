use ash::vk;

use crate::{
    app::AppState,
    device_context::DeviceContext,
    device_destructible::DeviceDestructible,
    timing::{
        cpu_time_sampler::TimeSampler,
        gpu_timestamper::{
            GpuTimestamper, GpuTimestamperLayout, GpuTimingCategory, TimestampTicket,
        },
        rolling_average::RollingAverage,
        window_average::SampleWindowAverage,
    },
};

pub struct Profiler {
    frame_time_sampler: TimeSampler<SampleWindowAverage>,
    pub scene_rendering: GpuTimingCategory<RollingAverage>,
    pub gui_rendering: GpuTimingCategory<RollingAverage>,

    pub gpu_timestamper: GpuTimestamper,
}

impl Profiler {
    pub fn new(
        mut timestamper_layout: GpuTimestamperLayout,
        device_context: &DeviceContext,
    ) -> Self {
        let frame_time_sampler = TimeSampler::new(SampleWindowAverage::new());

        let scene_rendering =
            GpuTimingCategory::new(RollingAverage::new(), timestamper_layout.category_ticket());
        let gui_rendering =
            GpuTimingCategory::new(RollingAverage::new(), timestamper_layout.category_ticket());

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
        timestamp_ticket: TimestampTicket,
        app_state: &mut AppState,
    ) {
        self.gpu_timestamper.collect(device, timestamp_ticket);

        app_state.timing_stats.scene_render_ms = self.scene_rendering.record(&self.gpu_timestamper);
        app_state.timing_stats.gui_render_ms = self.gui_rendering.record(&self.gpu_timestamper);

        app_state.timing_stats.render_interval_ms = self.frame_time_sampler.record();
    }

    pub fn reset_timestamper(
        &mut self,
        device: &ash::Device,
        command_buffer: vk::CommandBuffer,
        timestamp_ticket: TimestampTicket,
    ) {
        self.gpu_timestamper
            .reset_slots(device, command_buffer, timestamp_ticket);
    }

    pub unsafe fn destroy(self, device: &ash::Device) {
        unsafe {
            self.gpu_timestamper.destroy(device);
        }
    }
}
