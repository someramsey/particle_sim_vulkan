use crate::timing::average::Average;

const WINDOW_LENGTH: usize = 120;

#[derive(Clone)]
pub struct SampleWindowAverage {
    samples: [f64; WINDOW_LENGTH],
    next: usize,
    filled_length: usize,
}

impl SampleWindowAverage {
    pub fn new() -> Self {
        Self {
            samples: [0.0; WINDOW_LENGTH],
            next: 0,
            filled_length: 0,
        }
    }

    fn mean(&self) -> f64 {
        self.samples[..self.filled_length].iter().sum::<f64>() / self.filled_length as f64
    }
}

impl Average for SampleWindowAverage {
    fn push(&mut self, ms: f64) {
        self.samples[self.next] = ms;
        self.next = (self.next + 1) % WINDOW_LENGTH;
        self.filled_length = (self.filled_length + 1).min(WINDOW_LENGTH);
    }

    fn next(&mut self, ms: f64) -> f64 {
        self.push(ms);
        self.mean()
    }

    fn current(&self) -> Option<f64> {
        (self.filled_length > 0).then(|| self.mean())
    }
}
