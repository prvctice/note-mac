//! Keyed dynamics: the parametric `compressor` and the `dynamic_eq`.
//!
//! Both read a **key**: the block's own input (`self`), a pulse train from
//! this bus's note-ons (`notes`) or the transport's beat (`beat`), or
//! another track's post-chain signal (`track`), handed in each frame as
//! [`Keys`]. Audio keys (`self`, `track`) pass a key high-pass and
//! low-pass first. Pulse keys are an instant rise to the note's velocity
//! (1 for a beat) decaying with `key_decay`, so a compressor keyed by them
//! pumps with no drum in the mix.
//!
//! The gain computer is the usual soft-knee curve in dB (Giannoulis,
//! Massberg and Reiss 2012), and gain reduction is smoothed in dB with
//! separate attack and release time constants: after a step the reduction
//! reaches 1 - 1/e of its final value after `attack` seconds.
//!
//! That holds exactly for a steady key level (a step in loudness). On a
//! tone the detectors add their own lag: the peak detector reads the
//! rectified waveform, so the smoother attacks only near each crest and
//! reaches 63 % of the final reduction after about 1.3-1.75 times
//! `attack` (13-17 ms at 10 ms, the longer the release the later), and the
//! RMS detector's 10 ms power window adds about 7 ms. Measured at 48 kHz
//! on 100 Hz and 1 kHz tones 14 dB over the threshold at 4:1.
use super::util::{gain_to_db, Smooth};
use super::{
    Detector, DynamicBand, DynamicMode, DynamicShape, KeySource, Keys, Param, Stereo,
    CONTROL_FRAMES,
};
use crate::biquad::{Biquad, Coefficients, Kind};

/// The compressor's parameters, in index order.
pub(crate) const COMPRESSOR: [Param; 12] = [
    Param::new("threshold_db", "dB", -60.0, 0.0, -18.0, 0.02),
    Param::new("ratio", ":1", 1.0, 30.0, 3.0, 0.02),
    Param::new("knee_db", "dB", 0.0, 24.0, 6.0, 0.02),
    Param::new("attack", "s", 0.0001, 0.5, 0.01, 0.02),
    Param::new("release", "s", 0.005, 3.0, 0.15, 0.02),
    Param::new("makeup_db", "dB", -12.0, 24.0, 0.0, 0.02),
    Param::new("range_db", "dB", 0.0, 60.0, 60.0, 0.02),
    Param::new("key_highpass", "Hz", 0.0, 12000.0, 0.0, 0.03),
    Param::new("key_lowpass", "Hz", 500.0, 20000.0, 20000.0, 0.03),
    Param::new("key_decay", "s", 0.005, 2.0, 0.12, 0.02),
    Param::new("key_gain_db", "dB", -24.0, 24.0, 0.0, 0.02),
    Param::MIX,
];
/// The dynamic EQ's block parameters (then [`DYNAMIC_BAND`] per band, then
/// `mix`).
pub(crate) const DYNAMIC_KEY: [Param; 5] = [
    Param::new("knee_db", "dB", 0.0, 24.0, 6.0, 0.02),
    Param::new("key_highpass", "Hz", 0.0, 12000.0, 0.0, 0.03),
    Param::new("key_lowpass", "Hz", 500.0, 20000.0, 20000.0, 0.03),
    Param::new("key_decay", "s", 0.005, 2.0, 0.12, 0.02),
    Param::new("key_gain_db", "dB", -24.0, 24.0, 0.0, 0.02),
];
pub(crate) const DYNAMIC_BAND: [Param; 8] = [
    Param::new("frequency", "Hz", 20.0, 20000.0, 2000.0, 0.03),
    Param::new("q", "", 0.1, 18.0, 1.0, 0.03),
    Param::new("threshold_db", "dB", -80.0, 0.0, -30.0, 0.02),
    Param::new("ratio", ":1", 1.0, 20.0, 2.0, 0.02),
    Param::new("attack", "s", 0.0005, 0.5, 0.01, 0.02),
    Param::new("release", "s", 0.01, 3.0, 0.15, 0.02),
    Param::new("range_db", "dB", 0.0, 24.0, 6.0, 0.02),
    Param::new("gain_db", "dB", -24.0, 24.0, 0.0, 0.03),
];

