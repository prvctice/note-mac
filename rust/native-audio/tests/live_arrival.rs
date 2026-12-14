//! One key press played live sounds one strike, wherever it lands.
//!
//! The piano budget pass (7ae7aa22) lets resonator voices render ahead in
//! blocks up to the end of the renderer's chunk; its proofs were offline
//! and sequenced renders. These tests play notes the way a key press
//! arrives: through the interactive host's live-keys path
//! (`Host::positioned_on` / `player_off`), its commands taken by the device
//! callback (`Renderer::output_to_device`, the call the output worker
//! makes) at callback sizes of 128, 256 and 512 frames and an irregular
//! run, each note preceded by an odd-sized callback so its start falls at
//! a different offset inside the callbacks and the renderer's chunks.
//!
//! For every stock instrument (and a library copy of the Piano):
//! - the device output with render-ahead on is bit for bit the output with
//!   every voice rendered one frame at a time (`set_render_ahead(false)`,
//!   the render before the pass);
//! - each note has exactly one energy onset in its first 300 ms (no flam,
//!   no "da dum").
//!
//! Run in debug (the default `cargo test`) the pool's render-ahead
//! assertions are live too: no rendered-ahead frame is skipped or dropped.
use note_native_audio::control::{Choice, Host};
use note_native_audio::note_instrument;
use note_native_audio::render::{Renderer, SeededEntropy};

const RATE: u32 = 48000;

/// (key, velocity, frames of the odd callback before it).
const NOTES: [(u8, f64, usize); 4] = [(36, 0.35, 37), (60, 0.8, 129), (72, 1.0, 211), (93, 0.55, 5)];
/// Seconds a note is held, and from its key press to the next.
const HELD: f64 = 0.35;
const APART: f64 = 1.1;

/// The device output of one session: `id` chosen, `NOTES` played live at
/// callbacks of `sizes` (cycled), and each note's press frame.
fn session(id: &str, json: &str, sizes: &[usize], ahead: bool) -> (Vec<f32>, Vec<usize>) {
    // The same host noise in both renders (as a bounce prepares it).
    let _seeded = SeededEntropy::enter(77);
    let (mut renderer, port) = Renderer::new(RATE).unwrap();
    renderer.set_render_ahead(ahead);
    // The device's monitor gate open, as the app opens it for its stream.
    port.shared
        .monitor_enabled
        .store(true, std::sync::atomic::Ordering::Release);
    let mut host = Host::interactive(port, RATE, Some(10.0)).unwrap();
    host.set_library_characters(note_instrument::signature_characters())
        .unwrap();
    host.put_instrument(id, json).unwrap();
    let mut out: Vec<f32> = Vec::new();
    let mut buffer = vec![0.0f32; 4096];
    let mut next = 0usize;
    // One callback of `odd` frames (odd > 0), else callbacks of `sizes`
    // until the host's clock reaches `t`; the host pumps after each, as the
    // app's control thread does between device callbacks.
    let mut run = |host: &mut Host, renderer: &mut Renderer, out: &mut Vec<f32>, odd: usize, t: f64| loop {
        let frames = if odd > 0 {
            odd
        } else if host.now() < t {
            next += 1;
            sizes[(next - 1) % sizes.len()]
        } else {
            break;
        };
        let b = &mut buffer[..frames * 2];
        b.fill(0.0);
        renderer.output_to_device(b, 2);
        out.extend(b.chunks(2).map(|s| 0.5 * (s[0] + s[1])));
        let now = host.now();
        host.pump(now).unwrap();
        if odd > 0 {
            break;
        }
    };
    run(&mut host, &mut renderer, &mut out, 0, 0.05);
    host.select_instrument(Choice::Custom(id.into())).unwrap();
    run(&mut host, &mut renderer, &mut out, 0, 0.6);
    let mut presses = Vec::new();
    for &(key, velocity, odd) in &NOTES {
        run(&mut host, &mut renderer, &mut out, odd, 0.0);
        let start = host.now();
        presses.push(out.len());
        host.positioned_on(key, velocity, None, None).unwrap();
        run(&mut host, &mut renderer, &mut out, 0, start + HELD);
        host.player_off(key).unwrap();
        run(&mut host, &mut renderer, &mut out, 0, start + APART);
    }
    let _ = host.stop("live arrival test");
    (out, presses)
}

