//! A Standard MIDI File as a new song ([`to_song`]): File → Import MIDI file…
//! ([`super::parse`] reads a file as one score, for the audition tools and the
//! export tests).
//!
//! - Format 0 or 1, beat timing (PPQ); the same byte reader and limits as
//!   [`super::parse`].
//! - The tempo is the file's first tempo event (120 without one), within
//!   the transport's range; a tempo that changes later is said, and the song
//!   keeps the first.
//! - Each part is a MIDI track's notes on one channel (a format 0 file's
//!   channels are its parts), in the file's order. The first
//!   [`TRACK_COUNT`] parts become the song's tracks, each on the stock
//!   Studio Piano; the rest are named in [`MidiSong::left_out`], never dropped
//!   silently.
//! - Channel 10 (General MIDI drums) is named there too: NOTE's drums are a
//!   step pattern on a kit of its own, and a free drum part has no faithful
//!   place in it yet.
use crate::loop_format::EDITING_VERSION;
use crate::signature::TimeSignature;
use super::{Error, Reader, MAX_BYTES, MAX_EVENTS};
use crate::config::TRACK_COUNT;
use crate::loop_format::MAX_BEATS;
use crate::transport::{TEMPO_MAX, TEMPO_MIN};
use serde_json::{json, Value};

/// The instrument each imported track plays: the stock Studio Piano, as a track
/// added to a song starts on.
pub const TRACK_INSTRUMENT: &str = "note-overtone";

/// A MIDI file as a song.
#[derive(Clone, Debug, PartialEq)]
pub struct MidiSong {
    /// The song as NOTE stores it (`bpm` included), ready to keep.
    pub document: Value,
    pub bpm: f64,
    /// The file's tempo changed after its first tempo (the song keeps the first).
    pub tempo_changes: bool,
    /// What the song does not have, each in a few words: parts past the
    /// tracks, and the drums.
    pub left_out: Vec<String>,
}

/// One note as read: its part, pitch, start and end in ticks, velocity.
struct Heard {
    part: usize,
    midi: u8,
    on: u64,
    off: u64,
    velocity: u8,
}
/// A part: a MIDI track's notes on one channel.
struct Part {
    track: usize,
    channel: u8,
    name: Option<String>,
}

