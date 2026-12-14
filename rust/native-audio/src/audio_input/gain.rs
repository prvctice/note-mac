//! Input gain for audio tracks: a level per track, −24 to +24 dB, applied to
//! the input before a take is written ([`super::writer`]) and before it is
//! monitored (`render::TrackRender`), so what the performer hears and sees on
//! the meter is what is recorded. Control writes the table; the writer thread
//! and the output callback read it and glide to it ([`Ramp`]): no allocation,
//! no lock, no zipper noise.
use std::sync::atomic::{AtomicU32, Ordering};

/// The gain's range, dB.
pub const MIN_DB: f64 = -24.0;
pub const MAX_DB: f64 = 24.0;
/// A change glides over this long (linear in amplitude): short enough to
/// feel immediate, long enough not to click.
pub const RAMP_SECONDS: f64 = 0.02;

/// `db` is a gain a track may have.
pub fn valid_db(db: f64) -> bool {
    db.is_finite() && (MIN_DB..=MAX_DB).contains(&db)
}
/// The gain law: amplitude `10^(dB / 20)`.
pub fn linear(db: f64) -> f32 {
    10f64.powf(db / 20.0) as f32
}

/// Each track's gain as a linear amplitude (f32 bits): one writer (control),
/// any number of readers.
pub struct GainTable<const N: usize>([AtomicU32; N]);
impl<const N: usize> Default for GainTable<N> {
    fn default() -> Self {
        Self(std::array::from_fn(|_| AtomicU32::new(1.0f32.to_bits())))
    }
}
impl<const N: usize> GainTable<N> {
    /// Control: track `track`'s gain, in dB (refused out of range).
    pub fn set_db(&self, track: usize, db: f64) -> bool {
        match self.0.get(track) {
            Some(cell) if valid_db(db) => {
                cell.store(linear(db).to_bits(), Ordering::Release);
                true
            }
            _ => false,
        }
    }
    /// Any thread: track `track`'s linear gain (1 for a track it has none for).
    pub fn get(&self, track: usize) -> f32 {
        self.0
            .get(track)
            .map_or(1.0, |cell| f32::from_bits(cell.load(Ordering::Acquire)))
    }
}

/// A gain that glides to its target over [`RAMP_SECONDS`]. Copy, fixed size;
/// `next` is a few flops a sample.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ramp {
    now: f32,
    target: f32,
    step: f32,
    left: u32,
}
impl Ramp {
    /// Already at `gain` (a take begins at the gain set now, not gliding to it).
    pub fn at(gain: f32) -> Self {
        Self {
            now: gain,
            target: gain,
            step: 0.0,
            left: 0,
        }
    }
    pub fn now(&self) -> f32 {
        self.now
    }
    /// Jump to `gain` (nothing is sounding through this ramp).
    pub fn snap(&mut self, gain: f32) {
        *self = Self::at(gain);
    }
    /// The gain for the next sample at `rate`, gliding towards `target`.
    #[inline]
    pub fn next(&mut self, target: f32, rate: u32) -> f32 {
        if target != self.target {
            let frames = (RAMP_SECONDS * f64::from(rate.max(1))).round().max(1.0) as u32;
            self.target = target;
            self.left = frames;
            self.step = (target - self.now) / frames as f32;
        }
        if self.left > 0 {
            self.left -= 1;
            self.now = if self.left == 0 {
                self.target
            } else {
                self.now + self.step
            };
        }
        self.now
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn input_gain_law_is_twenty_log_ten() {
        assert_eq!(linear(0.0), 1.0);
        assert!((linear(6.0) - 1.995_262_3).abs() < 1e-6);
        assert!((linear(12.0) - 3.981_071_7).abs() < 1e-6);
        assert!((linear(-24.0) - 0.063_095_73).abs() < 1e-7);
        assert!((linear(24.0) - 15.848_932).abs() < 1e-4);
        for db in [-24.0, -6.5, 0.0, 3.0, 24.0] {
            let back = 20.0 * f64::from(linear(db)).log10();
            assert!((back - db).abs() < 1e-5, "{db} -> {back}");
        }
        assert!(valid_db(-24.0) && valid_db(24.0) && valid_db(0.0));
        for bad in [-24.01, 24.01, f64::NAN, f64::INFINITY, -1e9] {
            assert!(!valid_db(bad), "{bad}");
        }
        let table = GainTable::<2>::default();
        assert_eq!((table.get(0), table.get(1), table.get(7)), (1.0, 1.0, 1.0));
        assert!(table.set_db(1, 12.0));
        assert!(!table.set_db(1, 30.0), "out of range is refused");
        assert!(!table.set_db(2, 0.0), "no such track");
        assert_eq!(table.get(1), linear(12.0));
        assert_eq!(table.get(0), 1.0);
    }

    #[test]
    fn input_gain_glides_over_twenty_ms_without_a_step() {
        let rate = 48_000;
        let frames = (RAMP_SECONDS * f64::from(rate)) as usize;
        let mut ramp = Ramp::at(1.0);
        let target = linear(12.0);
        let mut last = 1.0f32;
        let mut biggest = 0.0f32;
        let mut reached = None;
        for i in 0..frames * 2 {
            let g = ramp.next(target, rate);
            biggest = biggest.max((g - last).abs());
            assert!(g >= last - 1e-6 && g <= target + 1e-6, "monotone, bounded");
            if reached.is_none() && g == target {
                reached = Some(i + 1);
            }
            last = g;
        }
        assert_eq!(reached, Some(frames), "exactly at the target after the ramp");
        // The largest step is the ramp's slope, ~1/960 of the change: no click.
        assert!(biggest <= (target - 1.0) / frames as f32 * 1.001, "{biggest}");
        // A change mid-glide starts a new glide from where it is.
        let mut ramp = Ramp::at(1.0);
        for _ in 0..frames / 2 {
            ramp.next(4.0, rate);
        }
        let middle = ramp.now();
        assert!((middle - 2.5).abs() < 0.01, "{middle}");
        let g = ramp.next(1.0, rate);
        assert!((g - middle).abs() < 0.01, "no jump on a reversal");
        for _ in 0..frames {
            ramp.next(1.0, rate);
        }
        assert_eq!(ramp.now(), 1.0);
        // Snap: no glide.
        ramp.snap(0.5);
        assert_eq!(ramp.next(0.5, rate), 0.5);
    }
}