/// Strikes in the 300 ms after `press` of a note on `key`, on the level of
/// windows of two of its periods (at least 10 ms) every 2.5 ms. The first is
/// the level's first rise to within 20 dB of the loudest window; another is
/// counted only after the level has fallen 6 dB from its high since the
/// last, and then only for an attack: a rise of 10 dB within one window, to
/// within 20 dB of the loudest. A piano's unison beating or a pad's swell
/// rises slower than that and is not a strike; a "da dum" is (the Piano's
/// own notes made into one are counted as two: `the_strike_count_hears_a_flam`).
fn onsets(x: &[f32], press: usize, key: u8) -> usize {
    let period = f64::from(RATE) / (440.0 * 2f64.powf((f64::from(key) - 69.0) / 12.0));
    let win = (RATE as usize / 100).max((2.0 * period) as usize);
    let hop = RATE as usize / 400;
    let lag = win.div_ceil(hop);
    let end = (press + RATE as usize * 3 / 10).min(x.len());
    let e: Vec<f64> = (press..end)
        .step_by(hop)
        .map(|a| {
            let c = &x[a..(a + win).min(x.len())];
            c.iter().map(|v| f64::from(*v) * f64::from(*v)).sum::<f64>() / win as f64
        })
        .collect();
    let peak = e.iter().cloned().fold(0.0, f64::max);
    if peak <= 0.0 {
        return 0;
    }
    let floor = peak * 0.01;
    let (mut count, mut armed, mut high) = (0, false, 0.0f64);
    for (i, &v) in e.iter().enumerate() {
        if count == 0 {
            if v > floor {
                count = 1;
                high = v;
            }
            continue;
        }
        high = high.max(v);
        if !armed && v < high / 4.0 {
            armed = true;
        }
        if armed && i >= lag && v > floor && v > 10.0 * e[i - lag] {
            count += 1;
            armed = false;
            high = v;
        }
    }
    count
}

fn instruments() -> Vec<(String, &'static str)> {
    let mut list: Vec<(String, &'static str)> = note_instrument::suite::SUITE
        .iter()
        .map(|(id, json)| ((*id).to_owned(), *json))
        .collect();
    // A library copy of the Piano's voice (any custom id plays it alike).
    list.push(("my-piano".into(), note_instrument::suite("note-piano").unwrap()));
    list
}

fn check(sizes: &[usize]) {
    let mut failures = Vec::new();
    for (id, json) in instruments() {
        let json = if id == "my-piano" {
            json.replacen("\"id\": \"note-piano\"", "\"id\": \"my-piano\"", 1)
                .replacen("\"id\":\"note-piano\"", "\"id\":\"my-piano\"", 1)
        } else {
            json.to_owned()
        };
        let (ahead, presses) = session(&id, &json, sizes, true);
        let (one, presses_one) = session(&id, &json, sizes, false);
        assert_eq!(presses, presses_one);
        assert!(
            ahead.iter().any(|v| v.abs() > 1e-4),
            "{id}: the device output was silent"
        );
        if let Some(i) = ahead.iter().zip(&one).position(|(a, b)| a.to_bits() != b.to_bits()) {
            failures.push(format!(
                "{id} at {sizes:?}: render-ahead differs from the one-frame render at frame {i} ({} vs {})",
                ahead[i], one[i]
            ));
        }
        assert_eq!(ahead.len(), one.len());
        for (n, &press) in presses.iter().enumerate() {
            let key = NOTES[n].0;
            let (count, reference) = (onsets(&ahead, press, key), onsets(&one, press, key));
            if count != 1 || reference != 1 {
                failures.push(format!(
                    "{id} at {sizes:?}: note {:?} has {count} onsets (one-frame render: {reference})",
                    NOTES[n]
                ));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn a_live_note_strikes_once_at_128_frame_callbacks() {
    check(&[128]);
}

#[test]
fn a_live_note_strikes_once_at_256_frame_callbacks() {
    check(&[256]);
}

#[test]
fn a_live_note_strikes_once_at_512_frame_callbacks() {
    check(&[512]);
}

#[test]
fn a_live_note_strikes_once_at_irregular_callbacks() {
    check(&[97, 333, 64, 511, 7, 256, 1000, 45]);
}

/// The strike count hears a "da dum": each of the Piano's live notes, its
/// first 40 ms at half level, 30 ms of nothing, then the note again.
#[test]
fn the_strike_count_hears_a_flam() {
    let json = note_instrument::suite("note-piano").unwrap();
    let (out, presses) = session("note-piano", json, &[256], true);
    for (n, &press) in presses.iter().enumerate() {
        let key = NOTES[n].0;
        assert_eq!(onsets(&out, press, key), 1, "{:?}", NOTES[n]);
        let note = &out[press..press + RATE as usize];
        let on = note.iter().position(|v| v.abs() > 1e-4).unwrap();
        let note = &note[on..];
        let (short, gap) = (RATE as usize * 4 / 100, RATE as usize * 7 / 100);
        let mut flam: Vec<f32> = (0..gap).map(|i| if i < short { 0.5 * note[i] } else { 0.0 }).collect();
        flam.extend_from_slice(note);
        assert_eq!(onsets(&flam, 0, key), 2, "a flam of {:?}", NOTES[n]);
    }
}
