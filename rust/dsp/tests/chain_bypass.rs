//! Live switches must let modulation and delay tails finish. A second
//! press must not resume a frozen fragment of the previous note.
use note_dsp::chain::{BlockSpec, Chain, ChainSpec, ChorusMode, Field, Keys, Kind, BYPASS_SECONDS};

fn effect(rate: f64, kind: Kind, params: &[(&str, f64)]) -> Chain {
    let mut block = BlockSpec::new(kind, Field::Attitude)
        .with("mix", None, 1.)
        .unwrap();
    for (name, value) in params {
        block = block.with(name, None, *value).unwrap();
    }
    Chain::prepare_rack(
        &ChainSpec {
            blocks: vec![block],
            seed: 77,
        },
        rate,
    )
    .unwrap()
}

fn silence(c: &mut Chain, frames: usize) -> f32 {
    let mut peak = 0.0f32;
    for _ in 0..frames {
        for sample in c.process([0.; 2], &Keys::NONE) {
            assert!(sample.is_finite());
            peak = peak.max(sample.abs());
        }
    }
    peak
}

#[test]
fn a_bypassed_chorus_rings_out_once_at_each_sample_rate() {
    for rate in [
        48000., 8000., 11025., 12000., 44100., 96000., 192000., 384000.,
    ] {
        for mode in [ChorusMode::Chorus, ChorusMode::Ensemble] {
            let build = || {
                effect(
                    rate,
                    Kind::Chorus { mode },
                    &[("delay", 30.), ("depth", 0.), ("feedback", 0.6)],
                )
            };
            let (mut reference, mut switched) = (build(), build());
            for c in [&mut reference, &mut switched] {
                c.process([0.5; 2], &Keys::NONE);
            }
            switched.set_enabled(0, false).unwrap();
            // The input from here is silence. The wet echo train should
            // sound just as it does without touching the switch.
            let mut lost = 0.0f32;
            for _ in 0..(rate * 0.3) as usize {
                let a = reference.process([0.; 2], &Keys::NONE);
                let b = switched.process([0.; 2], &Keys::NONE);
                lost = lost.max((a[0] - b[0]).abs());
            }
            silence(&mut switched, (rate * 1.2) as usize);
            assert!(switched.resting(), "{mode:?} {rate}: never settled");
            switched.set_enabled(0, true).unwrap();
            let replay = silence(&mut switched, (rate * 0.15) as usize);
            assert!(
                lost < 1e-6 && replay < 1e-6,
                "{mode:?} {rate}: lost {lost}, replayed {replay}"
            );
        }
    }
}

fn delay(time: f64, feedback: f64) -> Chain {
    effect(
        48000.,
        Kind::Delay,
        &[
            ("time", time),
            ("wobble", 0.),
            ("spread", 0.),
            ("feedback", feedback),
            ("tone", 500.),
            ("drive", 0.),
        ],
    )
}

#[test]
fn re_enabling_mid_tail_gives_the_next_note_its_own_ring_out() {
    let mut c = delay(0.08, 0.);
    c.process([0.5; 2], &Keys::NONE);
    c.set_enabled(0, false).unwrap();
    let before_end = (48000. * BYPASS_SECONDS) as usize + c.tail_frames() as usize - 128;
    silence(&mut c, before_end);
    c.set_enabled(0, true).unwrap();
    silence(&mut c, 2048);
    c.process([0.5; 2], &Keys::NONE);
    c.set_enabled(0, false).unwrap();
    let echo = silence(&mut c, 4800);
    assert!(echo > 0.49, "second echo cut to {echo}");
}

#[test]
fn a_delay_time_glide_is_audible_after_bypass() {
    let mut c = delay(0.9, 0.);
    for _ in 0..240 {
        c.process([0.5; 2], &Keys::NONE);
    }
    c.set(0, 0.01).unwrap();
    c.set_enabled(0, false).unwrap();
    let echo = silence(&mut c, 24000);
    assert!(echo > 0.49, "gliding echo cut to {echo}");
}

#[test]
fn reset_clears_the_delays_feedback_filters_too() {
    let mut c = delay(0.01, 0.8);
    c.process([0.5; 2], &Keys::NONE);
    assert!(silence(&mut c, 480) > 0.49);
    c.reset();
    assert_eq!(silence(&mut c, 2400), 0.);
}

#[test]
fn lengthening_delay_after_a_full_bypass_never_reads_a_previous_note() {
    let mut c = delay(0.01, 0.);
    for _ in 0..240 {
        c.process([0.5; 2], &Keys::NONE);
    }
    c.set_enabled(0, false).unwrap();
    silence(&mut c, 48000 * 3);
    assert!(c.resting());
    c.set(0, 1.5).unwrap();
    c.set_enabled(0, true).unwrap();
    let replay = silence(&mut c, 48000);
    assert!(replay < 1e-6, "old note on a longer delay: {replay}");
}

