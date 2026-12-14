//! The resonator piano voice's app pieces (M8): a frame at a time is the
//! block render bit for bit; a neutral voicing and no seed are `start`; a
//! seed makes the strike's noise independent of the voice's history; a
//! harder hammer is brighter, not louder; a bend turns the strings and comes
//! back exactly; a lifted damper lets the strings ring; a higher floor culls
//! sooner; a felt strip softens the knock and leaves the strings (M10); a
//! centred low end plays in phase at the same power (M10). None of it
//! touches the pinned goldens (their own tests).
#[path = "golden/resonator_piano.rs"]
mod golden;
use golden::*;
use note_dsp::resonator_piano::{Voicing, FRAME_CULL};

const RATE: f32 = 48000.0;

/// `frames` frames by `next_frame`, interleaved, with key ups at the given
/// frames.
fn by_frames(v: &mut Voice, frames: usize, ups: &[usize]) -> Vec<f32> {
    let mut out = Vec::with_capacity(2 * frames);
    for f in 0..frames {
        if ups.contains(&f) {
            v.release(0.2);
        }
        let [l, r] = v.next_frame();
        out.push(l);
        out.push(r);
    }
    out
}
/// The same by block renders of [`FRAME_CULL`] (both channels).
fn by_blocks(v: &mut Voice, frames: usize, ups: &[usize]) -> Vec<f32> {
    let n = FRAME_CULL as usize;
    let mut out = Vec::with_capacity(2 * frames);
    let (mut l, mut r) = (vec![0.0f32; n], vec![0.0f32; n]);
    let mut at = 0;
    while at < frames {
        if ups.contains(&at) {
            v.release(0.2);
        }
        let len = n.min(frames - at);
        l[..len].fill(0.0);
        r[..len].fill(0.0);
        v.render_add_stereo(&mut l[..len], &mut r[..len]);
        for i in 0..len {
            out.push(l[i]);
            out.push(r[i]);
        }
        at += len;
    }
    out
}
fn bits(x: &[f32]) -> Vec<u32> {
    x.iter().map(|v| v.to_bits()).collect()
}
fn rms(x: &[f32]) -> f64 {
    (x.iter().map(|v| f64::from(*v).powi(2)).sum::<f64>() / x.len().max(1) as f64).sqrt()
}
fn render(v: &mut Voice, frames: usize) -> Vec<f32> {
    let (mut l, mut r) = (vec![0.0f32; frames], vec![0.0f32; frames]);
    for (l, r) in l.chunks_mut(256).zip(r.chunks_mut(256)) {
        v.render_add_stereo(l, r);
    }
    l.iter().zip(&r).flat_map(|(l, r)| [*l, *r]).collect()
}

#[test]
fn a_frame_at_a_time_is_the_block_render_bit_for_bit() {
    // Mono keys (the attack's, with dampers, an arrival and the
    // longitudinal motion) and imaged keys, released on block boundaries;
    // long enough that modes are culled.
    for (name, tables) in [
        (
            "mono",
            with_damper(&with_arrival(&with_longitudinal(&knock_tables()))),
        ),
        ("image", with_damper(&with_longitudinal(&image_tables()))),
        ("plain", tables()),
    ] {
        for (key, velocity) in [(28u8, 0.9f32), (60, 0.5), (96, 0.95)] {
            let frames = 96_000;
            let ups = [128 * 300];
            let mut a = Voice::new(RATE).unwrap();
            let mut b = Voice::new(RATE).unwrap();
            assert!(a.start(&tables, key, velocity));
            assert!(b.start(&tables, key, velocity));
            let fa = by_frames(&mut a, frames, &ups);
            let fb = by_blocks(&mut b, frames, &ups);
            assert!(fa.iter().any(|v| *v != 0.0), "{name} {key} sounds");
            assert_eq!(bits(&fa), bits(&fb), "{name} key {key}");
            assert_eq!(
                a.live_modes(),
                b.live_modes(),
                "{name} key {key} culled alike"
            );
        }
    }
}

#[test]
fn a_neutral_voicing_without_a_seed_is_start() {
    let tables = with_damper(&image_tables());
    for key in [28u8, 60, 96] {
        let mut a = Voice::new(RATE).unwrap();
        let mut b = Voice::new(RATE).unwrap();
        a.start(&tables, key, 0.7);
        b.start_with(&tables, key, 0.7, Voicing::NEUTRAL, None);
        assert_eq!(bits(&render(&mut a, 24000)), bits(&render(&mut b, 24000)));
    }
}

#[test]
fn a_seeded_strike_does_not_depend_on_the_voices_history() {
    let tables = image_tables();
    let mut a = Voice::new(RATE).unwrap();
    let mut b = Voice::new(RATE).unwrap();
    // b has played other notes before.
    for key in [28u8, 96, 60] {
        b.start(&tables, key, 0.5);
        render(&mut b, 4800);
    }
    a.start_with(&tables, 60, 0.7, Voicing::NEUTRAL, Some(12345));
    b.start_with(&tables, 60, 0.7, Voicing::NEUTRAL, Some(12345));
    assert_eq!(bits(&render(&mut a, 9600)), bits(&render(&mut b, 9600)));
    // Another seed is another strike's noise.
    let mut c = Voice::new(RATE).unwrap();
    c.start_with(&tables, 60, 0.7, Voicing::NEUTRAL, Some(54321));
    a.start_with(&tables, 60, 0.7, Voicing::NEUTRAL, Some(12345));
    assert_ne!(bits(&render(&mut a, 4800)), bits(&render(&mut c, 4800)));
}

