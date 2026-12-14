//! The strings' starting phases on the bass keys the fit has no recording
//! of (BASS2.md).
//!
//! **What the recordings say.** Each fitted take's partials (M2's mode
//! fits: every mode's complex amplitude in each channel at the onset) start
//! at phases that no delay lines up: over A0-B2, the strongest mode of each
//! partial, its phase compensated by the best delay within +-30 ms, sums to
//! a mean resultant length of about 0.45 over 35-40 partials, where the same
//! partials at uniformly drawn phases reach about 0.38 by the same search
//! (and a phase-locked pulse train 1). Neither a strike-position sign
//! pattern nor a delay explains them: the board and the room between the
//! bridge and the microphones answer each partial with a phase of its own
//! (their modes are dense there), so the recorded partials start at what is
//! close to uniformly random phases.
//!
//! **What the tables had.** A fitted key keeps its own unison modes and
//! image, read from the recordings. A held-out or law key takes its levels
//! and decays from the laws and its pans from the image's smooth laws,
//! whose left channel carries no phase: every partial's leading mode starts
//! in sine phase in the left channel and at a smoothly varying phase in the
//! right. So each period is one sharp spike, a phase-locked pulse train:
//! Eb1's crest 3.2-3.3 dB over the recording's, its envelope's swing within
//! each period (`piano_study::hearing`'s buzz) 0.84 against 0.68.
//!
//! **The law.** On every bass key (A0-B2) without a recording, partial
//! `n`'s modes are all turned by one angle, drawn uniformly in [-pi, pi)
//! from a hash of the key and `n` (deterministic: the same tables every
//! bake). Their unison structure, their decays and the image between the
//! channels are kept: only where the partial starts in its cycle moves.
//! Fitted keys keep their own phases; the middle and treble are untouched.
use super::fit::{dither, Role};
use super::modes::TakeModes;
use note_dsp::resonator_piano::Key;
use std::f64::consts::{PI, TAU};
use std::fmt::Write as _;

/// The highest key the law turns (B2, the bass's top, as the arrival's).
pub const PHASE_TOP: u8 = 47;
/// The hash's salt for the phase draw.
const SALT: u32 = 0x0b45_5202;

/// Partial `n`'s turn on key `midi`, radians in [-pi, pi).
pub fn turn(midi: u8, n: usize) -> f64 {
    dither(midi, n, SALT) * TAU - PI
}

fn wrap(x: f64) -> f64 {
    (x + PI).rem_euclid(TAU) - PI
}

/// Turn every bass key without a recording; returns how many keys moved.
pub fn apply(keys: &mut [(Key, Role)]) -> usize {
    let mut moved = 0;
    for (key, role) in keys.iter_mut() {
        if *role == Role::Fitted || key.midi > PHASE_TOP {
            continue;
        }
        for (i, p) in key.partials.iter_mut().enumerate() {
            let th = turn(key.midi, i + 1);
            for m in p.modes.iter_mut().take(usize::from(p.mode_count)) {
                m.phase = wrap(f64::from(m.phase) + th) as f32;
            }
        }
        moved += 1;
    }
    moved
}

/// The largest mean resultant length of `phases` (radians, at `hz`) over
/// delays within +-30 ms in 0.05 ms steps.
fn coherence(parts: &[(f64, f64)]) -> f64 {
    let mut best = 0.0f64;
    for i in -600i32..=600 {
        let tau = f64::from(i) * 5e-5;
        let (mut re, mut im) = (0.0, 0.0);
        for &(hz, ph) in parts {
            let a = ph + TAU * hz * tau;
            re += a.cos();
            im += a.sin();
        }
        best = best.max((re * re + im * im).sqrt() / parts.len() as f64);
    }
    best
}

/// What the recordings' phases say, for the report: per fitted bass take
/// at layers 7 and 15, the delay-compensated coherence of each partial's
/// strongest mode in the left channel, against the same partials at
/// uniformly drawn phases.
pub fn report(modes: &[TakeModes], roles: &std::collections::BTreeMap<u8, Role>) -> String {
    let mut rows = Vec::new();
    for t in modes {
        if t.midi > PHASE_TOP
            || roles.get(&t.midi) != Some(&Role::Fitted)
            || !(t.layer == 7 || t.layer == 15)
        {
            continue;
        }
        let parts: Vec<(f64, f64)> = t
            .partials
            .iter()
            .filter_map(|(_, f)| {
                f.modes
                    .iter()
                    .max_by(|a, b| a.amp[0].norm().total_cmp(&b.amp[0].norm()))
                    .map(|m| (f.hz, m.amp[0].arg()))
            })
            .collect();
        if parts.len() < 8 {
            continue;
        }
        let drawn: Vec<(f64, f64)> = parts
            .iter()
            .enumerate()
            .map(|(i, &(hz, _))| (hz, dither(t.midi, i + 1, SALT ^ u32::from(t.layer)) * TAU))
            .collect();
        rows.push((
            t.name.clone(),
            parts.len(),
            coherence(&parts),
            coherence(&drawn),
        ));
    }
    let mut md = String::from("\n## The strings' starting phases (BASS2)\n\nPer fitted bass take (layers 7 and 15): the strongest mode of each fitted partial, its left-channel phase at the onset, compensated by the delay (within +-30 ms) that lines the partials up best; the mean resultant length there (1: a pulse train), against the same partials at uniformly drawn phases searched the same way. Bass keys without a recording take a uniformly drawn turn per partial (`--phase off` leaves it out).\n\n| take | partials | recording | uniform draw |\n|---|---:|---:|---:|\n");
    let (mut a, mut b) = (0.0, 0.0);
    for (name, n, r, d) in &rows {
        let _ = writeln!(md, "| {name} | {n} | {r:.2} | {d:.2} |");
        a += r;
        b += d;
    }
    if !rows.is_empty() {
        let k = rows.len() as f64;
        let _ = writeln!(md, "| mean | | {:.2} | {:.2} |", a / k, b / k);
    }
    md
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turns_are_spread_and_repeatable() {
        let v: Vec<f64> = (1..=400).map(|n| turn(27, n)).collect();
        assert!(v.iter().all(|x| (-PI..PI).contains(x)));
        assert_eq!(turn(27, 5), turn(27, 5));
        let (re, im) = v
            .iter()
            .fold((0.0, 0.0), |(a, b), x| (a + x.cos(), b + x.sin()));
        assert!((re * re + im * im).sqrt() / 400.0 < 0.15);
        assert!((wrap(3.0 + 1.0) - (4.0 - TAU)).abs() < 1e-12);
    }
}
