//! Organ construction controls and prepared key-click playback. The shared
//! engine owns envelopes/sources; destination cabinets and key ownership live
//! outside individual voices.
use crate::blocks::NoiseBurst;
use crate::organ_cabinet::{Cabinet, Chorus, Profile, Speed};
use crate::{
    biquad::{Biquad, Coefficients, Kind},
    Error,
};

struct Destination {
    cabinet: Cabinet,
    active: bool,
    input: f32,
}
pub(crate) struct Destinations {
    destinations: Box<[Destination]>,
    profile: Profile,
    speed: Speed,
    chorus: Chorus,
}
impl Destinations {
    /// Cabinets built from `profile`; the shared speed and chorus start at
    /// its default settings.
    pub fn with_profile(rate: f64, count: usize, profile: Profile) -> Result<Self, Error> {
        if count == 0 {
            return Err(Error::InvalidParameter);
        }
        let destinations = (0..count)
            .map(|_| {
                Ok(Destination {
                    cabinet: Cabinet::prepare_profile(rate, profile)?,
                    active: false,
                    input: 0.0,
                })
            })
            .collect::<Result<Vec<_>, Error>>()?
            .into_boxed_slice();
        Ok(Self {
            destinations,
            profile,
            speed: profile.default_speed,
            chorus: profile.default_chorus,
        })
    }
    pub(crate) fn route_active(&self, index: usize) -> bool {
        self.destinations.get(index).is_some_and(|d| d.active)
    }
    pub fn len(&self) -> usize {
        self.destinations.len()
    }
    pub fn profile(&self) -> Profile {
        self.profile
    }
    #[cfg(test)]
    pub fn active(&self) -> bool {
        self.destinations.iter().any(|d| d.active)
    }
    pub fn can_resume_suspended(&self, previous: u64) -> bool {
        self.destinations
            .iter()
            .filter(|d| d.active)
            .all(|d| d.cabinet.frame() == previous)
    }
    pub fn resume_suspended_frame(&mut self, frame: u64) {
        for d in self.destinations.iter_mut().filter(|d| d.active) {
            d.cabinet.resume_suspended_frame(frame);
        }
    }
    pub fn activate(&mut self, index: usize, frame: u64) -> Result<(), Error> {
        let destination = self
            .destinations
            .get_mut(index)
            .ok_or(Error::InvalidParameter)?;
        if !destination.active {
            destination
                .cabinet
                .activate(frame, self.speed, self.chorus)?;
            destination.active = true;
        }
        Ok(())
    }
    pub fn speed(&mut self, speed: Speed) -> Result<(), Error> {
        self.speed = speed;
        for d in self.destinations.iter_mut().filter(|d| d.active) {
            d.cabinet.set_speed(speed)?;
        }
        Ok(())
    }
    pub fn chorus(&mut self, chorus: Chorus) -> Result<(), Error> {
        self.chorus = chorus;
        for d in self.destinations.iter_mut().filter(|d| d.active) {
            d.cabinet.set_chorus(chorus)?;
        }
        Ok(())
    }
    pub fn add(&mut self, index: usize, sample: f32) {
        self.destinations[index].input += sample;
    }
    pub fn sample(&mut self) -> Result<[f32; 2], Error> {
        let mut output = [0.0; 2];
        self.sample_routed(|_, sample| {
            output[0] += sample[0];
            output[1] += sample[1];
        })?;
        Ok(output)
    }
    pub fn sample_routed(&mut self, mut emit: impl FnMut(usize, [f32; 2])) -> Result<(), Error> {
        for (index, d) in self
            .destinations
            .iter_mut()
            .enumerate()
            .filter(|(_, d)| d.active)
        {
            let mut left = [0.0];
            let mut right = [0.0];
            d.cabinet.process(&[d.input], &mut left, &mut right)?;
            d.input = 0.0;
            emit(index, [left[0], right[0]]);
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u32)]
pub enum Registration {
    #[default]
    Original,
    Jazz,
    Gospel,
    Mellow,
}
impl Registration {
    pub fn from_code(code: u32) -> Option<Self> {
        match code {
            0 => Some(Self::Original),
            1 => Some(Self::Jazz),
            2 => Some(Self::Gospel),
            3 => Some(Self::Mellow),
            _ => None,
        }
    }
    /// The hand-written drawbar levels. Parity reference only: the app's
    /// registrations are the Organ definition's variations.
    #[cfg(feature = "reference")]
    pub fn drawbars(self) -> [f64; 9] {
        match self {
            Self::Original => [0.55, 0.14, 1.0, 0.5, 0.22, 0.13, 0.055, 0.04, 0.025],
            Self::Jazz => [1.0, 1.0, 1.0, 0.06, 0.0, 0.0, 0.0, 0.0, 0.0],
            Self::Gospel => [1.0, 0.5, 1.0, 0.8, 0.5, 0.35, 0.2, 0.15, 0.1],
            Self::Mellow => [0.4, 0.0, 1.0, 0.25, 0.0, 0.08, 0.0, 0.0, 0.0],
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Options {
    pub registration: Registration,
    /// The destination's held-key ledger decides this before construction.
    pub percussion: bool,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            registration: Registration::Original,
            percussion: true,
        }
    }
}
impl Options {
    pub(crate) fn click_index(self) -> Option<usize> {
        (self.registration != Registration::Original).then_some(9 + usize::from(self.percussion))
    }
    pub fn source_count(self) -> usize {
        9 + usize::from(self.percussion) + usize::from(self.click_index().is_some())
    }
    /// The hand-written Organ's per-note data at `rate`: percussion in slot 9
    /// stopping 0.2 s after the onset, and the key click (every registration
    /// but Original) after the sounding sources. Parity reference only.
    #[cfg(feature = "reference")]
    pub fn voice_profile(self, rate: f64) -> VoiceProfile {
        VoiceProfile {
            percussion: self.percussion.then_some(Percussion {
                index: 9,
                stop: 0.2,
            }),
            click: self.click_index().map(|index| Click {
                index,
                burst: NoiseBurst::ORGAN,
                highpass: 900.0_f64.min(rate * 0.45),
                q: 0.707,
                gain: 0.025,
            }),
            trigger: None,
            wheels: None,
        }
    }
}

/// The single-trigger percussion source and when it stops after the onset.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Percussion {
    pub index: usize,
    pub stop: f64,
}
/// The key click: its source slot, the prepared noise burst it plays (at the
/// note's k-rate detune), its highpass corner and Q, and its gain.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Click {
    pub index: usize,
    pub burst: NoiseBurst,
    pub highpass: f64,
    pub q: f64,
    pub gain: f32,
}
/// The key's contacts: on a tonewheel organ every drawbar's busbar has its
/// own contact under the key, and they do not close at the same instant.
/// Each drawbar's tone switches on (and, after the key up, off) at its own
/// time, at whatever phase its wheel is in, and a contact bounces once as
/// it closes: that is the organ's key click, whose colour follows the
/// registration. Times are seconds after the note's onset (closing) and
/// after its release (opening); `ramp` is how long one switching takes.
/// Slots outside `mask` are not switched.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Contacts {
    pub mask: u32,
    pub close: [f32; crate::instrument::MAX_SOURCES],
    /// The bounce: the contact reopens `bounce` after it closed, for `gap`.
    pub bounce: [f32; crate::instrument::MAX_SOURCES],
    pub gap: f32,
    pub open: [f32; crate::instrument::MAX_SOURCES],
    pub ramp: f32,
}
impl Contacts {
    pub fn valid(&self) -> bool {
        let times = |t: &[f32]| t.iter().all(|t| t.is_finite() && *t >= 0.0 && *t <= 1.0);
        times(&self.close)
            && times(&self.bounce)
            && times(&self.open)
            && self.gap.is_finite()
            && (0.0..=1.0).contains(&self.gap)
            && self.ramp.is_finite()
            && self.ramp > 0.0
            && self.ramp <= 0.1
    }
    /// Slot `index`'s switch, 0..1, `elapsed` seconds after the onset and
    /// `released` seconds after the release (negative while held).
    #[inline]
    pub fn gate(&self, index: usize, elapsed: f32, released: f32) -> f32 {
        if self.mask & (1 << index) == 0 {
            return 1.0;
        }
        let ramp = |t: f32| (t / self.ramp).clamp(0.0, 1.0);
        let close = self.close[index];
        let bounce = close + self.bounce[index];
        let on = ramp(elapsed - close);
        let reopened = ramp(elapsed - bounce) - ramp(elapsed - bounce - self.gap);
        let off = ramp(released - self.open[index]);
        on * (1.0 - reopened) * (1.0 - off)
    }
}