/// Mid channel's energy above `hz` against all of it, over a window.
fn high_share(x: &[f32], hz: f64) -> f64 {
    // A one-pole highpass is enough to compare two renders.
    let a = (-std::f64::consts::TAU * hz / f64::from(RATE)).exp();
    let (mut prev, mut y) = (0.0f64, 0.0f64);
    let (mut hi, mut all) = (0.0, 0.0);
    for f in x.chunks(2) {
        let m = 0.5 * (f64::from(f[0]) + f64::from(f[1]));
        y = a * (y + m - prev);
        prev = m;
        hi += y * y;
        all += m * m;
    }
    hi / all.max(1e-30)
}

#[test]
fn a_harder_hammer_is_brighter_not_louder() {
    let tables = image_tables();
    let strike = |h: f32| {
        let mut v = Voice::new(RATE).unwrap();
        v.start_with(
            &tables,
            60,
            0.6,
            Voicing {
                hardness: h,
                felt: 0.0,
                centre_hz: 0.0,
            },
            Some(7),
        );
        render(&mut v, 24000)
    };
    let (soft, mid, hard) = (strike(-1.0), strike(0.0), strike(1.0));
    let (s, m, h) = (
        high_share(&soft, 2000.0),
        high_share(&mid, 2000.0),
        high_share(&hard, 2000.0),
    );
    assert!(s < m && m < h, "{s} {m} {h}");
    let db = |x: &[f32]| 20.0 * (rms(x) / rms(&mid)).log10();
    assert!(
        db(&soft).abs() < 3.0 && db(&hard).abs() < 3.0,
        "{} {}",
        db(&soft),
        db(&hard)
    );
}

/// The frequency of a one-partial key from its zero crossings.
fn frequency(x: &[f32]) -> f64 {
    let mono: Vec<f32> = x.chunks(2).map(|f| f[0]).collect();
    let crossings = mono
        .windows(2)
        .filter(|w| w[0] <= 0.0 && w[1] > 0.0)
        .count();
    crossings as f64 * f64::from(RATE) / mono.len() as f64
}
fn one_partial() -> Tables {
    let mut key = tables().keys()[1].clone();
    key.partials.truncate(1);
    key.partials[0].mode_count = 1;
    key.partials[0].modes[0].t60 = 30.0;
    key.body.clear();
    Tables::new(0.5625, vec![key]).unwrap()
}

#[test]
fn a_bend_turns_the_strings_and_comes_back_exactly() {
    let tables = one_partial();
    let mut v = Voice::new(RATE).unwrap();
    let mut plain = Voice::new(RATE).unwrap();
    v.start(&tables, 60, 0.7);
    plain.start(&tables, 60, 0.7);
    let f0 = frequency(&render(&mut v, 48000));
    render(&mut plain, 48000);
    v.bend(12.0);
    let up = frequency(&render(&mut v, 48000));
    render(&mut plain, 48000);
    assert!((up / f0 - 2.0).abs() < 0.01, "{f0} -> {up}");
    v.bend(-2.0);
    let down = frequency(&render(&mut v, 48000));
    render(&mut plain, 48000);
    assert!((down / f0 - 2f64.powf(-2.0 / 12.0)).abs() < 0.01, "{down}");
    // Back to the key: the same pitch and the same decay as never bent.
    v.bend(0.0);
    let a = render(&mut v, 48000);
    let b = render(&mut plain, 48000);
    assert!((frequency(&a) / f0 - 1.0).abs() < 0.005);
    assert!(
        (rms(&a) / rms(&b) - 1.0).abs() < 0.02,
        "{} {}",
        rms(&a),
        rms(&b)
    );
}

#[test]
fn a_lifted_damper_lets_the_strings_ring() {
    let tables = with_damper(&image_tables());
    let tail = |lift: Option<f32>| {
        let mut v = Voice::new(RATE).unwrap();
        v.start(&tables, 60, 0.7);
        render(&mut v, 9600);
        if let Some(lift) = lift {
            v.release_lifted(0.2, lift);
        }
        render(&mut v, 24000)[24000..].to_vec()
    };
    let held = rms(&tail(None));
    let damped = rms(&tail(Some(0.0)));
    // Raised a little, the felt grazes the string (LIVE.md problem 12):
    // no dead zone, the knob's height acts from zero.
    let graze = rms(&tail(Some(0.05)));
    let half = rms(&tail(Some(0.15)));
    // A third of the rise: the felt clears a mezzo-forte middle string.
    let clear = rms(&tail(Some(0.35)));
    let lifted = rms(&tail(Some(1.0)));
    assert!(damped < graze && graze < half && half < held, "{damped} {graze} {half} {held}");
    assert!(clear > 0.97 * held, "{clear} {held}");
    assert_eq!(lifted, held, "fully lifted, the key up does nothing");
    // Zero lift is `release`.
    let mut a = Voice::new(RATE).unwrap();
    let mut b = Voice::new(RATE).unwrap();
    a.start(&tables, 28, 0.8);
    b.start(&tables, 28, 0.8);
    render(&mut a, 4800);
    render(&mut b, 4800);
    a.release(0.2);
    b.release_lifted(0.2, 0.0);
    assert_eq!(bits(&render(&mut a, 24000)), bits(&render(&mut b, 24000)));
}