/// Read `bytes` (a Standard MIDI File) as a new song.
pub fn to_song(bytes: &[u8]) -> Result<MidiSong, Error> {
    if bytes.len() > MAX_BYTES {
        return Err(Error::TooLarge);
    }
    let mut reader = Reader { bytes, pos: 0, limit: bytes.len() };
    if reader.tag()? != *b"MThd" {
        return Err(Error::Damaged);
    }
    let header = reader.dword()? as usize;
    if header < 6 {
        return Err(Error::Damaged);
    }
    reader.need(header)?;
    let header_end = reader.pos + header;
    let format = reader.word()?;
    let tracks = reader.word()?;
    let division = reader.word()?;
    if format > 1 || tracks == 0 || (format == 0 && tracks != 1) {
        return Err(Error::UnsupportedFormat);
    }
    if division == 0 || division & 0x8000 != 0 {
        return Err(Error::UnsupportedTiming);
    }
    reader.pos = header_end;

    let mut parts: Vec<Part> = Vec::new();
    let mut notes: Vec<Heard> = Vec::new();
    let mut tempos: Vec<(u64, usize, u32)> = Vec::new();
    // The first time signature of the file, at its start.
    let mut meter: Option<TimeSignature> = None;
    let mut drum_notes = 0usize;
    let mut events = 0usize;
    for track in 0..usize::from(tracks) {
        reader.limit = bytes.len();
        if reader.tag()? != *b"MTrk" {
            return Err(Error::Damaged);
        }
        let length = reader.dword()? as usize;
        reader.need(length)?;
        reader.limit = reader.pos + length;
        let (mut tick, mut running, mut name) = (0u64, 0u8, None::<String>);
        // Notes sounding on this track: (channel, pitch) → (start, velocity), oldest first.
        let mut held: Vec<(u8, u8, u64, u8)> = Vec::new();
        let first_part = parts.len();
        while reader.pos < reader.limit {
            tick += u64::from(reader.vlq()?);
            let mut status = reader.byte()?;
            if status < 128 {
                if running == 0 {
                    return Err(Error::Damaged);
                }
                reader.pos -= 1;
                status = running;
            }
            if status == 255 {
                running = 0;
                let kind = reader.byte()?;
                let size = reader.vlq()? as usize;
                reader.need(size)?;
                let data = &bytes[reader.pos..reader.pos + size];
                match kind {
                    88 if size >= 2 && tick == 0 && meter.is_none() && data[1] < 8 => {
                        meter = TimeSignature::new(data[0], 1 << data[1]);
                    }
                    81 if size == 3 => {
                        let tempo = u32::from(data[0]) << 16 | u32::from(data[1]) << 8 | u32::from(data[2]);
                        if tempo == 0 {
                            return Err(Error::Damaged);
                        }
                        tempos.push((tick, track, tempo));
                    }
                    3 if name.is_none() => {
                        let text: String = String::from_utf8_lossy(data).chars().filter(|c| !c.is_control()).collect();
                        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
                        if !text.is_empty() {
                            name = Some(text.chars().take(40).collect());
                        }
                    }
                    _ => {}
                }
                reader.pos += size;
                if kind == 47 {
                    reader.pos = reader.limit;
                    break;
                }
                continue;
            }
            if status == 240 || status == 247 {
                running = 0;
                let size = reader.vlq()? as usize;
                reader.need(size)?;
                reader.pos += size;
                continue;
            }
            if status >= 240 {
                return Err(Error::Damaged);
            }
            running = status;
            let (kind, channel) = (status >> 4, status & 15);
            let a = reader.byte()?;
            let b = if kind == 12 || kind == 13 { 0 } else { reader.byte()? };
            if a > 127 || b > 127 {
                return Err(Error::Damaged);
            }
            let on = kind == 9 && b > 0;
            let off = kind == 8 || (kind == 9 && b == 0);
            if !on && !off {
                continue;
            }
            events += 1;
            if events > MAX_EVENTS {
                return Err(Error::TooManyEvents);
            }
            if channel == 9 {
                drum_notes += usize::from(on);
                continue;
            }
            if on {
                // A restrike of a sounding pitch ends the one before.
                if let Some(at) = held.iter().position(|h| h.0 == channel && h.1 == a) {
                    let (_, _, start, velocity) = held.remove(at);
                    notes.push(Heard { part: part_of(&mut parts, track, channel, first_part), midi: a, on: start, off: tick, velocity });
                }
                held.push((channel, a, tick, b));
            } else if let Some(at) = held.iter().position(|h| h.0 == channel && h.1 == a) {
                let (_, _, start, velocity) = held.remove(at);
                notes.push(Heard { part: part_of(&mut parts, track, channel, first_part), midi: a, on: start, off: tick, velocity });
            }
        }
        // A note never let go ends with its track.
        for (channel, midi, start, velocity) in held {
            notes.push(Heard { part: part_of(&mut parts, track, channel, first_part), midi, on: start, off: tick.max(start + 1), velocity });
        }
        for part in &mut parts[first_part..] {
            part.name = name.clone();
        }
    }

    // The tempo: the first tempo event of the file (by time, then track).
    tempos.sort_unstable_by_key(|&(tick, track, _)| (tick, track));
    let first = tempos.first().map_or(500_000, |t| t.2);
    let bpm = (60e6 / f64::from(first) * 1000.0).round() / 1000.0;
    let bpm = bpm.clamp(TEMPO_MIN, TEMPO_MAX);
    let tempo_changes = tempos.iter().any(|t| t.2 != first);

    // The parts in the file's order: the first TRACK_COUNT become tracks.
    let kept = parts.len().min(TRACK_COUNT);
    if kept == 0 {
        return Err(Error::NoPlayableNotes);
    }
    let division = f64::from(division);
    let beat = |tick: u64| tick as f64 / division;
    let end = notes.iter().filter(|n| n.part < kept).map(|n| beat(n.off)).fold(0.0, f64::max);
    if end > MAX_BEATS {
        return Err(Error::TooLong);
    }
    // The song's length is whole bars.
    let meter = meter.unwrap_or_default();
    let bar = meter.bar();
    let length = ((end / bar).ceil() * bar).clamp(bar, MAX_BEATS);
    let mut layers: Vec<Value> = Vec::new();
    let mut id = 0u64;
    for part in 0..kept {
        let mut these: Vec<&Heard> = notes.iter().filter(|n| n.part == part).collect();
        these.sort_by_key(|n| (n.on, n.midi));
        let notes: Vec<Value> = these
            .into_iter()
            .map(|n| {
                id += 1;
                let duration = (beat(n.off) - beat(n.on)).max(1.0 / division);
                json!({"id": id, "midi": n.midi, "velocity": (f64::from(n.velocity) / 127.0 * 1000.0).round() / 1000.0,
                    "beat": beat(n.on), "duration": duration})
            })
            .collect();
        layers.push(json!({"track": part, "notes": notes}));
    }
    let mut document = json!({
        "version": 2,
        "length": length,
        "tracks": kept,
        "layers": layers,
        "muted": vec![false; kept],
        "soloed": vec![false; kept],
        "quantize": vec![0; kept],
        "instruments": vec![TRACK_INSTRUMENT; kept],
        "bpm": bpm,
    });
    if !meter.is_common() {
        document["version"] = json!(EDITING_VERSION);
        document["meter"] = json!(meter);
    }
    let mut left_out: Vec<String> = parts[kept..]
        .iter()
        .map(|p| match &p.name {
            Some(name) => format!("{name} (channel {})", p.channel + 1),
            None => format!("track {}, channel {}", p.track + 1, p.channel + 1),
        })
        .collect();
    if drum_notes > 0 {
        left_out.push("the drums (channel 10)".into());
    }
    Ok(MidiSong { document, bpm, tempo_changes, left_out })
}

