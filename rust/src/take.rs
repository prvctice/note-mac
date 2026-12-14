//! Take metadata and derived names. Media, PCM and opaque metadata remain owned
//! by the host. Native callers use these typed values and supply local calendar
//! components only when an operation requests them; no clock is read here.
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::collections::BTreeMap;

pub const SCHEMA: u32 = 2;
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Field {
    Id,
    CreatedAt,
    Name,
    Scene,
    Mode,
    ContainerLabel,
    ContainerExt,
    Duration,
    Stamp,
    Bpm,
    Session,
    MidiEvents,
    PcmStats,
    Downloaded,
}
pub const FIELDS: [Field; 14] = [
    Field::Id,
    Field::CreatedAt,
    Field::Name,
    Field::Scene,
    Field::Mode,
    Field::ContainerLabel,
    Field::ContainerExt,
    Field::Duration,
    Field::Stamp,
    Field::Bpm,
    Field::Session,
    Field::MidiEvents,
    Field::PcmStats,
    Field::Downloaded,
];
impl Field {
    pub fn name(self) -> &'static str {
        match self {
            Self::Id => "id",
            Self::CreatedAt => "createdAt",
            Self::Name => "name",
            Self::Scene => "scene",
            Self::Mode => "mode",
            Self::ContainerLabel => "containerLabel",
            Self::ContainerExt => "containerExt",
            Self::Duration => "duration",
            Self::Stamp => "stamp",
            Self::Bpm => "bpm",
            Self::Session => "session",
            Self::MidiEvents => "midiEvents",
            Self::PcmStats => "pcmStats",
            Self::Downloaded => "downloaded",
        }
    }
}
/// Opaque values are resolved by the host after a command. Reference identity is
/// part of the stored-field API; this module never serializes a media payload.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HostReference {
    pub id: u32,
    pub truthy: bool,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "camelCase")]
