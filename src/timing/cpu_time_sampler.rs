use std::time::Instant;

use crate::timing::average::Average;

const MS: f64 = 1000.0;

pub struct TimeSampler<T: Average> {
    instant: Option<Instant>,
    average: T,
}

impl<T: Average> TimeSampler<T> {
    pub fn new(average: T) -> Self {
        Self {
            instant: None,
            average,
        }
    }

    pub fn record(&mut self) -> Option<f64> {
        let now = Instant::now();
        let previous = self.instant.replace(now)?;
        let elapsed_ms = now.duration_since(previous).as_secs_f64() * MS;

        Some(self.average.next(elapsed_ms))
    }
}