fn coefficient(seconds: f64, rate: f64) -> f64 {
    (-1.0 / (seconds.max(1e-5) * rate)).exp()
}

/// The soft-knee static curve: gain change in dB (<= 0) for a level in dB.
/// `Compress` reduces above the threshold; `Expand` reduces below it.
pub fn static_gain(level: f64, threshold: f64, ratio: f64, knee: f64, mode: DynamicMode) -> f64 {
    let slope = 1.0 / ratio - 1.0;
    match mode {
        DynamicMode::Compress => {
            let over = level - threshold;
            if 2.0 * over <= -knee {
                0.0
            } else if knee > 0.0 && 2.0 * over.abs() <= knee {
                let t = over + knee * 0.5;
                slope * t * t / (2.0 * knee)
            } else {
                slope * over
            }
        }
        DynamicMode::Expand => {
            let under = threshold - level;
            let slope = ratio - 1.0;
            if 2.0 * under <= -knee {
                0.0
            } else if knee > 0.0 && 2.0 * under.abs() <= knee {
                let t = under + knee * 0.5;
                -slope * t * t / (2.0 * knee)
            } else {
                -slope * under
            }
        }
    }
}

/// The key: where the detector listens.
struct Key {
    source: KeySource,
    highpass: [Biquad; 2],
    lowpass: [Biquad; 2],
    hp: Smooth,
    lp: Smooth,
    decay: Smooth,
    gain: Smooth,
    pulse: f64,
    pulse_coefficient: f64,
    db: super::util::DbGain,
}
impl Key {
    fn new(rate: f64, source: KeySource, hp: f64, lp: f64, decay: f64, gain: f64) -> Self {
        Self {
            source,
            highpass: [Biquad::new(
                Coefficients::rbj(
                    Kind::Highpass,
                    rate,
                    hp.max(1.0),
                    std::f64::consts::FRAC_1_SQRT_2,
                    0.0,
                )
                .unwrap(),
            ); 2],
            lowpass: [Biquad::new(
                Coefficients::rbj(
                    Kind::Lowpass,
                    rate,
                    lp,
                    std::f64::consts::FRAC_1_SQRT_2,
                    0.0,
                )
                .unwrap(),
            ); 2],
            hp: Smooth::new(hp, rate, 0.03),
            lp: Smooth::new(lp, rate, 0.03),
            decay: Smooth::new(decay, rate, 0.02),
            gain: Smooth::new(gain, rate, 0.02),
            pulse: 0.0,
            pulse_coefficient: coefficient(decay, rate),
            db: super::util::DbGain::new(),
        }
    }
    fn control(&mut self, rate: f64) {
        if self.hp.moving() || self.lp.moving() {
            self.hp.advance(CONTROL_FRAMES);
            self.lp.advance(CONTROL_FRAMES);
            let h = Coefficients::rbj(
                Kind::Highpass,
                rate,
                self.hp.value.max(1.0),
                std::f64::consts::FRAC_1_SQRT_2,
                0.0,
            )
            .unwrap();
            let l = Coefficients::rbj(
                Kind::Lowpass,
                rate,
                self.lp.value,
                std::f64::consts::FRAC_1_SQRT_2,
                0.0,
            )
            .unwrap();
            for f in self.highpass.iter_mut() {
                f.retune(h);
            }
            for f in self.lowpass.iter_mut() {
                f.retune(l);
            }
        }
        if self.decay.moving() {
            self.decay.advance(CONTROL_FRAMES);
            self.pulse_coefficient = coefficient(self.decay.value, rate);
        }
    }
    /// The key signal this frame (stereo; a pulse key is the same on both).
    #[inline]
    fn signal(&mut self, x: Stereo, keys: &Keys) -> Stereo {
        let gain = self.db.get(self.gain.next()) as f32;
        let audio = match self.source {
            KeySource::Own => x,
            KeySource::Track(n) => keys.tracks.get(n).copied().unwrap_or([0.0; 2]),
            KeySource::Notes | KeySource::Beat => {
                let trigger = if self.source == KeySource::Notes {
                    keys.notes
                } else {
                    keys.beat
                };
                self.pulse *= self.pulse_coefficient;
                if self.pulse < 1e-9 {
                    self.pulse = 0.0;
                }
                self.pulse = self.pulse.max(f64::from(trigger));
                let p = self.pulse as f32 * gain;
                return [p, p];
            }
        };
        // The key high-pass is off at 0 Hz, the low-pass at 20 kHz.
        let (high, low) = (self.hp.value >= 1.0, self.lp.value < 20000.0);
        let mut y = [0.0; 2];
        for ch in 0..2 {
            let mut k = audio[ch];
            if high {
                k = self.highpass[ch].process(k);
            }
            if low {
                k = self.lowpass[ch].process(k);
            }
            y[ch] = k * gain;
        }
        y
    }
    fn set(&mut self, which: usize, value: f64) {
        match which {
            0 => self.hp.set(value),
            1 => self.lp.set(value),
            2 => self.decay.set(value),
            _ => self.gain.set(value),
        }
    }
    fn reset(&mut self) {
        for f in self.highpass.iter_mut().chain(self.lowpass.iter_mut()) {
            f.reset();
        }
        self.pulse = 0.0;
    }
}

