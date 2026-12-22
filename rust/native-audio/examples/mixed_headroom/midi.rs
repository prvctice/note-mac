//! Standard MIDI files for running the same score in another host.
//! CC64 goes on the piano part, including the player overdub. The GM
//! programs are approximations. Instrument processing and racks stay in NOTE.
use super::{frames, groove, score, BARS, BPM, PARTS, RATE};
use note_core::{
    drum_machine::{DrumMachine, DEFAULT_KIT},
    session::{song_midi::drum_part, MidiOptions, MidiTrack, TrackEvent, DRUM_NOTE_BEATS},
};
use std::{fs, io, path::Path};

fn key(beat: f64, duration: f64, midi: u8, velocity: f64) -> TrackEvent {
    TrackEvent::On {
        f: frames(beat) as f64,
        midi: midi as f64,
        vel: (velocity * 127.).round().clamp(1., 127.),
        end: Some(frames(beat + duration) as f64),
    }
}

fn midi(n: usize, live: bool) -> Vec<u8> {
    let mut parts = score(n, live);
    let player = parts.pop().unwrap();
    parts[0].extend(player);
    let beats = (4 * BARS) as f64;
    let mut song = MidiOptions {
        name: format!("NOTE {n}-part mix"),
        rate: f64::from(RATE),
        bpm: BPM as f64,
        end: frames(beats) as f64,
        ..MidiOptions::default()
    };
    for (i, part) in parts.iter().enumerate() {
        let mut events: Vec<_> = part
            .iter()
            .map(|n| key(n.beat, n.duration, n.midi, n.velocity))
            .collect();
        if i == 0 {
            for bar in 0..BARS {
                for (beat, value) in [(0., 127.), (3.75, 0.)] {
                    events.push(TrackEvent::Cc {
                        f: frames(4. * bar as f64 + beat) as f64,
                        cc: 64.,
                        value,
                    });
                }
            }
        }
        let (name, program) = [
            ("Studio Piano", 0.),
            ("Pocket Bass", 33.),
            ("Reed 71", 4.),
            ("Parlor Poly", 62.),
            ("Strings", 48.),
            ("Bells", 11.),
        ][i];
        song.tracks.push(MidiTrack {
            src: PARTS[i].into(),
            name: name.into(),
            channel: i as f64,
            events,
            instrument: Some(name.into()),
            program: Some(program),
        });
    }
    let mut kit = DrumMachine::default();
    for edit in groove() {
        kit.apply(&edit).unwrap();
    }
    let percussion = drum_part(&kit, beats, DEFAULT_KIT.into());
    assert_eq!(percussion.hits.len(), 13 * BARS);
    song.tracks.push(MidiTrack {
        src: "drums".into(),
        name: "Drums".into(),
        channel: 9.,
        events: percussion
            .hits
            .into_iter()
            .map(|(b, m, v)| key(b, DRUM_NOTE_BEATS, m, v))
            .collect(),
        instrument: Some(percussion.name),
        program: None,
    });
    song.encode_song().unwrap()
}

pub fn export(folder: &Path) -> io::Result<()> {
    fs::create_dir(folder)?;
    for tracks in [4, 6] {
        for (label, live) in [("backing", false), ("with-keys", true)] {
            let file = folder.join(format!("note-{tracks}-{label}.mid"));
            fs::write(file, midi(tracks, live))?;
        }
    }
    Ok(())
}
