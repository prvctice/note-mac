//! The sampled renderer family: one sample set mapped onto key zones and
//! velocity layers, a stereo lowpass and low shelf, a linear envelope and
//! the `samples` end rule. Compiles onto `note_dsp::piano::SampledProfile`
//! and renders through the sampled voice Grand piano and Felt use. The
//! recordings themselves stay with the hosts: a definition either names an
//! asset-service set by id and describes its zones (`set`, `roots`,
//! `layers`), or lists file zones (`zones`: a WAV file in the instrument's
//! folder per zone, with its root key, tuning, key and velocity ranges), as
//! a captured instrument does. File zones play as `Key::zone(i)`.
use super::{
    linear_envelope, number_in, unsupported_choice, CompiledInstrument, Compiler, Failure, Range, Q,
};
use crate::error::{DefinitionError, ErrorKind, Result};
use crate::expr::{slot, Env, Scope};
use crate::json::{Node, Obj};
use note_dsp::piano::{
    Burst, Key, Layer, Mechanics, Plan as SamplePlan, SampledProfile, MAX_ZONES, ZONE_ROOT,
};
use note_dsp::{Error as DspError, VoiceParams};

/// Sampled cost units (estimates, like the modal units).
/// Sampled cost units, in hundredths (see `compile::cost`).
pub mod cost {
    /// One sounding velocity layer: an interpolated stereo read with a
    /// playback-rate target.
    pub const SAMPLE_LAYER: u32 = 119;
    /// A biquad on both channels (the sampled lowpass and low shelf).
    pub const STEREO_FILTER: u32 = 1;
    /// The piano action (`mechanics`): two noise bursts (a one-pole and a
    /// mono bandpass each, a noise draw), the damper gain and the
    /// placement's few multiplies: about two stereo filters.
    pub const ACTION: u32 = 2;
}

/// Source type names this family compiles.
pub const SOURCE_TYPES: [&str; 1] = ["samples"];
/// Chain block names this family compiles, in their required order.
pub const CHAIN_TYPES: [&str; 2] = ["lowpass", "low_shelf"];
/// `samples`: the voice ends when its recordings end (after the release
/// stops them, or when a held note outlives them); the host then cleans it.
pub const END_RULES: [&str; 1] = ["samples"];
/// Sample sets the asset services provide. `salamander-grand` is the
/// legacy bank layout for optional external recordings: roots every minor
/// third from MIDI 21 to 108, velocity layers 3, 7, 11 and 15 of 16.
pub const SAMPLE_SETS: [&str; 1] = ["salamander-grand"];
/// What [`super::CompiledInstrument::sample_set`] reports for a definition
/// that plays its own files (`zones`).
pub const FILE_SET: &str = "files";
/// Most file zones one definition lists (`Key::zone` holds 256).
pub const MAX_FILE_ZONES: usize = MAX_ZONES;
/// `neighbors`: blend the two layers around the velocity linearly (both
/// must be resident, even when one has zero weight). `equal_power`: the
/// same two layers at cos/sin gains, so two different recordings (which add
/// as uncorrelated signals) keep their loudness through the blend instead
/// of dipping 3 dB at its middle. `none`: play the nearest layer.
pub const CROSSFADES: [&str; 3] = ["neighbors", "equal_power", "none"];

/// The gains of the lower and upper layer at `blend` (0..1).
fn blend_gains(blend: f64, equal_power: bool) -> (f64, f64) {
    if equal_power {
        let a = blend * std::f64::consts::FRAC_PI_2;
        (a.cos(), a.sin())
    } else {
        (1.0 - blend, blend)
    }
}

/// A uniform value in [0, 1) for this strike and `salt` (one per use):
/// SplitMix64 seeded as the per-note uniforms are (`rand`, see
/// [`super::note_uniforms`]: the onset frame at `sr` and the key's bits),
/// plus the salt. The same note always varies the same way (renders
/// repeat); another onset or key draws another value.
fn strike_hash(p: &VoiceParams, sr: f64, salt: u64) -> f64 {
    let frame = (p.start_time * sr).floor();
    let frame = if frame.is_finite() {
        frame as i64 as u64
    } else {
        0
    };
    let mut z = frame
        ^ p.midi.to_bits().wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ salt.wrapping_mul(0xD1B5_4A32_D192_ED03);
    z = z.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^= z >> 31;
    (z >> 11) as f64 / (1u64 << 53) as f64
}

