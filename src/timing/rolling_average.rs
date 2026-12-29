use crate::timing::average::Average;

const RETAINED: f64 = 0.95;

#[derive(Clone, Default)]
pub struct RollingAverage {
    current: Option<f64>,
}

impl RollingAverage {
    pub fn new() -> Self {
        Self::default()
    }
}

impl Average for RollingAverage {
    fn next(&mut self, ms: f64) -> f64 {
        let value = match self.current {
            Some(previous) => previous * RETAINED + ms * (1.0 - RETAINED),
            None => ms,
        };

        self.current = Some(value);
        value
    }

    fn push(&mut self, ms: f64) {
        self.next(ms);
    }

    fn current(&self) -> Option<f64> {
        self.current
    }
}
