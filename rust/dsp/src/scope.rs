//! Instrument-scope modulators: sine LFOs that run once per instrument on an
//! engine and are shared by all of its voices (Rhodes's tremolo/pan and
//! chorus motion, Ice's tape wow and flutter). A modulator is the sum of its
//! LFOs, each `depth * sine(rate)`; voices read a modulator's value for the
//! current frame by index. The clock starts at the first voice's admission
//! frame and advances only while the owning family says so; the state is
//! fixed-size and the render path does not allocate.
use crate::waveform::{Oscillator, WaveTable};

/// Most modulators one instrument scope holds.
pub const MAX_MODULATORS: usize = 2;
/// Most LFOs summed into one modulator.
pub const MAX_LFOS: usize = 2;

/// One sine LFO: `depth * sine(rate Hz)`, in single precision as the
/// original oscillator and gain nodes compute it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Lfo {
    pub rate: f32,
    pub depth: f32,
}
/// The sum of `lfos[..count]`, in order.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Modulator {
    pub lfos: [Lfo; MAX_LFOS],
    pub count: usize,
}
impl Modulator {
    /// One LFO.
    pub const fn single(rate: f32, depth: f32) -> Self {
        Self {
            lfos: [
                Lfo { rate, depth },
                Lfo {
                    rate: 0.0,
                    depth: 0.0,
                },
            ],
            count: 1,
        }
    }
}
/// An instrument scope: `modulators[..count]`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ScopeProfile {
    pub modulators: [Modulator; MAX_MODULATORS],
    pub count: usize,
}
impl ScopeProfile {
    /// Counts in range and every rate and depth finite.
    pub fn valid(&self) -> bool {
        self.count <= MAX_MODULATORS
            && self.modulators[..self.count].iter().all(|m| {
                (1..=MAX_LFOS).contains(&m.count)
                    && m.lfos[..m.count]
                        .iter()
                        .all(|l| l.rate.is_finite() && l.depth.is_finite())
            })
    }
    /// Is `index` one of this scope's modulators?
    pub fn has(&self, index: usize) -> bool {
        index < self.count
    }
}

/// The running scope: one oscillator per LFO and the last 128 values of
/// each modulator (voices read the value for their parameter frame).
#[derive(Clone, Copy, Debug)]
pub(crate) struct Scope {
    profile: ScopeProfile,
    sources: [[Oscillator; MAX_LFOS]; MAX_MODULATORS],
    first_quantum: u64,
    history: [[f32; 128]; MAX_MODULATORS],
}
impl Scope {
    pub fn new(frame: u64, profile: ScopeProfile) -> Self {
        Self {
            profile,
            sources: [[Oscillator::new(0.0); MAX_LFOS]; MAX_MODULATORS],
            first_quantum: frame / 128,
            history: [[0.0; 128]; MAX_MODULATORS],
        }
    }
    pub fn profile(&self) -> &ScopeProfile {
        &self.profile
    }
    /// Advance every LFO one frame and record each modulator's sum.
    pub fn next(&mut self, frame: u64, table: &WaveTable) {
        let initial = frame / 128 == self.first_quantum;
        let i = (frame % 128) as usize;
        for (m, modulator) in self.profile.modulators[..self.profile.count]
            .iter()
            .enumerate()
        {
            let sources = &mut self.sources[m];
            let mut sum = sources[0].next(table, frame, modulator.lfos[0].rate, initial)
                * modulator.lfos[0].depth;
            for (source, lfo) in sources[1..modulator.count]
                .iter_mut()
                .zip(&modulator.lfos[1..modulator.count])
            {
                sum += source.next(table, frame, lfo.rate, initial) * lfo.depth;
            }
            self.history[m][i] = sum;
        }
    }
    /// Modulator `index`'s value for `frame` (within the current quantum).
    pub fn at(&self, index: usize, frame: u64) -> f32 {
        self.history[index][(frame % 128) as usize]
    }
}

/// Frame-indexed modulation, read identically from a live clock or a prepared block.
pub(crate) trait Read: Sync {
    fn at(&self, index: usize, frame: u64) -> f32;
}
impl Read for Scope {
    #[inline]
    fn at(&self, index: usize, frame: u64) -> f32 {
        Scope::at(self, index, frame)
    }
}
