//! The tonewheel renderer family: one `drawbars` source (sustained tonewheels
//! with an octave fold-back or clamp rule), an optional `percussion` tone
//! (optionally only on the first key held on its destination), an optional
//! `noise` key click (seeded, highpass, optionally enabled), one lowpass and
//! a linear envelope; at bus scope the `scanner_chorus` and `rotary_cabinet`
//! blocks. Compiles onto an `InstrumentProfile` with `organ::VoiceProfile`
//! data (rendered by `ModalVoice` with the Organ voice state),
//! `blocks::NoiseBurst` (the bank's click buffer) and
//! `organ_cabinet::Profile` (each destination's cabinet).
use super::blocks::{noise, NoisePlan, NoiseRules};
use super::{
    linear_envelope, number_in, unsupported_choice, CompiledInstrument, Compiler, Failure, Range,
    LEVEL, Q, SECONDS,
};
use crate::error::{DefinitionError, ErrorKind, Result};
use crate::expr::{Env, Scope};
use crate::json::{Node, Obj};
use note_dsp::blocks::NoiseBurst;
use note_dsp::instrument::{ModeSpec, ProfileParts, MAX_SOURCES};
use note_dsp::organ::{Click, Contacts, Percussion, VoiceProfile};
use note_dsp::organ_cabinet::{
    Chorus, ChorusSetting, Profile as CabinetProfile, Rotor, Scanner, Speed,
};
use note_dsp::waveform::Waveform;
use note_dsp::{Error as DspError, VoiceParams};

/// Source type names this family compiles, in their required order.
pub const SOURCE_TYPES: [&str; 3] = ["drawbars", "percussion", "noise"];
/// Bus blocks this family compiles (one composite cabinet in the engine).
pub const BUS_TYPES: [&str; 2] = ["scanner_chorus", "rotary_cabinet"];
/// Frequency rules for tonewheels and the percussion tone. `fold_back`:
/// while hz * ratio is above the limit, halve the ratio (an octave down).
/// `clamp`: above the limit, play at the limit (ratio = limit / hz).
pub const LIMIT_RULES: [&str; 2] = ["fold_back", "clamp"];
/// When a percussion tone sounds: on every note, or only when no other key
/// is held on the note's destination (single-trigger percussion; the host's
/// key ledger decides and passes it at note start).
pub const PERCUSSION_WHEN: [&str; 3] = ["always", "first_key", "shared"];
/// Scanner chorus settings, by `organ_cabinet::Chorus` code. The runtime
/// command `OrganChorus` selects one.
pub const CHORUS_SETTINGS: [&str; 3] = ["off", "warm", "wide"];
/// Rotary speeds, by `organ_cabinet::Speed` code. The runtime command
/// `OrganSpeed` selects one.
pub const ROTARY_SPEEDS: [&str; 3] = ["slow", "fast", "still"];

/// The engine chorus setting a name selects.
pub fn chorus_setting(name: &str) -> Option<Chorus> {
    CHORUS_SETTINGS
        .iter()
        .position(|n| *n == name)
        .and_then(|i| Chorus::from_code(i as u32))
}
/// The engine rotary speed a name selects.
pub fn rotary_speed(name: &str) -> Option<Speed> {
    ROTARY_SPEEDS
        .iter()
        .position(|n| *n == name)
        .and_then(|i| Speed::from_code(i as u32))
}

const RATIO: Range = Range::Fixed(0.000001, 64.0);
const DECAY: Range = Range::Fixed(0.001, 120.0);
const ENABLED: Range = Range::Fixed(0.0, 1.0);
const PHASE: Range = Range::Fixed(0.0, 1.0);

