const WINDOW_LENGTH: usize = 120;

#[derive(Clone)]
pub struct SampleWindow {
    samples: [f64; WINDOW_LENGTH],
    next: usize,
    filled_length: usize,
}

impl SampleWindow {
    pub fn new() -> Self {
        Self {
            samples: [0.0; WINDOW_LENGTH],
            next: 0,
            filled_length: 0,
        }
    }

    pub fn push(&mut self, ms: f64) {
        self.samples[self.next] = ms;
        self.next = (self.next + 1) % WINDOW_LENGTH;
        self.filled_length = (self.filled_length + 1).min(WINDOW_LENGTH);
    }

    pub fn average(&self) -> Option<f64> {
        (self.filled_length > 0).then(|| {
            self.samples[..self.filled_length].iter().sum::<f64>() / self.filled_length as f64
        })
    }
}
