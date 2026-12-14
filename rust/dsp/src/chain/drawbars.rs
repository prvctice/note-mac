//! `drawbars`: the live drawbar levels of a tonewheel instrument's bus.
//!
//! On a tonewheel organ the drawbars are not in the keys: every key feeds
//! nine busbars, and each drawbar sets one busbar's level, so pulling a
//! drawbar changes every held note at once. This block is that set of nine
//! busbar levels, carried as chain parameters so the pad and knobs reach
//! it the way they reach every chain parameter (expressions over the
//! macros, batched and smoothed, no republishing). It passes the sound
//! through untouched; the host hands its levels ([`super::Chain::drawbar_levels`])
//! to the engine, whose tonewheel voices on the bus multiply drawbar `i`
//! by level `i` while they sound (`InstrumentEngine::set_bus_drawbars`,
//! which glides them so a move never clicks).
use super::{Param, Stereo};

pub const PARAMS: [Param; 11] = [
    Param::new("bar_16", "", 0.0, 4.0, 1.0, 0.01),
    Param::new("bar_5_13", "", 0.0, 4.0, 1.0, 0.01),
    Param::new("bar_8", "", 0.0, 4.0, 1.0, 0.01),
    Param::new("bar_4", "", 0.0, 4.0, 1.0, 0.01),
    Param::new("bar_2_23", "", 0.0, 4.0, 1.0, 0.01),
    Param::new("bar_2", "", 0.0, 4.0, 1.0, 0.01),
    Param::new("bar_1_35", "", 0.0, 4.0, 1.0, 0.01),
    Param::new("bar_1_13", "", 0.0, 4.0, 1.0, 0.01),
    Param::new("bar_1", "", 0.0, 4.0, 1.0, 0.01),
    // Every busbar at once (the swell pedal's place).
    Param::new("level", "", 0.0, 4.0, 1.0, 0.01),
    Param::MIX,
];
/// Drawbars (busbars) per instrument.
pub const BARS: usize = 9;

pub(crate) struct Drawbars {
    levels: [f32; BARS],
    level: f32,
}
impl Drawbars {
    pub fn new(v: &[f64]) -> Self {
        Self {
            levels: std::array::from_fn(|i| v[i] as f32),
            level: v[BARS] as f32,
        }
    }
    pub fn set(&mut self, local: usize, value: f64) {
        if local < BARS {
            self.levels[local] = value as f32;
        } else if local == BARS {
            self.level = value as f32;
        }
    }
    /// Each busbar's level times `level`, as last set (the engine glides
    /// toward them).
    pub fn levels(&self) -> [f32; BARS] {
        self.levels.map(|l| l * self.level)
    }
    #[inline]
    pub fn process(&mut self, x: Stereo) -> Stereo {
        x
    }
}