#[derive(Clone, Copy, Debug)]
struct Limit {
    hz: usize,
    fold: bool,
}
impl Limit {
    /// The hand-written loops: `while hz * ratio > limit { ratio /= 2 }`, or
    /// `if hz * ratio > limit { limit / hz } else { ratio }`. The limit is at
    /// least 10 Hz (its range), so the fold terminates.
    fn apply(fold: bool, hz: f64, ratio: f64, limit: f64) -> f64 {
        if fold {
            let mut ratio = ratio;
            while hz * ratio > limit {
                ratio /= 2.0;
            }
            ratio
        } else if hz * ratio > limit {
            limit / hz
        } else {
            ratio
        }
    }
}
#[derive(Clone, Copy, Debug)]
struct Bar {
    ratio: usize,
    level: usize,
    /// The wheel's phase at the key press (cycles, 0..1): a tonewheel turns
    /// all the time, so a key catches it wherever it is.
    phase: usize,
}
/// The key contacts' timing (seconds): closing times spread over 0..spread
/// after the onset, one bounce each `bounce_after`..2x that after closing
/// lasting `bounce`, opening over 0..release after the release, each
/// switching in `ramp`. Every press differs: the times come from the note's
/// per-note uniforms (`note_uniforms`, the source of `rand`), and the
/// whole spread scales by `1 ± vary` per press (a tighter press clicks
/// sharper and louder). With `press`, a key pressed softer than its
/// velocity travels slower (see [`Press`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ContactPlan {
    spread: f64,
    bounce_after: f64,
    bounce: f64,
    release: f64,
    ramp: f64,
    vary: f64,
    press: Option<Press>,
}
/// A slow press: below velocity `below` the key travels slower. The
/// contacts close one after another in drawbar order (the busbars' order,
/// from the 16' up), the last `spread` seconds after its own closing, and
/// each switches over a longer `ramp`; both in proportion to
/// `1 - v / below`, reached at velocity 0 (continuous, and at `below` and
/// above the press is the plan's own, sample for sample). The organ has
/// no velocity; this is what a softer note in the timeline can mean on
/// it: the drawbars coming in from the bottom over the key's travel
/// instead of at once, the click rounded.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Press {
    below: f64,
    spread: f64,
    ramp: f64,
}
impl ContactPlan {
    /// This note's contacts for the first `bars` slots. Each press differs
    /// (the times hash the key, the onset and the slot), and the same
    /// phrase renders the same.
    fn contacts(&self, bars: usize, key: f64, start: f64, velocity: f64, sr: f64) -> Contacts {
        // Three uniforms per press, spread over the slots by golden-ratio
        // steps (each slot and timing its own value).
        let u = super::note_uniforms(key, start, sr);
        let unit = |slot: usize, which: usize| {
            (u[which] + slot as f64 * 0.618_033_988_749_895 + which as f64 * 0.414_213_56).fract()
        };
        let press = 1.0 + self.vary * (2.0 * u[0] - 1.0);
        // The slow press: how far the last bar's closing is put back, and
        // the switching ramp.
        let (travel, ramp) = match self.press {
            Some(p) if velocity < p.below => {
                let s = 1.0 - velocity.max(0.0) / p.below;
                (p.spread * s, self.ramp + (p.ramp - self.ramp) * s)
            }
            _ => (0.0, self.ramp),
        };
        let mut c = Contacts {
            mask: (1 << bars) - 1,
            close: [0.0; MAX_SOURCES],
            bounce: [0.0; MAX_SOURCES],
            gap: self.bounce as f32,
            open: [0.0; MAX_SOURCES],
            ramp: ramp as f32,
        };
        for i in 0..bars {
            let order = if bars > 1 {
                i as f64 / (bars - 1) as f64
            } else {
                0.0
            };
            c.close[i] = (self.spread * press * unit(i, 0) + travel * order) as f32;
            c.bounce[i] = (self.bounce_after * (1.0 + unit(i, 1))) as f32;
            c.open[i] = (self.release * unit(i, 2)) as f32;
        }
        c
    }
}
fn contacts(node: Node) -> Result<ContactPlan> {
    let o = node.object(&[
        "spread",
        "bounce_after",
        "bounce",
        "release",
        "ramp",
        "vary",
        "press",
    ])?;
    let number = |name: &str, lo: f64, hi: f64, default: f64| -> Result<f64> {
        match o.get(name) {
            Some(n) => number_in(n.node(), lo, hi),
            None => Ok(default),
        }
    };
    Ok(ContactPlan {
        spread: number("spread", 0.0, 0.05, 0.003)?,
        bounce_after: number("bounce_after", 0.0, 0.05, 0.0004)?,
        bounce: number("bounce", 0.0, 0.01, 0.0002)?,
        release: number("release", 0.0, 0.05, 0.002)?,
        ramp: number("ramp", 0.00002, 0.01, 0.00008)?,
        vary: number("vary", 0.0, 0.9, 0.0)?,
        press: match o.get("press") {
            Some(n) => {
                let p = n.node().object(&["below", "spread", "ramp"])?;
                Some(Press {
                    below: number_in(p.req("below")?.node(), 0.01, 1.0)?,
                    spread: number_in(p.req("spread")?.node(), 0.0, 0.05)?,
                    ramp: number_in(p.req("ramp")?.node(), 0.00002, 0.01)?,
                })
            }
            None => None,
        },
    })
}

