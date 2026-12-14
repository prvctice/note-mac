//! Platform output conversion. Implementations must have a fixed length during
//! a pull; clear/write must not allocate, block, perform I/O or call application
//! code. `write_sample` reports whether the converted sample is non-silent.
pub trait Output {
    fn sample_count(&self) -> usize;
    fn fill_silence(&mut self);
    fn write_sample(&mut self, index: usize, value: f32) -> bool;
}
impl Output for [f32] {
    fn sample_count(&self) -> usize {
        self.len()
    }
    fn fill_silence(&mut self) {
        self.fill(0.0);
    }
    fn write_sample(&mut self, index: usize, value: f32) -> bool {
        self[index] = value;
        value != 0.0
    }
}
impl<const N: usize> Output for [f32; N] {
    fn sample_count(&self) -> usize {
        N
    }
    fn fill_silence(&mut self) {
        self.fill(0.0);
    }
    fn write_sample(&mut self, index: usize, value: f32) -> bool {
        self[index] = value;
        value != 0.0
    }
}