/// Parameter indices of a noise burst (`level`, `hz`, `q`, `decay`).
#[derive(Clone, Copy, Debug)]
struct BurstPlan {
    level: usize,
    hz: usize,
    q: usize,
    decay: usize,
}
/// The action, damper and placement (`mechanics`), and the per-strike
/// variation (`variation`), as parameter indices.
#[derive(Clone, Copy, Debug)]
struct ActionPlan {
    hammer: Option<BurstPlan>,
    damper: Option<usize>,
    damper_noise: Option<BurstPlan>,
    width: Option<usize>,
    pan: Option<usize>,
    align: f64,
}
#[derive(Clone, Copy, Debug)]
struct VariationPlan {
    cents: usize,
    gain_db: usize,
    offset: usize,
    tone: usize,
    /// Alternate to the neighbouring root within this many semitones on
    /// about half the strikes (0: never).
    alternate: f64,
}
const BURST_LEVEL: Range = Range::Fixed(0.0, 4.0);
const BURST_HZ: Range = Range::Fixed(20.0, 20000.0);
const BURST_Q: Range = Range::Fixed(0.1, 20.0);
const BURST_DECAY: Range = Range::Fixed(0.0005, 1.0);
const DAMPER: Range = Range::Fixed(0.0, 60.0);
const WIDTH: Range = Range::Fixed(0.0, 2.0);
const PAN: Range = Range::Fixed(-1.0, 1.0);
const CENTS: Range = Range::Fixed(0.0, 50.0);
const JITTER_DB: Range = Range::Fixed(0.0, 6.0);
const JITTER_OFFSET: Range = Range::Fixed(0.0, 0.05);
const JITTER_TONE: Range = Range::Fixed(0.0, 0.5);

fn burst(c: &mut Compiler, node: Node) -> Result<BurstPlan> {
    let note = Scope::NOTE;
    let b = node.object(&["level", "hz", "q", "decay"])?;
    Ok(BurstPlan {
        level: c.param(b.req("level")?.node(), note, BURST_LEVEL)?,
        hz: c.param(b.req("hz")?.node(), note, BURST_HZ)?,
        q: c.opt_param(&b, "q", note, BURST_Q, 0.8)?,
        decay: c.param(b.req("decay")?.node(), note, BURST_DECAY)?,
    })
}
fn action(c: &mut Compiler, node: Node) -> Result<ActionPlan> {
    let note = Scope::NOTE;
    let m = node.object(&["hammer", "damper", "damper_noise", "width", "pan", "align"])?;
    Ok(ActionPlan {
        hammer: m.get("hammer").map(|n| burst(c, n.node())).transpose()?,
        damper: m
            .get("damper")
            .map(|n| c.param(n.node(), note, DAMPER))
            .transpose()?,
        damper_noise: m
            .get("damper_noise")
            .map(|n| burst(c, n.node()))
            .transpose()?,
        width: m
            .get("width")
            .map(|n| c.param(n.node(), note, WIDTH))
            .transpose()?,
        pan: m
            .get("pan")
            .map(|n| c.param(n.node(), note, PAN))
            .transpose()?,
        align: match m.get("align") {
            Some(n) => number_in(n.node(), 0.0, 0.05)?,
            None => 0.0,
        },
    })
}
fn variation(c: &mut Compiler, node: Node) -> Result<VariationPlan> {
    let note = Scope::NOTE;
    let v = node.object(&["cents", "gain_db", "offset", "tone", "alternate"])?;
    Ok(VariationPlan {
        cents: c.opt_param(&v, "cents", note, CENTS, 0.0)?,
        gain_db: c.opt_param(&v, "gain_db", note, JITTER_DB, 0.0)?,
        offset: c.opt_param(&v, "offset", note, JITTER_OFFSET, 0.0)?,
        tone: c.opt_param(&v, "tone", note, JITTER_TONE, 0.0)?,
        alternate: match v.get("alternate") {
            Some(n) => number_in(n.node(), 0.0, 3.0)?,
            None => 0.0,
        },
    })
}

/// Most velocity layers a zone map may name.
const MAX_LAYERS: usize = 16;
/// [0 Hz, sr / 2]: the sampled filters accept 0 Hz, as Web Audio does.
const NYQUIST: Range = Range::Nyquist;
const SHELF_GAIN: Range = Range::Fixed(-40.0, 40.0);
const OFFSET: Range = Range::Fixed(0.0, 1.0);