/// When a key sounds the percussion source.
#[derive(Clone, Copy, Debug, PartialEq)]
enum When {
    /// Every key.
    Always,
    /// Only a key pressed with no other held (its own envelope).
    FirstKey,
    /// The tonewheel organ's one envelope on one busbar: struck by a key
    /// pressed with none held, sounded by every key held with it, so a
    /// chord's notes all sound it and a key added later sounds it at its
    /// decayed level (none once it has died).
    Shared,
}

#[derive(Clone, Copy, Debug)]
struct PercussionPlan {
    when: When,
    enabled: usize,
    ratio: usize,
    level: usize,
    decay: usize,
    stop: usize,
    waveform: Option<Waveform>,
    limit: Option<Limit>,
}
/// A compiled tonewheel voice and its bus cabinet.
#[derive(Clone, Debug)]
pub(crate) struct Plan {
    bars: Vec<Bar>,
    waveform: Option<Waveform>,
    limit: Option<Limit>,
    contacts: Option<ContactPlan>,
    /// Play from the engine's tonewheel generator with this much leakage
    /// (`None`: each key's own oscillators).
    leakage: Option<f32>,
    percussion: Option<PercussionPlan>,
    click: Option<NoisePlan>,
    cutoff: usize,
    q: usize,
    level: usize,
    /// Boxed: the cabinet is bus data, read once when preparing.
    cabinet: Option<Box<CabinetProfile>>,
    /// `voice.parameter_start: "admission"`.
    initialize_at_admission: bool,
}

/// `sine` is the direct oscillator; the others read the prepared tables.
fn waveform(obj: &Obj) -> Result<Option<Waveform>> {
    Ok(match obj.get("waveform") {
        Some(n) => match n.node().choice(&super::SourceWaveform::NAMES)? {
            "sine" => None,
            "sine_table" => Some(Waveform::Sine),
            "sawtooth" => Some(Waveform::Sawtooth),
            "triangle" => Some(Waveform::Triangle),
            _ => Some(Waveform::Square),
        },
        None => Some(Waveform::Sine),
    })
}
fn limit(c: &mut Compiler, obj: &Obj) -> Result<Option<Limit>> {
    let Some(node) = obj.get("limit") else {
        return Ok(None);
    };
    let l = node.node().object(&["hz", "rule"])?;
    Ok(Some(Limit {
        hz: c.param(l.req("hz")?.node(), Scope::NOTE, Range::Cutoff)?,
        fold: l.req("rule")?.node().choice(&LIMIT_RULES)? == "fold_back",
    }))
}
fn enabled(c: &mut Compiler, obj: &Obj) -> Result<usize> {
    c.opt_param(obj, "enabled", Scope::NOTE, ENABLED, 1.0)
}
/// A source the tonewheel layout does not take at this position.
fn out_of_order(item: Node, order: &str) -> Result<DefinitionError> {
    let kind = item.map()?.req("type")?;
    let name = kind.node().str()?;
    Ok(kind
        .node()
        .error(ErrorKind::Unsupported, format!("'{name}' here: {order}")))
}