#[test]
fn a_higher_floor_culls_sooner() {
    let tables = knock_tables();
    let mut a = Voice::new(RATE).unwrap();
    let mut b = Voice::new(RATE).unwrap();
    b.set_floor(-100.0);
    a.start(&tables, 60, 0.6);
    b.start(&tables, 60, 0.6);
    render(&mut a, 96000);
    render(&mut b, 96000);
    assert!(
        b.live_modes() < a.live_modes(),
        "{} {}",
        b.live_modes(),
        a.live_modes()
    );
}

fn voiced(tables: &Tables, key: u8, voicing: Voicing, frames: usize) -> Vec<f32> {
    let mut v = Voice::new(RATE).unwrap();
    v.start_with(tables, key, 0.6, voicing, Some(7));
    render(&mut v, frames)
}

#[test]
fn a_felt_strip_softens_the_knock_and_leaves_the_strings() {
    let tables = image_tables();
    let plain = voiced(&tables, 60, Voicing::NEUTRAL, 72000);
    let none = voiced(
        &tables,
        60,
        Voicing {
            felt: 0.0,
            ..Voicing::NEUTRAL
        },
        72000,
    );
    assert_eq!(bits(&plain), bits(&none), "no strip is no change");
    let felt = voiced(
        &tables,
        60,
        Voicing {
            felt: 1.0,
            ..Voicing::NEUTRAL
        },
        72000,
    );
    // The knock alone (a key with no strings or ring): about
    // FELT_KNOCK_DB quieter, and less of it up high.
    let mut key = image_tables().keys()[1].clone();
    key.partials.clear();
    key.body.clear();
    key.image.partials.clear();
    key.image.body.clear();
    let knock = Tables::new(0.5625, vec![key]).unwrap();
    let midi = knock.keys()[0].midi;
    let a = voiced(&knock, midi, Voicing::NEUTRAL, 9600);
    let b = voiced(
        &knock,
        midi,
        Voicing {
            felt: 1.0,
            ..Voicing::NEUTRAL
        },
        9600,
    );
    let quieter = 20.0 * (rms(&b) / rms(&a)).log10();
    assert!(quieter < -6.0 && quieter > -14.0, "{quieter}");
    assert!(
        high_share(&b, 1000.0) < high_share(&a, 1000.0),
        "{} {}",
        high_share(&b, 1000.0),
        high_share(&a, 1000.0)
    );
    // The strings, once the knock has died (1-1.5 s): as they were.
    let tail = 2 * 48000..2 * 72000;
    let diff: Vec<f32> = plain[tail.clone()]
        .iter()
        .zip(&felt[tail.clone()])
        .map(|(x, y)| x - y)
        .collect();
    assert!(
        rms(&diff) < 1e-4 * rms(&plain[tail.clone()]),
        "{}",
        rms(&diff)
    );
}

#[test]
fn a_centred_low_end_plays_in_phase_at_the_same_power() {
    let tables = image_tables();
    let corr = |x: &[f32]| {
        let (mut ll, mut rr, mut lr) = (0.0f64, 0.0f64, 0.0f64);
        for f in x.chunks(2) {
            let (l, r) = (f64::from(f[0]), f64::from(f[1]));
            ll += l * l;
            rr += r * r;
            lr += l * r;
        }
        lr / (ll * rr).sqrt()
    };
    let fitted = voiced(&tables, 28, Voicing::NEUTRAL, 48000);
    let centred = voiced(
        &tables,
        28,
        Voicing {
            centre_hz: 500.0,
            ..Voicing::NEUTRAL
        },
        48000,
    );
    let (c0, c1) = (corr(&fitted), corr(&centred));
    assert!(c1 > 0.97 && c1 > c0 + 0.05, "{c0} {c1}");
    let db = 20.0 * (rms(&centred) / rms(&fitted)).log10();
    assert!(db.abs() < 1.0, "{db}");
    // A key whose every string partial lies over twice the centre keeps
    // its strings' image: only the low ring and knock modes may move.
    let high = voiced(&tables, 96, Voicing::NEUTRAL, 24000);
    let high_c = voiced(
        &tables,
        96,
        Voicing {
            centre_hz: 150.0,
            ..Voicing::NEUTRAL
        },
        24000,
    );
    assert!(
        (corr(&high) - corr(&high_c)).abs() < 0.05,
        "{} {}",
        corr(&high),
        corr(&high_c)
    );
}