/// The part for `channel` of MIDI track `track` (made the first time it
/// has a note).
fn part_of(parts: &mut Vec<Part>, track: usize, channel: u8, first: usize) -> usize {
    if let Some(at) = parts[first..].iter().position(|p| p.channel == channel) {
        return first + at;
    }
    parts.push(Part { track, channel, name: None });
    parts.len() - 1
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::loop_format::sanitize;

    /// A format 1 file: a tempo track, then `parts` tracks (name, channel, notes as (beat, pitch, beats)).
    fn smf(bpm: f64, parts: &[(&str, u8, &[(f64, u8, f64)])]) -> Vec<u8> {
        const PPQ: u16 = 480;
        let vlq = |mut v: u32, out: &mut Vec<u8>| {
            let mut stack = vec![(v & 127) as u8];
            v >>= 7;
            while v > 0 {
                stack.push((v & 127) as u8 | 128);
                v >>= 7;
            }
            out.extend(stack.into_iter().rev());
        };
        let chunk = |body: Vec<u8>| {
            let mut out = b"MTrk".to_vec();
            out.extend_from_slice(&(body.len() as u32).to_be_bytes());
            out.extend(body);
            out
        };
        let mut file = b"MThd".to_vec();
        file.extend_from_slice(&6u32.to_be_bytes());
        file.extend_from_slice(&1u16.to_be_bytes());
        file.extend_from_slice(&(parts.len() as u16 + 1).to_be_bytes());
        file.extend_from_slice(&PPQ.to_be_bytes());
        let tempo = (60e6 / bpm).round() as u32;
        let mut first = vec![0, 255, 81, 3];
        first.extend_from_slice(&tempo.to_be_bytes()[1..]);
        first.extend([0, 255, 47, 0]);
        file.extend(chunk(first));
        for (name, channel, notes) in parts {
            let mut body = vec![0, 255, 3, name.len() as u8];
            body.extend(name.bytes());
            let mut events: Vec<(u32, u8, u8, u8)> = Vec::new();
            for &(beat, pitch, beats) in *notes {
                events.push(((beat * f64::from(PPQ)) as u32, 0x90 | channel, pitch, 100));
                events.push((((beat + beats) * f64::from(PPQ)) as u32, 0x80 | channel, pitch, 0));
            }
            events.sort_by_key(|e| (e.0, e.1 & 0xf0 == 0x90));
            let mut at = 0;
            for (tick, status, a, b) in events {
                vlq(tick - at, &mut body);
                at = tick;
                body.extend([status, a, b]);
            }
            body.extend([0, 255, 47, 0]);
            file.extend(chunk(body));
        }
        file
    }

    #[test]
    fn a_time_signature_becomes_the_songs_and_is_written_back() {
        let mut file = smf(96.0, &[("Bass", 0, &[(0.0, 36, 1.0), (3.5, 43, 0.5)])]);
        // 7/8, at the start of the tempo track (its length grows by eight).
        let tempo_track = 14 + 8;
        file.splice(tempo_track..tempo_track, [0, 255, 88, 4, 7, 3, 12, 8]);
        let length = u32::from_be_bytes(file[18..22].try_into().unwrap()) + 8;
        file[18..22].copy_from_slice(&length.to_be_bytes());
        let song = to_song(&file).unwrap();
        assert_eq!(song.document["meter"], json!("7/8"));
        assert_eq!(song.document["length"], json!(7.0), "two bars of three and a half beats");
        let opened = crate::loop_format::sanitize_audio(&song.document, TRACK_COUNT).unwrap();
        assert_eq!(serde_json::to_value(&opened).unwrap()["meter"], json!("7/8"));
        let out = crate::session::midi(&crate::session::MidiOptions {
            signature: Some(TimeSignature::new(7, 8).unwrap()),
            ..Default::default()
        });
        assert!(out.windows(6).any(|w| w == [255, 88, 4, 7, 3, 12]), "7/8, a click an eighth");
    }

    #[test]
    fn a_midi_file_becomes_a_song_on_its_tracks() {
        let file = smf(96.0, &[("Bass", 0, &[(0.0, 36, 1.0), (2.0, 43, 0.5)]), ("Keys", 1, &[(0.5, 60, 2.0), (0.5, 64, 2.0)])]);
        let song = to_song(&file).unwrap();
        assert_eq!(song.bpm, 96.0);
        assert!(song.left_out.is_empty() && !song.tempo_changes);
        let doc = &song.document;
        assert_eq!(doc["length"], json!(4.0), "whole bars");
        assert_eq!(doc["instruments"], json!(["note-overtone", "note-overtone"]));
        assert_eq!(doc["layers"][0]["notes"][1], json!({"id": 2, "midi": 43, "velocity": 0.787, "beat": 2.0, "duration": 0.5}));
        assert_eq!(doc["layers"][1]["notes"].as_array().unwrap().len(), 2);
        let read = sanitize(doc, TRACK_COUNT).expect("NOTE reads it as a song");
        assert_eq!(read.layers.len(), 2);
    }

    #[test]
    fn parts_past_the_tracks_and_the_drums_are_named_not_dropped() {
        let one: &[(f64, u8, f64)] = &[(0.0, 60, 1.0)];
        let file = smf(120.0, &[("A", 0, one), ("B", 1, one), ("C", 2, one), ("D", 3, one), ("E", 4, one), ("F", 5, one), ("Strings", 6, one), ("Kit", 9, &[(0.0, 36, 0.25)])]);
        let song = to_song(&file).unwrap();
        assert_eq!(song.document["layers"].as_array().unwrap().len(), TRACK_COUNT);
        assert_eq!(song.left_out, vec!["Strings (channel 7)".to_owned(), "the drums (channel 10)".to_owned()]);
    }

    #[test]
    fn refusals_are_the_score_readers_words() {
        assert_eq!(to_song(b"not midi"), Err(Error::Damaged));
        let drums_only = smf(120.0, &[("Kit", 9, &[(0.0, 36, 0.25)])]);
        assert_eq!(to_song(&drums_only), Err(Error::NoPlayableNotes));
        let slow = to_song(&smf(20.0, &[("A", 0, &[(0.0, 60, 1.0)])])).unwrap();
        assert_eq!(slow.bpm, TEMPO_MIN, "within the transport's range");
    }
}
