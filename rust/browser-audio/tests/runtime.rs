use note_browser_audio::{BrowserAudio, SampleStage};
use note_dsp::piano::Key;
use std::sync::atomic::Ordering;
fn host(origin: u64) -> BrowserAudio {
    BrowserAudio::new(8000, origin, vec![0.5; 480]).unwrap()
}
fn command(h: &mut BrowserAudio, op: u32, fields: &[(usize, f64)]) -> u32 {
    h.command.fill(0.0);
    h.command[0] = op as f64;
    for &(i, v) in fields {
        h.command[i] = v;
    }
    h.submit()
}
#[test]
fn every_instrument_uses_the_actual_renderer_and_returns_all_pcm_ownership() {
    let origin = 128;
    let mut h = host(origin);
    let mut samples = Vec::new();
    for layer in [7, 11] {
        let mut stage = SampleStage::new(Key { root: 60, layer }, 8000.0, 4096, 2).unwrap();
        for channel in 0..2 {
            for (i, v) in stage.channel_mut(channel).unwrap().iter_mut().enumerate() {
                *v = ((i * 17 % 193) as f32 - 96.0) / 512.0;
            }
        }
        samples.push(stage.publish(&mut h).unwrap());
        assert!(stage.channel_mut(0).is_none());
        assert_eq!(stage.publish(&mut h), Err(1));
    }
    assert_eq!(command(&mut h, 15, &[(3, 1.0)]), 0);
    assert_eq!(command(&mut h, 16, &[(3, 1.0)]), 0);
    for instrument in 0..9 {
        let id = (instrument + 1) as f64;
        assert_eq!(
            command(
                &mut h,
                0,
                &[
                    (1, id),
                    (2, 1.0),
                    (3, instrument as f64),
                    // Tracks 0 and 1, then the backing bus (destination `TRACKS`).
                    (
                        4,
                        [0, 1, note_browser_audio::wire::MASTER_STRIP][instrument % 3] as f64
                    ),
                    (5, 60.0),
                    (6, 0.6),
                    (7, 0.028),
                    (8, 0.8),
                    (9, 1.0),
                    (10, 0.5),
                    (11, 0.016),
                    (13, 1.0),
                    (14, 0.016)
                ]
            ),
            0
        );
        if instrument >= 7 {
            assert_eq!(
                command(
                    &mut h,
                    9,
                    &[
                        (1, id),
                        (2, 1.0),
                        (3, samples[0].slot as f64),
                        (4, samples[0].generation as f64),
                        (5, samples[1].slot as f64),
                        (6, samples[1].generation as f64)
                    ]
                ),
                0
            );
        }
    }
    let pointers = [
        h.output.as_ptr(),
        h.capture.as_ptr().cast(),
        h.external.as_ptr().cast(),
        h.monitor.as_ptr().cast(),
    ];
    let mut heard = false;
    let mut recorded = false;
    let mut retired = 0;
    let mut returned = 0;
    let mut gap = 0;
    for block in 0..320 {
        if block == 6 {
            gap = 128;
            h.observe_suspension(note_dsp::click_route::ObservedSuspension {
                epoch: 1,
                frame: origin + block * 128 + gap,
                maximum_gap_frames: 128,
            })
            .unwrap();
        }
        if block == 16 {
            for slot in 1..=9 {
                assert_eq!(command(&mut h, 8, &[(1, slot as f64), (2, 1.0)]), 0);
            }
            for token in &samples {
                assert_eq!(
                    command(
                        &mut h,
                        18,
                        &[(1, token.slot as f64), (2, token.generation as f64)]
                    ),
                    0
                );
            }
        }
        assert_eq!(h.pull(origin + block * 128 + gap, 128), 0);
        heard |= h.output.iter().any(|x| *x != 0.0);
        recorded |= h.capture.iter().flatten().any(|x| *x != 0.0);
        while h.next_event() {
            if [1.0, 4.0, 5.0, 6.0].contains(&h.event[0]) {
                assert_eq!(h.event[4], 0.0);
            }
            if h.event[0] == 2.0 {
                retired += 1;
            }
        }
        while h.collect_sample() {
            returned += 1;
        }
    }
    h.refresh_state();
    assert!(heard && recorded);
    assert_eq!(retired, 9);
    assert_eq!(returned, 2);
    assert_eq!(&h.state[2..7], &[0.0; 5]);
    assert_eq!(h.state[0], 41216.0);
    assert_eq!(
        pointers,
        [
            h.output.as_ptr(),
            h.capture.as_ptr().cast(),
            h.external.as_ptr().cast(),
            h.monitor.as_ptr().cast()
        ]
    );
}
#[test]
fn queue_refusal_keeps_staged_pcm_for_a_successful_retry() {
    let mut h = host(0);
    let mut stage = SampleStage::new(Key { root: 60, layer: 7 }, 8000.0, 128, 1).unwrap();
    stage.channel_mut(0).unwrap().fill(0.25);
    while h.port.commands.available() != 0 {
        assert_eq!(command(&mut h, 13, &[(3, 0.0)]), 0);
    }
    assert_eq!(stage.publish(&mut h), Err(2));
    assert_eq!(stage.channel_mut(0).unwrap(), &[0.25; 128]);
    assert_eq!(h.port.commands.piano_sample_credits(), 0);
    assert_eq!(h.pull(0, 1), 0);
    let token = stage.publish(&mut h).unwrap();
    assert_eq!(token.generation, 1);
    assert_eq!(h.port.commands.piano_sample_credits(), 1);
}

