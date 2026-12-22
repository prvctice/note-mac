//! Construction data for the portable modal instruments. Hosts select a kind;
//! voice ownership, envelopes and sample processing remain shared.
#[cfg(feature = "reference")]
use super::{Error, GlassProfile, VoiceParams, GLASS_MODES};
use crate::waveform::Waveform;

pub const MAX_SOURCES: usize = 11;
pub const COUNT: usize = 9;
/// Published instrument definitions. A web session holds the whole stock
/// suite and two kit generations. Desktop still parks idle definitions.
pub const CUSTOM_PLAN_SLOTS: usize = if cfg!(feature = "web-suite") { 17 } else { 12 };
/// A retired definition can keep sounding on its bus after its slot is
/// reused. The desktop graph leaves space for one pass through all 15
/// stock instruments plus a kit and its replacement without shortening
/// releases or increasing the number of resident plans. A second pass can
/// still encounter a full graph. Keep the ordinary bounded wait then.
pub const CUSTOM_BUSES: usize = if cfg!(feature = "audition-tails") {
    17
} else {
    CUSTOM_PLAN_SLOTS
};
const _: () = assert!(CUSTOM_PLAN_SLOTS <= CUSTOM_BUSES);
/// Audio-input buses (bus ids `COUNT + CUSTOM_BUSES..BUSES`), one per track:
/// an audio track's recorded or monitored sound enters its track strip here,
/// as a normal strip with meters, and this bus's processing is the track's
/// attitude slot (a host configures it with `Mixer::configure_bus`). No
/// voice plays on these buses. As many as the engine's tracks
/// (`note_core::config::TRACK_COUNT`; this crate stands alone, so
/// `note-audio-render` asserts the two agree at compile time).
pub const INPUT_BUSES: usize = 6;
/// The audio-input bus of `track` (below `INPUT_BUSES`).
pub const fn input_bus(track: usize) -> usize {
    COUNT + CUSTOM_BUSES + track
}
/// Every instrument bus an engine and the mixer address.
pub const BUSES: usize = COUNT + CUSTOM_BUSES + INPUT_BUSES;
// The mixer uses one bit per bus for routing and draining tails.
const _: () = assert!(BUSES <= u32::BITS as usize);
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BusProfile {
    pub input_gain: f64,
    pub lowpass: Option<f64>,
    pub compressor: crate::compressor::Parameters,
    pub output_gain: f64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Instrument {
    #[default]
    Glass,
    Wurlitzer,
    Vibraphone,
    Waves,
    Ice,
    Rhodes,
    Organ,
    Piano,
    Felt,
}
/// A built-in's instrument bus id is its code.
impl From<Instrument> for usize {
    fn from(instrument: Instrument) -> Self {
        instrument.code() as usize
    }
}
impl Instrument {
    /// Authored post-voice processing, shared by every track on this sound.
    /// Gain calibration sits after compression; Rhodes keeps its extra trim.
    /// Parity reference only: the app takes each bus from its compiled
    /// instrument definition.
    #[cfg(feature = "reference")]
    pub fn bus_profile(self) -> BusProfile {
        let balance = match self {
            Self::Piano => 3.3,
            Self::Rhodes => 1.8,
            Self::Organ => 1.1,
            Self::Felt => 3.6,
            Self::Waves => -1.0,
            Self::Glass => 2.7,
            Self::Wurlitzer => 0.4,
            Self::Vibraphone => -1.1,
            Self::Ice => -3.5,
        };
        let trim = libm::pow(10.0, (balance - 4.7) / 20.0);
        if self == Self::Rhodes {
            BusProfile {
                input_gain: 0.6,
                lowpass: Some(8500.0),
                compressor: crate::compressor::Parameters::RHODES,
                output_gain: 0.6 * trim,
            }
        } else {
            BusProfile {
                input_gain: 0.8,
                lowpass: None,
                compressor: crate::compressor::Parameters::SUITE,
                output_gain: trim,
            }
        }
    }
    pub fn code(self) -> u32 {
        match self {
            Self::Glass => 0,
            Self::Wurlitzer => 1,
            Self::Vibraphone => 2,
            Self::Waves => 3,
            Self::Ice => 4,
            Self::Rhodes => 5,
            Self::Organ => 6,
            Self::Piano => 7,
            Self::Felt => 8,
        }
    }
    pub fn from_code(code: u32) -> Option<Self> {
        match code {
            0 => Some(Self::Glass),
            1 => Some(Self::Wurlitzer),
            2 => Some(Self::Vibraphone),
            3 => Some(Self::Waves),
            4 => Some(Self::Ice),
            5 => Some(Self::Rhodes),
            6 => Some(Self::Organ),
            7 => Some(Self::Piano),
            8 => Some(Self::Felt),
            _ => None,
        }
    }
    pub fn id(self) -> &'static str {
        match self {
            Self::Glass => "glass",
            Self::Wurlitzer => "wurlitzer",
            Self::Vibraphone => "vibraphone",
            Self::Waves => "waves",
            Self::Ice => "ice",
            Self::Rhodes => "rhodes",
            Self::Organ => "organ",
            Self::Piano => "piano",
            Self::Felt => "lofi",
        }
    }
    pub fn from_id(id: &str) -> Option<Self> {
        match id {
            "glass" => Some(Self::Glass),
            "wurlitzer" => Some(Self::Wurlitzer),
            "vibraphone" => Some(Self::Vibraphone),
            "waves" => Some(Self::Waves),
            "ice" => Some(Self::Ice),
            "rhodes" => Some(Self::Rhodes),
            "organ" => Some(Self::Organ),
            "piano" => Some(Self::Piano),
            "lofi" => Some(Self::Felt),
            _ => None,
        }
    }
}
/// One modal source slot: frequency ratio, level, linear attack and
/// exponential decay seconds (infinite sustains), detune cents, and an
/// optional band-limited table (`None` is the direct sine oscillator).
#[derive(Clone, Copy, Debug, Default)]
pub struct ModeSpec {
    pub ratio: f64,
    pub level: f64,
    pub attack: f64,
    pub decay: f64,
    pub detune: f64,
    pub waveform: Option<Waveform>,
    /// Start phase in cycles (0..1). Two table modes a fraction of a cycle
    /// apart, one of them with a negative level, make a pickup's comb.
    pub phase: f64,
    /// The mode stays silent until the note's release and then plays its
    /// attack and decay from there (a key-off sound).
    pub on_release: bool,
    /// How much of this mode a resonator tube carries (0..1): a
    /// vibraphone's tube is tuned to its bar's fundamental, so the disc
    /// turning in its mouth swings that mode by `1 - depth * tube * closed`
    /// (`InstrumentEngine::set_bus_motor`); 0 is untouched.
    pub tube: f32,
}
#[derive(Clone, Copy, Debug)]
pub struct InstrumentProfile {
    pub attack: f64,
    pub level: f64,
    pub release: f64,
    /// Bit i retains the source identity used by the shared voice controller.
    pub mode_mask: u32,
    pub(crate) modes: [ModeSpec; MAX_SOURCES],
    pub(crate) cutoff: f64,
    pub(crate) q: f64,
    pub(crate) pan: Option<f64>,
    pub(crate) tremolo: Option<(f64, f64, f64)>,
    pub(crate) notify_source_end: bool,
    pub(crate) filter_sweep: Option<Sweep>,
    pub(crate) string_loss: f64,
    pub(crate) drift: Option<(f64, f64)>,
    pub(crate) oscillator_clock: Option<crate::free_oscillators::Clock>,
    pub(crate) knock: Option<[f32; 3]>,
    pub(crate) string: Option<crate::partials::Profile>,
    pub(crate) bowed: Option<crate::bowed::Profile>,
    pub(crate) synth: Option<crate::synth::Profile>,
    pub(crate) glide: Option<Glide>,
    pub(crate) initialize_at_admission: bool,
    pub(crate) organ: Option<crate::organ::VoiceProfile>,
    /// An Organ voice's key contacts (see `organ::Contacts`).
    pub(crate) contacts: Option<crate::organ::Contacts>,
}
/// An exponential lowpass sweep: from `from` Hz to `to` Hz over `seconds`
/// after the onset, retuning the lowpass with `q` while it moves.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sweep {
    pub from: f32,
    pub to: f32,
    pub seconds: f64,
    pub q: f64,
}
/// One note at a time on a voice whose filter is a plain lowpass: a held
/// voice slides to the next key, its lowpass and level with it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Glide {
    /// Seconds the slide takes (an exponential, a third of it to 1/e).
    pub seconds: f32,
    /// Whether a note at these controls plays this way.
    pub mono: bool,
}
/// Plain construction data for a modal profile. Compiled instrument
/// definitions build voices from these parts; Organ options are not included.
#[derive(Clone, Copy, Debug)]
pub struct ProfileParts {
    pub attack: f64,
    pub level: f64,
    pub release: f64,
    /// Bit i enables `modes[i]`; disabled slots keep their authored data.
    pub mode_mask: u32,
    pub modes: [ModeSpec; MAX_SOURCES],
    pub cutoff: f64,
    pub q: f64,
    pub pan: Option<f64>,
    /// (rate Hz, base gain, depth) of the voice tremolo.
    pub tremolo: Option<(f64, f64, f64)>,
    pub notify_source_end: bool,
    /// The exponential lowpass sweep, if any.
    pub filter_sweep: Option<Sweep>,
    /// A string's frequency-dependent loss, `b3` in seconds (0: none): a
    /// partial at `f` Hz decays an extra `8.686 b3 (2 pi f)^2` dB/s, the
    /// viscous and internal losses that make a string's upper partials die
    /// first (Chaigne and Askenfelt, JASA 95 (1994): b3 6.25e-9 s for a
    /// steel piano string). Played as a second lowpass, four real poles at
    /// `sqrt(2) / (2 pi sqrt(b3 t))` Hz, t seconds after the onset.
    pub string_loss: f64,
    /// Each oscillator's own slow pitch wander, as an analog voice card's
    /// oscillators drift apart: (cents rms, bandwidth Hz); `None`: none.
    /// Every mode of the voice wanders independently (a seeded random walk:
    /// white noise through two one-pole lowpasses at the bandwidth).
    pub drift: Option<(f64, f64)>,
    /// A strike's knock: band noise (level, centre Hz, decay s) at the
    /// onset, summed with the modes (a mallet on a bar).
    pub knock: Option<[f32; 3]>,
    /// A string played as its partials (`crate::partials`), summed with
    /// the modes before the voice lowpass; `None`: none.
    pub string: Option<crate::partials::Profile>,
    /// A bowed section (`crate::bowed`), summed with the modes like a
    /// string, its stereo spread added after the pan.
    pub bowed: Option<crate::bowed::Profile>,
    /// An analog voice's ladder filter, its envelope, the amplifier
    /// envelope and glide (`crate::synth`), after the modes; `None`: none.
    pub synth: Option<crate::synth::Profile>,
    /// Glide on a voice without a ladder (a ladder has its own).
    pub glide: Option<Glide>,
    /// Web Audio parameter initialization: when the host supplies no
    /// initialization time (`InstrumentEngine::initialize_source`), the
    /// voice's oscillator and tremolo parameters are initialized at its
    /// admission (`true`: Waves, Ice, Organ) rather than at the first pulled
    /// quantum (`false`).
    pub initialize_at_admission: bool,
}
impl InstrumentProfile {
    /// A modal profile from plain parts, without Organ options.
    pub fn from_parts(parts: ProfileParts) -> Self {
        Self {
            attack: parts.attack,
            level: parts.level,
            release: parts.release,
            mode_mask: parts.mode_mask,
            modes: parts.modes,
            cutoff: parts.cutoff,
            q: parts.q,
            pan: parts.pan,
            tremolo: parts.tremolo,
            notify_source_end: parts.notify_source_end,
            filter_sweep: parts.filter_sweep,
            string_loss: parts.string_loss,
            drift: parts.drift,
            knock: parts.knock,
            string: parts.string,
            bowed: parts.bowed,
            synth: parts.synth,
            glide: parts.glide,
            initialize_at_admission: parts.initialize_at_admission,
            organ: None,
            contacts: None,
            oscillator_clock: None,
        }
    }
    /// The voice-envelope profile of a sampled voice: attack, level and
    /// release from its plan, one source identity per sounding layer.
    pub fn sampled(profile: &crate::piano::SampledProfile) -> Self {
        let plan = &profile.plan;
        Self {
            attack: plan.attack,
            level: plan.level,
            release: plan.release,
            mode_mask: (1 << plan.source_count()) - 1,
            modes: std::array::from_fn(|_| ModeSpec {
                level: 1.0,
                ..Default::default()
            }),
            cutoff: plan.lowpass,
            q: profile.lowpass_q,
            pan: None,
            tremolo: None,
            notify_source_end: false,
            filter_sweep: None,
            string_loss: 0.0,
            drift: None,
            knock: None,
            string: None,
            bowed: None,
            synth: None,
            glide: None,
            initialize_at_admission: false,
            organ: None,
            contacts: None,
            oscillator_clock: None,
        }
    }
    /// The voice-envelope profile of a resonator piano voice: attack, level
    /// and the logical release from the profile, and one source identity
    /// (the resonator voice; it is never rendered as a mode). The lowpass
    /// is carried for reference; the voice chain is the profile's own.
    pub fn resonator(profile: &crate::resonator_voice::ResonatorProfile) -> Self {
        Self {
            attack: profile.attack,
            level: profile.level,
            release: profile.release,
            mode_mask: 1,
            modes: std::array::from_fn(|_| ModeSpec {
                ratio: 1.0,
                level: 1.0,
                decay: f64::INFINITY,
                ..ModeSpec::default()
            }),
            cutoff: profile.lowpass.map_or(20000.0, |(f, _)| f),
            q: profile.lowpass.map_or(0.707, |(_, q)| q),
            pan: None,
            tremolo: None,
            notify_source_end: false,
            filter_sweep: None,
            string_loss: 0.0,
            drift: None,
            knock: None,
            string: None,
            bowed: None,
            synth: None,
            glide: None,
            initialize_at_admission: false,
            organ: None,
            contacts: None,
            oscillator_clock: None,
        }
    }
    /// The voice-envelope profile of a percussion hit: attack, level and the
    /// logical release (the controller's backstop) from the profile, and one
    /// source identity (the pool voice; it is never rendered as a mode).
    pub fn percussion(profile: &crate::percussion_voice::PercussionProfile) -> Self {
        Self {
            attack: profile.attack,
            level: profile.level,
            release: profile.release,
            mode_mask: 1,
            modes: std::array::from_fn(|_| ModeSpec {
                ratio: 1.0,
                level: 1.0,
                decay: f64::INFINITY,
                ..ModeSpec::default()
            }),
            cutoff: 20000.0,
            q: 0.707,
            pan: None,
            tremolo: None,
            notify_source_end: false,
            filter_sweep: None,
            string_loss: 0.0,
            drift: None,
            knock: None,
            string: None,
            bowed: None,
            synth: None,
            glide: None,
            initialize_at_admission: false,
            organ: None,
            contacts: None,
            oscillator_clock: None,
        }
    }
    /// The voice-envelope and source profile of a tine-family voice: the
    /// five fixed source slots (tone, carrier, modulator and bell on the
    /// family's sine table, then the hammer noise), attack, level and release
    /// from the tine profile. The tine voice does not read the modal lowpass;
    /// it carries the tine lowpass for reference.
    pub fn tine(profile: &crate::rhodes::TineProfile) -> Self {
        Self {
            attack: profile.attack,
            level: f64::from(profile.level),
            release: profile.release,
            // Slot 5 is the tonebar, when the voice has one.
            mode_mask: if profile.tonebar.is_some() { 63 } else { 31 },
            modes: std::array::from_fn(|i| ModeSpec {
                ratio: match (i, profile.tonebar) {
                    (0..=3, _) => profile.ratios[i],
                    (4, _) => 0.0,
                    (5, Some(tonebar)) => tonebar.ratio,
                    _ => 1.0,
                },
                level: 1.0,
                decay: f64::INFINITY,
                waveform: (i < 4 || (i == 5 && profile.tonebar.is_some()))
                    .then_some(Waveform::Sine),
                ..ModeSpec::default()
            }),
            cutoff: profile.lowpass.frequency,
            q: profile.lowpass.q,
            pan: None,
            tremolo: None,
            notify_source_end: false,
            filter_sweep: None,
            string_loss: 0.0,
            drift: None,
            knock: None,
            string: None,
            bowed: None,
            synth: None,
            glide: None,
            initialize_at_admission: false,
            organ: None,
            contacts: None,
            oscillator_clock: None,
        }
    }
    /// The plain parts of this profile. Organ options, if any, are omitted.
    pub fn parts(&self) -> ProfileParts {
        ProfileParts {
            attack: self.attack,
            level: self.level,
            release: self.release,
            mode_mask: self.mode_mask,
            modes: self.modes,
            cutoff: self.cutoff,
            q: self.q,
            pan: self.pan,
            tremolo: self.tremolo,
            notify_source_end: self.notify_source_end,
            filter_sweep: self.filter_sweep,
            string_loss: self.string_loss,
            drift: self.drift,
            knock: self.knock,
            string: self.string,
            bowed: self.bowed,
            synth: self.synth,
            glide: self.glide,
            initialize_at_admission: self.initialize_at_admission,
        }
    }
    /// True when Organ voice data is attached (not representable by parts).
    pub fn has_organ(&self) -> bool {
        self.organ.is_some()
    }
    /// An Organ voice profile: modal parts (tonewheels, percussion tone, an
    /// empty click slot) plus the Organ voice data the voice reads.
    pub fn with_organ(parts: ProfileParts, organ: crate::organ::VoiceProfile) -> Self {
        Self {
            organ: Some(organ),
            ..Self::from_parts(parts)
        }
    }
    /// The Organ voice data, if any.
    pub fn organ_voice(&self) -> Option<crate::organ::VoiceProfile> {
        self.organ
    }
    /// An Organ profile whose drawbars switch on and off at their own key
    /// contacts (`organ::Contacts`) instead of all at once.
    pub fn with_contacts(mut self, contacts: crate::organ::Contacts) -> Self {
        self.contacts = Some(contacts);
        self
    }
    /// The key contacts, if any.
    pub fn contacts(&self) -> Option<crate::organ::Contacts> {
        self.contacts
    }
    pub fn source_detune(&self, index: usize) -> Option<f64> {
        self.modes
            .get(index)
            .filter(|_| self.mode_mask & (1 << index) != 0)
            .map(|mode| mode.detune)
    }
    /// The hand-written profile of a built-in kind, from today's constants.
    /// Parity reference only: the app builds profiles from compiled
    /// instrument definitions (`note-instrument`).
    #[cfg(feature = "reference")]
    pub fn new(kind: Instrument, sample_rate: f64, params: VoiceParams) -> Result<Self, Error> {
        if kind == Instrument::Organ {
            return Self::organ(sample_rate, params, crate::organ::Options::default());
        }
        let glass = GlassProfile::new(sample_rate, params.midi, params.velocity, params.release)?;
        if ![
            params.start_time,
            params.brightness,
            params.volume,
            params.attack,
        ]
        .into_iter()
        .all(f64::is_finite)
            || !(params.volume as f32).is_finite()
        {
            return Err(Error::InvalidParameter);
        }
        let v = params.velocity.clamp(0.01, 1.0);
        let hz = 440.0 * 2.0_f64.powf((params.midi - 69.0) / 12.0);
        let mut result = Self {
            attack: glass.attack,
            level: glass.level,
            release: glass.release,
            mode_mask: glass.mode_mask,
            modes: std::array::from_fn(|i| {
                let (ratio, level, decay) = GLASS_MODES.get(i).copied().unwrap_or((0.0, 0.0, 0.0));
                ModeSpec {
                    ratio,
                    level,
                    decay,
                    ..ModeSpec::default()
                }
            }),
            cutoff: (hz * (12.0 + v * 18.0) * params.brightness)
                .clamp(500.0, 16000.0)
                .min(sample_rate * 0.45),
            q: 0.6,
            pan: Some(((params.midi - 60.0) / 80.0).clamp(-0.35, 0.35)),
            tremolo: None,
            notify_source_end: false,
            filter_sweep: None,
            string_loss: 0.0,
            drift: None,
            knock: None,
            string: None,
            bowed: None,
            synth: None,
            glide: None,
            initialize_at_admission: false,
            organ: None,
            contacts: None,
            oscillator_clock: None,
        };
        if matches!(kind, Instrument::Piano | Instrument::Felt) {
            return Ok(Self::sampled(&crate::piano::SampledProfile::new(
                sample_rate,
                params,
                kind == Instrument::Felt,
            )?));
        }
        if kind == Instrument::Rhodes {
            result.attack = 0.002;
            result.level = 1.0;
            result.release = params.release.min(1.2) * 0.55 + 0.06;
            result.mode_mask = 31;
            result.pan = None;
            result.modes = std::array::from_fn(|i| ModeSpec {
                ratio: match i {
                    2 => 14.02,
                    3 => 3.98,
                    4 => 0.0,
                    _ => 1.0,
                },
                level: 1.0,
                decay: f64::INFINITY,
                waveform: (i < 4).then_some(Waveform::Sine),
                ..ModeSpec::default()
            });
            return Ok(result);
        }
        if kind == Instrument::Waves {
            result.attack = params.attack.max(0.12);
            result.release = params.release.max(0.4);
            result.mode_mask = 15;
            let modes = [
                (Waveform::Sawtooth, 1.0, 0.13, -5.0),
                (Waveform::Sawtooth, 1.0, 0.13, 5.0),
                (Waveform::Triangle, 1.0, 0.36, 0.0),
                (Waveform::Sine, 0.5, 0.15, 0.0),
            ]
            .map(|(waveform, ratio, level, detune)| ModeSpec {
                ratio,
                level,
                detune,
                waveform: Some(waveform),
                decay: f64::INFINITY,
                ..ModeSpec::default()
            });
            result.modes[..4].copy_from_slice(&modes);
            let end = (hz * (4.0 + v * 10.0) * params.brightness).clamp(500.0, 16000.0);
            let initial = end.min(sample_rate * 0.45) as f32;
            let start = (initial as f64 * 0.3).max(240.0) as f32;
            result.cutoff = start as f64;
            result.filter_sweep = Some(Sweep {
                from: start,
                to: end as f32,
                seconds: 0.7,
                q: 0.6,
            });
            result.initialize_at_admission = true;
            return Ok(result);
        }
        if kind == Instrument::Ice {
            let v = params.velocity.clamp(0.0, 1.0);
            let hash = (params.midi * 12.9898 + 7.0 * 78.233).sin() * 43758.5453;
            let age = (hash - hash.floor() - 0.5) * 1.2;
            let strings = [-1.7 + age, 0.2, 1.5 - age];
            result.mode_mask = (1 << 9) - 1;
            result.modes = std::array::from_fn(|i| ModeSpec {
                ratio: if i == 7 {
                    2.006
                } else if i == 8 {
                    0.0
                } else {
                    1.0
                },
                level: 1.0,
                decay: f64::INFINITY,
                detune: if i < 6 { strings[i / 2] } else { 0.0 },
                waveform: if i < 6 {
                    Some(if i % 2 == 0 {
                        Waveform::Triangle
                    } else {
                        Waveform::Sawtooth
                    })
                } else if i < 8 {
                    Some(Waveform::Sine)
                } else {
                    None
                },
                ..ModeSpec::default()
            });
            result.attack = 0.002;
            result.level = 0.4;
            result.release = params.release.min(1.6) * 0.5 + 0.1;
            result.cutoff = ((900.0 + v * v * 2200.0) * params.brightness).clamp(400.0, 7000.0);
            result.filter_sweep = Some(Sweep {
                from: result.cutoff as f32,
                to: (420.0 + v * 360.0).clamp(300.0, 2000.0) as f32,
                seconds: 1.2,
                q: 0.6,
            });
            result.initialize_at_admission = true;
            result.pan = None;
            return Ok(result);
        }
        if kind == Instrument::Glass {
            return Ok(result);
        }
        let reed = kind == Instrument::Wurlitzer;
        let pitch = ((params.midi - 36.0) / 48.0).clamp(0.0, 1.0);
        let modes = if reed {
            [
                (1.0, 0.7, 4.8),
                (2.0, 0.12 + v * v * 0.22, 1.3),
                (3.0, 0.08 + v * v * 0.3, 0.48),
                (4.0, 0.035 + v * v * 0.08, 0.2),
            ]
        } else {
            [
                (1.0, 0.8, 5.8),
                (4.0, 0.12 + v * 0.13, 1.1),
                (9.8, 0.025 + v * v * 0.055, 0.22),
                (0.0, 0.0, 0.0),
            ]
        };
        result.mode_mask = 0;
        for (i, (ratio, level, decay)) in modes.into_iter().enumerate() {
            // The original struck family excludes the exact upper boundary;
            // Glass includes it. Keep those two source-construction rules.
            if ratio > 0.0 && hz * ratio < sample_rate * 0.42 {
                result.mode_mask |= 1 << i;
            }
            result.modes[i] = ModeSpec {
                ratio,
                level,
                attack: 0.003,
                decay: decay * (1.3 - pitch * 0.65),
                ..ModeSpec::default()
            };
        }
        if result.mode_mask == 0 {
            return Err(Error::InvalidParameter);
        }
        result.level = (if reed { 0.42 } else { 0.46 }) * (0.25 + 0.75 * v);
        result.release = if reed {
            0.08 + params.release * 0.22
        } else {
            0.07 + params.release * 0.28
        };
        result.cutoff = ((if reed {
            1800.0 + v * v * 4200.0
        } else {
            6500.0 + v * 5000.0
        }) * params.brightness)
            .clamp(0.0, sample_rate * 0.45);
        result.q = 0.707;
        result.pan = None;
        result.tremolo = Some(if reed {
            (4.7, 0.9, 0.1)
        } else {
            (5.2, 0.8, 0.2)
        });
        result.notify_source_end = true;
        Ok(result)
    }
    /// The hand-written Organ profile for a registration and percussion
    /// decision. Parity reference only.
    #[cfg(feature = "reference")]
    pub fn organ(
        rate: f64,
        params: VoiceParams,
        options: crate::organ::Options,
    ) -> Result<Self, Error> {
        let mut result = Self::new(Instrument::Glass, rate, params)?;
        let hz = 440.0 * 2.0_f64.powf((params.midi - 69.0) / 12.0);
        let bars = options.registration.drawbars();
        let gain = 2.66 / bars.iter().sum::<f64>();
        result.modes = [ModeSpec::default(); MAX_SOURCES];
        for (i, mut ratio) in [0.5, 1.5, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 8.0]
            .into_iter()
            .enumerate()
        {
            while hz * ratio > 5900.0_f64.min(rate * 0.42) {
                ratio /= 2.0;
            }
            result.modes[i] = ModeSpec {
                ratio,
                level: bars[i] * 0.15 * gain,
                decay: f64::INFINITY,
                waveform: Some(Waveform::Sine),
                ..ModeSpec::default()
            };
        }
        if options.percussion {
            let ratio = if hz * 3.0 > rate * 0.42 {
                rate * 0.42 / hz
            } else {
                3.0
            };
            result.modes[9] = ModeSpec {
                ratio,
                level: 0.055,
                decay: 0.18,
                waveform: Some(Waveform::Sine),
                ..ModeSpec::default()
            };
        }
        result.mode_mask = (1 << options.source_count()) - 1;
        result.attack = 0.004;
        result.level = 1.2;
        result.release = 0.035;
        result.cutoff = (5800.0 * params.brightness).clamp(0.0, rate * 0.45);
        result.q = 0.707;
        result.pan = None;
        result.initialize_at_admission = true;
        result.organ = Some(options.voice_profile(rate));
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Command, InstrumentEngine, VoiceId};
    #[test]
    fn waves_requires_preparation_without_admitting_or_retiming_a_voice() {
        let mut engine = InstrumentEngine::<2>::new(48000.0).unwrap();
        let start = Command::StartInstrument {
            id: VoiceId(1),
            instrument: Instrument::Waves,
            params: VoiceParams::default(),
        };
        assert_eq!(engine.command(start), Err(Error::NotPrepared));
        assert!(engine.state(VoiceId(1)).is_none());
        assert_eq!(engine.frame(), 0);
        engine.prepare_waveforms().unwrap();
        let pointer = engine
            .waveforms
            .as_ref()
            .unwrap()
            .saw
            .samples_ptr_for_test();
        engine.command(start).unwrap();
        let mut left = [0.0; 128];
        let mut right = [0.0; 128];
        engine.process(&mut left, &mut right).unwrap();
        engine.prepare_waveforms().unwrap();
        assert_eq!(
            pointer,
            engine
                .waveforms
                .as_ref()
                .unwrap()
                .saw
                .samples_ptr_for_test()
        );
        let mut late = InstrumentEngine::<1>::new(48000.0).unwrap();
        late.process(&mut left, &mut right).unwrap();
        assert_eq!(late.prepare_waveforms(), Err(Error::PreparationAfterStart));
        assert_eq!(late.frame(), 128);
        assert!(late.waveforms.is_none());
    }
    fn engine(kind: Instrument) -> InstrumentEngine<2> {
        let mut engine = InstrumentEngine::new(48000.0).unwrap();
        engine
            .command(Command::StartInstrument {
                id: VoiceId(1),
                instrument: kind,
                params: VoiceParams::default(),
            })
            .unwrap();
        engine
    }
    #[test]
    fn source_completion_waits_for_explicit_host_cleanup() {
        for kind in [Instrument::Wurlitzer, Instrument::Vibraphone] {
            let mut engine = engine(kind);
            let mut left = [0.0; 256];
            let mut right = [0.0; 256];
            for _ in 0..1688 {
                engine.process(&mut left, &mut right).unwrap();
            }
            let state = engine.state(VoiceId(1)).unwrap();
            assert!(state.source_ended);
            assert!(
                !state.ended && !state.released,
                "source completion is not a delivered logical clean"
            );
            engine.command(Command::Clean { id: VoiceId(1) }).unwrap();
            assert!(engine.state(VoiceId(1)).unwrap().ended);
            assert_eq!(engine.active_voices(), 0);
        }
    }
    #[test]
    fn tremolo_keeps_its_clock_when_the_played_pitch_bends() {
        for kind in [Instrument::Wurlitzer, Instrument::Vibraphone] {
            let mut fixed = engine(kind);
            let mut bent = engine(kind);
            bent.command(Command::PitchBend {
                id: VoiceId(1),
                semitones: 2.0,
            })
            .unwrap();
            let mut left = [0.0; 2048];
            let mut right = [0.0; 2048];
            fixed.process(&mut left, &mut right).unwrap();
            bent.process(&mut left, &mut right).unwrap();
            let a = fixed.voices[0].unwrap().1;
            let b = bent.voices[0].unwrap().1;
            assert_eq!(a.tremolo.unwrap().0.phase, b.tremolo.unwrap().0.phase);
            assert_ne!(a.modes[0].phase, b.modes[0].phase);
        }
    }
    #[test]
    fn struck_output_is_mono_upmixed_and_host_chunks_do_not_change_it() {
        for kind in [Instrument::Wurlitzer, Instrument::Vibraphone] {
            let render = |chunk: usize| {
                let mut engine = engine(kind);
                let mut left = vec![0.0; 8192];
                let mut right = left.clone();
                for (a, b) in left.chunks_mut(chunk).zip(right.chunks_mut(chunk)) {
                    engine.process(a, b).unwrap();
                }
                assert_eq!(left, right);
                assert!(left.iter().any(|x| x.abs() > 0.01));
                left
            };
            assert_eq!(render(73), render(256));
        }
    }
    #[test]
    fn invalid_instrument_parameters_do_not_consume_a_voice_slot() {
        let mut engine = InstrumentEngine::<1>::new(48000.0).unwrap();
        let command = Command::StartInstrument {
            id: VoiceId(1),
            instrument: Instrument::Wurlitzer,
            params: VoiceParams {
                midi: f64::NAN,
                ..VoiceParams::default()
            },
        };
        assert_eq!(engine.command(command), Err(Error::InvalidParameter));
        assert_eq!(engine.active_voices(), 0);
        assert!(engine
            .command(Command::StartInstrument {
                id: VoiceId(1),
                instrument: Instrument::Vibraphone,
                params: VoiceParams::default()
            })
            .is_ok());
        assert_eq!(Instrument::from_id("not-an-instrument"), None);
    }
}
