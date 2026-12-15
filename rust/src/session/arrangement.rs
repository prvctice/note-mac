//! A committed arrangement handed to the existing SMF encoder. Audition mute,
//! solo and cycle do not erase parts from an editable MIDI handoff.
use super::{midi, MidiOptions, MidiTrack, TrackEvent};
use crate::{instrument_catalog, looper::DrawnNote};

pub fn arrangement_midi(
    bpm: f64,
    length: f64,
    notes: &[DrawnNote],
    instruments: &[&str],
) -> Result<Vec<u8>, String> {
    let parts = instruments
        .iter()
        .map(|id| {
            let sound = instrument_catalog::by_id(id)
                .ok_or_else(|| format!("Unknown track instrument: {id}"))?;
            Ok(Some(MidiPart {
                name: sound.name.into(),
                program: (*id).into(),
                track: None,
            }))
        })
        .collect::<Result<Vec<_>, String>>()?;
    parts_midi(bpm, length, notes, &parts, "NOTE arrangement")
}
/// One note track of a MIDI export: its instrument's name (a library
/// instrument's own) and the catalog instrument whose General MIDI program
/// it carries.
#[derive(Clone, Debug, PartialEq)]
pub struct MidiPart {
    pub name: String,
    pub program: String,
    /// The track's own name, in place of "Track N" (`None`: "Track N").
    pub track: Option<String>,
}
/// A song's drum machine in a MIDI export: one General MIDI channel-10
/// track of its hits (a hit is a short note on its pad's drum note).
#[derive(Clone, Debug, PartialEq)]
pub struct DrumPart {
    /// The kit's name.
    pub name: String,
    /// Each hit: song beat, General MIDI drum note, velocity 0–1.
    pub hits: Vec<(f64, u8, f64)>,
}
/// How long a drum hit's note lasts in a MIDI file (a sixteenth's half).
pub const DRUM_NOTE_BEATS: f64 = 0.125;
/// [`arrangement_midi`] with each track's part given: `None` for a track
/// that is not a note track (an audio track), which the file leaves out
/// together with any notes on it. Tracks keep their numbers in their names.
pub fn parts_midi(
    bpm: f64,
    length: f64,
    notes: &[DrawnNote],
    parts: &[Option<MidiPart>],
    title: &str,
) -> Result<Vec<u8>, String> {
    parts_and_drums_midi(bpm, length, notes, parts, None, title)
}
/// [`parts_midi`] with the song's drums as a General MIDI channel-10
/// track after the note tracks.
pub fn parts_and_drums_midi(
    bpm: f64,
    length: f64,
    notes: &[DrawnNote],
    parts: &[Option<MidiPart>],
    drums: Option<&DrumPart>,
    title: &str,
) -> Result<Vec<u8>, String> {
    parts_and_drums_options(bpm, length, notes, parts, drums, title)?.encode_song()
}

impl MidiOptions {
    /// Standalone MIDI exports require music. A folder export can still
    /// carry the audio when the arrangement has no MIDI events.
    pub fn encode_song(&self) -> Result<Vec<u8>, String> {
        if self.tracks.iter().all(|t| t.events.is_empty()) {
            return Err("Record some notes before exporting MIDI.".into());
        }
        Ok(midi(self))
    }
}

