pub trait Average {
    fn next(&mut self, value: f64) -> f64;
    fn push(&mut self, value: f64);
    fn current(&self) -> Option<f64>;
}
