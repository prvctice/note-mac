//! Standard MIDI File import into the shared score model (`demo::Score`).
//! The host supplies a bounded byte slice; no files, clocks or browser callbacks
//! participate in parsing. Track order and per-channel insertion order matter.
//!
//! [`song`]: the same file as a new song of its own (File → Import MIDI file…).
mod song;
pub use song::{to_song, MidiSong, TRACK_INSTRUMENT};
use crate::demo::{Score, ScoreEvent};
use serde::ser::{Serialize, SerializeSeq, SerializeStruct, Serializer};

pub const MAX_BYTES: usize = 5 * 1024 * 1024;
pub const MAX_EVENTS: usize = 200_000;
pub const MAX_SECONDS: f64 = 1800.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Damaged,
    TooLarge,
    UnsupportedFormat,
    UnsupportedTiming,
    TooManyEvents,
    TooLong,
    NoPlayableNotes,
}
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Damaged => "This MIDI file is damaged or unsupported.",
            Self::TooLarge => "Choose a MIDI file smaller than 5 MB.",
            Self::UnsupportedFormat => "Choose a standard type 0 or type 1 MIDI file.",
            Self::UnsupportedTiming => "Choose a MIDI file with musical beat timing (PPQ).",
            Self::TooManyEvents => "This MIDI has too many events. Try a shorter arrangement.",
            Self::TooLong => "Choose a MIDI arrangement under 30 minutes.",
            Self::NoPlayableNotes => "No playable notes found. Choose a MIDI with melodic tracks.",
        })
    }
}
impl std::error::Error for Error {}

/// `score` feeds `demo::Sequencer` directly. Import metadata remains available
/// to a native host without inventing a second score or playback model.
#[derive(Clone, Debug)]
pub struct ImportedScore {
    pub score: Score,
    pub variable_tempo: bool,
    pub drums: bool,
}
impl Serialize for ImportedScore {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        struct Events<'a>(&'a [ScoreEvent]);
        impl Serialize for Events<'_> {
            fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                let mut out = serializer.serialize_seq(Some(self.0.len()))?;
                for e in self.0 {
                    out.serialize_element(&(e.beat, u8::from(e.on), e.midi, e.velocity))?;
                }
                out.end()
            }
        }
        let mut out = serializer.serialize_struct("ImportedScore", 7)?;
        out.serialize_field("bpm", &self.score.bpm)?;
        out.serialize_field("meter", &self.score.meter)?;
        out.serialize_field("loopBeats", &self.score.loop_beats)?;
        out.serialize_field("events", &Events(&self.score.events))?;
        out.serialize_field("imported", &true)?;
        out.serialize_field("variableTempo", &self.variable_tempo)?;
        out.serialize_field("drums", &self.drums)?;
        out.end()
    }
}

struct Reader<'a> {
    bytes: &'a [u8],
    pos: usize,
    limit: usize,
}
impl Reader<'_> {
    fn need(&self, count: usize) -> Result<(), Error> {
        if count > self.limit.saturating_sub(self.pos) {
            Err(Error::Damaged)
        } else {
            Ok(())
        }
    }
    fn byte(&mut self) -> Result<u8, Error> {
        self.need(1)?;
        let value = self.bytes[self.pos];
        self.pos += 1;
        Ok(value)
    }
    fn word(&mut self) -> Result<u16, Error> {
        self.need(2)?;
        let value = u16::from_be_bytes([self.bytes[self.pos], self.bytes[self.pos + 1]]);
        self.pos += 2;
        Ok(value)
    }
    fn dword(&mut self) -> Result<u32, Error> {
        self.need(4)?;
        let value = u32::from_be_bytes(self.bytes[self.pos..self.pos + 4].try_into().unwrap());
        self.pos += 4;
        Ok(value)
    }
    fn tag(&mut self) -> Result<[u8; 4], Error> {
        Ok([self.byte()?, self.byte()?, self.byte()?, self.byte()?])
    }
    fn vlq(&mut self) -> Result<u32, Error> {
        let mut value = 0;
        for _ in 0..4 {
            let byte = self.byte()?;
            value = value * 128 + u32::from(byte & 127);
            if byte & 128 == 0 {
                return Ok(value);
            }
        }
        Err(Error::Damaged)
    }
}
#[derive(Clone, Copy)]
enum Event {
    Tempo(u32),
    Meter { numerator: u8, denominator: u8 },
    Channel { kind: u8, channel: u8, a: u8, b: u8 },
}
struct RawEvent {
    tick: u64,
    order: usize,
    event: Event,
}
#[derive(Default)]
struct Channel {
    // These ordered sets are at most 128 entries each. Sorted/BTree sets would
    // change same-time final/controller releases compared with the browser.
    held: Vec<u8>,
    sustained: Vec<u8>,
    pedal: bool,
}
fn remove(set: &mut Vec<u8>, pitch: u8) -> bool {
    if let Some(index) = set.iter().position(|p| *p == pitch) {
        set.remove(index);
        true
    } else {
        false
    }
}
fn release(
    channel: &mut Channel,
    pitch: u8,
    time: f64,
    counts: &mut [u16; 128],
    events: &mut Vec<ScoreEvent>,
) {
    if !remove(&mut channel.held, pitch) && !remove(&mut channel.sustained, pitch) {
        return;
    }
    remove(&mut channel.sustained, pitch);
    let count = &mut counts[usize::from(pitch)];
    *count = (*count).max(1) - 1;
    if *count == 0 {
        events.push(ScoreEvent {
            beat: time,
            on: false,
            midi: f64::from(pitch),
            velocity: 0.0,
        });
    }
}
fn release_all(
    channel: &mut Channel,
    time: f64,
    counts: &mut [u16; 128],
    events: &mut Vec<ScoreEvent>,
) {
    // The two sets are disjoint: note-off moves held to sustained, while a
    // restrike releases either membership before inserting held again.
    while let Some(&pitch) = channel.held.first() {
        release(channel, pitch, time, counts, events);
    }
    while let Some(&pitch) = channel.sustained.first() {
        release(channel, pitch, time, counts, events);
    }
}

