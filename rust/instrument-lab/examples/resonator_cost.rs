//! What one resonator piano voice costs, piece by piece (the piano budget
//! pass, docs/piano/BUDGET.md): the strike's setup per key, the
//! per-frame render by live modes, and twenty voices rendered frame by
//! frame (as the engine does) against voice by voice. Nothing is played.
//!
//! ```text
//! cargo run --release --manifest-path rust/instrument-lab/Cargo.toml --example resonator_cost
//! ```
use note_dsp::resonator_piano::{Voice, Voicing};
use std::time::Instant;

fn main() {
    let tables = note_instrument::piano_tables::prepare("note-grand").unwrap();
    let rate = 48000.0f32;
    let voicing = Voicing { hardness: 0.0, felt: 0.0, centre_hz: 0.0 };
    // `LOOP=<seconds>`: strike a chord's keys over and over and render each
    // strike's first 0.15 s in blocks of 32 (for a profiler), then stop.
    if let Some(secs) = std::env::var("LOOP").ok().and_then(|v| v.parse::<f64>().ok()) {
        let mut v = Box::new(Voice::new(rate).unwrap());
        v.set_floor(-110.0);
        let end = Instant::now() + std::time::Duration::from_secs_f64(secs);
        let (mut l, mut r) = ([0.0f32; 32], [0.0f32; 32]);
        let mut n = 0u32;
        while Instant::now() < end {
            for key in [36u8, 48, 55, 60, 64, 67] {
                v.start_with(tables, key, 0.6, voicing, Some(n));
                n += 1;
                for _ in 0..(7200 / 32) {
                    let k = v.frames_to_cull().min(32);
                    v.next_frames(&mut l[..k], &mut r[..k]);
                    std::hint::black_box((&l, &r));
                }
            }
        }
        return;
    }
    // The strike's setup, per key.
    let mut v = Box::new(Voice::new(rate).unwrap());
    v.set_floor(-110.0);
    let mut worst = (0.0f64, 0u8);
    let mut total = 0.0;
    let mut n = 0;
    println!("key  start µs (min of 20)  live modes  frame ns (first 0.1 s)  frame ns (at 1 s)");
    for key in (21u8..=108).step_by(3) {
        let mut best = f64::MAX;
        for r in 0..20 {
            let t = Instant::now();
            v.start_with(tables, key, 0.6, voicing, Some(r));
            best = best.min(t.elapsed().as_secs_f64());
        }
        let live = v.live_modes();
        let t = Instant::now();
        for _ in 0..4800 {
            std::hint::black_box(v.next_frame());
        }
        let early = t.elapsed().as_secs_f64() / 4800.0;
        for _ in 0..(48000 - 9600) {
            std::hint::black_box(v.next_frame());
        }
        let t = Instant::now();
        for _ in 0..4800 {
            std::hint::black_box(v.next_frame());
        }
        let late = t.elapsed().as_secs_f64() / 4800.0;
        println!("{key:3}  {:8.1}  {live:4}  {:8.1}  {:8.1}  (live at 1 s {})", best * 1e6, early * 1e9, late * 1e9, v.live_modes());
        if best > worst.0 {
            worst = (best, key);
        }
        total += best;
        n += 1;
    }
    println!("start: worst {:.1} µs (key {}), mean {:.1} µs", worst.0 * 1e6, worst.1, total / n as f64 * 1e6);

    // Twenty voices (a dense pedalled passage), 256 frames: frame-major
    // (the engine's order) against voice-major.
    let keys: Vec<u8> = (0..20).map(|i| 36 + i * 2).collect();
    let mut voices: Vec<Box<Voice>> = keys
        .iter()
        .map(|&k| {
            let mut v = Box::new(Voice::new(rate).unwrap());
            v.set_floor(-110.0);
            v.start_with(tables, k, 0.6, voicing, Some(u32::from(k)));
            v
        })
        .collect();
    // Past the strikes' arrival.
    for v in &mut voices {
        for _ in 0..4800 {
            v.next_frame();
        }
    }
    let live: usize = voices.iter().map(|v| v.live_modes()).sum();
    let blocks = 200;
    let mut frame_major = f64::MAX;
    let mut voice_major = f64::MAX;
    for _ in 0..5 {
        let t = Instant::now();
        for _ in 0..blocks {
            for _ in 0..256 {
                let mut s = [0.0f32; 2];
                for v in &mut voices {
                    let x = v.next_frame();
                    s[0] += x[0];
                    s[1] += x[1];
                }
                std::hint::black_box(s);
            }
        }
        frame_major = frame_major.min(t.elapsed().as_secs_f64() / blocks as f64);
        let t = Instant::now();
        let mut buf = [[0.0f32; 2]; 256];
        for _ in 0..blocks {
            for v in &mut voices {
                for b in buf.iter_mut() {
                    let x = v.next_frame();
                    b[0] += x[0];
                    b[1] += x[1];
                }
            }
            std::hint::black_box(&buf);
        }
        voice_major = voice_major.min(t.elapsed().as_secs_f64() / blocks as f64);
    }
    let budget = 256.0 / 48000.0;
    println!(
        "20 voices ({live} live modes), 256 frames: frame-major {:.1} µs ({:.1} % of the budget), voice-major {:.1} µs ({:.1} %)",
        frame_major * 1e6,
        100.0 * frame_major / budget,
        voice_major * 1e6,
        100.0 * voice_major / budget
    );
}
