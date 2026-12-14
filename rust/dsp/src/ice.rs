//! Ice's prepared strike, per-voice nonlinear graph and suite-owned tape
//! motion (the string family). The engine owns source/control lifetimes;
//! these states do not schedule cleanup. Every sound-shaping number a voice
//! reads comes from its [`StringProfile`]; the hand-written Ice builds one
//! from its constants and compiled definitions build the same data.
use crate::{
    biquad::{Biquad, Coefficients, Kind},
    blocks::{Filter, NoiseBurst, Stages},
    scope::ScopeProfile,
    waveshaper::{Curve, Kernel2x, Shaper2x},
    Error,
};
#[cfg(feature = "reference")]
use crate::{
    scope::{Lfo, Modulator},
    VoiceParams,
};

/// Source slots of a string voice: six string oscillators, body, partial and
/// the noise thump (last).
pub const SOURCES: usize = 9;

/// Construction data for the string graph of one voice. Source slots are
/// fixed: 0..6 three (triangle, sawtooth) string pairs, 6 body, 7
/// inharmonic partial, 8 noise thump (their frequencies, detunes and tables
/// are the voice's modal profile). The mix is
/// `sum((tri + saw * strings[i].1) * strings[i].0) + body_tone * body +
/// partial * inharmonic(t) + thump`; after the voice lowpass the signal runs
/// through the `amp` envelope, `drive`, the 2x `tape` shaper, `post`, a high
/// shelf and a highpass, then the voice's linear output envelope.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StringProfile {
    /// Per string pair: (level, sawtooth level relative to the triangle).
    pub strings: [(f32, f32); 3],
    pub body: f32,
    pub inharmonic: Stages,
    pub noise: NoiseBurst,
    /// Thump noise lowpass and its gain after the filter.
    pub noise_filter: Filter,
    pub noise_gain: f32,
    pub amp: Stages,
    pub drive: f32,
    pub post: f32,
    /// High shelf (gain in dB) and highpass after the shaper.
    pub high_shelf: Filter,
    pub highpass: Filter,
    /// The modulator added (in cents) to every tone source's detune.
    pub tape: Option<usize>,
    /// The instrument scope the modulator belongs to (shared by every voice
    /// of the instrument on an engine).
    pub scope: ScopeProfile,
}
impl StringProfile {
    /// Ice's tape: wow 0.45 Hz x 5.5 cents plus flutter 6.3 Hz x 1.6 cents.
    #[cfg(feature = "reference")]
    pub const ICE_SCOPE: ScopeProfile = ScopeProfile {
        modulators: [
            Modulator {
                lfos: [
                    Lfo {
                        rate: 0.45,
                        depth: 5.5,
                    },
                    Lfo {
                        rate: 6.3,
                        depth: 1.6,
                    },
                ],
                count: 2,
            },
            Modulator {
                lfos: [Lfo {
                    rate: 0.0,
                    depth: 0.0,
                }; 2],
                count: 0,
            },
        ],
        count: 1,
    };
    /// The hand-written Ice graph, from its constants. Parity reference
    /// only.
    #[cfg(feature = "reference")]
    pub fn new(p: VoiceParams) -> Self {
        let v = p.velocity.clamp(0.0, 1.0);
        let pitch = ((p.midi - 36.0) / 48.0).clamp(0.0, 1.0);
        let peak = 0.2 + v * 0.26;
        let decay = 9.0 + (2.8 - 9.0) * pitch;
        let saw = (0.09 + v * v * 0.09) as f32;
        Self {
            strings: [(0.26, saw), (0.34, saw), (0.26, saw)],
            body: 0.5,
            inharmonic: Stages {
                levels: [(0.10 + v * v * 0.08) as f32, 0.0005, 0.0, 0.0, 0.0],
                ends: [0.9, 0.0, 0.0, 0.0],
                spans: [0.9, 0.0, 0.0, 0.0],
                count: 1,
            },
            noise: NoiseBurst::ICE,
            noise_filter: Filter::new(420.0 + v * 380.0, 1.0, 0.0),
            noise_gain: ((0.18 + v * 0.3) * 0.6) as f32,
            amp: Stages {
                levels: [
                    0.0001,
                    peak as f32,
                    (peak * 0.42) as f32,
                    (peak * 0.03) as f32,
                    0.0,
                ],
                ends: [0.008, decay * 0.3, decay, 0.0],
                spans: [0.008, decay * 0.3 - 0.008, decay * 0.7, 0.0],
                count: 3,
            },
            drive: (0.9 + v * 0.5) as f32,
            post: 0.62,
            high_shelf: Filter::new(2900.0, 1.0, -10.0),
            highpass: Filter::new(70.0, 1.0, 0.0),
            tape: Some(0),
            scope: Self::ICE_SCOPE,
        }
    }
    /// Every value finite, valid stages, noise and scope, and a tape
    /// modulator that exists.
    pub fn valid(&self) -> bool {
        self.strings
            .iter()
            .all(|(level, saw)| level.is_finite() && saw.is_finite())
            && [self.body, self.noise_gain, self.drive, self.post]
                .iter()
                .all(|g| g.is_finite())
            && self.inharmonic.valid()
            && self.amp.valid()
            && self.noise.seed.is_some()
            && self.noise.valid()
            && [self.noise_filter, self.high_shelf, self.highpass]
                .iter()
                .all(Filter::valid)
            && self.scope.valid()
            && self.tape.is_none_or(|m| self.scope.has(m))
    }
}