#[test]
fn reserved_publication_keeps_its_generation_through_refusal_and_real_return() {
    let mut h = host(0);
    let token = h.port.commands.reserve_piano_sample().unwrap();
    assert_eq!(h.port.commands.piano_sample_credits(), 1);
    let mut stage = SampleStage::new(Key { root: 60, layer: 7 }, 8000.0, 128, 1).unwrap();
    stage.channel_mut(0).unwrap().fill(0.25);
    while h.port.commands.available() != 0 {
        assert_eq!(command(&mut h, 13, &[(3, 0.0)]), 0);
    }
    assert_eq!(stage.publish_reserved(&mut h, token), Err(2));
    assert_eq!(h.port.commands.piano_sample_credits(), 1);
    assert_eq!(h.pull(0, 1), 0);
    assert_eq!(stage.publish_reserved(&mut h, token), Ok(token));
    assert!(!h.port.commands.release_piano_reservation(token));
    assert_eq!(
        command(
            &mut h,
            18,
            &[(1, token.slot as f64), (2, token.generation as f64)]
        ),
        0
    );
    assert_eq!(h.pull(1, 128), 0);
    assert!(h.collect_sample());
    assert_eq!(h.event[1], token.slot as f64);
    assert_eq!(h.event[2], token.generation as f64);
    assert_eq!(h.port.commands.piano_sample_credits(), 0);
    assert!(!h.port.commands.release_piano_reservation(token));
}

#[test]
fn released_or_published_tokens_cannot_consume_a_different_staged_recording() {
    let mut h = host(0);
    let old = h.port.commands.reserve_piano_sample().unwrap();
    assert!(h.port.commands.release_piano_reservation(old));
    let fresh = h.port.commands.reserve_piano_sample().unwrap();
    assert_ne!(old, fresh);
    let mut stage = SampleStage::new(Key { root: 60, layer: 7 }, 8000.0, 128, 1).unwrap();
    stage.channel_mut(0).unwrap().fill(0.25);
    assert_eq!(stage.publish_reserved(&mut h, old), Err(1));
    assert_eq!(stage.publish_reserved(&mut h, fresh), Ok(fresh));
    let mut other = SampleStage::new(
        Key {
            root: 60,
            layer: 11,
        },
        8000.0,
        128,
        1,
    )
    .unwrap();
    assert_eq!(other.publish_reserved(&mut h, fresh), Err(1));
    let next = h.port.commands.reserve_piano_sample().unwrap();
    assert_eq!(other.publish_reserved(&mut h, next), Ok(next));
}
#[test]
fn invalid_wire_and_clock_cannot_partially_change_audio_state() {
    let mut h = host(128);
    for (op, fields) in [
        (15, vec![(3, 2.0)]),
        (11, vec![(3, 9.0), (4, 0.0)]),
        (10, vec![(3, f64::NAN)]),
    ] {
        assert_eq!(command(&mut h, op, &fields), 1);
    }
    assert!(!h.port.shared.monitor_enabled.load(Ordering::Acquire));
    assert_eq!(h.port.commands.available(), 4096);
    h.output.fill(1.0);
    assert_eq!(h.pull(256, 128), 4);
    assert!(h.output.iter().all(|x| *x == 0.0));
    assert_eq!(h.port.shared.frame.load(Ordering::Acquire), 128);
    assert_eq!(h.pull(128, 128), 0);
}
#[test]
fn invalid_pcm_is_retryable_without_reserving_or_publishing_a_sample() {
    let mut h = host(0);
    let mut stage = SampleStage::new(Key { root: 60, layer: 7 }, 8000.0, 128, 1).unwrap();
    stage.channel_mut(0).unwrap()[42] = f32::NAN;
    assert_eq!(stage.publish(&mut h), Err(1));
    assert_eq!(h.port.commands.piano_sample_credits(), 0);
    stage.channel_mut(0).unwrap()[42] = 0.25;
    assert!(stage.publish(&mut h).is_ok());
}
#[test]
fn only_the_matching_observed_suspension_can_advance_a_missing_batch() {
    let mut h = host(128);
    assert_eq!(h.pull(256, 128), 4);
    let marker = note_dsp::click_route::ObservedSuspension {
        epoch: 1,
        frame: 256,
        maximum_gap_frames: 128,
    };
    h.observe_suspension(marker).unwrap();
    assert!(h.observe_suspension(marker).is_err());
    assert_eq!(h.pull(384, 128), 4);
    assert_eq!(h.pull(128, 128), 4);
    assert_eq!(h.port.shared.frame.load(Ordering::Acquire), 128);
    assert_eq!(h.pull(256, 128), 0);
    assert_eq!(h.port.shared.frame.load(Ordering::Acquire), 384);
    assert_eq!(h.pull(512, 128), 4);
}
