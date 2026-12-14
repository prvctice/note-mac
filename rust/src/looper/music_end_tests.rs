//! Where a song's music ends ([`Document::music_end`]), which an export's
//! span follows, against the timeline's end (`length`), which may lie long
//! after it (owner, 2026-11-13: an export "exports the whole TL and leaves
//! like a minute of dead space at the end").
use super::*;
use crate::drum_machine::{DrumEdit, DrumMachine, Mode};
use serde_json::{json, Value};

fn note(beat: f64, duration: f64) -> Value {
    json!({"id": (beat * 100.0) as u64 + 1, "midi": 60, "beat": beat, "duration": duration, "velocity": 0.7})
}
/// A four-track song `length` beats long with `layers`.
fn song(length: f64, layers: Vec<Value>) -> Document {
    let value = json!({
        "version": 6, "length": length, "tracks": 4,
        "instruments": [null, null, null, null],
        "quantize": [0, 0, 0, 0],
        "muted": [false, false, false, false],
        "soloed": [false, false, false, false],
        "layers": layers,
    });
    loop_format::sanitize_audio(&value, crate::config::TRACK_COUNT)
        .expect("a valid song")
        .into()
}
fn part(track: usize, span: [f64; 2], notes: Vec<Value>) -> Value {
    json!({"track": track, "span": span, "notes": notes})
}
fn beat(slot: u16) -> DrumMachine {
    let mut m = DrumMachine::default();
    m.apply(&DrumEdit::Paint {
        pattern: slot,
        voice: 0,
        steps: vec![0, 8],
        on: true,
        velocity: None,
    })
    .unwrap();
    m
}

#[test]
fn the_music_ends_at_its_last_part_on_one_to_four_tracks() {
    // The owner's song's shape: parts to bar 32 in a 52-bar timeline.
    for tracks in 1..=4 {
        let layers = (0..tracks)
            .map(|t| {
                let end = 32.0 + 16.0 * t as f64;
                part(t, [end - 16.0, end], vec![note(end - 16.0, 3.0)])
            })
            .collect();
        let doc = song(208.0, layers);
        let want = 32.0 + 16.0 * (tracks - 1) as f64;
        assert_eq!(doc.music_end(4.0, true), want, "{tracks} tracks");
        assert_eq!(doc.music_end(4.0, false), want, "{tracks} tracks");
        assert_eq!(doc.midi_end(4.0), want, "{tracks} tracks");
    }
}

#[test]
fn a_note_ringing_past_its_part_and_a_live_loops_repeats_count() {
    // A note held past the part's end; a part repeating to its loop end.
    let mut held = part(0, [0.0, 16.0], vec![note(14.0, 5.5)]);
    held["trimmed"] = json!(false);
    let mut looped = part(1, [16.0, 32.0], vec![note(16.0, 2.0)]);
    looped["loopEnd"] = json!(128.0);
    assert_eq!(song(208.0, vec![held.clone()]).music_end(4.0, true), 19.5);
    // MIDI ends on the bar line after it.
    assert_eq!(song(208.0, vec![held.clone()]).midi_end(4.0), 20.0);
    assert_eq!(song(208.0, vec![held, looped]).music_end(4.0, true), 128.0);
}

#[test]
fn muted_and_unsoloed_tracks_do_not_sound_but_a_midi_handoff_keeps_them() {
    let layers = vec![
        part(0, [0.0, 16.0], vec![note(0.0, 4.0)]),
        part(1, [0.0, 64.0], vec![note(60.0, 4.0)]),
    ];
    let mut doc = song(128.0, layers);
    doc.muted[1] = true;
    assert_eq!(doc.music_end(4.0, true), 16.0);
    assert_eq!(doc.music_end(4.0, false), 64.0);
    assert_eq!(doc.midi_end(4.0), 64.0);
    doc.muted[1] = false;
    doc.soloed[0] = true;
    assert_eq!(doc.music_end(4.0, true), 16.0);
    // Every part silenced: it ends where its parts would, never at 0.
    doc.soloed[0] = false;
    doc.muted = vec![true; 4];
    assert_eq!(doc.music_end(4.0, true), 64.0);
}