pub(super) fn parts_and_drums_options(
    bpm: f64,
    length: f64,
    notes: &[DrawnNote],
    parts: &[Option<MidiPart>],
    drums: Option<&DrumPart>,
    title: &str,
) -> Result<MidiOptions, String> {
    if !bpm.is_finite()
        || !(crate::transport::TEMPO_MIN..=crate::transport::TEMPO_MAX).contains(&bpm)
        || !length.is_finite()
        || length <= 0.0
        || length > crate::loop_format::MAX_BEATS
        || parts.is_empty()
        || parts.len() > 16
    {
        return Err("The arrangement has an invalid tempo, length or track count.".into());
    }
    let rate = 48000.0;
    let frames_per_beat = rate * 60.0 / bpm;
    let mut tracks = Vec::new();
    let mut index = vec![None; parts.len()];
    for (track, part) in parts.iter().enumerate() {
        let Some(part) = part else { continue };
        let sound = instrument_catalog::by_id(&part.program)
            .ok_or_else(|| format!("Unknown track instrument: {}", part.program))?;
        index[track] = Some(tracks.len());
        tracks.push(MidiTrack {
            src: format!("loop-{track}"),
            name: format!(
                "{} · {}",
                part.track.clone().unwrap_or_else(|| format!("Track {}", track + 1)),
                part.name
            ),
            channel: track as f64,
            events: Vec::new(),
            instrument: Some(part.name.clone()),
            program: Some(sound.gm.into()),
        });
    }
    for note in notes
        .iter()
        .filter(|n| n.active != Some(false) && n.draft != Some(true) && n.open != Some(true))
    {
        if note.track >= parts.len()
            || !note.beat.is_finite()
            || note.beat < 0.0
            || !note.duration.is_finite()
            || note.duration <= 0.0
            || !note.midi.is_finite()
            || note.midi.fract() != 0.0
            || !(0.0..=127.0).contains(&note.midi)
            || !note.velocity.is_finite()
            || !(0.0..=1.0).contains(&note.velocity)
        {
            return Err("The arrangement contains an invalid note.".into());
        }
        let Some(at) = index[note.track] else {
            continue;
        };
        if note.beat >= length {
            continue;
        }
        tracks[at].events.push(TrackEvent::On {
            f: note.beat * frames_per_beat,
            midi: note.midi,
            vel: (note.velocity * 127.0).round().clamp(1.0, 127.0),
            end: Some((note.beat + note.duration).min(length) * frames_per_beat),
        });
    }
    if let Some(drums) = drums {
        let mut events = Vec::with_capacity(drums.hits.len());
        for &(beat, pad, velocity) in &drums.hits {
            if !beat.is_finite() || pad > 127 || !velocity.is_finite() {
                return Err("The drums contain an invalid hit.".into());
            }
            if !(0.0..length).contains(&beat) {
                continue;
            }
            events.push(TrackEvent::On {
                f: beat * frames_per_beat,
                midi: f64::from(pad),
                vel: (velocity * 127.0).round().clamp(1.0, 127.0),
                end: Some((beat + DRUM_NOTE_BEATS).min(length) * frames_per_beat),
            });
        }
        if !events.is_empty() {
            tracks.push(MidiTrack {
                src: "drums".into(),
                name: format!("Drums · {}", drums.name),
                // General MIDI's drum channel (10).
                channel: 9.0,
                events,
                instrument: Some(drums.name.clone()),
                program: None,
            });
        }
    }
    Ok(MidiOptions {
        bpm,
        name: title.into(),
        rate,
        end: length * frames_per_beat,
        tracks,
        ..Default::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn note(track: usize, midi: f64, beat: f64, duration: f64) -> DrawnNote {
        DrawnNote {
            id: Some(1.0),
            beat,
            duration,
            midi,
            velocity: 0.7,
            track,
            layer: track,
            raw: Some(0.13),
            group: None,
            take: None,
            active: None,
            draft: None,
            open: None,
        }
    }
    #[test]
    fn two_parts_round_trip_on_the_edited_beat_clock_with_instrument_metadata() {
        let bytes = arrangement_midi(
            120.0,
            8.0,
            &[note(0, 60.0, 1.25, 0.5), note(1, 67.0, 6.0, 4.0)],
            &["piano", "lofi"],
        )
        .unwrap();
        assert_eq!(&bytes[..14], b"MThd\0\0\0\x06\0\x01\0\x03\x03\xc0");
        for name in ["Grand piano", "Felt"] {
            assert!(bytes.windows(name.len()).any(|b| b == name.as_bytes()));
        }
        let imported = crate::midi_import::parse(&bytes).unwrap();
        assert_eq!(imported.score.bpm, 120.0);
        let rows = imported
            .score
            .events
            .iter()
            .map(|e| (e.beat, e.on, e.midi))
            .collect::<Vec<_>>();
        assert_eq!(
            rows,
            [
                (1.25, true, 60.0),
                (1.75, false, 60.0),
                (6.0, true, 67.0),
                (8.0, false, 67.0)
            ]
        );
        assert_eq!(imported.score.events[0].velocity, 89.0 / 127.0);
    }
    #[test]
    fn only_selected_takes_and_committed_notes_are_exported() {
        let mut notes = vec![
            note(0, 60.0, 0.0, 1.0),
            note(1, 62.0, 1.0, 1.0),
            note(1, 64.0, 2.0, 1.0),
            note(1, 65.0, 3.0, 1.0),
            note(1, 66.0, 8.0, 1.0),
        ];
        notes[1].active = Some(false);
        notes[2].draft = Some(true);
        notes[3].open = Some(true);
        let bytes = arrangement_midi(100.0, 8.0, &notes, &["glass", "organ"]).unwrap();
        let imported = crate::midi_import::parse(&bytes).unwrap();
        assert_eq!(imported.score.events.len(), 2);
        assert!(imported.score.events.iter().all(|e| e.midi == 60.0));
        assert!(arrangement_midi(f64::NAN, 8.0, &notes, &["glass", "organ"]).is_err());
        assert!(arrangement_midi(100.0, 8.0, &[], &["glass", "organ"]).is_err());
        notes[0].duration = f64::NAN;
        assert!(arrangement_midi(100.0, 8.0, &notes, &["glass", "organ"]).is_err());
    }
    #[test]
    fn drums_are_a_general_midi_channel_ten_track() {
        let parts = [
            Some(MidiPart {
                name: "Piano".into(),
                program: "piano".into(),
                track: None,
            }),
            None,
        ];
        let drums = DrumPart {
            name: "Basement".into(),
            hits: vec![(0.0, 36, 1.0), (1.0, 38, 0.5), (8.0, 42, 1.0)],
        };
        let notes = [note(0, 60.0, 0.0, 1.0)];
        let bytes = parts_and_drums_midi(120.0, 8.0, &notes, &parts, Some(&drums), "Song").unwrap();
        assert_eq!(&bytes[..12], b"MThd\0\0\0\x06\0\x01\0\x03");
        let name = "Drums · Basement".as_bytes();
        assert!(bytes.windows(name.len()).any(|b| b == name));
        // Channel-10 note-ons: kick at full, snare at half (the hit at the
        // song's end is left out).
        assert!(bytes.windows(3).any(|b| b == [0x99, 36, 127]));
        assert!(bytes.windows(3).any(|b| b == [0x99, 38, 64]));
        assert!(!bytes.windows(2).any(|b| b == [0x99, 42]));
        // Drums alone export too; nothing at all does not.
        assert!(parts_and_drums_midi(120.0, 8.0, &[], &parts, Some(&drums), "Song").is_ok());
        assert!(parts_and_drums_midi(120.0, 8.0, &[], &parts, None, "Song").is_err());
    }
    #[test]
    fn parts_leave_audio_tracks_out_and_keep_track_numbers() {
        let parts = [
            None,
            Some(MidiPart {
                name: "Piano".into(),
                program: "piano".into(),
                track: None,
            }),
        ];
        let notes = [note(0, 50.0, 0.0, 1.0), note(1, 64.0, 2.0, 1.0)];
        let bytes = parts_midi(120.0, 8.0, &notes, &parts, "Song").unwrap();
        assert_eq!(&bytes[..12], b"MThd\0\0\0\x06\0\x01\0\x02");
        let name = "Track 2 · Piano".as_bytes();
        assert!(bytes.windows(name.len()).any(|b| b == name));
        // A track with a name of its own is named so, in place of "Track N".
        let mut named = parts.clone();
        named[1].as_mut().unwrap().track = Some("Lead".into());
        let bytes = parts_midi(120.0, 8.0, &notes, &named, "Song").unwrap();
        let name = "Lead · Piano".as_bytes();
        assert!(bytes.windows(name.len()).any(|b| b == name));
        assert!(!bytes.windows(7).any(|b| b == b"Track 2"));
        let imported = crate::midi_import::parse(&bytes).unwrap();
        let rows: Vec<_> = imported
            .score
            .events
            .iter()
            .map(|e| (e.beat, e.midi))
            .collect();
        assert_eq!(rows, [(2.0, 64.0), (3.0, 64.0)]);
        assert!(parts_midi(120.0, 8.0, &notes[..1], &parts, "Song").is_err());
    }
}
