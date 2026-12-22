//! Every stock instrument's pad axes and knobs do something you can hear,
//! through the app's own path: a session opened as the app opens one (the
//! player's preferences, the suite adopted, the song through the loop
//! loader, the track's controls in the song's sound), played and rendered
//! as the device would. "Accepts 0 and 1" (`stock_controls_ends`) is not
//! enough: a Piano can take its room axis and still sound dry.
//!
//! The song: a short chord (its release and the room after it) and a held
//! chord (what a held note does), then the tail. Each control at 0 and at 1
//! (the others at their defaults) is compared by octave band, over the
//! song and over the tail; a control the instrument's environment reads
//! (its room) is judged on the tail.
use super::live_tests::{bands, live_session, player_preferences, render_all, scratch};
use serde_json::{json, Value};
use std::fs;

/// The song: a short chord at beat 0, a held chord from beat 2, 8 beats at
/// 114 bpm, on track 0 with `values` as its controls.
fn song(id: &str, values: &Value) -> Value {
    let mut notes = Vec::new();
    for (i, midi) in [48, 55, 60, 64].iter().enumerate() {
        notes.push(json!({"id": i + 1, "beat": 0.0, "duration": 0.3, "midi": midi, "velocity": 0.7}));
        notes.push(json!({"id": i + 11, "beat": 2.0, "duration": 4.0, "midi": midi + 2, "velocity": 0.7}));
    }
    json!({
        "version": 3, "length": 8.0, "bpm": 114.0,
        "muted": [false, false], "soloed": [false, false], "quantize": [0.0, 0.0],
        "instruments": [id, id],
        "layers": [{"track": 0.0, "span": [0.0, 8.0], "notes": notes}],
        "sound": {"tracks": [{"controls": {"instrument": id, "values": values}}, {}]}
    })
}

/// The song (its own frames) and the tail after it, as the session plays it.
fn heard(id: &str, values: &Value) -> (Vec<[f32; 2]>, Vec<[f32; 2]>) {
    let dir = scratch(&format!("heard-{id}"));
    let live = live_session(&dir, &player_preferences(), &song(id, values), 0);
    let super::live_tests::Live { bounce, library, .. } = live;
    let (out, rendered) = render_all(bounce);
    drop(library);
    let _ = fs::remove_dir_all(&dir);
    let n = (rendered.song_frames as usize).min(out.len());
    (out[..n].to_vec(), out[n..].to_vec())
}

/// The largest octave-band change (dB) between two renders.
fn band_change(a: &[[f32; 2]], b: &[[f32; 2]]) -> f64 {
    bands(a)
        .iter()
        .zip(bands(b))
        .map(|(x, y)| (x - y).abs())
        .fold(0.0, f64::max)
}
/// The difference between two renders, sample by sample, against the
/// first (dB): a tremolo's speed or a section's spread moves no band but
/// changes every sample.
fn residue_db(a: &[[f32; 2]], b: &[[f32; 2]]) -> f64 {
    let (mut d, mut e) = (0.0f64, 0.0f64);
    for i in 0..a.len().max(b.len()) {
        let x = a.get(i).copied().unwrap_or([0.0; 2]);
        let y = b.get(i).copied().unwrap_or([0.0; 2]);
        for c in 0..2 {
            d += (f64::from(x[c]) - f64::from(y[c])).powi(2);
            e += f64::from(x[c]).powi(2);
        }
    }
    10.0 * (d / e.max(1e-30) + 1e-30).log10()
}
#[test]
fn wheel_take_moves_the_rendered_synth_during_a_held_chord() {
    let render = |bend: u16, y: u8| {
        // Sound Y at zero is a pluck with zero sustain. Start with
        // sustained brass so the note is still sounding at the sweep.
        let mut song = song("note-synth", &json!({"pad_y":1.0}));
        song["layers"][0]["wheels"] = json!([
            {"beat":0.0,"bend":8192,"pad_y":127},
            {"beat":3.0,"bend":bend,"pad_y":y},
            {"beat":5.0,"bend":8192,"pad_y":127}
        ]);
        let dir = scratch("wheel-audio");
        let live = live_session(&dir, &player_preferences(), &song, 0);
        let (out, _) = render_all(live.bounce);
        drop(live.library);
        let _ = fs::remove_dir_all(dir);
        out
    };
    let still = render(8192, 127);
    for (name, moved) in [("pitch", render(16383, 127)), ("modulation", render(8192, 0))] {
        let before = residue_db(&still[..66000], &moved[..66000]);
        let during = residue_db(&still[84000..120000], &moved[84000..120000]);
        eprintln!("wheel audio {name}: before {before:.1} dB, during {during:.1} dB");
        assert!(before < -60. && during > -50., "{name} did not follow its recorded beat");
    }
}

