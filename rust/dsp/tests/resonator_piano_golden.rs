//! Pins the resonator piano voice's render bit for bit (its own golden; no
//! existing golden is touched), and checks what the pin stands for: the
//! voice sounds, starts silent, and the treble key's culled modes leave it
//! active only while it rings.
#[path = "golden/resonator_piano.rs"]
mod golden;
use golden::*;

// Re-pinned once, deliberately, after merging piano/release 807aea27 into
// piano/live (docs/piano/LIVE.md, pass 10): every pin below moved with the
// voice's own changes since they were set: piano/live's per-mode rise and
// onset law (pass 1), its hammer-grid read and restrike take-over, and
// piano/release's key up (felt landing, the damper's laws, the half pedal).
// All six were already red at d128f882; nothing here reads the shipped tables.
// Every pin below re-pinned once (LIVE.md 14, night/integration): poles
// held inside their radius at the strike (`resonator_piano::inside`).
// Every pin below re-pinned once more (LIVE.md 16): the test tables' body
// ring and attack modes now take their frequencies' powers by plain
// multiplication (`golden::power`), not `powi`, whose last bit differed
// between debug and release builds, so the pins held in one build only.
// The voice is unchanged; the pins now hold in both.
const PINNED: [(u32, u64); 2] = [(48000, 0x88c89b47f8b4c464), (44100, 0x04c52136203662cd)];
/// The voice with its attack (M3), pinned on its own: the force pulse into
/// body modes and the shaped noise.
const KNOCK_PINNED: [(u32, u64); 2] = [(48000, 0x978048f9176cc899), (44100, 0xb6bb6324f0c5fc4d)];
/// The voice with its image (M4), pinned on its own: both channels,
/// interleaved.
const IMAGE_PINNED: [(u32, u64); 2] = [(48000, 0xa9649c3a6a4e90a5), (44100, 0x551158b669bfc321)];

/// The voice with its longitudinal motion (BASS.md), pinned on its own:
/// mono (the attack's keys) and both channels (the image's), interleaved.
const LONG_PINNED: [(u32, u64, u64); 2] = [
    (48000, 0x1f53acce61af18c6, 0x26b715fc0d193b0b),
    (44100, 0xeed21796ed9cebdd, 0xaa1af082463c2715),
];

/// The voice with its arrival (ATTACK.md), pinned on its own: mono (the
/// attack's keys) and both channels (the image's, with the longitudinal
/// motion), interleaved.
const ARRIVAL_PINNED: [(u32, u64, u64); 2] = [
    (48000, 0x7d638779a524a3fe, 0xbd1a82df89bfb0c2),
    (44100, 0xecf2a359f449f16f, 0x3917e51b11b6c2a4),
];

/// The voice with its dampers (M5), pinned on its own: mono (the attack's
/// keys with their arrival and longitudinal motion) and both channels (the
/// image's), interleaved. The bass key comes up at frame 237, before
/// its fundamental arrives. These pins include the bounded felt buzz
/// on that early release. Only the damper landing changed in 0.9.28.
const DAMPER_PINNED: [(u32, u64, u64); 2] = [
    (48000, 0x70191e3f6e977ada, 0x3077a998ad060af6),
    (44100, 0xd4766a7462dd9a2e, 0xd5484f8310e2f2ff),
];

#[test]
fn resonator_piano_render_is_pinned() {
    let mut got = Vec::new();
    for (rate, _) in PINNED {
        let out = render(rate as f32);
        assert_eq!(out[0], 0.0, "starts in sine phase");
        let peak = out.iter().fold(0.0f32, |m, v| m.max(v.abs()));
        assert!(peak > 0.05 && peak < 4.0, "peak {peak}");
        assert!(out.iter().all(|v| v.is_finite()));
        got.push((rate, fnv(&out)));
    }
    eprintln!("{got:x?}");
    for ((rate, hash), (_, pinned)) in got.iter().zip(PINNED) {
        assert_eq!(*hash, pinned, "resonator piano at {rate} Hz");
    }
}

#[test]
fn the_same_strike_renders_the_same_bits_twice() {
    assert_eq!(fnv(&render(48000.0)), fnv(&render(48000.0)));
}