/// Compile a voice whose first source is a drawbars block.
pub(crate) fn plan(c: &mut Compiler, obj: &Obj) -> Result<Plan> {
    let note = Scope::NOTE;
    let order = "a tonewheel voice has one drawbars source, then an optional percussion, \
                 then an optional noise click";
    let sources_node = obj.req("sources")?;
    let items = sources_node.node().array()?;
    if items[0].node().map()?.req("type")?.node().str()? != "drawbars" {
        return Err(out_of_order(items[0].node(), order)?);
    }
    let src = items[0]
        .node()
        .object(&["type", "waveform", "limit", "bars", "contacts", "leakage"])?;
    // The generator: every key reads the same turning wheels, each carrying
    // `leakage` of its terminal-strip neighbours and compartment partner.
    let leakage = match src.get("leakage") {
        Some(n) => Some(number_in(n.node(), 0.0, 0.1)? as f32),
        None => None,
    };
    let wheels = waveform(&src)?;
    let fold = limit(c, &src)?;
    let key_contacts = match src.get("contacts") {
        Some(n) => Some(contacts(n.node())?),
        None => None,
    };
    let bars_node = src.req("bars")?;
    let bar_items = bars_node.node().array()?;
    // Leave the voice's last two slots for the percussion tone and the click.
    let most = MAX_SOURCES - 2;
    if bar_items.is_empty() || bar_items.len() > most {
        return Err(bars_node.node().error(
            ErrorKind::Range,
            format!("1 to {most} drawbars are required"),
        ));
    }
    let mut bars = Vec::new();
    for item in &bar_items {
        let b = item.node().object(&["ratio", "level", "phase"])?;
        bars.push(Bar {
            ratio: c.param(b.req("ratio")?.node(), note, RATIO)?,
            level: c.param(b.req("level")?.node(), note, LEVEL)?,
            phase: c.opt_param(&b, "phase", note, PHASE, 0.0)?,
        });
    }

    let mut percussion = None;
    let mut click = None;
    for item in &items[1..] {
        let kind_node = item.node().map()?.req("type")?;
        let kind = kind_node.node().str()?;
        if kind == "percussion" && percussion.is_none() && click.is_none() {
            let p = item.node().object(&[
                "type", "when", "enabled", "waveform", "ratio", "limit", "level", "decay", "stop",
            ])?;
            percussion = Some(PercussionPlan {
                when: match p.get("when") {
                    Some(n) => match n.node().choice(&PERCUSSION_WHEN)? {
                        "first_key" => When::FirstKey,
                        "shared" => When::Shared,
                        _ => When::Always,
                    },
                    None => When::Always,
                },
                enabled: enabled(c, &p)?,
                waveform: waveform(&p)?,
                ratio: c.param(p.req("ratio")?.node(), note, RATIO)?,
                limit: limit(c, &p)?,
                level: c.param(p.req("level")?.node(), note, LEVEL)?,
                decay: c.param(p.req("decay")?.node(), note, DECAY)?,
                stop: c.param(p.req("stop")?.node(), note, SECONDS)?,
            });
        } else if kind == "noise" && click.is_none() {
            // The key click: a seeded burst (the Organ bank is prepared
            // without host noise) through a highpass.
            click = Some(noise(
                c,
                item.node(),
                &NoiseRules {
                    filters: &["highpass"],
                    random: "seed",
                    enabled: true,
                    frequency: Range::Nyquist,
                },
            )?);
        } else {
            return Err(out_of_order(item.node(), order)?);
        }
    }

    // One lowpass (0 Hz..sr/2, as the hand-written clamp allows 0 Hz).
    let chain_node = obj.req("chain")?;
    let chain = chain_node.node().array()?;
    let mut lowpass = None;
    for block in &chain {
        let kind = block.node().map()?.req("type")?;
        kind.node()
            .choice(&["lowpass"])
            .map_err(|e| unsupported_choice(e, "a tonewheel voice compiles one lowpass"))?;
        if lowpass.is_some() {
            return Err(block
                .node()
                .error(ErrorKind::Unsupported, "the voice has one lowpass"));
        }
        let lp = block.node().object(&["type", "cutoff", "q", "sweep"])?;
        if let Some(sweep) = lp.get("sweep") {
            return Err(sweep
                .node()
                .error(ErrorKind::Unsupported, "a tonewheel lowpass does not sweep"));
        }
        lowpass = Some((
            c.param(lp.req("cutoff")?.node(), note, Range::Nyquist)?,
            c.opt_param(&lp, "q", note, Q, 0.707)?,
        ));
    }
    let (cutoff, q) = lowpass.ok_or_else(|| {
        chain_node.node().error(
            ErrorKind::Unsupported,
            "a tonewheel voice requires one lowpass in the chain",
        )
    })?;
    let level = linear_envelope(c, obj)?;
    if let Some(n) = obj.get("ends") {
        n.node().choice(&["release"]).map_err(|e| {
            unsupported_choice(
                e,
                "a tonewheel voice ends by release; the host delivers its cleanup",
            )
        })?;
    }
    Ok(Plan {
        bars,
        waveform: wheels,
        limit: fold,
        contacts: key_contacts,
        leakage,
        percussion,
        click,
        cutoff,
        q,
        level,
        cabinet: None,
        initialize_at_admission: super::parameter_start(obj, true)?,
    })
}