/// Key zones and velocity layers, all as the hand-written arithmetic reads
/// them: a key plays root `lowest + floor((key - lowest) / step + 0.5) *
/// step`, clamped to `lowest..=highest` (the nearest root, ties up); the
/// layer position is `clamp((v * out_of - velocities[0]) / spacing, 0, n-1)`.
#[derive(Clone, Debug)]
struct Zones {
    lowest: f64,
    highest: f64,
    step: f64,
    velocities: Vec<u8>,
    out_of: f64,
    spacing: f64,
    crossfade: bool,
    equal_power: bool,
}

/// One file zone: a recording in the instrument's folder and where it
/// plays.
#[derive(Clone, Debug, PartialEq)]
pub struct SampleZone {
    /// Relative path in the instrument's folder (`samples/45-1.wav`).
    pub file: String,
    /// The key the recording sounds at, and its tuning from that key.
    pub root_key: u8,
    pub cents: f64,
    /// Keys it plays (inclusive).
    pub keys: (u8, u8),
    /// Velocities it plays, on 1..127 (inclusive).
    pub velocities: (u8, u8),
    /// Level trim (dB) applied to the recording.
    pub gain_db: f64,
    /// Recorded sustain loop (start, end, crossfade; seconds into the
    /// file), when one was found. The voice plays recordings once; the
    /// points are kept for hosts and later voices.
    pub loop_points: Option<(f64, f64, f64)>,
}

