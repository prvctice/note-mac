//! The resonator piano's real-time budget (docs/piano/BUDGET.md), in terms
//! that do not depend on the machine's speed: how much work the stock
//! tables give a voice on the stress pattern, frame by frame, and that the
//! block render the engine now uses plays exactly the frames of the
//! one-frame render. The timed check is `#[ignore]`d in native-audio
//! (`tests/piano_budget.rs`) with its recipe in the doc.
use note_dsp::resonator_piano::{Voice, Voicing, BAND_UNITS};

const RATE: f32 = 48000.0;

fn voice() -> Box<Voice> {
    let mut v = Box::new(Voice::new(RATE).unwrap());
    // The pool's floor (resonator_voice::FLOOR_DB).
    v.set_floor(-110.0);
    v
}

/// The stress pattern on one piano (callback_cost's `dense`): six notes on
/// every beat at 100 bpm, each key up after 0.9 beat (the damper lands, no
/// pedal), four voicings around C3, for `beats` beats. Returns each 32-frame
/// step's summed work (mode units) and voices still sounding.
fn stress(beats: usize) -> Vec<(u32, usize)> {
    let tables = note_instrument::piano_tables::prepare("note-grand").unwrap();
    let voicings: [[i32; 6]; 4] = [[0, 7, 12, 16, 19, 24], [-3, 4, 9, 12, 16, 21], [-7, 0, 5, 9, 12, 17], [-5, 2, 7, 11, 14, 19]];
    let beat = (0.6 * RATE) as usize;
    let held = (0.54 * RATE) as usize;
    let mut voices: Vec<(Box<Voice>, usize)> = Vec::new();
    let mut out = Vec::new();
    let (mut l, mut r) = ([0.0f32; 32], [0.0f32; 32]);
    let mut seed = 1;
    for frame in (0..beats * beat).step_by(32) {
        if frame % beat == 0 {
            let b = frame / beat;
            for (k, step) in voicings[(b / 4) % 4].iter().enumerate() {
                let mut v = voice();
                let key = (48 + step) as u8;
                v.start_with(tables, key, 0.55 + 0.05 * k as f32, Voicing::NEUTRAL, Some(seed));
                seed += 1;
                voices.push((v, frame + held));
            }
        }
        for (v, up) in &mut voices {
            if *up >= frame && *up < frame + 32 {
                v.release(0.1);
            }
            let mut done = 0;
            while done < 32 {
                let n = v.frames_to_cull().min(32 - done);
                v.next_frames(&mut l[..n], &mut r[..n]);
                done += n;
            }
        }
        voices.retain(|(v, _)| v.is_active());
        out.push((voices.iter().map(|(v, _)| v.work()).sum(), voices.len()));
    }
    out
}

#[test]
fn the_stress_pattern_stays_within_its_measured_work() {
    // Twenty beats: every voicing, the strikes' knocks, the key-up thumps
    // and the dampers' tails all overlapping.
    let steps = stress(20);
    let most = steps.iter().map(|s| s.0).max().unwrap();
    let mean = steps.iter().map(|s| u64::from(s.0)).sum::<u64>() / steps.len() as u64;
    let voices = steps.iter().map(|s| s.1).max().unwrap();
    println!("stress pattern, one piano: most work {most} units, mean {mean}, most voices {voices} (band = {BAND_UNITS} units)");
    // Measured on the stock tables (2026-11-16): most 3055 units, mean 1676,
    // 24 voices (BUDGET.md). A tenth over is a regression to look into: the
    // tables, the floor or the dampers giving the voices more to do. The
    // callback's cost follows this work (BUDGET.md).
    assert!(most <= 3400, "most work {most} units: over the budget's bound (BUDGET.md)");
    assert!(mean <= 1850, "mean work {mean} units: over the budget's bound (BUDGET.md)");
    assert!(voices <= 26, "{voices} voices sounding: the dampers no longer end the notes in time");
}

#[test]
fn a_block_render_plays_the_frames_of_the_one_frame_render() {
    let tables = note_instrument::piano_tables::prepare("note-grand").unwrap();
    for (key, velocity) in [(21u8, 0.9f32), (45, 0.4), (60, 0.7), (88, 0.2), (100, 1.0)] {
        let (mut a, mut b) = (voice(), voice());
        a.start_with(tables, key, velocity, Voicing::NEUTRAL, Some(7));
        b.start_with(tables, key, velocity, Voicing::NEUTRAL, Some(7));
        let mut want = Vec::new();
        let mut got = Vec::new();
        // Blocks of every length up to 32, never past a cull; the key comes
        // up and the strings bend between blocks, as the engine changes a
        // voice only between them.
        let mut frame = 0usize;
        let mut size = 1usize;
        let (mut l, mut r) = ([0.0f32; 32], [0.0f32; 32]);
        while frame < 40_000 {
            let n = size.min(b.frames_to_cull());
            if frame >= 20_000 && frame < 20_000 + n {
                a.release(0.1);
                b.release(0.1);
            }
            if frame % 3_200 < n {
                let bend = (frame / 3_200) as f32 * 0.05;
                a.bend(bend);
                b.bend(bend);
            }
            for _ in 0..n {
                want.push(a.next_frame());
            }
            b.next_frames(&mut l[..n], &mut r[..n]);
            got.extend((0..n).map(|k| [l[k], r[k]]));
            assert_eq!(a.is_active(), b.is_active());
            frame += n;
            size = size % 32 + 1;
        }
        assert!(want.iter().any(|s| s[0] != 0.0), "key {key} is silent");
        for (i, (w, g)) in want.iter().zip(&got).enumerate() {
            assert!(
                w[0].to_bits() == g[0].to_bits() && w[1].to_bits() == g[1].to_bits(),
                "key {key}: frame {i} differs ({w:?} against {g:?})"
            );
        }
    }
}
