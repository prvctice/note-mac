//! `delay`: a tape echo. One delay line per channel read at `time`
//! (the right side `spread` x 7 % later), wobbled by a slow wow and a fast
//! flutter (`wobble`), with filtered (`low_cut`, `tone`) and gently
//! saturated (`drive`) feedback. Echo n of an impulse has amplitude about
//! `feedback^(n-1)` with the filters open and drive 0. A change of `time`
//! glides (pitch bends, as on a tape echo) over about 0.25 s.
use super::util::{DelayLine, Drift, Lfo, OnePole, Smooth};
use super::{Param, Stereo, CONTROL_FRAMES};

pub(crate) const PARAMS: [Param; 8] = [
    Param::new("time", "s", 0.01, 2.0, 0.375, 0.25),
    Param::new("feedback", "", 0.0, 0.95, 0.35, 0.03),
    Param::new("tone", "Hz", 500.0, 20000.0, 4500.0, 0.03),
    Param::new("low_cut", "Hz", 20.0, 1000.0, 120.0, 0.03),
    Param::new("wobble", "", 0.0, 1.0, 0.2, 0.05),
    Param::new("spread", "", 0.0, 1.0, 0.2, 0.05),
    Param::new("drive", "", 0.0, 1.0, 0.2, 0.03),
    Param::new("mix", "", 0.0, 1.0, 0.25, 0.03),
];
const MAX_TIME: f64 = 2.0 * 1.07 + 0.02;

pub(crate) struct Delay {
    rate: f64,
    p: [Smooth; 7],
    lines: [DelayLine; 2],
    tone: [OnePole; 2],
    low: [OnePole; 2],
    wow: Lfo,
    flutter: Lfo,
    drift: Drift,
    feedback: [f64; 2],
    countdown: u32,
}
impl Delay {
    pub fn new(rate: f64, seed: u64, v: &[f64]) -> Self {
        let frames = (MAX_TIME * rate) as usize + 8;
        Self {
            rate,
            p: std::array::from_fn(|i| Smooth::new(v[i], rate, PARAMS[i].smoothing)),
            lines: [DelayLine::new(frames), DelayLine::new(frames)],
            tone: [OnePole::new(v[2], rate); 2],
            low: [OnePole::new(v[3], rate); 2],
            wow: Lfo::new(0.0),
            flutter: Lfo::new(0.37),
            drift: Drift::new(seed ^ 31, rate, 0.5),
            feedback: [0.0; 2],
            countdown: 0,
        }
    }
    pub fn set(&mut self, local: usize, value: f64) {
        if let Some(p) = self.p.get_mut(local) {
            p.set(value);
        }
    }
    fn control(&mut self) {
        let retune = self.p[2].moving() || self.p[3].moving();
        for i in 1..7 {
            self.p[i].advance(CONTROL_FRAMES);
        }
        if retune {
            for f in self.tone.iter_mut() {
                f.tune(self.p[2].value, self.rate);
            }
            for f in self.low.iter_mut() {
                f.tune(self.p[3].value, self.rate);
            }
        }
    }
    #[inline]
    pub fn process(&mut self, x: Stereo) -> Stereo {
        if self.countdown == 0 {
            self.control();
            self.countdown = CONTROL_FRAMES;
        }
        self.countdown -= 1;
        let rate = self.rate;
        let time = self.p[0].next();
        let feedback = self.p[1].value;
        let wobble = self.p[4].value;
        let spread = self.p[5].value;
        let drive = self.p[6].value;
        // 0.25 % wow at 0.6 Hz and 0.06 % flutter at 6.5 Hz at wobble 1.
        let w = self.wow.next(0.6, rate) * 0.7 + self.drift.next() * 0.6;
        let modulation = wobble
            * (0.0025 / (std::f64::consts::TAU * 0.6) * w
                + 0.0006 / (std::f64::consts::TAU * 6.5) * self.flutter.next(6.5, rate));
        let mut y = [0.0f32; 2];
        for ch in 0..2 {
            let t = time * if ch == 1 { 1.0 + 0.07 * spread } else { 1.0 } + modulation;
            // Read before this frame's write: one frame less than the time.
            let read = f64::from(self.lines[ch].read((t * rate - 1.0).max(1.0)));
            y[ch] = read as f32;
            let filtered = self.low[ch].highpass(self.tone[ch].lowpass(read));
            let fed = if drive > 0.0 {
                let d = 1.0 + 4.0 * drive;
                (filtered * d).tanh() / d
            } else {
                filtered
            };
            self.feedback[ch] = fed * feedback;
            let write = f64::from(x[ch]) + self.feedback[ch];
            self.lines[ch].push(if write.abs() < 1e-30 {
                0.0
            } else {
                write as f32
            });
        }
        y
    }
    /// Whether, fed exact silence, the echo plays exact zeros from here on
    /// and only its clocks move ([`Self::idle`]): nothing on the tape and
    /// nothing in its feedback filters.
    pub fn rests(&self) -> bool {
        self.tone.iter().chain(&self.low).all(|p| p.faint())
            && self.lines.iter().all(DelayLine::is_clear)
    }
    /// One frame of exact silence while [`Self::rests`] holds: the control
    /// clock, the time's glide and the wobble move as `process` moves them.
    #[inline]
    pub fn idle(&mut self) {
        if self.countdown == 0 {
            self.control();
            self.countdown = CONTROL_FRAMES;
        }
        self.countdown -= 1;
        let rate = self.rate;
        self.p[0].next();
        self.wow.skip(0.6, rate);
        self.drift.next();
        self.flutter.skip(6.5, rate);
        // The feedback filters' decay, the tone into the low cut as in
        // `process` (what they pass is under an f32's resolution and the
        // write flushes it).
        for ch in 0..2 {
            if !self.tone[ch].is_clear() || !self.low[ch].is_clear() {
                let toned = self.tone[ch].lowpass(0.0);
                self.low[ch].highpass(toned);
            }
        }
    }
    pub fn tail_frames(&self) -> u64 {
        let fb = self.p[1].target().max(1e-3);
        // Echoes until -120 dB.
        let repeats = (-6.0 / fb.log10()).clamp(1.0, 400.0);
        ((self.p[0].target() * 1.07 * repeats + 0.05) * self.rate) as u64
    }
    pub fn reset(&mut self) {
        for l in self.lines.iter_mut() {
            l.clear();
        }
        self.feedback = [0.0; 2];
    }
}