pub(crate) struct Compressor {
    rate: f64,
    detector: Detector,
    key: Key,
    threshold: Smooth,
    ratio: Smooth,
    knee: Smooth,
    attack: Smooth,
    release: Smooth,
    makeup: Smooth,
    range: Smooth,
    alpha_attack: f64,
    alpha_release: f64,
    rms: f64,
    rms_coefficient: f64,
    reduction: f64,
    countdown: u32,
    level_db: super::util::Memo<f64>,
    db: super::util::DbGain,
}
impl Compressor {
    pub fn new(rate: f64, key: KeySource, detector: Detector, v: &[f64]) -> Self {
        let s = |i: usize| Smooth::new(v[i], rate, COMPRESSOR[i].smoothing);
        Self {
            rate,
            detector,
            key: Key::new(rate, key, v[7], v[8], v[9], v[10]),
            threshold: s(0),
            ratio: s(1),
            knee: s(2),
            attack: s(3),
            release: s(4),
            makeup: s(5),
            range: s(6),
            alpha_attack: coefficient(v[3], rate),
            alpha_release: coefficient(v[4], rate),
            rms: 0.0,
            rms_coefficient: coefficient(0.01, rate),
            reduction: 0.0,
            countdown: 0,
            level_db: super::util::Memo::new(0.0),
            db: super::util::DbGain::new(),
        }
    }
    pub fn set(&mut self, local: usize, value: f64) {
        match local {
            0 => self.threshold.set(value),
            1 => self.ratio.set(value),
            2 => self.knee.set(value),
            3 => self.attack.set(value),
            4 => self.release.set(value),
            5 => self.makeup.set(value),
            6 => self.range.set(value),
            7..=10 => self.key.set(local - 7, value),
            _ => {}
        }
    }
    /// Current gain reduction in dB (<= 0).
    pub fn reduction(&self) -> f64 {
        self.reduction
    }
    fn control(&mut self) {
        self.key.control(self.rate);
        if self.attack.moving() || self.release.moving() {
            self.attack.advance(CONTROL_FRAMES);
            self.release.advance(CONTROL_FRAMES);
            self.alpha_attack = coefficient(self.attack.value, self.rate);
            self.alpha_release = coefficient(self.release.value, self.rate);
        }
    }
    #[inline]
    pub fn process(&mut self, x: Stereo, keys: &Keys) -> Stereo {
        if self.countdown == 0 {
            self.control();
            self.countdown = CONTROL_FRAMES;
        }
        self.countdown -= 1;
        let k = self.key.signal(x, keys);
        let level = match self.detector {
            Detector::Peak => f64::from(k[0].abs().max(k[1].abs())),
            Detector::Rms => {
                let power =
                    0.5 * (f64::from(k[0]) * f64::from(k[0]) + f64::from(k[1]) * f64::from(k[1]));
                self.rms = power + (self.rms - power) * self.rms_coefficient;
                self.rms.sqrt()
            }
        };
        let target = static_gain(
            self.level_db.get(level, gain_to_db),
            self.threshold.next(),
            self.ratio.next(),
            self.knee.next(),
            DynamicMode::Compress,
        )
        .max(-self.range.next());
        let alpha = if target < self.reduction {
            self.alpha_attack
        } else {
            self.alpha_release
        };
        self.reduction = target + (self.reduction - target) * alpha;
        if self.reduction > -1e-9 && target == 0.0 {
            self.reduction = 0.0;
        }
        let gain = self.db.get(self.reduction + self.makeup.next()) as f32;
        [x[0] * gain, x[1] * gain]
    }
    /// Whether it plays exact zeros for exact silence whatever its state:
    /// keyed by its own input it only scales what it hears (another key
    /// moves it with no sound of its own).
    pub fn rests(&self) -> bool {
        self.key.source == KeySource::Own
    }
    pub fn reset(&mut self) {
        self.key.reset();
        self.rms = 0.0;
        self.reduction = 0.0;
    }
}