pub(crate) struct Bank {
    pub noise: Box<[f32]>,
    pub burst: NoiseBurst,
    curve: Curve,
    kernel: Kernel2x,
}
impl Bank {
    pub fn new(rate: f64, burst: NoiseBurst) -> Result<Self, Error> {
        if !rate.is_finite() || !(1.0..=384000.0).contains(&rate) {
            return Err(Error::InvalidSampleRate);
        }
        if burst.seed.is_none() || !burst.valid() {
            return Err(Error::InvalidParameter);
        }
        Ok(Self {
            noise: burst.prepare(rate, &[])?,
            burst,
            curve: Curve::tape(),
            kernel: Kernel2x::new(),
        })
    }
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct State {
    profile: StringProfile,
    noise_position: f64,
    noise_started: bool,
    noise_rate: f64,
    noise_filter: Biquad,
    shaper: Shaper2x,
    highshelf: Biquad,
    highpass: Biquad,
}
impl State {
    pub fn new(rate: f64, profile: &StringProfile) -> Result<Self, Error> {
        let filter = |kind, f: Filter| {
            Coefficients::new(kind, rate, f.frequency, f.q, f.gain).map(Biquad::new)
        };
        Ok(Self {
            profile: *profile,
            noise_position: 0.0,
            noise_started: false,
            noise_rate: 1.0,
            noise_filter: filter(Kind::Lowpass, profile.noise_filter)?,
            shaper: Shaper2x::new(),
            highshelf: filter(Kind::Highshelf, profile.high_shelf)?,
            highpass: filter(Kind::Highpass, profile.highpass)?,
        })
    }
    pub fn profile(&self) -> &StringProfile {
        &self.profile
    }
    /// The modulator detuning the tone sources, if any.
    pub fn tape(&self) -> Option<usize> {
        self.profile.tape
    }
    /// The thump at `frame`, read from `noise` (the burst of the voice's
    /// bus: the bank's, or one the host bound to the bus).
    pub fn noise(
        &mut self,
        noise: &[f32],
        frame: u64,
        start_offset: f64,
        detune: f32,
        playing: bool,
    ) -> f32 {
        if !self.noise_started || frame.is_multiple_of(128) {
            self.noise_rate = 2.0_f64.powf(detune as f64 / 1200.0);
        }
        if !self.noise_started {
            self.noise_position = if start_offset > 0.0 {
                (1.0 - start_offset) * self.noise_rate
            } else {
                -start_offset * self.noise_rate
            };
            self.noise_started = true;
        }
        let mut sample = 0.0;
        if playing && self.noise_position < noise.len() as f64 {
            let i = self.noise_position as usize;
            let fraction = self.noise_position - i as f64;
            let a = noise[i] as f64;
            let b = noise[(i + 1).min(noise.len() - 1)] as f64;
            sample = if i + 1 == noise.len() && i > 0 {
                (a + (a - noise[i - 1] as f64) * fraction) as f32
            } else {
                ((1.0 - fraction) * a + fraction * b) as f32
            };
            self.noise_position += self.noise_rate;
        }
        self.noise_filter.process(sample) * self.profile.noise_gain
    }
    pub fn mix(&self, samples: &[f32; crate::instrument::MAX_SOURCES], elapsed: f64) -> f32 {
        let p = &self.profile;
        let mut sum = 0.0;
        for (i, (gain, saw)) in p.strings.into_iter().enumerate() {
            sum += (samples[2 * i] + samples[2 * i + 1] * saw) * gain;
        }
        sum += samples[6] * p.body;
        sum += samples[7] * p.inharmonic.level(elapsed);
        sum += samples[8];
        sum
    }
    pub fn process(&mut self, input: f32, elapsed: f64, bank: &Bank) -> f32 {
        let p = &self.profile;
        let amp = p.amp.level(elapsed);
        let shaped = self
            .shaper
            .process((input * amp) * p.drive, &bank.curve, &bank.kernel);
        self.highpass
            .process(self.highshelf.process(shaped * p.post))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        instrument::{Instrument, InstrumentProfile},
        Command, InstrumentEngine, RenderCommand, VoiceId,
    };
    #[test]
    fn preparation_is_explicit_reused_and_never_admits_a_partial_voice() {
        let mut e = InstrumentEngine::<1>::new(48000.0).unwrap();
        let on = Command::StartInstrument {
            id: VoiceId(1),
            instrument: Instrument::Ice,
            params: VoiceParams::default(),
        };
        assert_eq!(e.command(on), Err(Error::NotPrepared));
        assert_eq!(e.active_voices(), 0);
        assert!(e.scopes.is_none());
        e.prepare_ice().unwrap();
        let pointer = e.ice_bank.as_ref().unwrap().noise.as_ptr();
        e.command(on).unwrap();
        assert_eq!(e.state(VoiceId(1)).unwrap().mode_count, 9);
        let mut l = [0.0; 128];
        let mut r = [0.0; 128];
        e.process(&mut l, &mut r).unwrap();
        e.prepare_ice().unwrap();
        assert_eq!(pointer, e.ice_bank.as_ref().unwrap().noise.as_ptr());
        let mut late = InstrumentEngine::<1>::new(48000.0).unwrap();
        late.process(&mut l, &mut r).unwrap();
        assert_eq!(late.prepare_ice(), Err(Error::PreparationAfterStart));
        assert!(late.ice_bank.is_none());
        assert!(late.waveforms.is_none());
    }
    #[test]
    fn nine_sources_retain_detunes_without_expanding_other_instrument_sources() {
        let p = InstrumentProfile::new(Instrument::Ice, 48000.0, VoiceParams::default()).unwrap();
        assert_eq!(p.mode_mask, 511);
        assert_eq!(p.source_detune(0), p.source_detune(1));
        assert_eq!(p.source_detune(4), p.source_detune(5));
        assert_eq!(p.source_detune(6), Some(0.0));
        assert_eq!(p.source_detune(8), Some(0.0));
        assert_eq!(p.source_detune(9), None);
        let mut e = InstrumentEngine::<1>::new(48000.0).unwrap();
        e.command(Command::Start {
            id: VoiceId(1),
            params: VoiceParams::default(),
        })
        .unwrap();
        for mode in [4, 8, 9] {
            assert_eq!(
                e.render_command(VoiceId(1), RenderCommand::CleanMode { mode }),
                Err(Error::InvalidParameter)
            );
        }
        assert_eq!(e.state(VoiceId(1)).unwrap().mode_count, 4);
        assert_eq!(e.frame(), 0);
    }
    #[test]
    fn ice_bends_cleanup_and_idle_restart_are_independent_of_host_chunk_size() {
        let render = |chunk: usize| {
            let mut e = InstrumentEngine::<2>::new(48000.0).unwrap();
            e.prepare_ice().unwrap();
            let mut left = vec![0.0; 24000];
            let mut right = vec![0.0; 24000];
            let start = |id, start_time| Command::StartInstrument {
                id: VoiceId(id),
                instrument: Instrument::Ice,
                params: VoiceParams {
                    start_time,
                    ..VoiceParams::default()
                },
            };
            e.command(start(1, 0.000013)).unwrap();
            for (end, command) in [
                (
                    256,
                    Command::PitchBend {
                        id: VoiceId(1),
                        semitones: 1.5,
                    },
                ),
                (
                    1024,
                    Command::PitchBend {
                        id: VoiceId(1),
                        semitones: -1.0,
                    },
                ),
                (4096, Command::Clean { id: VoiceId(1) }),
                (8192, start(2, 8192.0 / 48000.0 + 0.000013)),
                (16384, Command::Stop { id: VoiceId(2) }),
                (24000, Command::Clean { id: VoiceId(2) }),
            ] {
                let mut frame = e.frame() as usize;
                while frame < end {
                    let next = (frame + chunk).min(end);
                    e.process(&mut left[frame..next], &mut right[frame..next])
                        .unwrap();
                    frame = next;
                }
                e.command(command).unwrap();
            }
            assert_eq!(left, right);
            assert!(left.iter().any(|v| v.abs() > 0.01));
            assert_eq!(e.active_voices(), 0);
            left
        };
        let reference = render(2048);
        assert_eq!(reference, render(73));
        assert_eq!(reference, render(1));
    }
}