#[test]
fn the_attack_render_is_pinned() {
    let tables = knock_tables();
    let mut got = Vec::new();
    for (rate, _) in KNOCK_PINNED {
        let out = render_tables(&tables, rate as f32);
        let plain = render(rate as f32);
        // The knock sounds at the strike, on top of the strings' first
        // millisecond (their upper partials rise within a few ms of it
        // since LIVE.md problem 1, so the knock no longer has it alone).
        let early = |o: &[f32]| o[..48].iter().fold(0.0f32, |m, v| m.max(v.abs()));
        assert!(
            early(&out) > 1.4 * early(&plain),
            "{} {}",
            early(&out),
            early(&plain)
        );
        assert!(out.iter().all(|v| v.is_finite()));
        got.push((rate, fnv(&out)));
    }
    eprintln!("{got:x?}");
    for ((rate, hash), (_, pinned)) in got.iter().zip(KNOCK_PINNED) {
        assert_eq!(
            *hash, pinned,
            "resonator piano with its attack at {rate} Hz"
        );
    }
    assert_eq!(fnv(&render_tables(&tables, 48000.0)), got[0].1);
}

#[test]
fn without_an_image_both_channels_are_the_mono_voice_bit_for_bit() {
    for tables in [tables(), knock_tables()] {
        let mono = render_tables(&tables, 48000.0);
        let stereo = render_stereo(&tables, 48000.0);
        for (i, m) in mono.iter().enumerate() {
            assert_eq!(m.to_bits(), stereo[2 * i].to_bits(), "left at {i}");
            assert_eq!(m.to_bits(), stereo[2 * i + 1].to_bits(), "right at {i}");
        }
    }
}

#[test]
fn the_image_render_is_pinned() {
    let tables = image_tables();
    let mut got = Vec::new();
    for (rate, _) in IMAGE_PINNED {
        let out = render_stereo(&tables, rate as f32);
        assert!(out.iter().all(|v| v.is_finite()));
        let (l, r): (Vec<f32>, Vec<f32>) = out.chunks(2).map(|c| (c[0], c[1])).unzip();
        // The channels differ, and each sounds.
        let power = |x: &[f32]| x.iter().map(|v| f64::from(*v) * f64::from(*v)).sum::<f64>();
        assert!(power(&l) > 1.0 && power(&r) > 1.0);
        assert!(l.iter().zip(&r).any(|(a, b)| (a - b).abs() > 1e-3));
        // Power is kept: each channel within 6 dB of the mono voice's.
        let mono = power(&render_tables(&knock_tables(), rate as f32));
        for p in [power(&l), power(&r)] {
            assert!((10.0 * (p / mono).log10()).abs() < 6.0, "{p} {mono}");
        }
        got.push((rate, fnv(&out)));
    }
    eprintln!("{got:x?}");
    for ((rate, hash), (_, pinned)) in got.iter().zip(IMAGE_PINNED) {
        assert_eq!(*hash, pinned, "resonator piano with its image at {rate} Hz");
    }
    assert_eq!(fnv(&render_stereo(&tables, 48000.0)), got[0].1);
}

#[test]
fn the_longitudinal_render_is_pinned() {
    let mono = with_longitudinal(&knock_tables());
    let stereo = with_longitudinal(&image_tables());
    let mut got = Vec::new();
    for (rate, _, _) in LONG_PINNED {
        let a = render_tables(&mono, rate as f32);
        let b = render_stereo(&stereo, rate as f32);
        assert!(a.iter().chain(&b).all(|v| v.is_finite()));
        // The response is added to the strings, which play as before:
        // the difference sounds, and is far under the strings.
        let plain = render_tables(&knock_tables(), rate as f32);
        let power = |x: &[f32]| x.iter().map(|v| f64::from(*v) * f64::from(*v)).sum::<f64>();
        let diff: Vec<f32> = a.iter().zip(&plain).map(|(x, y)| x - y).collect();
        let ratio = 10.0 * (power(&diff) / power(&plain)).log10();
        assert!(ratio > -60.0 && ratio < -6.0, "{ratio}");
        got.push((rate, fnv(&a), fnv(&b)));
    }
    eprintln!("{got:x?}");
    for ((rate, a, b), (_, pa, pb)) in got.iter().zip(LONG_PINNED) {
        assert_eq!(*a, pa, "longitudinal, mono, at {rate} Hz");
        assert_eq!(*b, pb, "longitudinal, stereo, at {rate} Hz");
    }
}

#[test]
fn without_a_longitudinal_motion_the_voice_is_unchanged() {
    // The pinned renders above hold it; here the same tables with an empty
    // motion read back identical.
    let t = knock_tables();
    let mut keys = t.keys().to_vec();
    for k in &mut keys {
        k.longitudinal = Longitudinal::default();
    }
    let same = Tables::new(t.reference_velocity(), keys).unwrap();
    assert_eq!(
        fnv(&render_tables(&same, 48000.0)),
        fnv(&render_tables(&t, 48000.0))
    );
}