#[test]
fn a_bypassed_effect_only_counts_while_it_can_still_ring() {
    let mut c = delay(2., 0.95);
    let original = c.tail_frames();
    assert!(original > 60 * 48000);
    c.set_enabled_now(0, false).unwrap();
    assert_eq!(c.tail_frames(), 0);
    c.set(0, 0.1).unwrap();
    assert_eq!(c.tail_frames(), 0, "changing time while off");
    c.set_enabled(0, true).unwrap();
    assert!(c.tail_frames() > 0 && c.tail_frames() < original);

    let mut c = effect(
        48000.,
        Kind::Chorus {
            mode: ChorusMode::Ensemble,
        },
        &[("feedback", -0.6), ("depth", 10.), ("delay", 30.)],
    );
    let tail = c.tail_frames();
    assert!(tail < 2 * 48000);
    c.process([0.5; 2], &Keys::NONE);
    c.set_enabled(0, false).unwrap();
    assert!(silence(&mut c, 2400) > 0.01);
    assert_eq!(c.tail_frames(), tail);
    silence(&mut c, 96000);
    assert!(c.resting());
    assert_eq!(c.tail_frames(), 0);
    c.set_enabled(0, true).unwrap();
    assert_eq!(c.tail_frames(), tail);
    assert!(silence(&mut c, 9600) < 1e-6);
}

#[test]
fn a_reset_at_a_fractional_delay_sounds_like_fresh_tape() {
    for rate in [8000., 12000., 44100., 48000., 96000., 384000.] {
        let build = || {
            effect(
                rate,
                Kind::Delay,
                &[
                    ("time", 0.01 + 0.5 / rate),
                    ("feedback", 0.5),
                    ("wobble", 0.),
                    ("spread", 0.),
                    ("drive", 0.),
                ],
            )
        };
        let (mut a, mut b) = (build(), build());
        for _ in 0..(0.03 * rate) as usize {
            a.process([0.5; 2], &Keys::NONE);
        }
        a.reset();
        for i in 0..(0.04 * rate) as usize {
            let x = if i == 0 { [0.5, -0.3] } else { [0.; 2] };
            let (y, z) = (a.process(x, &Keys::NONE), b.process(x, &Keys::NONE));
            for ch in 0..2 {
                assert!(
                    (y[ch] - z[ch]).abs() < 1e-6,
                    "{rate}, frame {i}: {y:?} vs {z:?}"
                );
            }
        }
    }
}

// A contact moving under a steady tone should follow the continuous
// fractional delay. A control-rate jump adds sidebands at rate/16.
#[test]
fn turning_delay_spread_preserves_the_continuous_tape_motion() {
    for rate in [44100., 48000., 96000.] {
        let mut c = effect(
            rate,
            Kind::Delay,
            &[
                ("time", 0.375),
                ("spread", 0.),
                ("wobble", 0.),
                ("feedback", 0.),
            ],
        );
        let change = (0.5 * rate) as usize + 3; // deliberately off the control grid
        let omega = std::f64::consts::TAU * 997. / rate;
        let mut err = 0.;
        let mut power = 0.;
        for i in 0..change + rate as usize / 5 {
            if i == change {
                c.set(5, 1.).unwrap();
            }
            let sample = (0.2 * (omega * i as f64).sin()) as f32;
            let y = c.process([sample; 2], &Keys::NONE);
            if i >= change {
                let spread = 1. - (-((i + 1 - change) as f64) / (rate * 0.05)).exp();
                let tap = i as f64 - 0.375 * rate * (1. + 0.07 * spread);
                let reference = 0.2 * (omega * tap).sin();
                err += (f64::from(y[1]) - reference).powi(2);
                power += reference.powi(2);
                let left = 0.2 * (omega * (i as f64 - 0.375 * rate)).sin();
                assert!((f64::from(y[0]) - left).abs() < 1e-5);
            }
        }
        let db = 10. * (err / power).log10();
        eprintln!("{rate} Hz: moving spread residual {db:.2} dB relative to reference");
        assert!(db < -90., "delay moved in steps: {db} dB");
    }
}

#[test]
fn changing_delay_while_quiet_matches_processing_zeroes() {
    for rate in [44100., 48000., 96000.] {
        let create = || effect(rate, Kind::Delay, &[("time", 0.017), ("feedback", 0.25)]);
        let (mut a, mut b) = (create(), create());
        // A silent chain can take the idle path. A subnormal input keeps
        // the other chain awake but is flushed at the tape write.
        for c in [&mut a, &mut b] {
            c.set(1, 0.6).unwrap();
            c.set(4, 0.8).unwrap();
            c.set(5, 0.85).unwrap();
            c.set(6, 0.7).unwrap();
        }
        for _ in 0..1379 {
            a.process([0.; 2], &Keys::NONE);
            b.process([1e-35; 2], &Keys::NONE);
        }
        for i in 0..4096 {
            let x = if i == 0 { [0.4; 2] } else { [0.; 2] };
            assert_eq!(a.process(x, &Keys::NONE), b.process(x, &Keys::NONE));
        }
    }
}