fn settings<const N: usize>(
    node: Node,
    names: &[&str; N],
    parse: impl Fn(Node) -> Result<ChorusSetting>,
) -> Result<[ChorusSetting; N]> {
    let obj = node.object(names)?;
    let mut out = [ChorusSetting {
        mix: 0.0,
        depth: 0.0,
    }; N];
    for (slot, name) in out.iter_mut().zip(names) {
        *slot = parse(obj.req(name)?.node())?;
    }
    Ok(out)
}

/// The bus-scope `scanner_chorus` and `rotary_cabinet` blocks, which the
/// engine runs as one composite cabinet per destination.
pub(crate) fn cabinet(scanner: Node, rotary: Node) -> Result<CabinetProfile> {
    let setting = |node: Node| -> Result<ChorusSetting> {
        let o = node.object(&["mix", "depth"])?;
        Ok(ChorusSetting {
            mix: number_in(o.req("mix")?.node(), 0.0, 1.0)?,
            depth: number_in(o.req("depth")?.node(), 0.0, 0.05)?,
        })
    };
    let s = scanner.object(&[
        "type",
        "input_gain",
        "rate",
        "delay",
        "max_delay",
        "initial",
        "ramp",
        "settings",
        "default",
    ])?;
    let chorus = settings(s.req("settings")?.node(), &CHORUS_SETTINGS, setting)?;
    let default_chorus = chorus_setting_named(s.req("default")?.node())?;
    let scanner_profile = Scanner {
        rate: number_in(s.req("rate")?.node(), 0.0, 40.0)? as f32,
        delay: number_in(s.req("delay")?.node(), 0.0, 0.05)? as f32,
        max_delay: number_in(s.req("max_delay")?.node(), 0.001, 1.0)?,
        initial: setting(s.req("initial")?.node())?,
        ramp: number_in(s.req("ramp")?.node(), 0.001, 10.0)?,
    };
    let input_gain = number_in(s.req("input_gain")?.node(), 0.0, 4.0)? as f32;

    let r = rotary.object(&["type", "crossover", "drum", "horn", "speeds", "default"])?;
    let x = r.req("crossover")?;
    let x = x.node().object(&["frequency", "q"])?;
    let rotor = |node: Node| -> Result<Rotor> {
        let o = node.object(&[
            "initial_rate",
            "ramp",
            "delay",
            "max_delay",
            "doppler",
            "amplitude",
            "tremolo",
            "width",
        ])?;
        Ok(Rotor {
            initial_rate: number_in(o.req("initial_rate")?.node(), 0.0, 40.0)?,
            ramp: number_in(o.req("ramp")?.node(), 0.001, 10.0)?,
            delay: number_in(o.req("delay")?.node(), 0.0, 0.05)? as f32,
            max_delay: number_in(o.req("max_delay")?.node(), 0.001, 1.0)?,
            doppler: number_in(o.req("doppler")?.node(), 0.0, 0.05)? as f32,
            amplitude: number_in(o.req("amplitude")?.node(), 0.0, 4.0)? as f32,
            tremolo: number_in(o.req("tremolo")?.node(), 0.0, 4.0)? as f32,
            width: number_in(o.req("width")?.node(), 0.0, 1.0)? as f32,
        })
    };
    let speeds_node = r.req("speeds")?;
    let speeds_obj = speeds_node.node().object(&ROTARY_SPEEDS)?;
    let mut speeds = [[0.0; 2]; 3];
    for (slot, name) in speeds.iter_mut().zip(ROTARY_SPEEDS) {
        let o = speeds_obj.req(name)?;
        let o = o.node().object(&["drum", "horn"])?;
        *slot = [
            number_in(o.req("drum")?.node(), 0.0, 40.0)?,
            number_in(o.req("horn")?.node(), 0.0, 40.0)?,
        ];
    }
    let default_speed = {
        let n = r.req("default")?;
        rotary_speed(n.node().choice(&ROTARY_SPEEDS)?).unwrap()
    };
    let profile = CabinetProfile {
        input_gain,
        scanner: scanner_profile,
        chorus,
        crossover: number_in(x.req("frequency")?.node(), 20.0, 20000.0)?,
        crossover_q: number_in(x.req("q")?.node(), 0.0001, 40.0)?,
        rotors: [rotor(r.req("drum")?.node())?, rotor(r.req("horn")?.node())?],
        speeds,
        default_speed,
        default_chorus,
    };
    if !profile.valid() {
        return Err(rotary.error(
            ErrorKind::Range,
            "every swept delay (delay plus its depth or doppler) must fit its max_delay",
        ));
    }
    Ok(profile)
}
fn chorus_setting_named(node: Node) -> Result<Chorus> {
    Ok(chorus_setting(node.choice(&CHORUS_SETTINGS)?).unwrap())
}

