//! A light speed reading (not a pass/fail test; `--ignored`): the cost of
//! one 128-frame quantum of the web session (the batch applied, the pull,
//! the service: the processor's work per quantum) natively, release
//! build, for a four-track song driven by the page's song control as
//! `host.js` drives it, against one instrument. The worklet's budget is
//! 2.67 ms at 48 kHz; WebAssembly in a browser costs about 1.5-2x the
//! native time (docs/web/WEB-HOST.md, "Performance").
use note_core::web_control::{Op, WebControl};
use note_web_session::{WebSession, BLOCK, SUITE};
use std::time::Instant;

fn song(muted: bool, light: bool) -> note_core::looper::Document {
    use serde_json::json;
    let n = |beat: f64, midi: u8, duration: f64| {
        json!({"beat": beat, "midi": midi, "duration": duration, "velocity": 0.75})
    };
    let mut layers = Vec::new();
    for track in 0..4u8 {
        let mut notes = Vec::new();
        for k in 0..16 {
            let beat = f64::from(k) * 0.5;
            if light && k % 2 == 1 {
                continue;
            }
            notes.push(n(beat, 40 + track * 9 + (k * 5 % 12), if light { 0.9 } else { 1.5 }));
            if k % 2 == 0 && !light {
                notes.push(n(beat, 47 + track * 9 + (k * 7 % 12), 2.0));
            }
        }
        layers.push(json!({"track": track, "span": [0, 8], "notes": notes}));
    }
    note_core::loop_format::sanitize(
        &json!({"version": 2, "length": 8, "muted": [false, muted, muted, muted],
            "instruments": ["note-piano", "note-electric-piano", "note-organ", "note-bass"],
            "layers": layers}),
        note_core::config::TRACK_COUNT,
    )
    .unwrap()
    .into()
}

/// Per-quantum costs (ms) over `seconds` of the song looping at 120 bpm.
fn measure(muted: bool, light: bool, seconds: f64) -> (Vec<f64>, usize) {
    let mut s = WebSession::new(48000, 0, 7).unwrap();
    s.install_suite().unwrap();
    s.select(0, 0).unwrap();
    for (t, id) in [(1, "note-electric-piano"), (2, "note-organ"), (3, "note-bass")] {
        s.select(t, SUITE.iter().position(|(x, _)| *x == id).unwrap()).unwrap();
    }
    let mut c = WebControl::new(s.now(), "note-piano").unwrap();
    for _ in 0..600 {
        assert_eq!(s.pull(BLOCK), 0);
        s.service().unwrap();
    }
    c.at(s.now());
    assert!(c.load(song(muted, light)).unwrap());
    c.message(&serde_json::json!({"type": "tempo", "bpm": 120})).unwrap();
    c.message(&serde_json::json!({"type": "loop", "action": "loop", "value": 1})).unwrap();
    c.message(&serde_json::json!({"type": "loop", "action": "play"})).unwrap();
    let mut ops = c.take_ops();
    let mut costs = Vec::new();
    let mut voices = 0;
    let quanta = (seconds * 48000.0 / BLOCK as f64) as usize;
    for _ in 0..quanta {
        let t = Instant::now();
        for op in ops.drain(..) {
            match op {
                Op::MuteGates { mask, deferred } => s.set_mute_gates(mask, deferred).unwrap(),
                Op::NoteOn { midi, velocity, when, track } => {
                    s.song_on(track, midi, velocity, when).unwrap()
                }
                Op::NoteOff { midi, when, track } => s.song_off(track, midi, when).unwrap(),
                Op::CancelNotes { now } => s.song_cancel(now).unwrap(),
                _ => {}
            }
        }
        assert_eq!(s.pull(BLOCK), 0);
        s.service().unwrap();
        costs.push(t.elapsed().as_secs_f64() * 1000.0);
        s.refresh_state();
        voices = voices.max(s.state[1] as usize);
        // The page's pump (on the main thread: not the worklet's time).
        c.pump(s.now()).unwrap();
        ops = c.take_ops();
    }
    (costs, voices)
}

fn report(name: &str, (mut costs, voices): (Vec<f64>, usize)) {
    // The first two seconds left out (voices building up).
    let costs = costs.split_off(750.min(costs.len()));
    let mut sorted = costs.clone();
    sorted.sort_by(f64::total_cmp);
    let at = |q: f64| sorted[((sorted.len() - 1) as f64 * q) as usize];
    let mean = costs.iter().sum::<f64>() / costs.len() as f64;
    let over = costs.iter().filter(|c| **c > 128.0 / 48.0).count();
    println!(
        "{name}: at most {voices} voices, {} quanta, mean {mean:.3} ms, median {:.3}, p90 {:.3}, p99 {:.3}, worst {:.3}; over 2.67 ms: {over}",
        costs.len(),
        at(0.5),
        at(0.9),
        at(0.99),
        at(1.0)
    );
}

#[test]
#[ignore]
fn a_four_track_songs_cost_per_quantum() {
    report("dense, four tracks (Piano, Electric piano, Organ, Bass)", measure(false, false, 12.0));
    report("dense, one track (the Piano; the other three muted)", measure(true, false, 12.0));
    report("light, four tracks (a note a beat each)", measure(false, true, 12.0));
    report("light, one track", measure(true, true, 12.0));
}
