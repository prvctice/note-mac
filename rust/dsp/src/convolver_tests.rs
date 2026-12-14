use super::*;
fn prepared(left: Vec<f32>, right: Vec<f32>) -> Prepared {
    Prepared::new(Impulse::new(48000.0, left, Some(right), false).unwrap()).unwrap()
}
#[test]
fn impulse_taps_keep_exact_sample_positions_through_every_partition_boundary() {
    let taps = [
        0, 1, 31, 127, 128, 129, 255, 256, 511, 512, 1023, 1024, 2047, 2048, 4095, 4096, 8194,
    ];
    let mut left = vec![0.0; 8195];
    let mut right = left.clone();
    for (i, tap) in taps.iter().enumerate() {
        left[*tap] = 0.01 * (i + 1) as f32;
        right[*tap] = -left[*tap] * 0.3;
    }
    let mut convolver = Convolver::new(prepared(left.clone(), right.clone())).unwrap();
    for frame in 0..24000 {
        let input = if frame == 0 { [1.0, -0.5] } else { [0.0; 2] };
        let output = convolver.process(input);
        let expected = [
            left.get(frame).copied().unwrap_or(0.0),
            -0.5 * right.get(frame).copied().unwrap_or(0.0),
        ];
        for ch in 0..2 {
            assert!(
                (output[ch] - expected[ch]).abs() < 1e-6,
                "frame {frame} ch {ch}: {} != {}",
                output[ch],
                expected[ch]
            );
        }
    }
}
#[test]
fn deferred_history_is_not_overwritten_by_the_next_block_of_stereo_input() {
    let mut left = vec![0.0; 16389];
    let mut right = left.clone();
    let taps = [
        0, 127, 128, 256, 1023, 1024, 2048, 4095, 4096, 4097, 6144, 8192, 10240, 16388,
    ];
    for (i, tap) in taps.iter().enumerate() {
        left[*tap] = (i as f32 * 0.37).sin() * 0.07;
        right[*tap] = (i as f32 * 0.71).cos() * 0.05;
    }
    let input: Vec<_> = (0..7113)
        .map(|i| {
            [
                (i as f32 * 0.13).sin() * 0.4,
                (i as f32 * 0.071).cos() * 0.2,
            ]
        })
        .collect();
    let mut c = Convolver::new(prepared(left.clone(), right.clone())).unwrap();
    for frame in 0..input.len() + left.len() + 8192 {
        let actual = c.process(input.get(frame).copied().unwrap_or([0.0; 2]));
        let mut expected = [0.0_f64; 2];
        for tap in taps {
            if let Some(x) = frame.checked_sub(tap).and_then(|i| input.get(i)) {
                expected[0] += f64::from(x[0]) * f64::from(left[tap]);
                expected[1] += f64::from(x[1]) * f64::from(right[tap]);
            }
        }
        for ch in 0..2 {
            assert!(
                (f64::from(actual[ch]) - expected[ch]).abs() < 2e-6,
                "frame {frame} ch {ch}"
            );
        }
    }
}
#[test]
fn dense_convolution_matches_independent_direct_summation_and_reset_is_fresh() {
    let impulse: Vec<_> = (0..521)
        .map(|i| {
            [
                (i as f32 * 0.3).sin() * 0.013,
                (i as f32 * 0.7).cos() * 0.019,
            ]
        })
        .collect();
    let input: Vec<_> = (0..917)
        .map(|i| [(i as f32 * 0.11).sin() * 0.4, (i as f32 * 0.13).cos() * 0.2])
        .collect();
    let make = || {
        Convolver::new(prepared(
            impulse.iter().map(|p| p[0]).collect(),
            impulse.iter().map(|p| p[1]).collect(),
        ))
        .unwrap()
    };
    let mut c = make();
    for frame in 0..input.len() + impulse.len() + 1024 {
        let actual = c.process(input.get(frame).copied().unwrap_or([0.0; 2]));
        let mut expected = [0.0_f64; 2];
        for (tap, h) in impulse.iter().enumerate() {
            if let Some(x) = frame.checked_sub(tap).and_then(|i| input.get(i)) {
                for ch in 0..2 {
                    expected[ch] += f64::from(x[ch]) * f64::from(h[ch]);
                }
            }
        }
        for ch in 0..2 {
            assert!(
                (f64::from(actual[ch]) - expected[ch]).abs() < 2e-6,
                "frame {frame} ch {ch}"
            );
        }
    }
    c.reset();
    let mut fresh = make();
    for pair in input {
        assert_eq!(c.process(pair), fresh.process(pair));
    }
}
#[test]
fn preparation_validates_geometry_and_normalization_of_silence_is_finite() {
    assert!(Impulse::new(0.0, vec![1.0], None, true).is_err());
    assert!(Impulse::new(48000.0, vec![], None, true).is_err());
    assert!(Impulse::new(48000.0, vec![1.0], Some(vec![1.0, 2.0]), true).is_err());
    assert!(Impulse::new(48000.0, vec![f32::NAN], None, true).is_err());
    let i = Impulse::new(48000.0, vec![0.0; 8195], None, true).unwrap();
    assert!(i.scale().is_finite());
    assert_eq!(i.channels(), 1);
    let p = Prepared::new(i).unwrap();
    assert!(p.kernels.is_empty());
    let mut c = Convolver::new(p).unwrap();
    for _ in 0..1000 {
        assert_eq!(c.process([1.0, -1.0]), [0.0; 2]);
    }
}