pub enum FieldValue {
    #[default]
    Undefined,
    Null,
    Bool(bool),
    Number(#[serde(with = "wire_number")] f64),
    /// UTF-16 units preserve the existing 80-unit filename boundary exactly.
    Text(Vec<u16>),
    Reference(HostReference),
    List(Vec<FieldValue>),
    Object(Vec<(String, FieldValue)>),
}
impl FieldValue {
    pub fn text(value: &str) -> Self {
        Self::Text(value.encode_utf16().collect())
    }
    pub fn truthy(&self) -> bool {
        match self {
            Self::Undefined | Self::Null => false,
            Self::Bool(v) => *v,
            Self::Number(v) => *v != 0.0 && !v.is_nan(),
            Self::Text(v) => !v.is_empty(),
            Self::Reference(v) => v.truthy,
            _ => true,
        }
    }
    fn text_is(&self, value: &str) -> bool {
        matches!(self,Self::Text(v) if v.iter().copied().eq(value.encode_utf16()))
    }
    fn number(&self) -> f64 {
        match self {
            Self::Number(n) => *n,
            Self::Null => 0.0,
            Self::Bool(v) => {
                if *v {
                    1.0
                } else {
                    0.0
                }
            }
            Self::Text(v) => {
                let s = String::from_utf16_lossy(v);
                let s = s.trim();
                if s.is_empty() {
                    0.0
                } else {
                    s.parse().unwrap_or(f64::NAN)
                }
            }
            _ => f64::NAN,
        }
    }
    fn text_units(&self) -> Option<&[u16]> {
        if let Self::Text(v) = self {
            Some(v)
        } else {
            None
        }
    }
}
mod wire_number {
    use serde::{Deserialize, Deserializer, Serializer};
    pub fn serialize<S: Serializer>(value: &f64, serializer: S) -> Result<S::Ok, S::Error> {
        let s = if value.is_nan() {
            "NaN".into()
        } else if *value == f64::INFINITY {
            "Infinity".into()
        } else if *value == f64::NEG_INFINITY {
            "-Infinity".into()
        } else {
            value.to_string()
        };
        serializer.serialize_str(&s)
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<f64, D::Error> {
        let s = String::deserialize(deserializer)?;
        s.parse().map_err(serde::de::Error::custom)
    }
}
// Stored key names only determine whitelist membership. UTF-16 on the wire also
// accepts malformed legacy JS keys; replacement units can never match ASCII fields.
mod wire_keys {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};
    pub fn serialize<S: Serializer>(keys: &[String], serializer: S) -> Result<S::Ok, S::Error> {
        keys.iter()
            .map(|key| key.encode_utf16().collect::<Vec<_>>())
            .collect::<Vec<_>>()
            .serialize(serializer)
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Vec<String>, D::Error> {
        Ok(Vec::<Vec<u16>>::deserialize(deserializer)?
            .iter()
            .map(|key| String::from_utf16_lossy(key))
            .collect())
    }
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Facts {
    pub stamp_file: FieldValue,
    pub stamp_label: FieldValue,
    pub midi_array: bool,
    pub session_rate: FieldValue,
    pub stats_rate: FieldValue,
    pub stats_frames: FieldValue,
    pub pcm_rate: FieldValue,
    /// Chunk lengths only, never PCM sample data. Some(empty) is a loaded empty take.
    pub pcm_lengths: Option<Vec<f64>>,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Take {
    pub fields: BTreeMap<Field, FieldValue>,
    pub facts: Facts,
    pub present: bool,
    pub schema: FieldValue,
    #[serde(with = "wire_keys")]
    pub keys: Vec<String>,
}
impl Take {
    pub fn get(&self, field: Field) -> &FieldValue {
        self.fields.get(&field).unwrap_or(&FieldValue::Undefined)
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Stamp {
    pub label: String,
    pub file: String,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct LocalDate {
    #[serde(with = "wire_number")]
    pub year: f64,
    #[serde(with = "wire_number")]
    pub month: f64,
    #[serde(with = "wire_number")]
    pub day: f64,
    #[serde(with = "wire_number")]
    pub hour: f64,
    #[serde(with = "wire_number")]
    pub minute: f64,
    #[serde(with = "wire_number")]
    pub second: f64,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Record {
    pub schema: u32,
    pub fields: Vec<(Field, FieldValue)>,
}
impl Record {
    fn get(&self, field: Field) -> &FieldValue {
        self.fields
            .iter()
            .find(|(f, _)| *f == field)
            .map(|(_, v)| v)
            .unwrap_or(&FieldValue::Undefined)
    }
    fn put(&mut self, field: Field, value: FieldValue) {
        if let Some((_, v)) = self.fields.iter_mut().find(|(f, _)| *f == field) {
            *v = value;
        } else {
            self.fields.push((field, value));
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Command {
    Stamp { date: FieldValue },
    ToRecord,
    FromRecord,
    Stale,
    Rate,
    Frames,
    FileName { ext: FieldValue },
    Title,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "camelCase")]
pub enum Outcome {
    Value(FieldValue),
    Stamp(Stamp),
    Record(Record),
    DateRequired(FieldValue),
    TypeError(String),
}

fn number_text(n: f64) -> String {
    if n.is_nan() {
        "NaN".into()
    } else if n == f64::INFINITY {
        "Infinity".into()
    } else if n == f64::NEG_INFINITY {
        "-Infinity".into()
    } else if n == 0.0 {
        "0".into()
    } else {
        n.to_string()
    }
}
fn pad(n: f64) -> String {
    let s = number_text(n);
    if s.len() < 2 {
        format!("0{s}")
    } else {
        s
    }
}
pub fn stamp(date: LocalDate) -> Stamp {
    Stamp {
        label: format!(
            "{}:{}:{}",
            pad(date.hour),
            pad(date.minute),
            pad(date.second)
        ),
        file: format!(
            "{}{}{}-{}{}{}",
            number_text(date.year),
            pad(date.month),
            pad(date.day),
            pad(date.hour),
            pad(date.minute),
            pad(date.second)
        ),
    }
}
pub fn to_record(take: &Take) -> Record {
    let mut record = Record {
        schema: SCHEMA,
        fields: FIELDS
            .into_iter()
            .filter(|f| !matches!(take.get(*f), FieldValue::Undefined))
            .map(|f| (f, take.get(f).clone()))
            .collect(),
    };
    record.put(
        Field::Downloaded,
        FieldValue::Bool(take.get(Field::Downloaded).truthy()),
    );
    record
}
pub fn stale(take: &Take) -> bool {
    !take.present
        || !matches!(take.schema,FieldValue::Number(n) if n==SCHEMA as f64)
        || take
            .keys
            .iter()
            .any(|k| k != "schema" && !FIELDS.iter().any(|f| f.name() == k))
}
pub fn rate(take: &Take) -> FieldValue {
    for value in [
        &take.facts.session_rate,
        &take.facts.stats_rate,
        &take.facts.pcm_rate,
    ] {
        if value.truthy() {
            return value.clone();
        }
    }
    FieldValue::Number(48000.0)
}
fn round(n: f64) -> f64 {
    if !n.is_finite() || n == 0.0 {
        return n;
    }
    let base = n.floor();
    let rounded = base + if n - base >= 0.5 { 1.0 } else { 0.0 };
    if rounded == 0.0 && n < 0.0 {
        -0.0
    } else {
        rounded
    }
}
pub fn frames(take: &Take) -> f64 {
    if let Some(lengths) = &take.facts.pcm_lengths {
        return lengths.iter().fold(0.0, |sum, length| sum + length);
    }
    if let FieldValue::Number(n) = take.facts.stats_frames {
        if n.is_finite() {
            return n;
        }
    }
    let duration = take.get(Field::Duration);
    round(
        if duration.truthy() {
            duration.number()
        } else {
            0.0
        } * rate(take).number(),
    )
}
fn stamp_value(stamp: Stamp) -> FieldValue {
    FieldValue::Object(vec![
        ("label".into(), FieldValue::text(&stamp.label)),
        ("file".into(), FieldValue::text(&stamp.file)),
    ])
}
fn js_space(c: u16) -> bool {
    matches!(c,0x0009..=0x000d|0x0020|0x00a0|0x1680|0x2000..=0x200a|0x2028|0x2029|0x202f|0x205f|0x3000|0xfeff)
}
fn clean_name(value: &FieldValue) -> Result<Vec<u16>, String> {
    if !value.truthy() {
        return Ok(Vec::new());
    }
    let Some(units) = value.text_units() else {
        return Err("take.name.replace is not a function".into());
    };
    let name: Vec<_> = units
        .iter()
        .map(|c| {
            if *c <= 31 || matches!(*c, 92 | 47 | 58 | 42 | 63 | 34 | 60 | 62 | 124) {
                45
            } else {
                *c
            }
        })
        .collect();
    let start = name
        .iter()
        .position(|c| !js_space(*c))
        .unwrap_or(name.len());
    let end = name
        .iter()
        .rposition(|c| !js_space(*c))
        .map_or(start, |i| i + 1);
    Ok(name[start..end].iter().copied().take(80).collect())
}
fn concat_value(value: &FieldValue) -> Vec<u16> {
    match value {
        FieldValue::Text(v) => v.clone(),
        FieldValue::Number(n) => number_text(*n).encode_utf16().collect(),
        FieldValue::Bool(v) => v.to_string().encode_utf16().collect(),
        FieldValue::Null => "null".encode_utf16().collect(),
        FieldValue::Undefined => "undefined".encode_utf16().collect(),
        _ => "[object Object]".encode_utf16().collect(),
    }
}
fn uppercase(units: &[u16]) -> Vec<u16> {
    let mut out = Vec::new();
    for item in char::decode_utf16(units.iter().copied()) {
        match item {
            Ok(c) => {
                for upper in c.to_uppercase() {
                    let mut buffer = [0; 2];
                    out.extend_from_slice(upper.encode_utf16(&mut buffer));
                }
            }
            Err(error) => out.push(error.unpaired_surrogate()),
        }
    }
    out
}
/// A date request suspends only the platform-dependent calendar lookup. Calling
/// execute again with those components completes the same deterministic command.
pub fn execute(command: &Command, take: &Take, date: Option<LocalDate>) -> Outcome {
    let request = || Outcome::DateRequired(take.get(Field::CreatedAt).clone());
    match command {
        Command::Stamp { date: input } => date
            .map(|d| Outcome::Stamp(stamp(d)))
            .unwrap_or_else(|| Outcome::DateRequired(input.clone())),
        Command::ToRecord => Outcome::Record(to_record(take)),
        Command::Stale => Outcome::Value(FieldValue::Bool(stale(take))),
        Command::Rate => Outcome::Value(rate(take)),
        Command::Frames => Outcome::Value(FieldValue::Number(frames(take))),
        Command::FromRecord => {
            let mut record = to_record(take);
            if !take.facts.midi_array {
                record.put(Field::MidiEvents, FieldValue::List(Vec::new()));
            }
            if !record.get(Field::Stamp).truthy() || !take.facts.stamp_file.truthy() {
                let Some(date) = date else {
                    return request();
                };
                record.put(Field::Stamp, stamp_value(stamp(date)));
            }
            if !record.get(Field::ContainerExt).truthy() {
                let ext = match record.get(Field::ContainerLabel) {
                    v if v.text_is("MP4") => ".mp4",
                    v if v.text_is("M4A") => ".m4a",
                    _ => ".webm",
                };
                record.put(Field::ContainerExt, FieldValue::text(ext));
            }
            if !record.get(Field::ContainerLabel).truthy() {
                let Some(ext) = record.get(Field::ContainerExt).text_units() else {
                    return Outcome::TypeError("take.containerExt.slice is not a function".into());
                };
                record.put(
                    Field::ContainerLabel,
                    FieldValue::Text(uppercase(ext.get(1..).unwrap_or(&[]))),
                );
            }
            Outcome::Record(record)
        }
        Command::FileName { ext } => {
            let mut name = match clean_name(take.get(Field::Name)) {
                Ok(v) => v,
                Err(e) => return Outcome::TypeError(e),
            };
            if name.is_empty() {
                name.extend("note-".encode_utf16());
                if take.facts.stamp_file.truthy() {
                    name.extend(concat_value(&take.facts.stamp_file));
                } else {
                    let Some(date) = date else {
                        return request();
                    };
                    name.extend(stamp(date).file.encode_utf16());
                }
            }
            if ext.truthy() {
                name.extend(concat_value(ext));
            }
            Outcome::Value(FieldValue::Text(name))
        }
        Command::Title => {
            if take.get(Field::Name).truthy() {
                return Outcome::Value(take.get(Field::Name).clone());
            }
            let mut out: Vec<u16> = if take.get(Field::Mode).text_is("video") {
                "Film "
            } else {
                "Sound "
            }
            .encode_utf16()
            .collect();
            if take.facts.stamp_label.truthy() {
                out.extend(concat_value(&take.facts.stamp_label));
            } else {
                let Some(date) = date else {
                    return request();
                };
                out.extend(stamp(date).label.encode_utf16());
            }
            Outcome::Value(FieldValue::Text(out))
        }
    }
}

// JSON allocation is a browser boundary only; native callers use execute above.
#[derive(Deserialize)]
struct Request {
    command: Command,
    take: Take,
    date: Option<LocalDate>,
}
#[derive(Default)]
struct Buffer {
    input: Vec<u8>,
    output: Vec<u8>,
}
#[derive(Default)]
struct Registry {
    next: u32,
    buffers: BTreeMap<u32, Buffer>,
}
thread_local! {static BUFFERS:RefCell<Registry>=RefCell::new(Registry::default());}
fn with_buffer<T: Default>(id: u32, f: impl FnOnce(&mut Buffer) -> T) -> T {
    BUFFERS.with(|r| {
        r.borrow_mut()
            .buffers
            .get_mut(&id)
            .map(f)
            .unwrap_or_default()
    })
}
#[no_mangle]
pub extern "C" fn note_take_version() -> u32 {
    1
}
#[no_mangle]
pub extern "C" fn note_take_new(len: u32) -> u32 {
    BUFFERS.with(|r| {
        let mut r = r.borrow_mut();
        r.next = r.next.checked_add(1).expect("take buffer ID exhausted");
        let id = r.next;
        r.buffers.insert(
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
pub extern "C" fn note_take_input(id: u32) -> usize {
    with_buffer(id, |b| b.input.as_mut_ptr() as usize)
}
#[no_mangle]
pub extern "C" fn note_take_output(id: u32) -> usize {
    with_buffer(id, |b| b.output.as_ptr() as usize)
}
#[no_mangle]
pub extern "C" fn note_take_output_len(id: u32) -> usize {
    with_buffer(id, |b| b.output.len())
}
#[no_mangle]
pub extern "C" fn note_take_run(id: u32) -> u32 {
    with_buffer(id, |b| {
        let Ok(r) = serde_json::from_slice::<Request>(&b.input) else {
            return 0;
        };
        let Ok(out) = serde_json::to_vec(&execute(&r.command, &r.take, r.date)) else {
            return 0;
        };
        b.output = out;
        1
    })
}
#[no_mangle]
pub extern "C" fn note_take_free(id: u32) {
    BUFFERS.with(|r| {
        r.borrow_mut().buffers.remove(&id);
    });
}
#[no_mangle]
pub extern "C" fn note_take_live_buffers() -> usize {
    BUFFERS.with(|r| r.borrow().buffers.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn date() -> LocalDate {
        LocalDate {
            year: 2026.0,
            month: 10.0,
            day: 3.0,
            hour: 9.0,
            minute: 4.0,
            second: 5.0,
        }
    }
    #[test]
    fn calendar_is_host_supplied_and_record_is_whitelisted() {
        let mut take = Take {
            present: true,
            ..Take::default()
        };
        take.fields.insert(Field::Id, FieldValue::text("a"));
        take.fields.insert(
            Field::Session,
            FieldValue::Reference(HostReference {
                id: 4,
                truthy: true,
            }),
        );
        assert_eq!(
            stamp(date()),
            Stamp {
                label: "09:04:05".into(),
                file: "20261003-090405".into()
            }
        );
        let result = to_record(&take);
        assert_eq!(result.schema, 2);
        assert_eq!(result.get(Field::Session), take.get(Field::Session));
        assert_eq!(result.get(Field::Downloaded), &FieldValue::Bool(false));
        assert!(matches!(
            execute(&Command::FromRecord, &take, None),
            Outcome::DateRequired(_)
        ));
        assert!(matches!(
            execute(&Command::FromRecord, &take, Some(date())),
            Outcome::Record(_)
        ));
    }
    #[test]
    fn loaded_pcm_then_statistics_then_clock_own_frame_precedence() {
        let mut take = Take::default();
        take.fields.insert(Field::Duration, FieldValue::Number(2.5));
        take.facts.pcm_rate = FieldValue::Number(8000.0);
        assert_eq!(frames(&take), 20000.0);
        take.facts.stats_frames = FieldValue::Number(12.0);
        assert_eq!(frames(&take), 12.0);
        take.facts.pcm_lengths = Some(vec![4.0, 9.0]);
        assert_eq!(frames(&take), 13.0);
        take.facts.pcm_lengths = Some(vec![]);
        assert_eq!(frames(&take), 0.0);
    }
    #[test]
    fn filenames_keep_the_browser_utf16_slice() {
        let mut take = Take::default();
        let mut name = vec![65; 79];
        name.extend([0xd83e, 0xdd86]);
        take.fields.insert(Field::Name, FieldValue::Text(name));
        let result = execute(
            &Command::FileName {
                ext: FieldValue::text(".wav"),
            },
            &take,
            None,
        );
        let Outcome::Value(FieldValue::Text(name)) = result else {
            panic!("text expected")
        };
        assert_eq!(&name[79..], &[0xd83e, 46, 119, 97, 118]);
    }
}