struct Band {
    shape: DynamicBand,
    frequency: Smooth,
    q: Smooth,
    threshold: Smooth,
    ratio: Smooth,
    attack: Smooth,
    release: Smooth,
    range: Smooth,
    gain: Smooth,
    alpha_attack: f64,
    alpha_release: f64,
    detector: [Biquad; 2],
    filter: [Biquad; 2],
    reduction: f64,
    applied: f64,
}
fn filter_kind(shape: DynamicShape) -> Kind {
    match shape {
        DynamicShape::Peak => Kind::Peaking,
        DynamicShape::LowShelf => Kind::Lowshelf,
        DynamicShape::HighShelf => Kind::Highshelf,
    }
}
fn detector_coefficients(shape: DynamicShape, rate: f64, frequency: f64, q: f64) -> Coefficients {
    match shape {
        DynamicShape::Peak => Coefficients::rbj(Kind::Bandpass, rate, frequency, q, 0.0),
        DynamicShape::LowShelf => Coefficients::rbj(
            Kind::Lowpass,
            rate,
            frequency,
            std::f64::consts::FRAC_1_SQRT_2,
            0.0,
        ),
        DynamicShape::HighShelf => Coefficients::rbj(
            Kind::Highpass,
            rate,
            frequency,
            std::f64::consts::FRAC_1_SQRT_2,
            0.0,
        ),
    }
    .unwrap()
}