#[test]
fn a_take_that_is_not_its_groups_active_one_does_not_count() {
    let mut a = part(0, [0.0, 16.0], vec![note(0.0, 4.0)]);
    let mut b = part(0, [0.0, 16.0], vec![note(0.0, 4.0)]);
    a["group"] = json!(1);
    a["take"] = json!(1);
    a["active"] = json!(true);
    b["group"] = json!(1);
    b["take"] = json!(2);
    b["active"] = json!(false);
    // The inactive take reaches further (a loop end), but does not play.
    b["loopEnd"] = json!(64.0);
    let doc = song(128.0, vec![a, b]);
    assert_eq!(doc.music_end(4.0, true), 16.0);
}

#[test]
fn drums_end_after_their_chains_last_bar_or_play_the_whole_song() {
    let parts = || vec![part(0, [0.0, 16.0], vec![note(0.0, 4.0)])];
    // Song mode: two bars of beat, a silent bar, then nothing.
    let mut doc = song(128.0, parts());
    let mut m = beat(0);
    m.mode = Mode::Song;
    m.chain = vec![Some(0), Some(0), Some(0), Some(0), Some(0), None, Some(7)];
    doc.drums = Some(Box::new(m.clone()));
    assert_eq!(doc.music_end(4.0, true), 20.0);
    assert_eq!(m.sounding_end(4.0, 128.0), 20.0);
    // Pattern mode repeats its pattern to the song's end: the bar line
    // after its parts, not the timeline's end (the owner, 2026-11-20: a
    // Pattern-mode export ran to the full length).
    m.mode = Mode::Pattern;
    doc.drums = Some(Box::new(m.clone()));
    assert_eq!(doc.pattern_end(4.0), 16.0);
    assert_eq!(doc.music_end(4.0, true), 16.0);
    assert_eq!(doc.midi_end(4.0), 16.0);
    // Muted drums do not sound (the MIDI handoff keeps them, to the same end).
    let mut muted = m.clone();
    muted.strip.mute = true;
    doc.drums = Some(Box::new(muted));
    assert_eq!(doc.music_end(4.0, true), 16.0);
    assert_eq!(doc.music_end(4.0, false), 16.0);
    // Drums alone, in Song mode.
    let mut only = song(64.0, parts());
    only.layers.clear();
    m.mode = Mode::Song;
    m.chain = vec![Some(0); 3];
    only.drums = Some(Box::new(m));
    assert_eq!(only.music_end(4.0, true), 12.0);
    assert_eq!(only.midi_end(4.0), 12.0);
}

#[test]
fn the_music_never_runs_past_the_song() {
    let mut looped = part(0, [0.0, 16.0], vec![note(0.0, 4.0)]);
    looped["loopEnd"] = json!(96.0);
    let doc = song(64.0, vec![looped]);
    assert_eq!(doc.music_end(4.0, true), 64.0);
    assert_eq!(doc.midi_end(4.0), 64.0);
}

/// Pattern-mode drums end with the song: the bar line after the furthest
/// part (mid-bar parts round up to it; a muted track still shapes it, so
/// muting never stretches the beat), at least one whole pattern, and the
/// song's length for drums alone or an end set by hand.
#[test]
fn a_pattern_repeats_to_the_songs_end_not_the_timelines() {
    let mut doc = song(208.0, vec![part(0, [0.0, 16.0], vec![note(124.0, 2.5)])]);
    doc.layers[0].span = Some([120.0, 126.5]);
    let mut m = beat(0);
    m.mode = Mode::Pattern;
    doc.drums = Some(Box::new(m.clone()));
    assert_eq!(doc.pattern_end(4.0), 128.0);
    assert_eq!(doc.music_end(4.0, true), 128.0);
    doc.muted[0] = true;
    assert_eq!(doc.music_end(4.0, true), 128.0, "the muted part still ends the song");
    doc.muted[0] = false;
    // A two-bar pattern under a one-bar part plays whole.
    let mut short = song(64.0, vec![part(0, [0.0, 2.0], vec![note(0.0, 1.0)])]);
    let mut two = m.clone();
    two.apply(&DrumEdit::SetPattern {
        pattern: 0,
        change: crate::drum_machine::PatternChange {
            length: Some(32),
            ..Default::default()
        },
    })
    .unwrap();
    short.drums = Some(Box::new(two.clone()));
    assert_eq!(two.length_beats(4.0), 8.0);
    assert_eq!(short.music_end(4.0, true), 8.0);
    // Drums alone play their song (its length is their own).
    let mut alone = song(8.0, vec![part(0, [0.0, 4.0], vec![note(0.0, 1.0)])]);
    alone.layers.clear();
    alone.drums = Some(Box::new(m.clone()));
    assert_eq!(alone.music_end(4.0, true), 8.0);
    // An end set by hand is the drums' end too.
    doc.end_set = true;
    assert_eq!(doc.pattern_end(4.0), 208.0);
    assert_eq!(doc.music_end(4.0, true), 208.0);
}