/// Per-note Organ construction data beyond the modal parts, read by the voice.
/// The hand-written path builds it from `Options::voice_profile`; compiled
/// definitions build it from their percussion and noise-burst blocks.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct VoiceProfile {
    pub percussion: Option<Percussion>,
    pub click: Option<Click>,
    /// When the percussion envelope this key belongs to was struck (engine
    /// seconds): the onset of the first key of the group of keys held
    /// since. A key pressed while others are held joins their envelope
    /// (`InstrumentEngine::organ_held_trigger`). `None`: its own onset.
    pub trigger: Option<f64>,
    /// Play the drawbars and percussion from the engine's tonewheel
    /// generator ([`Wheels`]) with this much of each wheel's leakage
    /// (`None`: the key's own oscillators, as the built-in Organ).
    pub wheels: Option<f32>,
}
impl VoiceProfile {
    /// Slots inside the voice and enabled by `mode_mask`, distinct, and
    /// finite parameters.
    pub fn valid(&self, mode_mask: u32) -> bool {
        let slot =
            |index: usize| index < crate::instrument::MAX_SOURCES && mode_mask & (1 << index) != 0;
        self.trigger.is_none_or(f64::is_finite)
            && self.wheels.is_none_or(|l| l.is_finite() && (0.0..=1.0).contains(&l))
            && self
                .percussion
                .is_none_or(|p| slot(p.index) && p.stop.is_finite() && p.stop >= 0.0)
            && self.click.is_none_or(|c| {
                slot(c.index)
                    && self.percussion.is_none_or(|p| p.index != c.index)
                    && c.burst.valid()
                    && c.highpass.is_finite()
                    && c.highpass >= 0.0
                    && c.q.is_finite()
                    && c.q > 0.0
                    && c.gain.is_finite()
            })
    }
}
pub(crate) struct Bank {
    click: Box<[f32]>,
    burst: Option<NoiseBurst>,
}
impl Bank {
    /// A bank whose key click plays `burst`; `None` prepares no click, and
    /// voices with a click are then refused.
    pub fn with_burst(rate: f64, burst: Option<NoiseBurst>) -> Result<Self, Error> {
        if !rate.is_finite() || !(8000.0..=384000.0).contains(&rate) {
            return Err(Error::InvalidSampleRate);
        }
        let click = match burst {
            // The bank is prepared without host noise: the click is seeded.
            Some(burst) if burst.seed.is_none() => return Err(Error::InvalidParameter),
            Some(burst) => burst.prepare(rate, &[])?,
            None => Box::default(),
        };
        Ok(Self { click, burst })
    }
    pub fn burst(&self) -> Option<NoiseBurst> {
        self.burst
    }
    /// The prepared click buffer.
    pub fn click(&self) -> &[f32] {
        &self.click
    }
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct State {
    pub profile: VoiceProfile,
    /// The key contacts (`None`: every source starts with the envelope).
    pub contacts: Option<Contacts>,
    position: f64,
    started: bool,
    rate: f64,
    /// The click's highpass (present with the click).
    filter: Option<Biquad>,
}
impl State {
    pub fn new(rate: f64, profile: VoiceProfile) -> Result<Self, Error> {
        Ok(Self {
            profile,
            contacts: None,
            position: 0.0,
            started: false,
            rate: 1.0,
            filter: profile
                .click
                .map(|click| {
                    Coefficients::new(Kind::Highpass, rate, click.highpass, click.q, 0.0)
                        .map(Biquad::new)
                })
                .transpose()?,
        })
    }
    pub fn is_click(&self, index: usize) -> bool {
        self.profile.click.is_some_and(|c| c.index == index)
    }
    /// Slot `index` is a drawbar (busbar) tone: one of the first nine,
    /// not the percussion tone or the click.
    pub fn is_drawbar(&self, index: usize) -> bool {
        index < crate::chain::drawbars::BARS
            && !self.is_click(index)
            && self.profile.percussion.is_none_or(|p| p.index != index)
    }
    pub fn click(
        &mut self,
        click: &[f32],
        frame: u64,
        offset: f64,
        detune: f32,
        playing: bool,
    ) -> f32 {
        // BufferSource detune is k-rate, unlike the tonewheel oscillators.
        if !self.started || frame.is_multiple_of(128) {
            self.rate = 2.0_f64.powf(detune as f64 / 1200.0);
        }
        if !self.started {
            self.position = if offset > 0.0 {
                (1.0 - offset) * self.rate
            } else {
                -offset * self.rate
            };
            self.started = true;
        }
        let mut sample = 0.0;
        if playing && self.position < click.len() as f64 {
            let i = self.position as usize;
            let fraction = self.position - i as f64;
            let a = click[i] as f64;
            sample = if i + 1 == click.len() && i > 0 {
                (a + (a - click[i - 1] as f64) * fraction) as f32
            } else {
                ((1.0 - fraction) * a + fraction * click[(i + 1).min(click.len() - 1)] as f64)
                    as f32
            };
            self.position += self.rate;
        }
        match (&mut self.filter, self.profile.click) {
            (Some(filter), Some(click)) => filter.process(sample) * click.gain,
            _ => 0.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{instrument::InstrumentProfile, Command, InstrumentEngine, VoiceId, VoiceParams};
    #[test]
    fn preparation_is_explicit_and_late_preparation_cannot_admit_a_voice() {
        let start = Command::StartOrgan {
            id: VoiceId(1),
            params: VoiceParams::default(),
            options: Options::default(),
            destination: None,
        };
        let mut e = InstrumentEngine::<1>::new(48000.0).unwrap();
        assert_eq!(e.command(start), Err(Error::NotPrepared));
        assert_eq!(e.active_voices(), 0);
        assert_eq!(e.frame(), 0);
        e.prepare_organ().unwrap();
        let pointer = e.organ_bank.as_ref().unwrap().click.as_ptr();
        e.command(start).unwrap();
        e.process(&mut [0.0; 128], &mut [0.0; 128]).unwrap();
        e.prepare_organ().unwrap();
        assert_eq!(e.organ_bank.as_ref().unwrap().click.as_ptr(), pointer);
        let mut late = InstrumentEngine::<1>::new(48000.0).unwrap();
        late.process(&mut [0.0; 128], &mut [0.0; 128]).unwrap();
        assert_eq!(late.prepare_organ(), Err(Error::PreparationAfterStart));
        assert!(late.organ_bank.is_none());
        assert!(late.waveforms.is_none());
    }
    #[test]
    fn registrations_keep_all_tonewheel_sources_with_foldback_and_contiguous_identities() {
        for rate in [8000.0, 48000.0, 192000.0] {
            for midi in [24.0, 60.0, 120.0] {
                for code in 0..4 {
                    for percussion in [false, true] {
                        let options = Options {
                            registration: Registration::from_code(code).unwrap(),
                            percussion,
                        };
                        let params = VoiceParams {
                            midi,
                            ..VoiceParams::default()
                        };
                        let p = InstrumentProfile::organ(rate, params, options).unwrap();
                        let hz = 440.0 * 2.0_f64.powf((midi - 69.0) / 12.0);
                        assert_eq!(p.mode_mask.count_ones() as usize, options.source_count());
                        for i in 0..options.source_count() {
                            assert_eq!(p.source_detune(i), Some(0.0));
                        }
                        assert_eq!(p.source_detune(options.source_count()), None);
                        for m in &p.modes[..9] {
                            assert!(hz * m.ratio <= 5900.0_f64.min(rate * 0.42));
                        }
                        if percussion {
                            assert!(hz * p.modes[9].ratio <= rate * 0.42 + 1e-9);
                        }
                        assert_eq!(p.attack, 0.004);
                        assert_eq!(p.release, 0.035);
                        assert_eq!(p.level, 1.2);
                    }
                }
            }
        }
    }
    #[test]
    fn destinations_are_prepared_once_and_bad_routes_do_not_admit_or_retime_voices() {
        let mut e = InstrumentEngine::<2>::new(48000.0).unwrap();
        e.prepare_organ().unwrap();
        let start = |destination| Command::StartOrgan {
            id: VoiceId(1),
            params: VoiceParams::default(),
            options: Options::default(),
            destination: Some(destination),
        };
        assert_eq!(e.command(start(0)), Err(Error::NotPrepared));
        assert_eq!(e.active_voices(), 0);
        assert_eq!(
            e.prepare_organ_destinations(0),
            Err(Error::InvalidParameter)
        );
        e.prepare_organ_destinations(2).unwrap();
        assert_eq!(e.command(start(2)), Err(Error::InvalidParameter));
        assert!(!e.organ_destinations.as_ref().unwrap().active());
        assert_eq!(e.active_voices(), 0);
        assert_eq!(e.frame(), 0);
        e.command(Command::OrganChorus {
            chorus: Chorus::Wide,
        })
        .unwrap();
        e.command(start(1)).unwrap();
        assert_eq!(
            e.prepare_organ_destinations(3),
            Err(Error::PreparationAfterStart)
        );
        let mut left = [0.0; 1024];
        let mut right = left;
        e.process(&mut left, &mut right).unwrap();
        assert_ne!(left, right);
        e.prepare_organ_destinations(2).unwrap();
        // An invalid jump remains atomic; a bounded suspended batch advances
        // all destination clocks while retaining source oscillator phases.
        assert_eq!(
            e.resume_suspended_frame(1280, 128),
            Err(Error::InvalidParameter)
        );
        assert_eq!(e.frame(), 1024);
        let phases: Vec<_> = e.voices[0]
            .as_ref()
            .unwrap()
            .1
            .modes
            .iter()
            .map(|m| m.phase)
            .collect();
        e.resume_suspended_frame(1152, 128).unwrap();
        assert_eq!(e.frame(), 1152);
        assert_eq!(
            e.organ_destinations.as_ref().unwrap().destinations[1]
                .cabinet
                .frame(),
            1152
        );
        assert_eq!(
            phases,
            e.voices[0]
                .as_ref()
                .unwrap()
                .1
                .modes
                .iter()
                .map(|m| m.phase)
                .collect::<Vec<_>>()
        );
        e.process(&mut left, &mut right).unwrap();
        assert_eq!(e.frame(), 2176);
        assert!(left.iter().chain(&right).all(|s| s.is_finite()));
        assert_eq!(e.active_voices(), 1);
    }
    #[test]
    fn released_organ_graph_retains_ownership_until_the_logical_cleanup_is_delivered() {
        let mut e = InstrumentEngine::<1>::new(48000.0).unwrap();
        e.prepare_organ_destinations(1).unwrap();
        let start = |id, at| Command::StartOrgan {
            id: VoiceId(id),
            params: VoiceParams {
                start_time: at,
                ..VoiceParams::default()
            },
            options: Options::default(),
            destination: Some(0),
        };
        e.command(start(1, 0.0)).unwrap();
        e.command(Command::Release {
            id: VoiceId(1),
            at: Some(0.1),
        })
        .unwrap();
        for _ in 0..200 {
            e.process(&mut [0.0; 256], &mut [0.0; 256]).unwrap();
        }
        assert!(!e.state(VoiceId(1)).unwrap().ended);
        assert_eq!(e.active_voices(), 1);
        assert_eq!(e.command(start(2, e.current_time())), Err(Error::Capacity));
        e.command(Command::Clean { id: VoiceId(1) }).unwrap();
        assert_eq!(e.active_voices(), 0);
        e.command(start(2, e.current_time())).unwrap();
        assert_eq!(e.active_voices(), 1);
    }
}

/// The tonewheel generator: 91 wheels, C1 (32.7 Hz) to F#8 (5.9 kHz) at
/// equal temperament, always turning, one per engine, so every key and
/// every busbar that uses a wheel hears it at the same phase (a key closes
/// onto a turning wheel; it does not start one). Each wheel also carries
/// its leakage, `leak[n]`: its two neighbours on the terminal strip and its
/// compartment partner four octaves away (the wheel on its shaft), the
/// paths setBfree's model gives at -40 dB each; a voice adds
/// `level * leak[n]`. Recursive sine oscillators (a rotation per frame,
/// renormalised), allocation-free.
#[derive(Clone, Debug)]
pub struct Wheels {
    re: [f64; WHEELS],
    im: [f64; WHEELS],
    rot: [(f64, f64); WHEELS],
    pub out: [f32; WHEELS],
    pub leak: [f32; WHEELS],
    frames: u32,
}
/// Wheels in the generator.
pub const WHEELS: usize = 91;
/// The lowest wheel (C1), Hz.
pub const WHEEL_0_HZ: f64 = 32.703_195_662_574_83;
impl Wheels {
    pub fn new(rate: f64) -> Self {
        let mut seed = 0x2545_F491u32;
        let mut w = Self {
            re: [0.0; WHEELS],
            im: [0.0; WHEELS],
            rot: [(1.0, 0.0); WHEELS],
            out: [0.0; WHEELS],
            leak: [0.0; WHEELS],
            frames: 0,
        };
        for n in 0..WHEELS {
            let f = WHEEL_0_HZ * (n as f64 / 12.0).exp2();
            let a = std::f64::consts::TAU * f / rate;
            w.rot[n] = (a.cos(), a.sin());
            // Each wheel at its own phase (the generator has run for ages).
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            let ph = f64::from(seed) / f64::from(u32::MAX) * std::f64::consts::TAU;
            w.re[n] = ph.cos();
            w.im[n] = ph.sin();
        }
        w.mix();
        w
    }
    /// The wheel nearest `hz` (equal temperament from C1), if in range.
    pub fn wheel(hz: f64) -> Option<usize> {
        if !(hz > 0.0) {
            return None;
        }
        let n = (12.0 * (hz / WHEEL_0_HZ).log2()).round();
        (0.0..WHEELS as f64).contains(&n).then_some(n as usize)
    }
    fn mix(&mut self) {
        for n in 0..WHEELS {
            self.out[n] = self.im[n] as f32;
        }
        for n in 0..WHEELS {
            let mut l = 0.0f32;
            if n > 0 {
                l += self.out[n - 1];
            }
            if n + 1 < WHEELS {
                l += self.out[n + 1];
            }
            let partner = if n >= 48 { n - 48 } else { n + 48 };
            if partner < WHEELS {
                l += self.out[partner];
            }
            self.leak[n] = l;
        }
    }
    /// Turn every wheel one frame.
    #[inline]
    pub fn advance(&mut self) {
        for n in 0..WHEELS {
            let (c, s) = self.rot[n];
            let (re, im) = (self.re[n], self.im[n]);
            self.re[n] = re * c - im * s;
            self.im[n] = re * s + im * c;
        }
        self.frames += 1;
        if self.frames >= 4096 {
            self.frames = 0;
            for n in 0..WHEELS {
                let g = 1.0 / self.re[n].hypot(self.im[n]);
                self.re[n] *= g;
                self.im[n] *= g;
            }
        }
        self.mix();
    }
}