/// `dynamic_eq`: bands whose gain follows the key's level in that band,
/// each a band-limited compressor (or expander) with its own threshold,
/// ratio, attack, release and range. The detector hears the key through
/// the band's own band-pass (a peak) or low/high-pass (a shelf); the audio
/// passes one peaking or shelving filter per band whose gain is the band's
/// static `gain_db` plus its current reduction, retuned every 16 frames.
pub(crate) struct DynamicEq {
    rate: f64,
    key: Key,
    knee: Smooth,
    bands: Box<[Band]>,
    countdown: u32,
}
impl DynamicEq {
    pub fn new(rate: f64, key: KeySource, shapes: &[DynamicBand], v: &[f64]) -> Self {
        let bands = shapes
            .iter()
            .enumerate()
            .map(|(i, shape)| {
                let b = &v[DYNAMIC_KEY.len() + i * DYNAMIC_BAND.len()..][..DYNAMIC_BAND.len()];
                let s = |j: usize| Smooth::new(b[j], rate, DYNAMIC_BAND[j].smoothing);
                let f =
                    Coefficients::rbj(filter_kind(shape.shape), rate, b[0], b[1], b[7]).unwrap();
                Band {
                    shape: *shape,
                    frequency: s(0),
                    q: s(1),
                    threshold: s(2),
                    ratio: s(3),
                    attack: s(4),
                    release: s(5),
                    range: s(6),
                    gain: s(7),
                    alpha_attack: coefficient(b[4], rate),
                    alpha_release: coefficient(b[5], rate),
                    detector: [Biquad::new(detector_coefficients(shape.shape, rate, b[0], b[1]));
                        2],
                    filter: [Biquad::new(f); 2],
                    reduction: 0.0,
                    applied: b[7],
                }
            })
            .collect::<Vec<_>>()
            .into_boxed_slice();
        Self {
            rate,
            key: Key::new(rate, key, v[1], v[2], v[3], v[4]),
            knee: Smooth::new(v[0], rate, 0.02),
            bands,
            countdown: 0,
        }
    }
    pub fn set(&mut self, local: usize, value: f64) {
        if local == 0 {
            self.knee.set(value);
        } else if local < DYNAMIC_KEY.len() {
            self.key.set(local - 1, value);
        } else {
            let i = local - DYNAMIC_KEY.len();
            if let Some(band) = self.bands.get_mut(i / DYNAMIC_BAND.len()) {
                match i % DYNAMIC_BAND.len() {
                    0 => band.frequency.set(value),
                    1 => band.q.set(value),
                    2 => band.threshold.set(value),
                    3 => band.ratio.set(value),
                    4 => band.attack.set(value),
                    5 => band.release.set(value),
                    6 => band.range.set(value),
                    _ => band.gain.set(value),
                }
            }
        }
    }
    /// The band's current dynamic gain change in dB (<= 0).
    pub fn band_reduction(&self, band: usize) -> Option<f64> {
        self.bands.get(band).map(|b| b.reduction)
    }
    fn control(&mut self) {
        self.key.control(self.rate);
        self.knee.advance(CONTROL_FRAMES);
        let rate = self.rate;
        for band in self.bands.iter_mut() {
            if band.attack.moving() || band.release.moving() {
                band.attack.advance(CONTROL_FRAMES);
                band.release.advance(CONTROL_FRAMES);
                band.alpha_attack = coefficient(band.attack.value, rate);
                band.alpha_release = coefficient(band.release.value, rate);
            }
            for s in [&mut band.threshold, &mut band.ratio, &mut band.range] {
                s.advance(CONTROL_FRAMES);
            }
            let retune_detector = band.frequency.moving() || band.q.moving();
            band.frequency.advance(CONTROL_FRAMES);
            band.q.advance(CONTROL_FRAMES);
            band.gain.advance(CONTROL_FRAMES);
            if retune_detector {
                let d = detector_coefficients(
                    band.shape.shape,
                    rate,
                    band.frequency.value,
                    band.q.value,
                );
                for f in band.detector.iter_mut() {
                    f.retune(d);
                }
            }
            let total = band.gain.value + band.reduction;
            if retune_detector || (total - band.applied).abs() > 1e-4 {
                band.applied = total;
                let c = Coefficients::rbj(
                    filter_kind(band.shape.shape),
                    rate,
                    band.frequency.value,
                    band.q.value,
                    total,
                )
                .unwrap();
                for f in band.filter.iter_mut() {
                    f.retune(c);
                }
            }
        }
    }
    #[inline]
    pub fn process(&mut self, x: Stereo, keys: &Keys) -> Stereo {
        if self.countdown == 0 {
            self.control();
            self.countdown = CONTROL_FRAMES;
        }
        self.countdown -= 1;
        let k = self.key.signal(x, keys);
        let pulse = matches!(self.key.source, KeySource::Notes | KeySource::Beat);
        let knee = self.knee.value;
        let mut y = x;
        for band in self.bands.iter_mut() {
            // Pulse keys are a level, not audio: they skip the band filter.
            let level = if pulse {
                f64::from(k[0])
            } else {
                let l = band.detector[0].process(k[0]).abs();
                let r = band.detector[1].process(k[1]).abs();
                f64::from(l.max(r))
            };
            let target = static_gain(
                gain_to_db(level),
                band.threshold.value,
                band.ratio.value,
                knee,
                band.shape.mode,
            )
            .max(-band.range.value);
            let alpha = if target < band.reduction {
                band.alpha_attack
            } else {
                band.alpha_release
            };
            band.reduction = target + (band.reduction - target) * alpha;
            if band.reduction > -1e-9 && target == 0.0 {
                band.reduction = 0.0;
            }
            y[0] = band.filter[0].process(y[0]);
            y[1] = band.filter[1].process(y[1]);
        }
        y
    }
    pub fn reset(&mut self) {
        self.key.reset();
        for band in self.bands.iter_mut() {
            for f in band.detector.iter_mut().chain(band.filter.iter_mut()) {
                f.reset();
            }
            band.reduction = 0.0;
        }
    }
}
