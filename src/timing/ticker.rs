use std::time::{Duration, Instant};

pub struct Ticker {
    next_tick: Instant,
}

impl Ticker {
    pub fn new() -> Self {
        Self {
            next_tick: Instant::now(),
        }
    }

    pub fn is_due(&mut self, fps: f64) -> bool {
        let now = Instant::now();

        if now < self.next_tick {
            return false;
        }

        let interval = Duration::from_secs_f64(1.0 / fps);
        self.next_tick += interval;

        if self.next_tick <= now {
            self.next_tick = now + interval;
        }

        true
    }

    pub fn next_tick(&self) -> Instant {
        self.next_tick
    }
}