/// The owner's end (Fault B): `SetLength` (the ruler's end grip) marks the
/// end as set by hand and exports end there, before or after the music; it
/// saves as `endSet` (absent otherwise, so other songs save as before),
/// reopens, and undoes with the length. A cycle end dragged past the song's
/// end sets it too; a cycle over the whole song stays over it.
#[test]
fn a_hand_set_end_is_where_exports_end_and_it_saves_reopens_and_undoes() {
    use super::recording_tests::Host;
    let looper = Looper::new(Config::default());
    let mut host = Host::new();
    host.load(
        &looper,
        json!({"version":2,"length":32,"cycle":[0,32],"layers":[{"track":0,"span":[0,8],"notes":[note(0.0, 6.0)]}]}),
    );
    let doc = host.document(&looper);
    assert!(!doc.end_set);
    let saved = serde_json::to_value(&doc).unwrap();
    assert!(saved.get("endSet").is_none(), "a song whose end was never set saves as before");
    let stored = serde_json::to_value(crate::song_control::public_document(&doc).unwrap()).unwrap();
    assert!(stored.get("endSet").is_none());
    assert_eq!(doc.music_end(4.0, true), 8.0, "the computed end: the music's");

    // Dragged out past the music: the export keeps it.
    host.run(&looper, Command::SetLength(48.0));
    let doc = host.document(&looper);
    assert!(doc.end_set);
    assert_eq!(doc.length, 48.0);
    assert_eq!(doc.cycle, None, "the cycle over the whole song follows its end");
    assert_eq!(doc.music_end(4.0, true), 48.0);
    assert_eq!(doc.midi_end(4.0), 48.0);
    let stored = serde_json::to_value(crate::song_control::public_document(&doc).unwrap()).unwrap();
    assert_eq!(stored["endSet"], json!(true));
    assert_eq!(serde_json::to_value(&doc).unwrap()["endSet"], json!(true));
    // It reopens with its end set (and its bounce, read from the file, too).
    let fresh = Looper::new(Config::default());
    let mut again = Host::new();
    again.load(&fresh, stored.clone());
    let reopened = again.document(&fresh);
    assert!(reopened.end_set);
    assert_eq!(reopened.music_end(4.0, true), 48.0);
    let read: Document = loop_format::sanitize_audio(&stored, crate::config::TRACK_COUNT)
        .unwrap()
        .into();
    assert!(read.end_set);

    // Undo takes the end back with the length.
    host.run(&looper, Command::Undo);
    let doc = host.document(&looper);
    assert_eq!((doc.length, doc.end_set), (32.0, false));
    assert_eq!(doc.music_end(4.0, true), 8.0);

    // Dragged in before the music ends: the export ends there.
    host.run(&looper, Command::SetLength(4.0));
    let doc = host.document(&looper);
    assert_eq!((doc.length, doc.end_set), (4.0, true));
    assert_eq!(doc.music_end(4.0, true), 4.0);
    host.run(&looper, Command::Undo);

    // A cycle end dragged past the song's end moves the song's end there.
    assert!(host.bool(&looper, Command::SetCycle(Some(4.0), Some(40.0))));
    let doc = host.document(&looper);
    assert_eq!((doc.length, doc.end_set), (40.0, true));
    assert_eq!(doc.music_end(4.0, true), 40.0);
    // A cycle inside the song does not.
    let looper = Looper::new(Config::default());
    let mut host = Host::new();
    host.load(
        &looper,
        json!({"version":2,"length":32,"layers":[{"track":0,"span":[0,8],"notes":[note(0.0, 6.0)]}]}),
    );
    assert!(host.bool(&looper, Command::SetCycle(Some(0.0), Some(12.0))));
    let doc = host.document(&looper);
    assert_eq!((doc.length, doc.end_set), (32.0, false));
    assert_eq!(doc.music_end(4.0, true), 8.0);
}