/// Recorded knob movement is in the export at its own beats, as it plays.
#[test]
fn recorded_movement_moves_the_export_at_its_beats() {
    let render = |moves: Value| {
        let mut song = song("note-synth", &json!({"pad_y":1.0}));
        song["version"] = json!(9);
        if !moves.is_null() {
            song["layers"][0]["moves"] = moves;
        }
        let dir = scratch("movement-audio");
        let live = live_session(&dir, &player_preferences(), &song, 0);
        let (out, _) = render_all(live.bounce);
        drop(live.library);
        let _ = fs::remove_dir_all(dir);
        out
    };
    let still = render(Value::Null);
    let moved = render(
        json!([{"to": "pad_y", "points": [[3.0, 1.0], [3.0, 0.0], [5.0, 0.0], [5.0, 1.0]]}]),
    );
    let before = residue_db(&still[..66000], &moved[..66000]);
    let during = residue_db(&still[84000..120000], &moved[84000..120000]);
    eprintln!("movement audio: before {before:.1} dB, during {during:.1} dB");
    assert!(
        before < -60. && during > -50.,
        "the export did not follow the movement"
    );
    assert_eq!(
        render(
            json!([{"to": "pad_y", "points": [[3.0, 1.0], [3.0, 0.0], [5.0, 0.0], [5.0, 1.0]]}])
        ),
        moved
    );
}

fn whole(song: &[[f32; 2]], tail: &[[f32; 2]]) -> Vec<[f32; 2]> {
    song.iter().chain(tail).copied().collect()
}

/// The suite's definitions: (id, its controls' names, the controls its
/// environment reads).
fn suite() -> Vec<(String, Vec<String>, Vec<String>)> {
    note_instrument::suite::SUITE
        .iter()
        // An instrument with no controls of its own (Phase 77) has none to hear.
        .filter(|(_, text)| serde_json::from_str::<Value>(text).unwrap()["macros"].is_array())
        .map(|(id, text)| {
            let d: Value = serde_json::from_str(text).unwrap();
            let names: Vec<String> = d["macros"]
                .as_array()
                .unwrap()
                .iter()
                .map(|m| m["name"].as_str().unwrap().to_owned())
                .collect();
            // The room: what sets a reverb's or a plate's length or level.
            let rooms: Vec<String> = d["environment"]["chain"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|b| matches!(b["type"].as_str(), Some("reverb" | "plate")))
                .map(|b| format!("{} {}", b["mix"], b["decay"]))
                .collect();
            let room = names
                .iter()
                .filter(|n| rooms.iter().any(|r| r.contains(n.as_str())))
                .cloned()
                .collect();
            ((*id).to_owned(), names, room)
        })
        .collect()
}

/// Every stock instrument's every pad axis and knob, from 0 to 1 (the others
/// at their defaults), changes what the session plays: some octave band of
/// the song or of its tail moves by at least 1 dB. A control the
/// instrument's room reads (a reverb's or plate's mix or decay) moves the
/// post-release bands by at least 3 dB. Or, for a control that moves no band (a
/// tremolo's speed, a section's spread), the two renders differ sample by
/// sample within 20 dB of the render itself, well above the instrument's
/// own run-to-run wander (the same render twice: under -30 dB).
#[test]
fn every_stock_control_is_heard_through_the_session() {
    let mut report = Vec::new();
    let mut failures = Vec::new();
    for (id, names, room) in suite() {
        assert!(!names.is_empty(), "{id} declares no controls");
        let (a, at) = heard(&id, &json!({}));
        let (b, bt) = heard(&id, &json!({}));
        let floor = residue_db(&whole(&a, &at), &whole(&b, &bt));
        report.push(format!("{id}: the same render twice differs by {floor:.1} dB"));
        if floor > -30.0 {
            failures.push(format!("{id} does not repeat: {floor:.1} dB"));
        }
        for name in &names {
            let (s0, t0) = heard(&id, &json!({name.as_str(): 0.0}));
            let (s1, t1) = heard(&id, &json!({name.as_str(): 1.0}));
            let (song, tail) = (band_change(&s0, &s1), band_change(&t0, &t1));
            let residue = residue_db(&whole(&s0, &t0), &whole(&s1, &t1));
            let is_room = room.contains(name);
            report.push(format!(
                "{id} {name}{}: song {song:.1} dB, tail {tail:.1} dB, residue {residue:.1} dB",
                if is_room { " (room)" } else { "" }
            ));
            if song.max(tail) < 1.0 && residue < -20.0 {
                failures.push(format!(
                    "{id} {name} is not heard: song {song:.2}, tail {tail:.2}, residue {residue:.1} dB"
                ));
            }
            if is_room {
                // The chord ends at beat 6 of 8. At Studio Piano's default
                // Pedal the late tail (over a second later) is mostly strings.
                // Use the piano diagnostic's 0.4–1 s window after keys up,
                // keeping the full song and tail checks above at stock settings.
                let room_change = if id == "note-overtone" {
                    let rate = super::live_tests::RATE as usize;
                    let release = s0.len() * 6 / 8;
                    let window = release + rate * 4 / 10..release + rate;
                    let early = band_change(&s0[window.clone()], &s1[window]);
                    report.push(format!("{id} {name}: early release {early:.2} dB"));
                    early
                } else {
                    tail
                };
                if room_change < 3.0 {
                    failures.push(format!("{id} {name} moves its room by only {room_change:.2} dB after release"));
                }
            }
        }
    }
    println!("{}", report.join("\n"));
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