/// Where the recordings come from.
#[derive(Clone, Debug)]
enum Set {
    /// An asset-service set on a regular grid of roots and layers.
    Bank(&'static str, Zones),
    /// File zones, with neighbouring-layer crossfades (or none), equal
    /// power or linear.
    Files(Vec<SampleZone>, bool, bool),
}

/// A compiled sampled voice: zones plus parameter indices.
#[derive(Clone, Debug)]
pub(crate) struct Plan {
    set: Set,
    offset: usize,
    cutoff: usize,
    q: usize,
    shelf_frequency: usize,
    shelf_q: usize,
    shelf_gain: usize,
    level: usize,
    has_lowpass: bool,
    has_shelf: bool,
    action: Option<ActionPlan>,
    variation: Option<VariationPlan>,
}

fn integer(node: Node, lo: u64, hi: u64) -> Result<u8> {
    Ok(node.integer(lo, hi)? as u8)
}

/// Compile a voice whose source is one sample set.
pub(crate) fn plan(c: &mut Compiler, obj: &Obj) -> Result<Plan> {
    let note = Scope::NOTE;
    let sources = obj.req("sources")?;
    let items = sources.node().array()?;
    if let Some(extra) = items.get(1) {
        return Err(extra.node().error(
            ErrorKind::Unsupported,
            "a sampled voice plays one sample set (one samples source)",
        ));
    }
    let src = items[0].node().object(&[
        "type",
        "set",
        "roots",
        "layers",
        "offset",
        "zones",
        "crossfade",
        "mechanics",
        "variation",
    ])?;
    let set = match src.get("zones") {
        Some(zones) => {
            for key in ["set", "roots", "layers"] {
                if let Some(n) = src.get(key) {
                    return Err(n.node().error(
                        ErrorKind::Unsupported,
                        "a samples source lists file zones or names a set, not both",
                    ));
                }
            }
            let law = match src.get("crossfade") {
                Some(n) => n.node().choice(&CROSSFADES)?.to_owned(),
                None => "neighbors".to_owned(),
            };
            Set::Files(
                file_zones(zones.node())?,
                law != "none",
                law == "equal_power",
            )
        }
        None => {
            if let Some(n) = src.get("crossfade") {
                return Err(n.node().error(
                    ErrorKind::Unsupported,
                    "a set's crossfade is layers.crossfade; source crossfade is for file zones",
                ));
            }
            bank(&src)?
        }
    };
    let offset = c.opt_param(&src, "offset", note, OFFSET, 0.0)?;
    let action = src
        .get("mechanics")
        .map(|n| action(c, n.node()))
        .transpose()?;
    let variation = src
        .get("variation")
        .map(|n| variation(c, n.node()))
        .transpose()?;

    // Chain: an optional lowpass, then an optional low shelf. Omitted, each
    // is an exact pass-through (cutoff at sr/2, shelf at 0 Hz).
    let chain_node = obj.req("chain")?;
    let mut lowpass = None;
    let mut shelf = None;
    for block in &chain_node.node().array()? {
        let kind_obj = block.node().map()?;
        let kind = kind_obj.req("type")?;
        let kind = kind
            .node()
            .choice(&CHAIN_TYPES)
            .map_err(|e| unsupported_choice(e, "a sampled voice compiles lowpass and low_shelf"))?;
        match kind {
            "lowpass" => {
                if lowpass.is_some() || shelf.is_some() {
                    return Err(block.node().error(
                        ErrorKind::Unsupported,
                        "the voice has one lowpass, before any low_shelf",
                    ));
                }
                let lp = block.node().object(&["type", "cutoff", "q", "sweep"])?;
                if let Some(sweep) = lp.get("sweep") {
                    return Err(sweep
                        .node()
                        .error(ErrorKind::Unsupported, "a sampled lowpass does not sweep"));
                }
                lowpass = Some((
                    c.param(lp.req("cutoff")?.node(), note, NYQUIST)?,
                    c.opt_param(&lp, "q", note, Q, 0.707)?,
                ));
            }
            _ => {
                if shelf.is_some() {
                    return Err(block
                        .node()
                        .error(ErrorKind::Unsupported, "the voice has one low_shelf"));
                }
                let s = block
                    .node()
                    .object(&["type", "frequency", "q", "gain_db"])?;
                shelf = Some((
                    c.param(s.req("frequency")?.node(), note, NYQUIST)?,
                    c.opt_param(&s, "q", note, Q, 0.707)?,
                    c.param(s.req("gain_db")?.node(), note, SHELF_GAIN)?,
                ));
            }
        }
    }
    let path = format!("{}.chain", obj.path);
    let (has_lowpass, (cutoff, q)) = match lowpass {
        Some(lp) => (true, lp),
        None => (
            false,
            (
                c.default_expr(&path, "0.5 * sr", NYQUIST),
                c.constant(&path, 0.707, Q),
            ),
        ),
    };
    let (has_shelf, (shelf_frequency, shelf_q, shelf_gain)) = match shelf {
        Some(s) => (true, s),
        None => (
            false,
            (
                c.constant(&path, 0.0, NYQUIST),
                c.constant(&path, 0.707, Q),
                c.constant(&path, 0.0, SHELF_GAIN),
            ),
        ),
    };

    let level = linear_envelope(c, obj)?;
    match obj.get("ends") {
        Some(n) => {
            n.node()
                .choice(&END_RULES)
                .map_err(|e| unsupported_choice(e, "a sampled voice ends when its samples end"))?;
        }
        None => {
            return Err(DefinitionError::new(
                ErrorKind::Missing,
                format!("{}.ends", obj.path),
                "a sampled voice ends when its samples end; write \"ends\": \"samples\"",
            ))
        }
    }
    super::parameter_start(obj, false)?;
    Ok(Plan {
        set,
        offset,
        cutoff,
        q,
        shelf_frequency,
        shelf_q,
        shelf_gain,
        level,
        has_lowpass,
        has_shelf,
        action,
        variation,
    })
}

/// A zone file path: [`crate::library::PLAIN_PATH_RULE`], a `.wav` file.
fn zone_file(node: Node) -> Result<String> {
    let path = node.str()?;
    if !crate::library::plain_wav_path(path) {
        return Err(node.error(
            ErrorKind::Range,
            format!(
                "'{path}' is not a .wav file as {}",
                crate::library::PLAIN_PATH_RULE
            ),
        ));
    }
    Ok(path.to_string())
}
fn key_range(obj: &Obj, key: &str, lo: u64, default: Option<(u8, u8)>) -> Result<(u8, u8)> {
    let Some(node) = obj.get(key) else {
        return default.ok_or_else(|| {
            DefinitionError::new(
                ErrorKind::Missing,
                format!("{}.{key}", obj.path),
                format!("required field '{key}' is missing"),
            )
        });
    };
    let range = node.node().object(&["lowest", "highest"])?;
    let lowest = integer(range.req("lowest")?.node(), lo, 127)?;
    let highest = integer(range.req("highest")?.node(), u64::from(lowest), 127)?;
    Ok((lowest, highest))
}
/// File zones: each a recording with its root, tuning, keys, velocities,
/// level and loop. Zones that share a key must not share a velocity.
fn file_zones(node: Node) -> Result<Vec<SampleZone>> {
    let items = node.array()?;
    if items.is_empty() || items.len() > MAX_FILE_ZONES {
        return Err(node.error(
            ErrorKind::Range,
            format!("1 to {MAX_FILE_ZONES} zones are required"),
        ));
    }
    let mut zones: Vec<SampleZone> = Vec::with_capacity(items.len());
    for item in &items {
        let z = item.node().object(&[
            "file",
            "root_key",
            "cents",
            "keys",
            "velocities",
            "gain_db",
            "loop",
        ])?;
        let loop_points = match z.get("loop") {
            Some(n) => {
                let l = n.node().object(&["start", "end", "crossfade"])?;
                let start = number_in(l.req("start")?.node(), 0.0, 3600.0)?;
                let end_node = l.req("end")?;
                let end = number_in(end_node.node(), 0.0, 3600.0)?;
                if end < start + 0.002 {
                    return Err(end_node.node().error(
                        ErrorKind::Range,
                        "a loop ends at least 2 ms after it starts",
                    ));
                }
                let crossfade = match l.get("crossfade") {
                    Some(c) => number_in(c.node(), 0.0, (0.5f64).min(0.5 * (end - start)))?,
                    None => 0.0,
                };
                Some((start, end, crossfade))
            }
            None => None,
        };
        let zone = SampleZone {
            file: zone_file(z.req("file")?.node())?,
            root_key: integer(z.req("root_key")?.node(), 0, 127)?,
            cents: match z.get("cents") {
                Some(n) => number_in(n.node(), -100.0, 100.0)?,
                None => 0.0,
            },
            keys: key_range(&z, "keys", 0, None)?,
            velocities: key_range(&z, "velocities", 1, Some((1, 127)))?,
            gain_db: match z.get("gain_db") {
                Some(n) => number_in(n.node(), -40.0, 24.0)?,
                None => 0.0,
            },
            loop_points,
        };
        if let Some(other) = zones.iter().position(|o| {
            o.keys.0 <= zone.keys.1
                && zone.keys.0 <= o.keys.1
                && o.velocities.0 <= zone.velocities.1
                && zone.velocities.0 <= o.velocities.1
        }) {
            return Err(item.node().error(
                ErrorKind::Range,
                format!(
                    "zone overlaps zone {other} (keys {}-{}, velocities {}-{}): zones that share a key need separate velocities",
                    zones[other].keys.0, zones[other].keys.1, zones[other].velocities.0, zones[other].velocities.1
                ),
            ));
        }
        zones.push(zone);
    }
    Ok(zones)
}

/// An asset-service set on its grid of roots and velocity layers.
fn bank(src: &Obj) -> Result<Set> {
    let set_node = src.req("set")?;
    let set = set_node
        .node()
        .choice(&SAMPLE_SETS)
        .map_err(|e| unsupported_choice(e, "the asset services provide these sample sets"))?;
    let set = SAMPLE_SETS.iter().find(|s| **s == set).copied().unwrap();

    let roots_node = src.req("roots")?;
    let roots = roots_node.node().object(&["lowest", "highest", "step"])?;
    let lowest = integer(roots.req("lowest")?.node(), 0, 127)?;
    let highest = integer(roots.req("highest")?.node(), u64::from(lowest), 127)?;
    let step = integer(roots.req("step")?.node(), 1, 127)?;
    if (highest - lowest) % step != 0 {
        return Err(roots_node.node().error(
            ErrorKind::Range,
            format!(
                "highest {highest} is not lowest {lowest} plus a whole number of steps of {step}"
            ),
        ));
    }

    let layers_node = src.req("layers")?;
    let layers = layers_node
        .node()
        .object(&["velocities", "out_of", "crossfade"])?;
    let velocities_node = layers.req("velocities")?;
    let items = velocities_node.node().array()?;
    if items.is_empty() || items.len() > MAX_LAYERS {
        return Err(velocities_node.node().error(
            ErrorKind::Range,
            format!("1 to {MAX_LAYERS} velocity layers are required"),
        ));
    }
    let mut velocities = Vec::new();
    for item in &items {
        let velocity = integer(item.node(), 1, 127)?;
        if velocities.last().is_some_and(|last| *last >= velocity) {
            return Err(item
                .node()
                .error(ErrorKind::Range, "layer velocities must increase"));
        }
        velocities.push(velocity);
    }
    let spacing = if velocities.len() > 1 {
        velocities[1] - velocities[0]
    } else {
        1
    };
    if velocities.windows(2).any(|w| w[1] - w[0] != spacing) {
        return Err(velocities_node.node().error(
            ErrorKind::Unsupported,
            "velocity layers must be evenly spaced (uneven layers are not compiled yet)",
        ));
    }
    let out_of = number_in(layers.req("out_of")?.node(), 1.0, 127.0)?;
    let law = match layers.get("crossfade") {
        Some(n) => n.node().choice(&CROSSFADES)?.to_owned(),
        None => "neighbors".to_owned(),
    };
    let (crossfade, equal_power) = (law != "none", law == "equal_power");
    // Every zone must exist in the set: the engine's bank layout is the truth.
    let mut root = lowest;
    loop {
        for &layer in &velocities {
            if !(Key { root, layer }).valid() {
                return Err(DefinitionError::new(
                    ErrorKind::Range,
                    src.path.clone(),
                    format!("sample set '{set}' has no recording for root {root}, velocity layer {layer}"),
                ));
            }
        }
        if root == highest {
            break;
        }
        root += step;
    }
    Ok(Set::Bank(
        set,
        Zones {
            lowest: f64::from(lowest),
            highest: f64::from(highest),
            step: f64::from(step),
            velocities,
            out_of,
            spacing: f64::from(spacing),
            crossfade,
            equal_power,
        },
    ))
}

/// The zones a file-zone voice plays for `midi` at `velocity` (0..1): the
/// zones covering the nearest key, blended between the two whose velocity
/// centres surround the velocity (or the one whose range holds it, without
/// crossfade). Each layer names its zone (`Key::zone`) and carries the
/// zone's level. The first layer's zone sets the tuning. `None` when no
/// zone covers the key: the key does not sound.
fn file_layers(
    zones: &[SampleZone],
    crossfade: bool,
    equal_power: bool,
    midi: f64,
    velocity: f64,
) -> Option<([Layer; 2], usize, &SampleZone)> {
    let key = midi.round().clamp(0.0, 127.0) as u8;
    let v = (velocity * 127.0).clamp(1.0, 127.0);
    let on_key = || {
        zones
            .iter()
            .enumerate()
            .filter(move |(_, z)| z.keys.0 <= key && key <= z.keys.1)
    };
    let centre = |z: &SampleZone| 0.5 * (f64::from(z.velocities.0) + f64::from(z.velocities.1));
    let gain = |z: &SampleZone| 10f64.powf(z.gain_db / 20.0);
    let layer = |i: usize, g: f64| Layer {
        velocity: i as u8,
        gain: g,
    };
    if !crossfade {
        // The zone whose range holds the velocity, else the nearest range.
        let distance = |z: &SampleZone| {
            (f64::from(z.velocities.0) - v)
                .max(v - f64::from(z.velocities.1))
                .max(0.0)
        };
        let (i, z) = on_key().min_by(|(_, a), (_, b)| distance(a).total_cmp(&distance(b)))?;
        return Some(([layer(i, gain(z)); 2], 1, z));
    }
    let below = on_key()
        .filter(|(_, z)| centre(z) <= v)
        .max_by(|(_, a), (_, b)| centre(a).total_cmp(&centre(b)));
    let above = on_key()
        .filter(|(_, z)| centre(z) > v)
        .min_by(|(_, a), (_, b)| centre(a).total_cmp(&centre(b)));
    match (below, above) {
        (Some((i, a)), Some((j, b))) => {
            let blend = (v - centre(a)) / (centre(b) - centre(a));
            let (ga, gb) = blend_gains(blend, equal_power);
            Some((
                [layer(i, ga * gain(a)), layer(j, gb * gain(b))],
                2,
                if blend <= 0.5 { a } else { b },
            ))
        }
        (Some((i, z)), None) | (None, Some((i, z))) => Some(([layer(i, gain(z)); 2], 1, z)),
        (None, None) => None,
    }
}

impl Plan {
    /// Estimated per-voice cost and its breakdown for the budget message.
    pub(crate) fn cost(&self) -> (u32, String) {
        let layers = match &self.set {
            Set::Bank(_, z) if z.crossfade && z.velocities.len() > 1 => 2,
            // Two layers sound where zones on one key blend.
            Set::Files(zones, true, _)
                if zones.iter().enumerate().any(|(i, a)| {
                    zones[i + 1..]
                        .iter()
                        .any(|b| a.keys.0 <= b.keys.1 && b.keys.0 <= a.keys.1)
                }) =>
            {
                2
            }
            _ => 1,
        };
        let filters = u32::from(self.has_lowpass) + u32::from(self.has_shelf);
        let action = if self.action.is_some() {
            cost::ACTION
        } else {
            0
        };
        (
            super::cost::ENVELOPE
                + layers * cost::SAMPLE_LAYER
                + filters * cost::STEREO_FILTER
                + action,
            format!(
                "sample layer {}, stereo filter {}, envelope {}",
                super::cost::shown(cost::SAMPLE_LAYER),
                super::cost::shown(cost::STEREO_FILTER),
                super::cost::shown(super::cost::ENVELOPE)
            ),
        )
    }
    pub(crate) fn sample_set(&self) -> &'static str {
        match &self.set {
            Set::Bank(set, _) => set,
            Set::Files(..) => FILE_SET,
        }
    }
    pub(crate) fn zones(&self) -> Option<&[SampleZone]> {
        match &self.set {
            Set::Files(zones, ..) => Some(zones),
            Set::Bank(..) => None,
        }
    }

