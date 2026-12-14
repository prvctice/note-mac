//! One organ destination's shared scanner chorus and rotary cabinet. Allocate
//! once before pulling; keys share this state and never reset its LFO phase.
use crate::{
    biquad::{Biquad, Coefficients, Kind},
    waveform::{Oscillator, WaveTable},
    Error, Target,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u32)]
pub enum Speed {
    #[default]
    Slow,
    Fast,
    Still,
}
impl Speed {
    pub fn from_code(code: u32) -> Option<Self> {
        match code {
            0 => Some(Self::Slow),
            1 => Some(Self::Fast),
            2 => Some(Self::Still),
            _ => None,
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u32)]
pub enum Chorus {
    #[default]
    Off,
    Warm,
    Wide,
}
impl Chorus {
    pub fn from_code(code: u32) -> Option<Self> {
        match code {
            0 => Some(Self::Off),
            1 => Some(Self::Warm),
            2 => Some(Self::Wide),
            _ => None,
        }
    }
}
/// The scanner chorus: an LFO-swept delay mixed with the dry signal.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scanner {
    /// LFO rate (Hz).
    pub rate: f32,
    /// Centre delay (s) the LFO sweeps around.
    pub delay: f32,
    /// Delay line length (s).
    pub max_delay: f64,
    /// Mix and sweep depth (s) before the first setting applies.
    pub initial: ChorusSetting,
    /// Time constant (s) of every setting change.
    pub ramp: f64,
}
/// One scanner chorus setting: wet mix (the dry path gets 1 - mix) and sweep
/// depth in seconds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChorusSetting {
    pub mix: f64,
    pub depth: f64,
}
/// One rotor (drum on the low band, horn on the high band): its rate before
/// the first speed applies, speed-change time constant, Doppler delay,
/// amplitude modulation and pan width.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rotor {
    pub initial_rate: f64,
    pub ramp: f64,
    pub delay: f32,
    pub max_delay: f64,
    pub doppler: f32,
    pub amplitude: f32,
    pub tremolo: f32,
    pub width: f32,
}
/// Construction data for one destination's scanner chorus and rotary
/// cabinet. The runtime commands select a speed and a chorus setting by
/// code; the numbers they stand for live here.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Profile {
    /// Gain into the scanner and its dry path.
    pub input_gain: f32,
    pub scanner: Scanner,
    /// By `Chorus` code: off, warm, wide.
    pub chorus: [ChorusSetting; 3],
    /// Crossover corner (Hz) and Q of the drum lowpass and horn highpass.
    pub crossover: f64,
    pub crossover_q: f64,
    /// Drum, horn.
    pub rotors: [Rotor; 2],
    /// By `Speed` code (slow, fast, still): drum and horn rates in Hz.
    pub speeds: [[f64; 2]; 3],
    pub default_speed: Speed,
    pub default_chorus: Chorus,
}
impl Profile {
    /// The hand-written Organ cabinet. Parity reference only.
    #[cfg(feature = "reference")]
    pub const ORGAN: Self = Self {
        input_gain: 0.65,
        scanner: Scanner {
            rate: 6.8,
            delay: 0.003,
            max_delay: 0.02,
            initial: ChorusSetting {
                mix: 0.0,
                depth: 0.00035,
            },
            ramp: 0.03,
        },
        chorus: [
            ChorusSetting {
                mix: 0.0,
                depth: 0.0003,
            },
            ChorusSetting {
                mix: 0.3,
                depth: 0.0003,
            },
            ChorusSetting {
                mix: 0.5,
                depth: 0.00065,
            },
        ],
        crossover: 800.0,
        crossover_q: 0.707,
        rotors: [
            Rotor {
                initial_rate: 0.65,
                ramp: 0.7,
                delay: 0.008,
                max_delay: 0.03,
                doppler: 0.00015,
                amplitude: 0.85,
                tremolo: 0.12,
                width: 0.18,
            },
            Rotor {
                initial_rate: 0.82,
                ramp: 0.35,
                delay: 0.008,
                max_delay: 0.03,
                doppler: 0.00045,
                amplitude: 0.85,
                tremolo: 0.12,
                width: 0.55,
            },
        ],
        speeds: [[0.65, 0.82], [5.2, 6.7], [0.0, 0.0]],
        default_speed: Speed::Slow,
        default_chorus: Chorus::Off,
    };
    /// Finite numbers, positive ramps and corner, delay lines of at most one
    /// second that hold every swept delay.
    pub fn valid(&self) -> bool {
        let finite = |x: f64| x.is_finite() && (x as f32).is_finite();
        let line = |delay: f32, swing: f64, max: f64| {
            finite(max)
                && max > 0.0
                && max <= 1.0
                && delay.is_finite()
                && delay >= 0.0
                && f64::from(delay) + swing.abs() <= max
        };
        let depths = self.chorus.iter().chain([&self.scanner.initial]);
        self.input_gain.is_finite()
            && self.scanner.rate.is_finite()
            && finite(self.scanner.ramp)
            && self.scanner.ramp > 0.0
            && depths.clone().all(|c| finite(c.mix) && finite(c.depth))
            && depths
                .into_iter()
                .all(|c| line(self.scanner.delay, c.depth, self.scanner.max_delay))
            && finite(self.crossover)
            && self.crossover > 0.0
            && finite(self.crossover_q)
            && self.crossover_q > 0.0
            && self.rotors.iter().all(|r| {
                finite(r.initial_rate)
                    && finite(r.ramp)
                    && r.ramp > 0.0
                    && line(r.delay, f64::from(r.doppler), r.max_delay)
                    && r.amplitude.is_finite()
                    && r.tremolo.is_finite()
                    && r.width.is_finite()
            })
            && self.speeds.iter().flatten().all(|x| finite(*x))
    }
}
struct Delay {
    samples: Box<[f32]>,
    write: usize,
    rate: f32,
}
impl Delay {
    fn new(rate: f64, maximum: f64) -> Self {
        Self {
            samples: vec![0.0; 128 + (rate * maximum).ceil() as usize].into_boxed_slice(),
            write: 0,
            rate: rate as f32,
        }
    }
    fn sample(&mut self, input: f32, seconds: f32) -> f32 {
        self.samples[self.write] = input;
        let length = self.samples.len();
        let mut position = self.write as f32 + (length as f32 - seconds.max(0.0) * self.rate);
        if position >= length as f32 {
            position -= length as f32;
        }
        let a = position as usize;
        let b = (a + 1) % length;
        let result = self.samples[a] + (position - a as f32) * (self.samples[b] - self.samples[a]);
        self.write = (self.write + 1) % length;
        result
    }
}
pub struct Cabinet {
    profile: Profile,
    rate: f64,
    frame: u64,
    created: Option<u64>,
    sine: WaveTable,
    oscillators: [Oscillator; 3],
    frequencies: [Target; 2],
    dry: Target,
    wet: Target,
    scan_depth: Target,
    scanner: Delay,
    bands: [Biquad; 2],
    delays: [Delay; 2],
}
impl Cabinet {
    /// The hand-written cabinet, activated. Parity reference only.
    #[cfg(feature = "reference")]
    pub fn new(rate: f64, frame: u64, speed: Speed, chorus: Chorus) -> Result<Self, Error> {
        let mut cabinet = Self::prepare(rate)?;
        cabinet.activate(frame, speed, chorus)?;
        Ok(cabinet)
    }
    /// Allocate before the device starts. Activation later supplies the first
    /// destination-use clock without allocating or advancing an idle LFO.
    /// The hand-written cabinet; parity reference only.
    #[cfg(feature = "reference")]
    pub fn prepare(rate: f64) -> Result<Self, Error> {
        Self::prepare_profile(rate, Profile::ORGAN)
    }
    /// `prepare` with the cabinet built from `profile`.
    pub fn prepare_profile(rate: f64, profile: Profile) -> Result<Self, Error> {
        if !rate.is_finite() || !(8000.0..=384000.0).contains(&rate) {
            return Err(Error::InvalidSampleRate);
        }
        if !profile.valid() {
            return Err(Error::InvalidParameter);
        }
        let [drum, horn] = profile.rotors;
        let (crossover, q) = (profile.crossover, profile.crossover_q);
        Ok(Self {
            profile,
            rate,
            frame: 0,
            created: None,
            sine: WaveTable::canonical_sine(rate)?,
            oscillators: [Oscillator::new(0.0); 3],
            frequencies: [
                Target::constant(drum.initial_rate),
                Target::constant(horn.initial_rate),
            ],
            dry: Target::constant(1.0 - profile.scanner.initial.mix),
            wet: Target::constant(profile.scanner.initial.mix),
            scan_depth: Target::constant(profile.scanner.initial.depth),
            scanner: Delay::new(rate, profile.scanner.max_delay),
            bands: [
                Biquad::new(Coefficients::new(Kind::Lowpass, rate, crossover, q, 0.0)?),
                Biquad::new(Coefficients::new(Kind::Highpass, rate, crossover, q, 0.0)?),
            ],
            delays: [
                Delay::new(rate, drum.max_delay),
                Delay::new(rate, horn.max_delay),
            ],
        })
    }
    pub fn activate(&mut self, frame: u64, speed: Speed, chorus: Chorus) -> Result<(), Error> {
        if self.created.is_some() {
            return Err(Error::PreparationAfterStart);
        }
        self.frame = frame;
        self.created = Some(frame);
        self.set_chorus(chorus)?;
        self.set_speed(speed)?;
        Ok(())
    }
    pub fn frame(&self) -> u64 {
        self.frame
    }
    pub(crate) fn resume_suspended_frame(&mut self, frame: u64) {
        for target in
            self.frequencies
                .iter_mut()
                .chain([&mut self.dry, &mut self.wet, &mut self.scan_depth])
        {
            target.resume_suspended(self.frame, frame, self.rate);
        }
        self.frame = frame;
    }
    pub fn set_speed(&mut self, speed: Speed) -> Result<(), Error> {
        if self.created.is_none() {
            return Err(Error::NotPrepared);
        }
        let [low, high] = self.profile.speeds[speed as usize];
        let [drum, horn] = self.profile.rotors;
        self.frequencies[0].set(low, self.frame, drum.ramp, self.rate);
        self.frequencies[1].set(high, self.frame, horn.ramp, self.rate);
        Ok(())
    }
    pub fn set_chorus(&mut self, chorus: Chorus) -> Result<(), Error> {
        if self.created.is_none() {
            return Err(Error::NotPrepared);
        }
        let setting = self.profile.chorus[chorus as usize];
        let ramp = self.profile.scanner.ramp;
        self.dry.set(1.0 - setting.mix, self.frame, ramp, self.rate);
        self.wet.set(setting.mix, self.frame, ramp, self.rate);
        self.scan_depth
            .set(setting.depth, self.frame, ramp, self.rate);
        Ok(())
    }
    fn sample(&mut self, input: f32) -> [f32; 2] {
        let frame = self.frame;
        let initial = frame / 128 == self.created.unwrap() / 128;
        let profile = &self.profile;
        let scanner = self.oscillators[2].next(&self.sine, frame, profile.scanner.rate, initial);
        let scanned = self.scanner.sample(
            input * profile.input_gain,
            profile.scanner.delay + scanner * self.scan_depth.value(frame, self.rate),
        );
        let signal = input * profile.input_gain * self.dry.value(frame, self.rate)
            + scanned * self.wet.value(frame, self.rate);
        let mut output = [0.0; 2];
        for i in 0..2 {
            let frequency = self.frequencies[i].value(frame, self.rate);
            let lfo = self.oscillators[i].next(
                &self.sine,
                frame,
                frequency,
                self.frequencies[i].audio_rate(frame, self.rate) || initial,
            );
            let rotor = &profile.rotors[i];
            let filtered = self.bands[i].process(signal);
            let delayed = self.delays[i].sample(filtered, rotor.delay + lfo * rotor.doppler);
            let amplitude = rotor.amplitude + lfo * rotor.tremolo;
            let pan = (lfo * rotor.width).clamp(-1.0, 1.0);
            let angle = (pan as f64 * 0.5 + 0.5) * std::f64::consts::FRAC_PI_2;
            let sample = delayed * amplitude;
            output[0] += sample * angle.cos() as f32;
            output[1] += sample * angle.sin() as f32;
        }
        self.frame += 1;
        output
    }
    pub fn process(
        &mut self,
        input: &[f32],
        left: &mut [f32],
        right: &mut [f32],
    ) -> Result<(), Error> {
        if self.created.is_none() {
            return Err(Error::NotPrepared);
        }
        if input.len() != left.len() || input.len() != right.len() {
            return Err(Error::UnequalChannels);
        }
        if self.frame.checked_add(input.len() as u64).is_none()
            || input.iter().any(|s| !s.is_finite())
        {
            return Err(Error::InvalidParameter);
        }
        for ((input, left), right) in input.iter().zip(left).zip(right) {
            let sample = self.sample(*input);
            *left = sample[0];
            *right = sample[1];
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn activation_is_deferred_and_cannot_reset_a_running_destination() {
        let mut deferred = Cabinet::prepare(48000.0).unwrap();
        let mut left = [1.0; 512];
        let mut right = [2.0; 512];
        assert_eq!(deferred.set_speed(Speed::Fast), Err(Error::NotPrepared));
        assert_eq!(deferred.set_chorus(Chorus::Wide), Err(Error::NotPrepared));
        assert_eq!(
            deferred.process(&[0.0; 512], &mut left, &mut right),
            Err(Error::NotPrepared)
        );
        assert_eq!(left, [1.0; 512]);
        assert_eq!(right, [2.0; 512]);
        assert_eq!(deferred.frame(), 0);
        deferred.activate(16384, Speed::Fast, Chorus::Wide).unwrap();
        let mut direct = Cabinet::new(48000.0, 16384, Speed::Fast, Chorus::Wide).unwrap();
        let mut expected_left = [0.0; 512];
        let mut expected_right = [0.0; 512];
        let input = [0.1; 512];
        for _ in 0..3 {
            assert_eq!(
                deferred.activate(0, Speed::Still, Chorus::Off),
                Err(Error::PreparationAfterStart)
            );
            deferred.process(&input, &mut left, &mut right).unwrap();
            direct
                .process(&input, &mut expected_left, &mut expected_right)
                .unwrap();
            assert_eq!(left, expected_left);
            assert_eq!(right, expected_right);
            assert_eq!(deferred.frame(), direct.frame());
        }
    }
    #[test]
    fn input_and_channel_errors_leave_clock_and_output_untouched() {
        let mut c = Cabinet::new(48000.0, 128, Speed::Slow, Chorus::Off).unwrap();
        let mut l = [1.0; 8];
        let mut r = [2.0; 8];
        assert_eq!(
            c.process(&[0.0; 7], &mut l, &mut r),
            Err(Error::UnequalChannels)
        );
        assert_eq!(
            c.process(&[f32::NAN; 8], &mut l, &mut r),
            Err(Error::InvalidParameter)
        );
        assert_eq!(c.frame(), 128);
        assert_eq!(l, [1.0; 8]);
        assert_eq!(r, [2.0; 8]);
    }
    #[test]
    fn caller_blocks_do_not_restart_cabinet_phase_or_change_pcm() {
        let mut a = Cabinet::new(44100.0, 128, Speed::Fast, Chorus::Wide).unwrap();
        let mut b = Cabinet::new(44100.0, 128, Speed::Fast, Chorus::Wide).unwrap();
        let input: Vec<_> = (0..8192)
            .map(|i| {
                if i < 3000 {
                    (i as f32 * 0.13).sin() * 0.2
                } else {
                    0.0
                }
            })
            .collect();
        let mut al = vec![0.0; input.len()];
        let mut ar = al.clone();
        let mut bl = al.clone();
        let mut br = al.clone();
        a.process(&input, &mut al, &mut ar).unwrap();
        for (i, chunk) in input.chunks(71).enumerate() {
            let at = i * 71;
            b.process(
                chunk,
                &mut bl[at..at + chunk.len()],
                &mut br[at..at + chunk.len()],
            )
            .unwrap();
        }
        assert_eq!(al, bl);
        assert_eq!(ar, br);
        assert!(al.iter().any(|x| *x != 0.0));
        assert_ne!(al, ar);
    }
}