pub fn parse(bytes: &[u8]) -> Result<ImportedScore, Error> {
    if bytes.len() > MAX_BYTES {
        return Err(Error::TooLarge);
    }
    let mut reader = Reader {
        bytes,
        pos: 0,
        limit: bytes.len(),
    };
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
    let mut raw = Vec::new();
    let mut end_tick = 0;
    let mut drums = false;
    for _ in 0..tracks {
        reader.limit = bytes.len();
        if reader.tag()? != *b"MTrk" {
            return Err(Error::Damaged);
        }
        let length = reader.dword()? as usize;
        reader.need(length)?;
        reader.limit = reader.pos + length;
        let mut tick = 0u64;
        let mut running = 0;
        while reader.pos < reader.limit {
            tick += u64::from(reader.vlq()?);
            end_tick = end_tick.max(tick);
            let mut status = reader.byte()?;
            if status < 128 {
                if running == 0 {
                    return Err(Error::Damaged);
                }
                reader.pos -= 1;
                status = running;
            }
            let event = if status == 255 {
                running = 0;
                let kind = reader.byte()?;
                let size = reader.vlq()? as usize;
                reader.need(size)?;
                let event = if kind == 81 && size == 3 {
                    let pos = reader.pos;
                    let tempo = u32::from(bytes[pos]) * 65536
                        + u32::from(bytes[pos + 1]) * 256
                        + u32::from(bytes[pos + 2]);
                    if tempo == 0 {
                        return Err(Error::Damaged);
                    }
                    Some(Event::Tempo(tempo))
                } else if kind == 88 && size >= 2 {
                    Some(Event::Meter {
                        numerator: bytes[reader.pos],
                        denominator: bytes[reader.pos + 1],
                    })
                } else {
                    None
                };
                reader.pos += size;
                if kind == 47 {
                    // End-of-track ignores any remaining bytes in this chunk,
                    // regardless of its declared meta length, as before.
                    reader.pos = reader.limit;
                    break;
                }
                event
            } else if status == 240 || status == 247 {
                running = 0;
                let size = reader.vlq()? as usize;
                reader.need(size)?;
                reader.pos += size;
                None
            } else {
                if status >= 240 {
                    return Err(Error::Damaged);
                }
                running = status;
                let kind = status >> 4;
                let channel = status & 15;
                let a = reader.byte()?;
                let b = if kind == 12 || kind == 13 {
                    0
                } else {
                    reader.byte()?
                };
                if a > 127 || b > 127 {
                    return Err(Error::Damaged);
                }
                if channel == 9 {
                    drums |= kind == 9 && b != 0;
                    continue;
                }
                if kind == 8 || kind == 9 || (kind == 11 && [64, 120, 123].contains(&a)) {
                    Some(Event::Channel {
                        kind,
                        channel,
                        a,
                        b,
                    })
                } else {
                    None
                }
            };
            if let Some(event) = event {
                raw.push(RawEvent {
                    tick,
                    order: raw.len(),
                    event,
                });
            }
            if raw.len() > MAX_EVENTS {
                return Err(Error::TooManyEvents);
            }
        }
    }
    raw.sort_unstable_by_key(|e| (e.tick, e.order));
    let mut tempo = 500_000;
    let mut initial_tempo = 500_000;
    let mut last_tick = 0;
    let mut seconds = 0.0;
    let mut variable_tempo = false;
    let mut meter = 4;
    let mut events = Vec::new();
    let mut channels: [Channel; 16] = std::array::from_fn(|_| Channel::default());
    let mut counts = [0; 128];
    for raw in raw {
        seconds += (raw.tick - last_tick) as f64 * f64::from(tempo) / f64::from(division) / 1e6;
        last_tick = raw.tick;
        if seconds > MAX_SECONDS {
            return Err(Error::TooLong);
        }
        match raw.event {
            Event::Tempo(value) => {
                if raw.tick == 0 {
                    initial_tempo = value;
                } else if tempo != value {
                    variable_tempo = true;
                }
                tempo = value;
            }
            Event::Meter {
                numerator,
                denominator,
            } => {
                if raw.tick == 0 && denominator == 2 && numerator != 0 {
                    meter = numerator;
                } else {
                    variable_tempo = true;
                }
            }
            Event::Channel {
                kind,
                channel,
                a,
                b,
            } => {
                let channel = &mut channels[usize::from(channel)];
                if kind == 11 {
                    if a == 64 {
                        channel.pedal = b >= 64;
                        if !channel.pedal {
                            while let Some(&pitch) = channel.sustained.first() {
                                release(channel, pitch, seconds, &mut counts, &mut events);
                            }
                        }
                    } else {
                        release_all(channel, seconds, &mut counts, &mut events);
                    }
                } else if kind == 9 && b != 0 {
                    release(channel, a, seconds, &mut counts, &mut events);
                    channel.held.push(a);
                    counts[usize::from(a)] += 1;
                    events.push(ScoreEvent {
                        beat: seconds,
                        on: true,
                        midi: f64::from(a),
                        velocity: f64::from(b) / 127.0,
                    });
                } else if channel.held.contains(&a) {
                    if channel.pedal {
                        remove(&mut channel.held, a);
                        channel.sustained.push(a);
                    } else {
                        release(channel, a, seconds, &mut counts, &mut events);
                    }
                }
            }
        }
    }
    let duration =
        seconds + (end_tick - last_tick) as f64 * f64::from(tempo) / f64::from(division) / 1e6;
    if duration > MAX_SECONDS {
        return Err(Error::TooLong);
    }
    for channel in &mut channels {
        release_all(channel, duration, &mut counts, &mut events);
    }
    if !events.iter().any(|e| e.on) || duration <= 0.0 {
        return Err(Error::NoPlayableNotes);
    }
    let bpm = 60_000_000.0 / f64::from(initial_tempo);
    for event in &mut events {
        event.beat *= bpm / 60.0;
    }
    Ok(ImportedScore {
        score: Score {
            bpm,
            meter: (!variable_tempo).then_some(f64::from(meter)),
            loop_beats: Some(duration * bpm / 60.0),
            events,
        },
        variable_tempo,
        drums,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn vlq(mut value: u32) -> Vec<u8> {
        let mut bytes = vec![(value & 127) as u8];
        value >>= 7;
        while value != 0 {
            bytes.insert(0, (value & 127) as u8 | 128);
            value >>= 7;
        }
        bytes
    }
    fn event(delta: u32, data: &[u8]) -> Vec<u8> {
        let mut bytes = vlq(delta);
        bytes.extend(data);
        bytes
    }
    fn file(tracks: &[Vec<u8>], format: u16, division: u16) -> Vec<u8> {
        let mut bytes = b"MThd\0\0\0\x06".to_vec();
        bytes.extend(format.to_be_bytes());
        bytes.extend((tracks.len() as u16).to_be_bytes());
        bytes.extend(division.to_be_bytes());
        for track in tracks {
            bytes.extend(b"MTrk");
            bytes.extend((track.len() as u32).to_be_bytes());
            bytes.extend(track);
        }
        bytes
    }
    fn basic() -> Vec<u8> {
        file(
            &[[
                event(0, &[0x90, 60, 100]),
                event(480, &[60, 0]),
                event(0, &[255, 47, 0]),
            ]
            .concat()],
            0,
            480,
        )
    }
    #[test]
    fn running_status_and_native_score_reuse() {
        let imported = parse(&basic()).unwrap();
        let score: Score = imported.score;
        assert_eq!(score.bpm, 120.0);
        assert_eq!(score.loop_beats, Some(1.0));
        assert_eq!(score.meter, Some(4.0));
        assert_eq!(score.events.len(), 2);
        assert!(score.events[0].on);
        assert_eq!(score.events[0].velocity, 100.0 / 127.0);
        assert!(!score.events[1].on);
        assert_eq!(score.events[1].beat, 1.0);
    }
    #[test]
    fn same_tick_track_order_selects_initial_tempo_and_preserves_final_release_order() {
        let tracks = [
            [
                event(0, &[255, 81, 3, 7, 161, 32]),
                event(0, &[0x90, 67, 100]),
                event(0, &[0x90, 60, 90]),
                event(960, &[255, 47, 0]),
            ]
            .concat(),
            [
                event(0, &[255, 81, 3, 15, 66, 64]),
                event(480, &[255, 81, 3, 7, 161, 32]),
                event(480, &[255, 47, 0]),
            ]
            .concat(),
        ];
        let imported = parse(&file(&tracks, 1, 480)).unwrap();
        assert_eq!(imported.score.bpm, 60.0);
        assert!(imported.variable_tempo);
        assert_eq!(imported.score.meter, None);
        assert_eq!(imported.score.loop_beats, Some(1.5));
        assert_eq!(
            imported
                .score
                .events
                .iter()
                .map(|e| (e.on, e.midi))
                .collect::<Vec<_>>(),
            vec![(true, 67.0), (true, 60.0), (false, 67.0), (false, 60.0)]
        );
    }
    #[test]
    fn sustain_shared_pitches_and_controller_flush_retain_order() {
        let track = [
            event(0, &[0x90, 67, 80]),
            event(0, &[0x90, 60, 90]),
            event(0, &[0x91, 60, 70]),
            event(0, &[0xb0, 64, 127]),
            event(240, &[0x80, 67, 0]),
            event(0, &[0x80, 60, 0]),
            event(240, &[0xb0, 123, 0]),
            event(240, &[0x81, 60, 0]),
            event(0, &[0x99, 36, 100]),
            event(240, &[255, 47, 0]),
        ]
        .concat();
        let imported = parse(&file(&[track], 0, 480)).unwrap();
        assert!(imported.drums);
        assert_eq!(
            imported
                .score
                .events
                .iter()
                .map(|e| (e.on, e.midi, e.beat))
                .collect::<Vec<_>>(),
            vec![
                (true, 67.0, 0.0),
                (true, 60.0, 0.0),
                (true, 60.0, 0.0),
                (false, 67.0, 1.0),
                (false, 60.0, 1.5)
            ]
        );
    }
    #[test]
    fn track_bounds_status_reset_and_exact_error_precedence() {
        let basic = basic();
        for length in 0..basic.len() {
            assert_eq!(parse(&basic[..length]).unwrap_err(), Error::Damaged);
        }
        assert_eq!(
            parse(&file(&[vec![]], 2, 0)).unwrap_err(),
            Error::UnsupportedFormat
        );
        assert_eq!(
            parse(&file(&[vec![]], 0, 0x8001)).unwrap_err(),
            Error::UnsupportedTiming
        );
        for reset in [vec![255, 1, 0], vec![240, 0], vec![247, 0]] {
            let track = [
                event(0, &[0x90, 60, 80]),
                event(0, &reset),
                event(480, &[60, 0]),
            ]
            .concat();
            assert_eq!(parse(&file(&[track], 0, 480)).unwrap_err(), Error::Damaged);
        }
        let track = [
            event(0, &[0x90, 60, 100]),
            event(480, &[255, 47, 1, 42]),
            vec![255, 255, 255],
        ]
        .concat();
        assert!(parse(&file(&[track], 0, 480)).is_ok());
    }
    #[test]
    fn file_event_and_duration_limits_keep_the_inclusive_boundary() {
        let mut max_file = basic();
        max_file.resize(MAX_BYTES, 0);
        assert!(parse(&max_file).is_ok());
        max_file.push(0);
        assert_eq!(parse(&max_file).unwrap_err(), Error::TooLarge);
        let mut track = event(0, &[0x90, 60, 100]);
        for _ in 1..MAX_EVENTS {
            track.extend(event(0, &[0xb0, 64, 0]));
        }
        let mut allowed = track.clone();
        allowed.extend(event(480, &[255, 47, 0]));
        assert!(parse(&file(&[allowed], 0, 480)).is_ok());
        track.extend(event(0, &[0xb0, 64, 0]));
        assert_eq!(
            parse(&file(&[track], 0, 480)).unwrap_err(),
            Error::TooManyEvents
        );
        for (tick, expected) in [(1_728_000, None), (1_728_001, Some(Error::TooLong))] {
            let track = [event(0, &[0x90, 60, 100]), event(tick, &[255, 47, 0])].concat();
            assert_eq!(parse(&file(&[track], 0, 480)).err(), expected);
        }
    }
    #[test]
    fn slice_offsets_preserve_buffer_ownership() {
        let basic = basic();
        let mut padded = vec![13; 19];
        padded.extend(&basic);
        padded.extend([42; 11]);
        assert!(parse(&padded[19..19 + basic.len()]).is_ok());
        assert_eq!(parse(&padded).unwrap_err(), Error::Damaged);
    }
}