impl Plan {
    pub(crate) fn set_cabinet(&mut self, cabinet: Option<CabinetProfile>) {
        self.cabinet = cabinet.map(Box::new);
    }
    pub(crate) fn cabinet(&self) -> Option<CabinetProfile> {
        self.cabinet.as_deref().copied()
    }
    pub(crate) fn noise_burst(&self) -> Option<NoiseBurst> {
        self.click.map(|c| c.burst)
    }
    /// This note's key contacts, when the drawbars declare them.
    pub(crate) fn contacts(&self, p: &VoiceParams, sr: f64) -> Option<Contacts> {
        self.contacts
            .map(|c| c.contacts(self.bars.len(), p.midi, p.start_time, p.velocity, sr))
    }
    pub(crate) fn needs_waveforms(&self) -> bool {
        self.waveform.is_some() || self.percussion.is_some_and(|p| p.waveform.is_some())
    }
    /// Estimated per-voice cost (the cabinet runs once per destination and
    /// is not part of the voice budget).
    pub(crate) fn cost(&self) -> (u32, String) {
        // Drawbars are sustained oscillators; the percussion tone decays;
        // the click is a noise read and its highpass.
        use super::blocks::cost::{BIQUAD, NOISE, TABLE_OSCILLATOR};
        // Up to nine contact switches (three clamped ramps each) per sample,
        // in hundredths of a unit like the others.
        const CONTACTS: u32 = 250;
        use super::modal::cost::{LOWPASS, MODE_DECAY, SINE_OSCILLATOR, TABLE_VOICE};
        let oscillator = |w: Option<Waveform>| {
            if w.is_some() {
                TABLE_OSCILLATOR
            } else {
                SINE_OSCILLATOR
            }
        };
        let mut cost =
            super::cost::ENVELOPE + LOWPASS + self.bars.len() as u32 * oscillator(self.waveform);
        if self.needs_waveforms() {
            cost += TABLE_VOICE;
        }
        if let Some(p) = &self.percussion {
            cost += oscillator(p.waveform) + MODE_DECAY;
        }
        if self.click.is_some() {
            cost += NOISE + BIQUAD;
        }
        if self.contacts.is_some() {
            cost += CONTACTS;
        }
        (
            cost,
            format!(
                "sine oscillator {}, table oscillator {}, table voice {}, mode decay {}, noise {}, biquad {}, lowpass {}, envelope {}",
                super::cost::shown(SINE_OSCILLATOR),
                super::cost::shown(TABLE_OSCILLATOR),
                super::cost::shown(TABLE_VOICE),
                super::cost::shown(MODE_DECAY),
                super::cost::shown(NOISE),
                super::cost::shown(BIQUAD),
                super::cost::shown(LOWPASS),
                super::cost::shown(super::cost::ENVELOPE),
            ),
        )
    }