    /// This note's sampled profile. The input checks follow the engine's
    /// hand-written path (`InstrumentProfile::new`, then `Plan::new`), so
    /// invalid notes fail with the same error.
    pub(crate) fn evaluate(
        &self,
        inst: &CompiledInstrument,
        sr: f64,
        p: &VoiceParams,
        controls: &super::ControlValues,
        strict: bool,
    ) -> std::result::Result<SampledProfile, Failure> {
        let invalid = Err(Failure::Dsp(DspError::InvalidParameter));
        if !sr.is_finite() || sr <= 0.0 {
            return Err(Failure::Dsp(DspError::InvalidSampleRate));
        }
        if ![p.midi, p.velocity, p.release]
            .into_iter()
            .all(f64::is_finite)
        {
            return invalid;
        }
        let hz = super::frequency(p.midi);
        if !hz.is_finite()
            || ![p.start_time, p.brightness, p.volume, p.attack]
                .into_iter()
                .all(f64::is_finite)
            || !(p.volume as f32).is_finite()
        {
            return invalid;
        }
        if !(8000.0..=384000.0).contains(&sr) {
            return Err(Failure::Dsp(DspError::InvalidSampleRate));
        }
        let env: Env = inst.note_env(sr, p, hz, controls);
        let get = |index: usize| inst.eval(index, &env, sr, strict);
        let velocity = env[slot::V];
        let (root, layers, required, playback_rate) = match &self.set {
            Set::Bank(_, z) => {
                let mut root = (z.lowest + ((p.midi - z.lowest) / z.step + 0.5).floor() * z.step)
                    .clamp(z.lowest, z.highest);
                // Repetition: about half the strikes play the neighbouring
                // root on the key's other side when it is near enough, a
                // different recording of a nearby string.
                if let Some(var) = &self.variation {
                    if var.alternate > 0.0 && strike_hash(p, sr, 1) < 0.5 {
                        let other = if p.midi >= root {
                            root + z.step
                        } else {
                            root - z.step
                        };
                        if (z.lowest..=z.highest).contains(&other)
                            && (p.midi - other).abs() <= var.alternate + 1e-9
                        {
                            root = other;
                        }
                    }
                }
                let root = root as u8;
                let top = z.velocities.len() - 1;
                let position = if top == 0 {
                    0.0
                } else {
                    ((velocity * z.out_of - f64::from(z.velocities[0])) / z.spacing)
                        .clamp(0.0, top as f64)
                };
                let single = |index: usize| {
                    [Layer {
                        velocity: z.velocities[index],
                        gain: 1.0,
                    }; 2]
                };
                let (layers, required) = if z.crossfade {
                    let lower = position.floor() as usize;
                    let upper = (lower + 1).min(top);
                    let blend = position - lower as f64;
                    if lower == upper {
                        (single(lower), 1)
                    } else {
                        (
                            {
                                let (lo, hi) = blend_gains(blend, z.equal_power);
                                [
                                    Layer {
                                        velocity: z.velocities[lower],
                                        gain: lo,
                                    },
                                    Layer {
                                        velocity: z.velocities[upper],
                                        gain: hi,
                                    },
                                ]
                            },
                            2,
                        )
                    }
                } else {
                    (single(((position + 0.5).floor() as usize).min(top)), 1)
                };
                let playback_rate = 2.0_f64.powf((p.midi - f64::from(root)) / 12.0) as f32;
                (root, layers, required, playback_rate)
            }
            Set::Files(zones, crossfade, equal_power) => {
                // A key no zone covers does not sound; probing still
                // evaluates every parameter, at the nearest zone.
                let (layers, required, zone) =
                    file_layers(zones, *crossfade, *equal_power, p.midi, velocity)
                        .or_else(|| {
                            let (i, z) = zones.iter().enumerate().min_by_key(|(_, z)| {
                                let k = p.midi.round().clamp(0.0, 127.0) as i32;
                                (i32::from(z.keys.0) - k).max(k - i32::from(z.keys.1))
                            })?;
                            strict.then_some((
                                [Layer {
                                    velocity: i as u8,
                                    gain: 1.0,
                                }; 2],
                                1,
                                z,
                            ))
                        })
                        .ok_or(Failure::Dsp(DspError::InvalidParameter))?;
                let playback_rate = 2.0_f64
                    .powf((p.midi - f64::from(zone.root_key) - zone.cents / 100.0) / 12.0)
                    as f32;
                (ZONE_ROOT, layers, required, playback_rate)
            }
        };
        // The hand-written rule refuses a negative release; above the range
        // the compiled value is clamped like every other parameter.
        if inst.eval_unclamped(inst.release, &env)? < 0.0 {
            return invalid;
        }
        let release = get(inst.release)?;
        let lowpass = get(self.cutoff)?;
        if !playback_rate.is_finite() || !(lowpass as f32).is_finite() {
            return invalid;
        }
        let attack = get(inst.attack)?;
        if strict && attack <= 0.0 {
            return Err(Failure::Rule(
                inst.attack,
                "a sampled voice needs an attack above 0",
            ));
        }
        let mut layers = layers;
        let mut playback_rate = playback_rate;
        let mut lowpass = lowpass;
        let mut offset = get(self.offset)?;
        if let Some(var) = &self.variation {
            // Each strike a little different: tuning, level, where the
            // recording starts and the tone, from the strike's hash.
            let signed = |salt| 2.0 * strike_hash(p, sr, salt) - 1.0;
            let cents = get(var.cents)? * signed(2);
            playback_rate = (f64::from(playback_rate) * (cents / 1200.0).exp2()) as f32;
            let gain = 10f64.powf(get(var.gain_db)? * signed(3) / 20.0);
            for layer in &mut layers {
                layer.gain *= gain;
            }
            offset = (offset + get(var.offset)? * strike_hash(p, sr, 4)).clamp(0.0, 1.0);
            lowpass = (lowpass * (1.0 + get(var.tone)? * signed(5))).clamp(0.0, 0.5 * sr);
        }
        let mechanics = match &self.action {
            None => Mechanics::NONE,
            Some(a) => {
                let burst = |b: &Option<BurstPlan>| -> std::result::Result<Burst, Failure> {
                    Ok(match b {
                        None => Burst::NONE,
                        Some(b) => Burst {
                            level: get(b.level)?,
                            hz: get(b.hz)?,
                            q: get(b.q)?,
                            decay: get(b.decay)?,
                        },
                    })
                };
                let opt = |i: Option<usize>, d: f64| i.map_or(Ok(d), get);
                Mechanics {
                    hammer: burst(&a.hammer)?,
                    damper: opt(a.damper, 0.0)?,
                    damper_noise: burst(&a.damper_noise)?,
                    width: opt(a.width, 1.0)?,
                    pan: opt(a.pan, 0.0)?,
                    seed: (strike_hash(p, sr, 6) * f64::from(u32::MAX)) as u32,
                    align: a.align,
                }
            }
        };
        Ok(SampledProfile {
            plan: SamplePlan {
                root,
                layers,
                required,
                playback_rate,
                attack,
                level: get(self.level)?,
                release,
                lowpass,
                body_gain: get(self.shelf_gain)?,
            },
            lowpass_q: get(self.q)?,
            shelf_frequency: get(self.shelf_frequency)?,
            shelf_q: get(self.shelf_q)?,
            offset,
            mechanics,
        })
    }
}