#[test]
fn the_arrival_render_is_pinned() {
    let mono = with_arrival(&knock_tables());
    let stereo = with_arrival(&with_longitudinal(&image_tables()));
    let mut got = Vec::new();
    for (rate, _, _) in ARRIVAL_PINNED {
        let a = render_tables(&mono, rate as f32);
        let b = render_stereo(&stereo, rate as f32);
        assert!(a.iter().chain(&b).all(|v| v.is_finite()));
        // The same strings, later: after the first 50 ms the arrival only
        // shifts them, so the power over 0.05-1 s is within 1 dB.
        let plain = render_tables(&knock_tables(), rate as f32);
        let power = |x: &[f32]| x.iter().map(|v| f64::from(*v) * f64::from(*v)).sum::<f64>();
        let (s, e) = ((0.05 * rate as f32) as usize, rate as usize);
        let ratio = 10.0 * (power(&a[s..e]) / power(&plain[s..e])).log10();
        assert!(ratio.abs() < 1.0, "{ratio}");
        got.push((rate, fnv(&a), fnv(&b)));
    }
    eprintln!("{got:x?}");
    for ((rate, a, b), (_, pa, pb)) in got.iter().zip(ARRIVAL_PINNED) {
        assert_eq!(*a, pa, "arrival, mono, at {rate} Hz");
        assert_eq!(*b, pb, "arrival, stereo, at {rate} Hz");
    }
}

#[test]
fn without_an_arrival_the_voice_is_unchanged() {
    // An empty arrival reads back identical to the pinned attack render.
    let t = knock_tables();
    let mut keys = t.keys().to_vec();
    for k in &mut keys {
        k.arrival = Arrival::default();
    }
    let same = Tables::new(t.reference_velocity(), keys).unwrap();
    assert_eq!(
        fnv(&render_tables(&same, 48000.0)),
        fnv(&render_tables(&t, 48000.0))
    );
}

#[test]
fn the_damper_render_is_pinned() {
    let mono_plain = with_arrival(&with_longitudinal(&knock_tables()));
    let stereo_plain = with_arrival(&with_longitudinal(&image_tables()));
    let (mono, stereo) = (with_damper(&mono_plain), with_damper(&stereo_plain));
    let mut got = Vec::new();
    for (rate, _, _) in DAMPER_PINNED {
        let a = render_released(&mono, rate as f32, false);
        let b = render_released(&stereo, rate as f32, true);
        assert!(a.iter().chain(&b).all(|v| v.is_finite()));
        // The dampers end the notes sooner than the plain damper did, and
        // the treble key, above the dampers, rings on: over 1.2-1.4 s the
        // damped render is quieter, but it sounds.
        let plain = render_released(&mono_plain, rate as f32, false);
        let power = |x: &[f32]| x.iter().map(|v| f64::from(*v) * f64::from(*v)).sum::<f64>();
        let (s, e) = ((1.2 * rate as f32) as usize, (1.4 * rate as f32) as usize);
        assert!(power(&a[s..e]) > 0.0);
        let ratio = 10.0 * (power(&a[s..e]) / power(&plain[s..e])).log10();
        assert!(ratio.abs() < 40.0, "{ratio}");
        got.push((rate, fnv(&a), fnv(&b)));
    }
    eprintln!("{got:x?}");
    for ((rate, a, b), (_, pa, pb)) in got.iter().zip(DAMPER_PINNED) {
        assert_eq!(*a, pa, "damper, mono, at {rate} Hz");
        assert_eq!(*b, pb, "damper, stereo, at {rate} Hz");
    }
}

#[test]
fn without_a_damper_the_voice_is_unchanged() {
    // An empty damper reads back identical to the pinned renders, key ups
    // included (the plain damper).
    for t in [
        knock_tables(),
        with_arrival(&with_longitudinal(&image_tables())),
    ] {
        let mut keys = with_damper(&t).keys().to_vec();
        for k in &mut keys {
            k.damper = Damper::default();
        }
        let same = Tables::new(t.reference_velocity(), keys).unwrap();
        assert_eq!(
            fnv(&render_tables(&same, 48000.0)),
            fnv(&render_tables(&t, 48000.0))
        );
        assert_eq!(
            fnv(&render_released(&same, 48000.0, true)),
            fnv(&render_released(&t, 48000.0, true))
        );
    }
}

#[test]
fn a_damper_changes_nothing_before_the_key_up() {
    // The thump waits armed and the felt rates wait unused: a note held
    // throughout renders bit for bit as without a damper.
    let t = with_arrival(&with_longitudinal(&image_tables()));
    assert_eq!(
        fnv(&render_stereo(&with_damper(&t), 48000.0)[..2 * 200 * 128]),
        fnv(&render_stereo(&t, 48000.0)[..2 * 200 * 128])
    );
}