    /// This note's parts and Organ voice data. `key` is the host's
    /// decision: the destination ledger's first-key answer (no other key
    /// held there) and the percussion envelope the key joins. The input checks
    /// follow `InstrumentProfile::organ`, so invalid notes fail with the same
    /// error.
    pub(crate) fn evaluate(
        &self,
        inst: &CompiledInstrument,
        sr: f64,
        p: &VoiceParams,
        controls: &super::ControlValues,
        key: super::KeyContext,
        strict: bool,
    ) -> std::result::Result<(ProfileParts, VoiceProfile), Failure> {
        if !sr.is_finite() || sr <= 0.0 {
            return Err(Failure::Dsp(DspError::InvalidSampleRate));
        }
        if ![p.midi, p.velocity, p.release]
            .into_iter()
            .all(f64::is_finite)
        {
            return Err(Failure::Dsp(DspError::InvalidParameter));
        }
        let hz = super::frequency(p.midi);
        if !hz.is_finite()
            || ![p.start_time, p.brightness, p.volume, p.attack]
                .into_iter()
                .all(f64::is_finite)
            || !(p.volume as f32).is_finite()
        {
            return Err(Failure::Dsp(DspError::InvalidParameter));
        }
        let env: Env = inst.note_env(sr, p, hz, controls);
        let get = |index: usize| inst.eval(index, &env, sr, strict);
        let limited = |ratio: f64, limit: Option<Limit>| -> std::result::Result<f64, Failure> {
            Ok(match limit {
                Some(l) => Limit::apply(l.fold, hz, ratio, get(l.hz)?),
                None => ratio,
            })
        };
        let mut modes = [ModeSpec::default(); MAX_SOURCES];
        for (i, bar) in self.bars.iter().enumerate() {
            modes[i] = ModeSpec {
                ratio: limited(get(bar.ratio)?, self.limit)?,
                level: get(bar.level)?,
                decay: f64::INFINITY,
                phase: get(bar.phase)?,
                waveform: self.waveform,
                ..ModeSpec::default()
            };
        }
        let mut count = self.bars.len();
        let mut voice = VoiceProfile {
            wheels: self.leakage,
            ..VoiceProfile::default()
        };
        if let Some(plan) = &self.percussion {
            // How long the envelope this key sounds has been decaying.
            let age = match plan.when {
                When::Always => Some(0.0),
                When::FirstKey => key.first_key.then_some(0.0),
                // A first key strikes the envelope; a key held with others
                // joins theirs. A host that knows neither (no trigger, not
                // a first key: the shared controller's view of a note) sees
                // no percussion source, as with `first_key`.
                When::Shared => {
                    let trigger = match (key.first_key, key.trigger) {
                        (_, Some(t)) => Some(t),
                        (true, None) => Some(p.start_time),
                        (false, None) => None,
                    };
                    voice.trigger = trigger;
                    trigger.map(|t| (p.start_time - t).max(0.0))
                }
            };
            let (decay, stop) = (get(plan.decay)?, get(plan.stop)?);
            if let Some(age) = age.filter(|a| plan.when != When::Shared || *a < decay.min(stop)) {
                if get(plan.enabled)? > 0.0 {
                    let level = get(plan.level)?;
                    // The mode falls exponentially from `level` to the floor
                    // over `decay`: joining at `age`, it starts where the
                    // envelope is and ends when it does.
                    let floor = f64::from(note_dsp::MODE_FLOOR);
                    let level = if level > floor {
                        level * (floor / level).powf(age / decay)
                    } else {
                        level
                    };
                    modes[count] = ModeSpec {
                        ratio: limited(get(plan.ratio)?, plan.limit)?,
                        level,
                        decay: decay - age,
                        waveform: plan.waveform,
                        ..ModeSpec::default()
                    };
                    voice.percussion = Some(Percussion {
                        index: count,
                        stop: stop - age,
                    });
                    count += 1;
                }
            }
        }
        if let Some(plan) = &self.click {
            let enabled = plan.enabled.expect("a tonewheel click reads enabled");
            if get(enabled)? > 0.0 {
                voice.click = Some(Click {
                    index: count,
                    burst: plan.burst,
                    highpass: get(plan.filter.frequency)?,
                    q: get(plan.filter.q)?,
                    gain: get(plan.level)? as f32,
                });
                count += 1;
            }
        }
        Ok((
            ProfileParts {
                attack: get(inst.attack)?,
                level: get(self.level)?,
                release: get(inst.release)?,
                mode_mask: (1 << count) - 1,
                modes,
                cutoff: get(self.cutoff)?,
                q: get(self.q)?,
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
                initialize_at_admission: self.initialize_at_admission,
            },
            voice,
        ))
    }
}

/// A cabinet block outside the tonewheel family.
pub(crate) fn refuse_cabinet(path: String) -> DefinitionError {
    DefinitionError::new(
        ErrorKind::Unsupported,
        path,
        "the scanner chorus and rotary cabinet run on Organ destinations; only a tonewheel voice \
         (drawbars) compiles them",
    )
}
