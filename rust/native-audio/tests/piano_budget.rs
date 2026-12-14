//! The resonator piano's real-time budget, timed (docs/piano/BUDGET.md).
//! Ignored: a timing is only meaningful on a quiet machine, release build.
//! The CI-stable bounds (work per frame, block render = one-frame render)
//! are in instrument-lab's `tests/piano_budget.rs`.
//!
//! ```text
//! cargo test --release --manifest-path rust/native-audio/Cargo.toml --test piano_budget -- --ignored --nocapture
//! ```
//!
//! It renders the stress pattern (four tracks of the stock Piano, six-note
//! chords on every beat at 100 bpm) through the app's renderer in 256-frame
//! callbacks back to back on the test's thread: a measure of the work more
//! than of the scheduler. The app's
//! own deadline is measured with `examples/callback_cost.rs`
//! (`PACED=1 RT=1 WORKGROUP=1`, BUDGET.md).
use note_native_audio::control::{Choice, Host};
use note_native_audio::note_instrument;
use note_native_audio::render::Renderer;
use std::time::Instant;

const RATE: u32 = 48000;
const FRAMES: usize = 256;

#[test]
#[ignore = "timing: run alone, release, on a quiet machine (BUDGET.md)"]
fn four_stock_pianos_on_the_stress_pattern_fit_the_default_buffer() {
    let (mut renderer, port) = Renderer::new(RATE).unwrap();
    let mut host = Host::interactive(port, RATE, Some(600.0)).unwrap();
    host.set_library_characters(note_instrument::signature_characters()).unwrap();
    host.put_instrument("note-piano", note_instrument::suite("note-piano").unwrap()).unwrap();
    let mut out = vec![0.0f32; FRAMES * 2];
    let mut step = |host: &mut Host, renderer: &mut Renderer| -> f64 {
        let t = Instant::now();
        renderer.output(&mut out, 2, true);
        let spent = t.elapsed().as_secs_f64();
        let now = host.now();
        host.pump(now).unwrap();
        spent
    };
    while host.now() < 0.3 {
        step(&mut host, &mut renderer);
    }
    host.select_instrument(Choice::Custom("note-piano".into())).unwrap();
    let voicings: [[i32; 6]; 4] = [[0, 7, 12, 16, 19, 24], [-3, 4, 9, 12, 16, 21], [-7, 0, 5, 9, 12, 17], [-5, 2, 7, 11, 14, 19]];
    let mut layers = Vec::new();
    let mut id = 1;
    for t in 0..4 {
        let root = [36, 48, 60, 72][t];
        let mut notes = Vec::new();
        for (bar, voicing) in voicings.iter().enumerate() {
            for beat in 0..4 {
                for (k, s) in voicing.iter().enumerate() {
                    notes.push(serde_json::json!({"id": id, "midi": root + s, "velocity": 0.55 + 0.05 * k as f64,
                        "beat": bar * 4 + beat, "duration": 0.9}));
                    id += 1;
                }
            }
        }
        layers.push(serde_json::json!({"track": t, "notes": notes}));
    }
    let song = serde_json::json!({"version": 6, "length": 16, "bpm": 100, "layers": layers,
        "muted": vec![false; 4], "soloed": vec![false; 4], "quantize": vec![0; 4],
        "instruments": vec!["note-piano"; 4], "tracks": 4});
    let doc: note_core::looper::Document = note_core::loop_format::sanitize_audio(&song, 4).unwrap().into();
    host.loop_command(note_core::looper::Command::Load(doc, String::new())).unwrap();
    host.set_loop_tempo(100.0).unwrap();
    while host.now() < 0.6 {
        step(&mut host, &mut renderer);
    }
    host.loop_command(note_core::looper::Command::Play).unwrap();
    // A second to settle, then twenty seconds measured.
    let start = host.now();
    let mut times = Vec::new();
    while host.now() < start + 21.0 {
        let t = step(&mut host, &mut renderer);
        if host.now() > start + 1.0 {
            times.push(t);
        }
    }
    let _ = host.stop("piano budget");
    times.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let budget = FRAMES as f64 / f64::from(RATE);
    let share = |p: f64| 100.0 * times[((times.len() - 1) as f64 * p).round() as usize] / budget;
    let (median, p999, worst) = (share(0.5), share(0.999), 100.0 * times.last().unwrap() / budget);
    println!("four stock pianos, stress pattern, {FRAMES}-frame callbacks back to back: median {median:.1} %, 99.9 % {p999:.1} %, worst {worst:.1} %");
    // Measured 2026-11-16 on an M4 Pro (BUDGET.md): median about 35 %,
    // 99.9 % about 70 %, worst 74 % (before the budget pass: worst over
    // 100 % paced). The target is a worst case under 85 %.
    assert!(p999 < 85.0, "99.9 % of callbacks took up to {p999:.1} % of the budget");
}
