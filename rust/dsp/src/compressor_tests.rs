use super::*;
#[test]
fn lookahead_is_exact_and_silence_has_no_offset_or_nonfinite_output() {
    for rate in [
        8000.0, 22050.0, 44100.0, 48000.0, 96000.0, 192000.0, 384000.0,
    ] {
        let mut c = Compressor::new(rate, Parameters::SUITE).unwrap();
        let latency = c.latency_frames();
        for frame in 0..latency + 4096 {
            let output = c.process(if frame == 0 { [0.4, -0.2] } else { [0.0; 2] });
            assert!(output.iter().all(|v| v.is_finite()));
            if frame == latency {
                assert!(output[0] > 0.0);
                assert_eq!(output[1], -output[0] * 0.5);
            } else {
                assert_eq!(output, [0.0; 2]);
            }
        }
    }
}
#[test]
fn linked_detector_preserves_stereo_balance_under_heavy_reduction_and_reset_is_fresh() {
    let mut c = Compressor::new(48000.0, Parameters::RHODES).unwrap();
    let mut fresh = Compressor::new(48000.0, Parameters::RHODES).unwrap();
    for _ in 0..24000 {
        let out = c.process([2.0, -0.5]);
        assert_eq!(out[1], -out[0] * 0.25);
    }
    assert!(c.reduction() < -6.0);
    c.reset();
    for i in 0..10000 {
        let input = [(i as f32 * 0.1).sin(), (i as f32 * 0.13).cos()];
        assert_eq!(c.process(input), fresh.process(input));
    }
}
#[test]
fn invalid_parameters_preserve_the_queued_change_and_updates_wait_for_k_rate_boundary() {
    let mut c = Compressor::new(48000.0, Parameters::SUITE).unwrap();
    c.process([0.2; 2]);
    c.set_parameters(Parameters::RHODES).unwrap();
    let bad = Parameters {
        ratio: f32::NAN,
        ..Parameters::SUITE
    };
    assert!(c.set_parameters(bad).is_err());
    for _ in 1..128 {
        c.process([0.2; 2]);
    }
    assert_eq!(c.parameters, Parameters::SUITE);
    c.process([0.2; 2]);
    assert_eq!(c.parameters, Parameters::RHODES);
    assert!(Compressor::new(f64::INFINITY, Parameters::SUITE).is_err());
    assert!(Compressor::new(48000.0, bad).is_err());
}
