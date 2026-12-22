//! Feed 48 kHz stereo interleaved float32 on stdin and capture stdout.
//! The same control moves can be replayed against two builds.
use note_dsp::chain::{BlockSpec, Chain, ChainSpec, Field, Keys, Kind};
use std::io::{Read, Write};
fn main() {
    let mut input = Vec::new();
    std::io::stdin().read_to_end(&mut input).unwrap();
    assert_eq!(input.len() % 8, 0);
    let mut block = BlockSpec::new(Kind::Delay, Field::Attitude);
    for (name, value) in [
        ("mix", 0.65),
        ("time", 0.375),
        ("feedback", 0.31),
        ("spread", 0.),
        ("wobble", 0.05),
        ("tone", 7250.),
    ] {
        block = block.with(name, None, value).unwrap();
    }
    let mut delay = Chain::prepare_rack(
        &ChainSpec {
            blocks: vec![block],
            seed: 77,
        },
        48000.,
    )
    .unwrap();
    for (i, frame) in input.chunks_exact_mut(8).enumerate() {
        let t = i as f64 / 48000.;
        if i % 400 == 0 {
            // Two fast sweeps and a slow return, like turning the same knob.
            let sweep = |start: f64, duration: f64| ((t - start) / duration).clamp(0., 1.);
            let spread = sweep(0.6, 0.25) - sweep(1.15, 0.3) + sweep(2.15, 0.48) - sweep(3.2, 0.86)
                + sweep(5.0, 0.28)
                - sweep(6.5, 1.2);
            delay.set(5, spread).unwrap();
        }
        let x = [
            f32::from_le_bytes(frame[0..4].try_into().unwrap()),
            f32::from_le_bytes(frame[4..8].try_into().unwrap()),
        ];
        let y = delay.process(x, &Keys::NONE);
        for (value, dst) in y.iter().zip(frame.chunks_exact_mut(4)) {
            assert!(value.is_finite() && value.abs() < 0.9999);
            dst.copy_from_slice(&value.to_le_bytes());
        }
    }
    std::io::stdout().write_all(&input).unwrap();
}
