//! DAW handoff on the recorded PCM clock. This module has no browser dependencies.
//! Native hosts call the typed functions; the JSON buffer ABI below only marshals
//! the website's existing API and does not define a second session/project format.
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::cell::RefCell;
use std::collections::BTreeMap;

mod arrangement;
pub use arrangement::{arrangement_midi, parts_and_drums_midi, parts_midi, DrumPart, MidiPart, DRUM_NOTE_BEATS};
pub mod song_midi;

pub const PPQ: f64 = 960.0;
pub const DEFAULT_TRACK_COUNT: usize = 2;
const ROOTS: [&str; 12] = [
    "C", "C#", "D", "Eb", "E", "F", "F#", "G", "Ab", "A", "Bb", "B",
];
const MAJOR_SF: [i8; 12] = [0, -5, 2, -3, 4, -1, 6, 1, -4, 3, -2, 5];

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct LogEvent {
    pub f: Option<f64>,
    pub t: Option<f64>,
    pub on: bool,
    pub midi: Option<f64>,
    pub vel: Option<f64>,
    pub src: Option<String>,
    pub track: Option<f64>,
    pub inst: Option<String>,
    pub key_up: bool,
    pub cc: Option<f64>,
    pub value: Option<f64>,
    pub bend: Option<f64>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct KeySignature {
    pub root: f64,
    pub mode: String,
    pub name: String,
    pub sf: f64,
    pub mi: f64,
}
/// Catalog metadata is supplied by the host, independent of its synthesis backend.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Instrument {
    pub id: String,
    pub name: String,
    pub program: Option<f64>,
}
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum TrackEvent {
    On {
        f: f64,
        midi: f64,
        vel: f64,
        end: Option<f64>,
    },
    Cc {
        f: f64,
        cc: f64,
        value: f64,
    },
    Bend {
        f: f64,
        bend: f64,
    },
    Program {
        f: f64,
        program: f64,
    },
}
impl Serialize for TrackEvent {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let mut state = serializer.serialize_struct(
            "TrackEvent",
            match self {
                Self::On { .. } => 5,
                Self::Cc { .. } => 4,
                _ => 3,
            },
        )?;
        state.serialize_field("f", &self.frame())?;
        match self {
            Self::On { midi, vel, end, .. } => {
                state.serialize_field("type", "on")?;
                state.serialize_field("midi", midi)?;
                state.serialize_field("vel", vel)?;
                state.serialize_field("end", end)?;
            }
            Self::Cc { cc, value, .. } => {
                state.serialize_field("type", "cc")?;
                state.serialize_field("cc", cc)?;
                state.serialize_field("value", value)?;
            }
            Self::Bend { bend, .. } => {
                state.serialize_field("type", "bend")?;
                state.serialize_field("bend", bend)?;
            }
            Self::Program { program, .. } => {
                state.serialize_field("type", "program")?;
                state.serialize_field("program", program)?;
            }
        }
        state.end()
    }
}
impl TrackEvent {
    pub fn frame(&self) -> f64 {
        match self {
            Self::On { f, .. }
            | Self::Cc { f, .. }
            | Self::Bend { f, .. }
            | Self::Program { f, .. } => *f,
        }
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MidiTrack {
    pub src: String,
    pub name: String,
    pub channel: f64,
    pub events: Vec<TrackEvent>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub instrument: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub program: Option<f64>,
}
#[derive(Clone, Debug)]
pub struct TrackOptions {
    pub rate: f64,
    pub end: Option<f64>,
    pub track_count: usize,
}
impl Default for TrackOptions {
    fn default() -> Self {
        Self {
            rate: 48000.0,
            end: None,
            track_count: DEFAULT_TRACK_COUNT,
        }
    }
}
#[derive(Clone, Debug)]
pub struct MidiOptions {
    pub bpm: f64,
    pub meter: f64,
    /// The song's time signature; `None`: `meter` quarter notes a bar.
    pub signature: Option<crate::signature::TimeSignature>,
    pub key: Option<KeySignature>,
    pub name: String,
    pub rate: f64,
    pub offset: f64,
    pub end: f64,
    pub tracks: Vec<MidiTrack>,
    pub format: f64,
    pub ppq: f64,
}
impl Default for MidiOptions {
    fn default() -> Self {
        Self {
            bpm: 100.0,
            meter: 4.0,
            signature: None,
            key: None,
            name: "NOTE take".into(),
            rate: 48000.0,
            offset: 0.0,
            end: 0.0,
            tracks: Vec::new(),
            format: 1.0,
            ppq: PPQ,
        }
    }
}
#[derive(Clone, Debug, Default)]
pub struct Take {
    pub midi_events: Vec<LogEvent>,
    pub bpm: Option<f64>,
    pub id: Option<String>,
    pub mode: String,
    /// ISO timestamp supplied by the host's clock/calendar adapter, not read during encoding.
    pub recorded: String,
}
#[derive(Clone, Debug, Default)]
pub struct SessionInfo {
    pub bpm: Option<f64>,
    pub meter: Option<f64>,
    pub key: Option<KeySignature>,
    /// These are the existing handoff metadata, preserved without inventing a project schema.
    pub scale: Value,
    pub grid: Value,
    pub voice: Value,
    pub scene: Value,
    pub loop_info: Value,
    pub bus_delay_frames: Option<f64>,
}
#[derive(Clone, Debug)]
pub struct MidiFileOptions {
    pub rate: f64,
    pub frames: Option<f64>,
    pub offset: f64,
    pub name: String,
    pub format: f64,
    pub track_count: usize,
    pub track_list: Option<Vec<MidiTrack>>,
}
impl Default for MidiFileOptions {
    fn default() -> Self {
        Self {
            rate: 48000.0,
            frames: None,
            offset: 0.0,
            name: "NOTE take".into(),
            format: 1.0,
            track_count: DEFAULT_TRACK_COUNT,
            track_list: None,
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SessionFiles {
    pub base: String,
    pub mix: String,
    pub midi: String,
}
#[derive(Clone, Debug)]
pub struct ManifestOptions {
    pub rate: f64,
    pub frames: f64,
    pub offset: f64,
    pub files: SessionFiles,
    pub track_list: Vec<MidiTrack>,
    pub release: Option<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AppManifest {
    pub name: String,
    pub release: Option<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TakeManifest {
    pub name: String,
    pub id: Option<String>,
    pub recorded: String,
    pub mode: String,
    pub seconds: f64,
    pub take_seconds: f64,
    pub sample_rate: f64,
    pub frames: f64,
    pub pre_roll_frames: f64,
    pub pre_roll_seconds: f64,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TempoManifest {
    pub bpm: f64,
    pub meter: Vec<f64>,
    pub grid: Value,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct KeyManifest {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub root: Option<String>,
    pub mode: String,
    pub name: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FilesManifest {
    pub mix: String,
    pub midi: String,
    pub readme: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TrackManifest {
    pub name: String,
    pub channel: f64,
    pub notes: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub instrument: Option<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MidiManifest {
    pub format: u8,
    pub ppq: u16,
    pub bus_delay_frames: Option<f64>,
    pub tracks: Vec<TrackManifest>,
}
/// Declaration order is the established session.json order, including nested records.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Manifest {
    pub format: String,
    pub version: u8,
    pub app: AppManifest,
    pub take: TakeManifest,
    pub tempo: TempoManifest,
    pub key: Option<KeyManifest>,
    pub scale: Value,
    pub voice: Value,
    pub scene: Value,
    #[serde(rename = "loop")]
    pub loop_info: Value,
    pub files: FilesManifest,
    pub midi: MidiManifest,
}
#[derive(Clone, Debug)]
pub struct PackOptions {
    pub rate: f64,
    pub frames: f64,
    pub offset: f64,
    pub base: String,
    pub release: Option<String>,
    pub format: f64,
    pub track_count: usize,
}
#[derive(Clone, Debug, Serialize)]
pub struct Pack {
    pub manifest: Manifest,
    pub midi: Vec<u8>,
    pub readme: String,
    pub names: [String; 4],
}
impl Pack {
    /// Native file adapters can write this alongside MIDI and the existing mix bytes.
    pub fn manifest_json(&self) -> Result<String, serde_json::Error> {
        Ok(serde_json::to_string_pretty(&self.manifest)? + "\n")
    }
}

fn truthy(n: f64) -> bool {
    n != 0.0 && !n.is_nan()
}
fn fallback(n: Option<f64>, default: f64) -> f64 {
    n.filter(|n| truthy(*n)).unwrap_or(default)
}
fn integer(n: f64) -> bool {
    n.is_finite() && n.fract() == 0.0
}
fn round(n: f64) -> f64 {
    if !n.is_finite() || n == 0.0 {
        return n;
    }
    let floor = n.floor();
    let result = floor + if n - floor >= 0.5 { 1.0 } else { 0.0 };
    if result == 0.0 && n < 0.0 {
        -0.0
    } else {
        result
    }
}
fn max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.max(b)
    }
}
fn min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.min(b)
    }
}
fn int32(n: f64) -> i32 {
    if !n.is_finite() || n == 0.0 {
        0
    } else {
        n.trunc().rem_euclid(4294967296.0) as u32 as i32
    }
}
fn byte(n: f64) -> u8 {
    int32(n) as u8
}
fn value_truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(truthy),
        Value::String(s) => !s.is_empty(),
        _ => true,
    }
}
fn metadata(v: &Value) -> Value {
    if value_truthy(v) {
        v.clone()
    } else {
        Value::Null
    }
}
fn same(a: f64, b: f64) -> bool {
    a == b || a.is_nan() && b.is_nan()
}
fn position(items: &[(f64, usize)], key: f64) -> Option<usize> {
    items.iter().position(|(k, _)| same(*k, key))
}

pub fn key_signature(root: f64, mode: &str) -> Option<KeySignature> {
    if !integer(root) || !matches!(mode, "major" | "minor") {
        return None;
    }
    let pc = root.rem_euclid(12.0) as usize;
    let minor = mode == "minor";
    Some(KeySignature {
        root: pc as f64,
        mode: mode.into(),
        name: format!("{} {}", ROOTS[pc], mode),
        sf: MAJOR_SF[if minor { (pc + 3) % 12 } else { pc }] as f64,
        mi: if minor { 1.0 } else { 0.0 },
    })
}
fn voice(id: &str, instruments: &[Instrument]) -> (String, Option<f64>) {
    instruments
        .iter()
        .find(|i| i.id == id)
        .map(|i| (i.name.clone(), i.program.filter(|p| integer(*p))))
        .unwrap_or_else(|| (id.into(), None))
}
fn close(
    list: &mut MidiTrack,
    open: &mut Vec<(f64, usize)>,
    midi: f64,
    f: f64,
    key_up: &mut Vec<(f64, f64)>,
    bent: &mut bool,
) {
    let Some(i) = position(open, midi) else {
        return;
    };
    let (_, event) = open.remove(i);
    if let TrackEvent::On { f: start, end, .. } = &mut list.events[event] {
        let mut at = f;
        if list.src == "player" {
            if let Some(k) = key_up.iter().position(|(k, _)| same(*k, midi)) {
                let (_, lift) = key_up.remove(k);
                at = min(f, max(*start, lift));
            }
        }
        *end = Some(max(at, *start));
    }
    if list.src == "player" && *bent && open.is_empty() {
        list.events.push(TrackEvent::Bend { f, bend: 0.0 });
        *bent = false;
    }
}
pub fn tracks(
    events: &[LogEvent],
    options: &TrackOptions,
    instruments: &[Instrument],
) -> Vec<MidiTrack> {
    let count = if options.track_count == 0 {
        DEFAULT_TRACK_COUNT
    } else {
        options.track_count
    };
    let make = |src: &str, name: String, channel: usize| MidiTrack {
        src: src.into(),
        name,
        channel: channel as f64,
        events: Vec::new(),
        instrument: None,
        program: None,
    };
    // Played, then each track (from index 1), then the one-layer loop.
    let mut list = vec![make("player", "Played".into(), 0)];
    for t in 0..count {
        let ch = 2 + t;
        list.push(make(
            &format!("loop:{}", t),
            format!("Track {}", t + 1),
            if ch >= 9 { (ch + 1).min(15) } else { ch },
        ));
    }
    list.push(make("loop", "Loop".into(), 2));
    let mut held: Vec<Vec<(f64, usize)>> = vec![Vec::new(); list.len()];
    let mut voices: Vec<Option<(String, String)>> = vec![None; list.len()];
    let mut key_up = Vec::new();
    let mut last = 0.0;
    let mut bent = false;
    let mut sorted: Vec<_> = events
        .iter()
        .enumerate()
        .map(|(i, e)| {
            let f =
                e.f.filter(|f| f.is_finite())
                    .unwrap_or_else(|| round(fallback(e.t, 0.0) * options.rate / 1000.0));
            (i, e, max(0.0, f))
        })
        .filter(|(_, e, f)| options.end.is_none_or(|end| !e.on || *f < end))
        .map(|(i, e, f)| (i, e, options.end.filter(|end| f > *end).unwrap_or(f)))
        .collect();
    sorted.sort_by(|(a, _, af), (b, _, bf)| {
        af.partial_cmp(bf)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(a.cmp(b))
    });
    for (_, e, f) in sorted {
        let src = match e.src.as_deref() {
            Some("loop")
                if e.track
                    .is_some_and(|t| integer(t) && t >= 0.0 && t < (count as f64)) =>
            {
                1 + e.track.unwrap() as usize
            }
            Some(s) => list.iter().position(|t| t.src == s).unwrap_or(0),
            None => 0,
        };
        last = max(last, f);
        let midi = e.midi.unwrap_or(f64::NAN);
        if e.key_up {
            if position(&held[src], midi).is_some() {
                if let Some(k) = key_up.iter().position(|(k, _)| same(*k, midi)) {
                    key_up[k].1 = f;
                } else {
                    key_up.push((midi, f));
                }
            }
            continue;
        }
        if let Some(cc) = e.cc {
            list[src].events.push(TrackEvent::Cc {
                f,
                cc: (int32(cc) & 127) as f64,
                value: (int32(e.value.unwrap_or(f64::NAN)) & 127) as f64,
            });
            continue;
        }
        if let Some(bend) = e.bend {
            let b = max(-2.0, min(2.0, fallback(Some(bend), 0.0)));
            bent = b != 0.0;
            list[src].events.push(TrackEvent::Bend { f, bend: b });
            continue;
        }
        if e.midi.is_none() {
            continue;
        }
        if e.on {
            if position(&held[src], midi).is_some() {
                close(
                    &mut list[src],
                    &mut held[src],
                    midi,
                    f,
                    &mut key_up,
                    &mut bent,
                );
            }
            if src >= 1 && src < 1 + count {
                if let Some(id) = e.inst.as_ref().filter(|s| !s.is_empty()) {
                    if let Some((_, now)) = &mut voices[src] {
                        if now != id {
                            let (_, program) = voice(id, instruments);
                            *now = id.clone();
                            if let Some(program) = program {
                                list[src].events.push(TrackEvent::Program { f, program });
                            }
                        }
                    } else {
                        let (name, program) = voice(id, instruments);
                        list[src].name += &format!(" — {}", name);
                        list[src].instrument = Some(name);
                        list[src].program = program;
                        voices[src] = Some((id.clone(), id.clone()));
                    }
                }
            }
            held[src].push((midi, list[src].events.len()));
            list[src].events.push(TrackEvent::On {
                f,
                midi: (int32(midi) & 127) as f64,
                vel: max(
                    1.0,
                    min(127.0, fallback(Some(round(e.vel.unwrap_or(f64::NAN))), 1.0)),
                ),
                end: None,
            });
        } else {
            close(
                &mut list[src],
                &mut held[src],
                midi,
                f,
                &mut key_up,
                &mut bent,
            );
        }
    }
    let stop = max(last, options.end.unwrap_or(last));
    for i in 0..list.len() {
        while let Some((midi, _)) = held[i].first().copied() {
            close(
                &mut list[i],
                &mut held[i],
                midi,
                stop,
                &mut key_up,
                &mut bent,
            );
        }
    }
    list
}

#[derive(Clone)]
struct Item {
    tick: f64,
    order: i8,
    bytes: Vec<u8>,
    seq: usize,
}
fn item(seq: &mut usize, tick: f64, order: i8, bytes: Vec<u8>) -> Item {
    let result = Item {
        tick,
        order,
        bytes,
        seq: *seq,
    };
    *seq += 1;
    result
}
fn vlq(out: &mut Vec<u8>, n: f64) {
    let mut n = int32(max(0.0, round(n))) as u32;
    let mut s = vec![(n & 127) as u8];
    while {
        n >>= 7;
        n != 0
    } {
        s.push(((n & 127) | 128) as u8);
    }
    out.extend(s.into_iter().rev());
}
fn meta(kind: u8, data: &[u8]) -> Vec<u8> {
    let mut out = vec![0xff, kind];
    vlq(&mut out, data.len() as f64);
    out.extend(data);
    out
}
fn chunk(kind: &[u8; 4], body: Vec<u8>) -> Vec<u8> {
    let mut out = kind.to_vec();
    out.extend((body.len() as u32).to_be_bytes());
    out.extend(body);
    out
}
fn write_track(mut items: Vec<Item>) -> Vec<u8> {
    items.sort_by(|a, b| {
        a.tick
            .partial_cmp(&b.tick)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(a.order.cmp(&b.order))
            .then(a.seq.cmp(&b.seq))
    });
    let mut out = Vec::new();
    let mut at = 0.0;
    for it in items {
        vlq(&mut out, it.tick - at);
        at = it.tick;
        out.extend(it.bytes);
    }
    chunk(b"MTrk", out)
}
pub fn midi(options: &MidiOptions) -> Vec<u8> {
    midi_with_text(options, |s| s.as_bytes().to_vec())
}
fn midi_with_text(options: &MidiOptions, text: fn(&str) -> Vec<u8>) -> Vec<u8> {
    let tick =
        |f: f64| round((f + options.offset) / options.rate * options.bpm / 60.0 * options.ppq);
    let mut seq = 0;
    let us = int32(round(60000000.0 / options.bpm));
    let mut conductor = vec![
        item(&mut seq, 0.0, -3, meta(3, &text(&options.name))),
        item(
            &mut seq,
            0.0,
            -3,
            meta(
                0x51,
                &[
                    ((us >> 16) & 255) as u8,
                    ((us >> 8) & 255) as u8,
                    (us & 255) as u8,
                ],
            ),
        ),
        item(
            &mut seq,
            0.0,
            -3,
            meta(0x58, &time_signature(options)),
        ),
    ];
    if let Some(key) = &options.key {
        conductor.push(item(
            &mut seq,
            0.0,
            -3,
            meta(0x59, &[byte(key.sf), byte(key.mi)]),
        ));
    }
    if options.offset > 0.0 {
        conductor.push(item(&mut seq, tick(0.0), -3, meta(6, b"Take")));
    }
    let mut last = tick(options.end);
    let mut voices = Vec::new();
    for track in &options.tracks {
        let ch = (int32(track.channel) & 15) as u8;
        let mut items = Vec::new();
        if options.format != 0.0 {
            items.push(item(&mut seq, 0.0, -3, meta(3, &text(&track.name))));
        }
        if let Some(name) = track.instrument.as_ref().filter(|s| !s.is_empty()) {
            items.push(item(&mut seq, 0.0, -3, meta(4, &text(name))));
        }
        if let Some(program) = track.program.filter(|p| integer(*p)) {
            items.push(item(
                &mut seq,
                0.0,
                -1,
                vec![0xc0 | ch, (int32(program) & 127) as u8],
            ));
        }
        if track
            .events
            .iter()
            .any(|e| matches!(e, TrackEvent::Bend { .. }))
        {
            for (cc, v) in [(101, 0), (100, 0), (6, 2), (38, 0), (101, 127), (100, 127)] {
                items.push(item(&mut seq, 0.0, -2, vec![0xb0 | ch, cc, v]));
            }
        }
        for event in &track.events {
            let t = tick(event.frame());
            match event {
                TrackEvent::On { midi, vel, end, .. } => {
                    let off = max(t + 1.0, tick(end.unwrap_or(0.0)));
                    last = max(last, off);
                    items.push(item(
                        &mut seq,
                        t,
                        3,
                        vec![0x90 | ch, byte(*midi), byte(*vel)],
                    ));
                    items.push(item(&mut seq, off, 0, vec![0x80 | ch, byte(*midi), 0]));
                }
                TrackEvent::Cc { cc, value, .. } => items.push(item(
                    &mut seq,
                    t,
                    1,
                    vec![0xb0 | ch, byte(*cc), byte(*value)],
                )),
                TrackEvent::Program { program, .. } => items.push(item(
                    &mut seq,
                    t,
                    1,
                    vec![0xc0 | ch, (int32(*program) & 127) as u8],
                )),
                TrackEvent::Bend { bend, .. } => {
                    let v = int32(max(0.0, min(16383.0, round(8192.0 + bend / 2.0 * 8191.0))));
                    items.push(item(
                        &mut seq,
                        t,
                        2,
                        vec![0xe0 | ch, (v & 127) as u8, (v >> 7) as u8],
                    ));
                }
            }
            last = max(last, t);
        }
        voices.push(items);
    }
    let n = if options.format == 0.0 {
        1
    } else {
        1 + voices.len()
    };
    let mut body = chunk(
        b"MThd",
        vec![
            0,
            byte(options.format),
            0,
            n as u8,
            ((int32(options.ppq) >> 8) & 255) as u8,
            byte(options.ppq),
        ],
    );
    if options.format == 0.0 {
        for v in voices {
            conductor.extend(v);
        }
        conductor.push(item(&mut seq, last, 9, vec![0xff, 0x2f, 0]));
        body.extend(write_track(conductor));
    } else {
        conductor.push(item(&mut seq, last, 9, vec![0xff, 0x2f, 0]));
        body.extend(write_track(conductor));
        for mut v in voices {
            v.push(item(&mut seq, last, 9, vec![0xff, 0x2f, 0]));
            body.extend(write_track(v));
        }
    }
    body
}
pub fn take_tracks(
    take: &Take,
    session: &SessionInfo,
    options: &TrackOptions,
    instruments: &[Instrument],
) -> Vec<MidiTrack> {
    let mut list = tracks(&take.midi_events, options, instruments);
    list.retain(|t| t.src == "player" || !t.events.is_empty());
    if value_truthy(&session.voice) {
        list[0].instrument = session
            .voice
            .get("name")
            .and_then(Value::as_str)
            .map(String::from);
    }
    list
}
pub fn midi_file(
    take: &Take,
    session: &SessionInfo,
    options: &MidiFileOptions,
    instruments: &[Instrument],
) -> Vec<u8> {
    midi_file_with_text(take, session, options, instruments, |s| {
        s.as_bytes().to_vec()
    })
}
fn midi_file_with_text(
    take: &Take,
    session: &SessionInfo,
    options: &MidiFileOptions,
    instruments: &[Instrument],
    text: fn(&str) -> Vec<u8>,
) -> Vec<u8> {
    let list = options.track_list.clone().unwrap_or_else(|| {
        take_tracks(
            take,
            session,
            &TrackOptions {
                rate: options.rate,
                end: options.frames,
                track_count: options.track_count,
            },
            instruments,
        )
    });
    midi_with_text(
        &MidiOptions {
            bpm: fallback(take.bpm, 100.0),
            meter: fallback(session.meter, 4.0),
            signature: None,
            key: session.key.clone(),
            name: options.name.clone(),
            rate: options.rate,
            offset: options.offset,
            end: options.frames.unwrap_or(0.0),
            tracks: list,
            format: options.format,
            ppq: PPQ,
        },
        text,
    )
}
/// A time signature event: the numerator, the denominator as a power of two,
/// MIDI clocks a metronome click (a dotted quarter in compound time), and
/// 32nds a quarter.
fn time_signature(options: &MidiOptions) -> [u8; 4] {
    match options.signature {
        None => [byte(options.meter), 2, 24, 8],
        Some(signature) => {
            let (over, under) = signature.parts();
            [over, under.trailing_zeros() as u8, (signature.felt() * 24.0) as u8, 8]
        }
    }
}
fn rounded(n: f64) -> f64 {
    round(n * 10000.0) / 10000.0
}
pub fn manifest(take: &Take, session: &SessionInfo, options: &ManifestOptions) -> Manifest {
    Manifest {
        format: "note-session".into(),
        version: 1,
        app: AppManifest {
            name: "NOTE".into(),
            release: options.release.clone(),
        },
        take: TakeManifest {
            name: options.files.base.clone(),
            id: take.id.clone().filter(|s| !s.is_empty()),
            recorded: take.recorded.clone(),
            mode: if take.mode == "video" {
                "film"
            } else {
                "sound"
            }
            .into(),
            seconds: rounded(options.frames / options.rate),
            take_seconds: rounded((options.frames - options.offset) / options.rate),
            sample_rate: options.rate,
            frames: options.frames,
            pre_roll_frames: options.offset,
            pre_roll_seconds: rounded(options.offset / options.rate),
        },
        tempo: TempoManifest {
            bpm: rounded(fallback(take.bpm, fallback(session.bpm, 100.0))),
            meter: vec![fallback(session.meter, 4.0), 4.0],
            grid: metadata(&session.grid),
        },
        key: session.key.as_ref().map(|key| KeyManifest {
            root: if integer(key.root) && key.root >= 0.0 {
                ROOTS.get(key.root as usize).map(|s| (*s).into())
            } else {
                None
            },
            mode: key.mode.clone(),
            name: key.name.clone(),
        }),
        scale: metadata(&session.scale),
        voice: metadata(&session.voice),
        scene: metadata(&session.scene),
        loop_info: metadata(&session.loop_info),
        files: FilesManifest {
            mix: options.files.mix.clone(),
            midi: options.files.midi.clone(),
            readme: "README.txt".into(),
        },
        midi: MidiManifest {
            format: 1,
            ppq: PPQ as u16,
            bus_delay_frames: session.bus_delay_frames,
            tracks: options
                .track_list
                .iter()
                .map(|t| TrackManifest {
                    name: t.name.clone(),
                    channel: t.channel + 1.0,
                    notes: t
                        .events
                        .iter()
                        .filter(|e| matches!(e, TrackEvent::On { .. }))
                        .count(),
                    instrument: t.instrument.clone().filter(|s| !s.is_empty()),
                })
                .collect(),
        },
    }
}
pub(crate) fn number_text(n: f64) -> String {
    if n.is_nan() {
        return "NaN".into();
    }
    if n == f64::INFINITY {
        return "Infinity".into();
    }
    if n == f64::NEG_INFINITY {
        return "-Infinity".into();
    }
    if n == 0.0 {
        return "0".into();
    }
    if n.abs() >= 1e21 || n.abs() < 1e-6 {
        let raw = serde_json::to_string(&n).unwrap_or_else(|_| n.to_string());
        if let Some((mantissa, exponent)) = raw.split_once('e') {
            return format!(
                "{}e{}{}",
                mantissa.trim_end_matches(".0"),
                if exponent.starts_with('-') { "" } else { "+" },
                exponent.trim_start_matches('+')
            );
        }
    }
    n.to_string()
}
// JavaScript toFixed rounds the exact binary value, with ties away from zero.
// Integer arithmetic avoids double-rounding values such as 1.0005 and 0.0625.
fn fixed_three(n: f64) -> String {
    if !n.is_finite() || n.abs() >= 1e21 {
        return number_text(n);
    }
    let bits = n.abs().to_bits();
    let exponent = ((bits >> 52) & 0x7ff) as i32;
    let mantissa = (bits & ((1u64 << 52) - 1)) | if exponent == 0 { 0 } else { 1u64 << 52 };
    let exponent = if exponent == 0 {
        -1074
    } else {
        exponent - 1023 - 52
    };
    let scaled = (mantissa as u128) * 1000;
    let value = if exponent >= 0 {
        scaled << (exponent as u32)
    } else {
        let shift = (-exponent) as u32;
        if shift >= 128 {
            0
        } else {
            let whole = scaled >> shift;
            let rest = scaled - (whole << shift);
            whole + u128::from(shift > 0 && rest >= (1u128 << (shift - 1)))
        }
    };
    format!(
        "{}{}.{:03}",
        if n < 0.0 { "-" } else { "" },
        value / 1000,
        value % 1000
    )
}
fn field_text(value: &Value, key: &str) -> String {
    match value.get(key) {
        None => "undefined".into(),
        Some(Value::String(s)) => s.clone(),
        Some(Value::Null) => "null".into(),
        Some(v) => v.to_string(),
    }
}
pub fn readme(m: &Manifest) -> String {
    let pre = m.take.pre_roll_seconds;
    let tracks = m
        .midi
        .tracks
        .iter()
        .map(|t| {
            format!(
                "{} ({} note{}, channel {})",
                t.name,
                t.notes,
                if t.notes == 1 { "" } else { "s" },
                number_text(t.channel)
            )
        })
        .collect::<Vec<_>>()
        .join(", ");
    let release = m
        .app
        .release
        .as_ref()
        .filter(|s| !s.is_empty())
        .map(|s| format!(" (release {})", s))
        .unwrap_or_default();
    let date = m.take.recorded.chars().take(10).collect::<String>();
    let key = m
        .key
        .as_ref()
        .map(|k| format!(", key of {}", k.name))
        .unwrap_or_default();
    let grid = value_truthy(&m.tempo.grid);
    let line3 = if pre > 0.0 {
        format!("  3. The take itself starts {} s in, so bar 1 falls on the {} downbeat and the notes sit on your grid.",fixed_three(pre),if grid {field_text(&m.tempo.grid,"source")} else {"beat".into()})
    } else {
        format!(
            "  3. The take starts on bar 1. {}",
            if grid {
                ""
            } else {
                "No loop or metronome set a grid, so the barlines follow the tempo from the first sample."
            }
        )
    };
    [m.take.name.clone(),format!("Recorded with NOTE{} on {}.",release,date),"".into(),"In this folder".into(),
        format!("  {}  stereo 24-bit WAV, {} Hz, the full mix exactly as you heard it.",m.files.mix,number_text(m.take.sample_rate)),
        format!("  {}  type-1 MIDI: a tempo track, then {}.",m.files.midi,tracks),
        "  session.json  tempo, meter, key, voice, scene and loop details.".into(),"".into(),"Line it up".into(),
        format!("  1. Set your project to {} BPM in {}{}.",number_text(m.tempo.bpm),m.tempo.meter.iter().map(|n|number_text(*n)).collect::<Vec<_>>().join("/"),key),
        "  2. Drag the WAV and the MIDI file to the start of bar 1. Both begin at the same instant.".into(),line3,
        "  Logic: import the tempo from the MIDI file when asked. Ableton Live: set the tempo by hand and turn Warp off on the WAV.".into(),"".into(),"Notes".into(),
        "  Played includes your sustain pedal (CC64) and canvas pitch bends (+/-2 semitones) when you used them.".into(),
        "  The WAV is the finished stereo mix; separate per-voice audio is not available.".into(),"".into()].join("\r\n")
}
pub fn pack(
    take: &Take,
    session: &SessionInfo,
    options: &PackOptions,
    instruments: &[Instrument],
) -> Pack {
    pack_with_text(take, session, options, instruments, |s| {
        s.as_bytes().to_vec()
    })
}
fn pack_with_text(
    take: &Take,
    session: &SessionInfo,
    options: &PackOptions,
    instruments: &[Instrument],
    text: fn(&str) -> Vec<u8>,
) -> Pack {
    let files = SessionFiles {
        base: options.base.clone(),
        mix: format!("{} mix.wav", options.base),
        midi: format!("{}.mid", options.base),
    };
    let tracks = take_tracks(
        take,
        session,
        &TrackOptions {
            rate: options.rate,
            end: Some(options.frames - options.offset),
            track_count: options.track_count,
        },
        instruments,
    );
    let bytes = midi_file_with_text(
        take,
        session,
        &MidiFileOptions {
            rate: options.rate,
            frames: Some(options.frames - options.offset),
            offset: options.offset,
            name: options.base.clone(),
            format: options.format,
            track_count: options.track_count,
            track_list: Some(tracks.clone()),
        },
        instruments,
        text,
    );
    let m = manifest(
        take,
        session,
        &ManifestOptions {
            rate: options.rate,
            frames: options.frames,
            offset: options.offset,
            files: files.clone(),
            track_list: tracks,
            release: options.release.clone(),
        },
    );
    Pack {
        readme: readme(&m),
        manifest: m,
        midi: bytes,
        names: [
            files.mix,
            files.midi,
            "session.json".into(),
            "README.txt".into(),
        ],
    }
}

// Browser boundary. Native callers do not use these buffers or JSON requests.
// Opaque host metadata is carried as reference tokens; only name/source are read.
// JS strings may contain isolated UTF-16 surrogate units. The wire escapes them
// so serde sees valid Unicode; MIDI's TextEncoder-equivalent path replaces each
// isolated unit while the host restores the original unit in JSON/text results.
fn wire_text(value: &str) -> Vec<u8> {
    let mut out = String::new();
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        if c != '\u{fdd0}' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('e') => out.push('\u{fdd0}'),
            Some('u') => {
                for _ in 0..4 {
                    let _ = chars.next();
                }
                out.push('\u{fffd}');
            }
            Some(c) => {
                out.push('\u{fdd0}');
                out.push(c);
            }
            None => out.push('\u{fdd0}'),
        }
    }
    out.into_bytes()
}
fn number(v: &Value) -> f64 {
    match v {
        Value::Number(n) => n.as_f64().unwrap_or(f64::NAN),
        Value::Null => 0.0,
        Value::Bool(b) => {
            if *b {
                1.0
            } else {
                0.0
            }
        }
        Value::String(s) => s.parse().unwrap_or(f64::NAN),
        Value::Object(o) => match o.get("__note_number").and_then(Value::as_str) {
            Some("NaN") => f64::NAN,
            Some("Infinity") => f64::INFINITY,
            Some("-Infinity") => f64::NEG_INFINITY,
            Some("-0") => -0.0,
            _ => f64::NAN,
        },
        _ => f64::NAN,
    }
}
fn number_field(v: &Value, key: &str, default: f64) -> f64 {
    v.get(key).map(number).unwrap_or(default)
}
fn optional_number(v: &Value, key: &str) -> Option<f64> {
    v.get(key).filter(|v| !v.is_null()).map(number)
}
fn string_field(v: &Value, key: &str, default: &str) -> String {
    v.get(key).and_then(Value::as_str).unwrap_or(default).into()
}
fn count(v: &Value) -> usize {
    let n = number(v);
    if integer(n) && n >= 1.0 {
        n as usize
    } else {
        DEFAULT_TRACK_COUNT
    }
}
fn key_from(v: &Value) -> Option<KeySignature> {
    if !value_truthy(v) {
        return None;
    }
    Some(KeySignature {
        root: number_field(v, "root", f64::NAN),
        mode: string_field(v, "mode", ""),
        name: string_field(v, "name", ""),
        sf: number_field(v, "sf", f64::NAN),
        mi: number_field(v, "mi", f64::NAN),
    })
}
fn log_from(v: &Value) -> Vec<LogEvent> {
    v.as_array()
        .map(|events| {
            events
                .iter()
                .map(|e| LogEvent {
                    f: optional_number(e, "f"),
                    t: optional_number(e, "t"),
                    on: value_truthy(&e["on"]),
                    midi: optional_number(e, "midi"),
                    vel: optional_number(e, "vel"),
                    src: e["src"].as_str().map(String::from),
                    track: optional_number(e, "track"),
                    inst: e["inst"].as_str().map(String::from),
                    key_up: value_truthy(&e["keyUp"]),
                    cc: optional_number(e, "cc"),
                    value: optional_number(e, "value"),
                    bend: optional_number(e, "bend"),
                })
                .collect()
        })
        .unwrap_or_default()
}
fn take_from(v: &Value) -> Take {
    Take {
        midi_events: log_from(&v["midiEvents"]),
        bpm: optional_number(v, "bpm"),
        id: v["id"].as_str().map(String::from),
        mode: string_field(v, "mode", ""),
        recorded: string_field(v, "recorded", ""),
    }
}
fn wire_metadata(v: &Value) -> Value {
    if v.get("__note_number").is_some() && !truthy(number(v))
        || v.get("__noteSessionBigInt").and_then(Value::as_str) == Some("0")
    {
        Value::Null
    } else {
        v.clone()
    }
}
fn session_from(v: &Value) -> SessionInfo {
    SessionInfo {
        bpm: optional_number(v, "bpm"),
        meter: optional_number(v, "meter"),
        key: key_from(&v["key"]),
        scale: wire_metadata(&v["scale"]),
        grid: wire_metadata(&v["grid"]),
        voice: wire_metadata(&v["voice"]),
        scene: wire_metadata(&v["scene"]),
        loop_info: wire_metadata(&v["loop"]),
        bus_delay_frames: optional_number(v, "busDelayFrames"),
    }
}
fn catalog_from(v: &Value) -> Vec<Instrument> {
    v.as_array()
        .map(|list| {
            list.iter()
                .map(|i| Instrument {
                    id: string_field(i, "id", ""),
                    name: string_field(i, "name", ""),
                    program: optional_number(i, "program"),
                })
                .collect()
        })
        .unwrap_or_default()
}
fn track_options(v: &Value) -> TrackOptions {
    TrackOptions {
        rate: number_field(v, "rate", 48000.0),
        end: optional_number(v, "end"),
        track_count: count(&v["tracks"]),
    }
}
fn event_from(v: &Value) -> Option<TrackEvent> {
    let f = number_field(v, "f", f64::NAN);
    match v["type"].as_str()? {
        "on" => Some(TrackEvent::On {
            f,
            midi: number_field(v, "midi", f64::NAN),
            vel: number_field(v, "vel", f64::NAN),
            end: optional_number(v, "end"),
        }),
        "cc" => Some(TrackEvent::Cc {
            f,
            cc: number_field(v, "cc", f64::NAN),
            value: number_field(v, "value", f64::NAN),
        }),
        "bend" => Some(TrackEvent::Bend {
            f,
            bend: number_field(v, "bend", f64::NAN),
        }),
        "program" => Some(TrackEvent::Program {
            f,
            program: number_field(v, "program", f64::NAN),
        }),
        _ => None,
    }
}
fn tracks_from(v: &Value) -> Vec<MidiTrack> {
    v.as_array()
        .map(|list| {
            list.iter()
                .map(|t| MidiTrack {
                    src: string_field(t, "src", ""),
                    name: string_field(t, "name", ""),
                    channel: number_field(t, "channel", f64::NAN),
                    events: t["events"]
                        .as_array()
                        .map(|events| events.iter().filter_map(event_from).collect())
                        .unwrap_or_default(),
                    instrument: t["instrument"].as_str().map(String::from),
                    program: optional_number(t, "program"),
                })
                .collect()
        })
        .unwrap_or_default()
}
fn midi_options(v: &Value) -> MidiOptions {
    MidiOptions {
        bpm: number_field(v, "bpm", 100.0),
        meter: number_field(v, "meter", 4.0),
        signature: None,
        key: key_from(&v["key"]),
        name: string_field(v, "name", "NOTE take"),
        rate: number_field(v, "rate", 48000.0),
        offset: number_field(v, "offset", 0.0),
        end: number_field(v, "end", 0.0),
        tracks: tracks_from(&v["tracks"]),
        format: number_field(v, "format", 1.0),
        ppq: number_field(v, "ppq", PPQ),
    }
}
fn file_options(v: &Value) -> MidiFileOptions {
    MidiFileOptions {
        rate: number_field(v, "rate", 48000.0),
        frames: optional_number(v, "frames"),
        offset: number_field(v, "offset", 0.0),
        name: string_field(v, "name", "NOTE take"),
        format: number_field(v, "format", 1.0),
        track_count: count(&v["tracks"]),
        track_list: v.get("trackList").map(tracks_from),
    }
}
fn manifest_options(v: &Value) -> ManifestOptions {
    let files = &v["files"];
    ManifestOptions {
        rate: number_field(v, "rate", f64::NAN),
        frames: number_field(v, "frames", f64::NAN),
        offset: number_field(v, "offset", 0.0),
        files: SessionFiles {
            base: string_field(files, "base", ""),
            mix: string_field(files, "mix", ""),
            midi: string_field(files, "midi", ""),
        },
        track_list: tracks_from(&v["trackList"]),
        release: v["release"].as_str().map(String::from),
    }
}
fn pack_options(v: &Value) -> PackOptions {
    PackOptions {
        rate: number_field(v, "rate", f64::NAN),
        frames: number_field(v, "frames", f64::NAN),
        offset: number_field(v, "offset", 0.0),
        base: string_field(v, "base", ""),
        release: v["release"].as_str().map(String::from),
        format: number_field(v, "format", 1.0),
        track_count: count(&v["tracks"]),
    }
}
// JSON itself has no nonfinite numbers. Keep that representation detail at the
// browser boundary; native Manifest serialization remains ordinary session JSON.
fn wire_number_value(n: f64) -> Value {
    if n.is_finite() {
        Value::from(n)
    } else {
        serde_json::json!({"__note_number":number_text(n)})
    }
}
fn wire_tracks(list: &[MidiTrack]) -> Option<Value> {
    let mut output = serde_json::to_value(list).ok()?;
    for (i, track) in list.iter().enumerate() {
        for (j, event) in track.events.iter().enumerate() {
            output[i]["events"][j]["f"] = wire_number_value(event.frame());
            if let TrackEvent::On { end: Some(end), .. } = event {
                output[i]["events"][j]["end"] = wire_number_value(*end);
            }
        }
    }
    Some(output)
}
fn wire_manifest(m: &Manifest) -> Option<Value> {
    let mut output = serde_json::to_value(m).ok()?;
    for (field, n) in [
        ("seconds", m.take.seconds),
        ("takeSeconds", m.take.take_seconds),
        ("sampleRate", m.take.sample_rate),
        ("frames", m.take.frames),
        ("preRollFrames", m.take.pre_roll_frames),
        ("preRollSeconds", m.take.pre_roll_seconds),
    ] {
        output["take"][field] = wire_number_value(n);
    }
    output["tempo"]["bpm"] = wire_number_value(m.tempo.bpm);
    output["tempo"]["meter"] = Value::Array(
        m.tempo
            .meter
            .iter()
            .map(|n| wire_number_value(*n))
            .collect(),
    );
    output["midi"]["busDelayFrames"] = m
        .midi
        .bus_delay_frames
        .map(wire_number_value)
        .unwrap_or(Value::Null);
    for (i, track) in m.midi.tracks.iter().enumerate() {
        output["midi"]["tracks"][i]["channel"] = wire_number_value(track.channel);
    }
    Some(output)
}
fn wire_pack(p: &Pack) -> Option<Value> {
    let mut output = serde_json::to_value(p).ok()?;
    output["manifest"] = wire_manifest(&p.manifest)?;
    Some(output)
}
fn finite_json(v: &mut Value) {
    if v.get("__note_number").is_some() {
        *v = Value::from(0);
        return;
    }
    match v {
        Value::Array(items) => items.iter_mut().for_each(finite_json),
        Value::Object(fields) => fields.values_mut().for_each(finite_json),
        _ => {}
    }
}
fn readme_manifest(v: &Value) -> Option<Manifest> {
    let mut safe = v.clone();
    finite_json(&mut safe);
    let mut m: Manifest = serde_json::from_value(safe).ok()?;
    let take = &v["take"];
    m.take.sample_rate = number_field(take, "sampleRate", f64::NAN);
    m.take.pre_roll_seconds = number_field(take, "preRollSeconds", f64::NAN);
    m.tempo.bpm = number_field(&v["tempo"], "bpm", f64::NAN);
    for (i, meter) in m.tempo.meter.iter_mut().enumerate() {
        *meter = number(&v["tempo"]["meter"][i]);
    }
    for (i, track) in m.midi.tracks.iter_mut().enumerate() {
        track.channel = number_field(&v["midi"]["tracks"][i], "channel", f64::NAN);
    }
    Some(m)
}
fn dispatch(mode: u32, request: &Value) -> Option<Vec<u8>> {
    let data = &request["data"];
    let catalog = catalog_from(&request["instruments"]);
    match mode {
        0 => serde_json::to_vec(&key_signature(
            number_field(data, "root", f64::NAN),
            data["mode"].as_str().unwrap_or(""),
        ))
        .ok(),
        1 => serde_json::to_vec(&wire_tracks(&tracks(
            &log_from(&data["events"]),
            &track_options(&data["options"]),
            &catalog,
        ))?)
        .ok(),
        2 => serde_json::to_vec(&wire_tracks(&take_tracks(
            &take_from(&data["take"]),
            &session_from(&data["session"]),
            &TrackOptions {
                rate: number_field(data, "rate", f64::NAN),
                end: optional_number(data, "frames"),
                track_count: count(&data["count"]),
            },
            &catalog,
        ))?)
        .ok(),
        3 => Some(midi_with_text(&midi_options(data), wire_text)),
        4 => Some(midi_file_with_text(
            &take_from(&data["take"]),
            &session_from(&data["session"]),
            &file_options(&data["options"]),
            &catalog,
            wire_text,
        )),
        5 => serde_json::to_vec(&wire_manifest(&manifest(
            &take_from(&data["take"]),
            &session_from(&data["session"]),
            &manifest_options(data),
        ))?)
        .ok(),
        6 => readme_manifest(data).and_then(|m| serde_json::to_vec(&readme(&m)).ok()),
        7 => serde_json::to_vec(&wire_pack(&pack_with_text(
            &take_from(&data["take"]),
            &session_from(&data["session"]),
            &pack_options(data),
            &catalog,
            wire_text,
        ))?)
        .ok(),
        _ => None,
    }
}
#[derive(Default)]
struct Buffers {
    next: u32,
    values: BTreeMap<u32, Buffer>,
}
struct Buffer {
    input: Vec<u8>,
    output: Vec<u8>,
}
thread_local! {static BUFFERS:RefCell<Buffers>=RefCell::new(Buffers::default());}
fn with_buffer<T: Default>(id: u32, f: impl FnOnce(&mut Buffer) -> T) -> T {
    BUFFERS.with(|registry| {
        registry
            .borrow_mut()
            .values
            .get_mut(&id)
            .map(f)
            .unwrap_or_default()
    })
}
#[no_mangle]
pub extern "C" fn note_session_version() -> u32 {
    1
}
#[no_mangle]
pub extern "C" fn note_session_new(len: u32) -> u32 {
    BUFFERS.with(|registry| {
        let mut registry = registry.borrow_mut();
        registry.next = registry
            .next
            .checked_add(1)
            .expect("session buffer ID exhausted");
        let id = registry.next;
        registry.values.insert(
            id,
            Buffer {
                input: vec![0; len as usize],
                output: Vec::new(),
            },
        );
        id
    })
}
#[no_mangle]
pub extern "C" fn note_session_input(id: u32) -> usize {
    with_buffer(id, |b| b.input.as_mut_ptr() as usize)
}
#[no_mangle]
pub extern "C" fn note_session_output(id: u32) -> usize {
    with_buffer(id, |b| b.output.as_ptr() as usize)
}
#[no_mangle]
pub extern "C" fn note_session_output_len(id: u32) -> usize {
    with_buffer(id, |b| b.output.len())
}
#[no_mangle]
pub extern "C" fn note_session_run(id: u32, mode: u32) -> u32 {
    with_buffer(id, |b| {
        let Ok(request) = serde_json::from_slice::<Value>(&b.input) else {
            return 0;
        };
        let Some(output) = dispatch(mode, &request) else {
            return 0;
        };
        b.output = output;
        1
    })
}
#[no_mangle]
pub extern "C" fn note_session_free(id: u32) {
    BUFFERS.with(|registry| {
        registry.borrow_mut().values.remove(&id);
    });
}
#[no_mangle]
pub extern "C" fn note_session_live_buffers() -> usize {
    BUFFERS.with(|registry| registry.borrow().values.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn on(f: f64, midi: f64) -> LogEvent {
        LogEvent {
            f: Some(f),
            on: true,
            midi: Some(midi),
            vel: Some(90.0),
            ..LogEvent::default()
        }
    }
    fn off(f: f64, midi: f64) -> LogEvent {
        LogEvent {
            f: Some(f),
            midi: Some(midi),
            ..LogEvent::default()
        }
    }
    #[test]
    fn native_sparse_log_defaults_match_the_recorded_take_schema() {
        let event: LogEvent =
            serde_json::from_str(r#"{"t":0,"on":true,"midi":60,"vel":90}"#).unwrap();
        assert!(event.on);
        assert!(!event.key_up);
        assert_eq!(event.f, None);
        let list = tracks(
            &[event],
            &TrackOptions {
                end: Some(48000.0),
                ..TrackOptions::default()
            },
            &[],
        );
        assert!(matches!(
            list[0].events[0],
            TrackEvent::On {
                f: 0.0,
                midi: 60.0,
                vel: 90.0,
                end: Some(48000.0)
            }
        ));
        let default_tracks = tracks(
            &[],
            &TrackOptions {
                track_count: 0,
                ..TrackOptions::default()
            },
            &[],
        );
        assert_eq!(default_tracks.len(), 4);
        assert_eq!(default_tracks[2].name, "Track 2");
    }
    #[test]
    fn sustained_player_and_same_pitch_tracks_keep_their_clock() {
        let mut a = on(30.0, 60.0);
        a.src = Some("loop".into());
        a.track = Some(0.0);
        a.inst = Some("rhodes".into());
        let mut b = a.clone();
        b.track = Some(1.0);
        b.inst = Some("organ".into());
        let events = vec![
            on(0.0, 60.0),
            LogEvent {
                f: Some(10.0),
                bend: Some(1.0),
                ..LogEvent::default()
            },
            LogEvent {
                f: Some(20.0),
                key_up: true,
                midi: Some(60.0),
                ..LogEvent::default()
            },
            a,
            b,
            off(40.0, 60.0),
        ];
        let tracks = tracks(
            &events,
            &TrackOptions {
                end: Some(100.0),
                ..TrackOptions::default()
            },
            &[
                Instrument {
                    id: "rhodes".into(),
                    name: "Rhodes".into(),
                    program: Some(4.0),
                },
                Instrument {
                    id: "organ".into(),
                    name: "Organ".into(),
                    program: Some(16.0),
                },
            ],
        );
        assert!(matches!(
            tracks[0].events[0],
            TrackEvent::On {
                end: Some(20.0),
                ..
            }
        ));
        assert_eq!(
            tracks[0].events.last(),
            Some(&TrackEvent::Bend { f: 40.0, bend: 0.0 })
        );
        assert!(matches!(
            tracks[1].events[0],
            TrackEvent::On {
                end: Some(100.0),
                ..
            }
        ));
        assert!(matches!(
            tracks[2].events[0],
            TrackEvent::On {
                end: Some(100.0),
                ..
            }
        ));
        assert_eq!(tracks[1].name, "Track 1 — Rhodes");
        assert_eq!(tracks[2].program, Some(16.0));
    }
    #[test]
    fn native_midi_header_empty_conductor_and_keys() {
        let bytes = midi(&MidiOptions::default());
        assert_eq!(&bytes[..14], b"MThd\0\0\0\x06\0\x01\0\x01\x03\xc0");
        assert_eq!(&bytes[bytes.len() - 4..], &[0, 255, 47, 0]);
        assert_eq!(key_signature(-3.0, "minor").unwrap().name, "A minor");
        assert_eq!(key_signature(0.0, "minor").unwrap().sf, -3.0);
        assert!(key_signature(0.5, "major").is_none());
    }
    #[test]
    fn native_pack_is_the_same_encoder_and_existing_handoff_schema() {
        let take = Take {
            midi_events: vec![on(0.0, 60.0), off(24000.0, 60.0)],
            bpm: Some(96.0),
            id: Some("take".into()),
            recorded: "2026-10-03T22:00:00.000Z".into(),
            ..Take::default()
        };
        let session = SessionInfo {
            voice: serde_json::json!({"id":"rhodes","name":"Rhodes"}),
            ..SessionInfo::default()
        };
        let packed = pack(
            &take,
            &session,
            &PackOptions {
                rate: 48000.0,
                frames: 48000.0,
                offset: 0.0,
                base: "Idea".into(),
                release: None,
                format: 1.0,
                track_count: 2,
            },
            &[],
        );
        assert_eq!(
            packed.midi,
            midi_file(
                &take,
                &session,
                &MidiFileOptions {
                    frames: Some(48000.0),
                    name: "Idea".into(),
                    ..MidiFileOptions::default()
                },
                &[]
            )
        );
        assert_eq!(
            packed.names,
            ["Idea mix.wav", "Idea.mid", "session.json", "README.txt"]
        );
        assert_eq!(packed.manifest.midi.tracks[0].notes, 1);
        assert_eq!(packed.manifest.take.mode, "sound");
        assert!(packed.readme.contains("96 BPM in 4/4"));
        assert!(packed.manifest_json().unwrap().ends_with("\n"));
    }
}
