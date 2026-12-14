use note_audio_render::{Ack, Applied, Control, InputBuses, Message, MixerControl, Port, Renderer};
use note_dsp::{click::ClickParams, click_route, live_timing::VoiceToken, VoiceParams};
use std::sync::atomic::Ordering;

fn prepared(frame: u64) -> (Renderer, Port) {
    Renderer::at_frame(8000, frame, |n| Ok(vec![0.5; n])).unwrap()
}
fn capture(port: &mut Port) -> Vec<f32> {
    let mut samples = Vec::new();
    while let Ok(pcm) = port.capture.pop() {
        for i in 0..pcm.len {
            samples.extend([pcm.left[i], pcm.right[i]]);
        }
    }
    samples
}
#[test]
fn a_late_created_host_uses_absolute_voice_click_ack_and_meter_frames() {
    let origin = 60 * 8000 + 128;
    let (mut renderer, mut port) = prepared(origin);
    port.shared.monitor_enabled.store(true, Ordering::Release);
    port.shared.meters_requested.store(true, Ordering::Release);
    let token = VoiceToken {
        slot: 1,
        generation: 1,
    };
    let at = origin as f64 / 8000.0 + 0.012;
    port.commands
        .push(Message {
            token,
            control: Control::Start {
                params: VoiceParams {
                    start_time: at,
                    ..Default::default()
                },
                destination: 0,
            },
        })
        .unwrap();
    port.click
        .commands
        .push(click_route::Command {
            sequence: 1,
            token,
            call_frame: origin,
            operation: click_route::Operation::Start(ClickParams { at, accent: true }),
        })
        .unwrap();
    let mut heard = false;
    for _ in 0..8 {
        let mut output = [0.0; 256];
        renderer.output_to_bus(&mut output, 2, InputBuses::default());
        heard |= output.iter().any(|s| *s != 0.0);
        let pcm = port.capture.pop().unwrap();
        assert!(pcm.frame >= origin);
        if let Some(m) = pcm.meters {
            assert!(m.frame > origin);
        }
    }
    assert!(heard);
    assert_eq!(port.shared.frame.load(Ordering::Acquire), origin + 1024);
    assert_eq!(port.shared.late_starts.load(Ordering::Acquire), 0);
    assert_eq!(port.shared.fault.load(Ordering::Acquire), 0);
    assert!(
        matches!(port.acknowledgments.pop(), Ok(Ack::Command { frame, status: Applied::Ok, .. }) if frame == origin)
    );
    assert!(port.click.reports.pop().is_ok());
}
#[test]
fn monitoring_is_unclipped_and_never_enters_recording_meters_or_tail() {
    let (mut renderer, mut port) = prepared(128);
    port.shared.monitor_enabled.store(true, Ordering::Release);
    port.shared.meters_requested.store(true, Ordering::Release);
    port.commands
        .mixer(MixerControl::Sound {
            volume: 1.0,
            reverb: 1.0,
        })
        .unwrap();
    let input = [[1.5, -1.25]; 128];
    let mut peak = 0.0_f32;
    for _ in 0..24 {
        let mut output = [0.0; 256];
        renderer.output_to_bus(
            &mut output,
            2,
            InputBuses {
                monitor: &input,
                ..Default::default()
            },
        );
        peak = output.iter().fold(peak, |a, b| a.max(b.abs()));
        let pcm = port.capture.pop().unwrap();
        assert!(pcm.left[..pcm.len]
            .iter()
            .chain(&pcm.right[..pcm.len])
            .all(|s| *s == 0.0));
        if let Some(m) = pcm.meters {
            assert!(m
                .strips
                .iter()
                .all(|s| s.peak == f64::NEG_INFINITY && s.rms == f64::NEG_INFINITY));
        }
    }
    assert!(
        peak > 1.4,
        "floating monitor buses must retain over-unity samples"
    );
    assert_eq!(port.shared.mixer_tail_frames.load(Ordering::Acquire), 0);
    assert_eq!(port.shared.fault.load(Ordering::Acquire), 0);
}
#[test]
fn muted_external_music_records_and_is_independent_of_host_pull_boundaries() {
    let (mut a, mut pa) = prepared(128);
    let (mut b, mut pb) = prepared(128);
    let input: Vec<_> = (0..1024)
        .map(|i| [((i * 7 % 31) as f32 - 15.0) / 64.0, 0.1])
        .collect();
    let mut combined = [1.0; 2048];
    a.output_to_bus(
        &mut combined,
        2,
        InputBuses {
            external: &input,
            ..Default::default()
        },
    );
    assert!(combined.iter().all(|s| *s == 0.0));
    for chunk in input.chunks(73) {
        let mut output = vec![1.0; chunk.len() * 2];
        b.output_to_bus(
            &mut output[..],
            2,
            InputBuses {
                external: chunk,
                ..Default::default()
            },
        );
        assert!(output.iter().all(|s| *s == 0.0));
    }
    let ac = capture(&mut pa);
    assert!(ac.iter().any(|s| *s != 0.0));
    assert_eq!(ac, capture(&mut pb));
    assert_eq!(pa.shared.frame.load(Ordering::Acquire), 1152);
    assert_eq!(
        pa.shared.frame.load(Ordering::Acquire),
        pb.shared.frame.load(Ordering::Acquire)
    );
}
#[test]
fn malformed_input_cannot_apply_commands_or_partially_render() {
    for input in [vec![[0.0; 2]; 127], vec![[f32::NAN, 0.0]; 128]] {
        let (mut renderer, mut port) = prepared(128);
        port.commands
            .mixer(MixerControl::Sound {
                volume: 0.5,
                reverb: 0.2,
            })
            .unwrap();
        let mut output = [1.0; 256];
        renderer.output_to_bus(
            &mut output,
            2,
            InputBuses {
                external: &input,
                ..Default::default()
            },
        );
        assert!(output.iter().all(|s| *s == 0.0));
        assert_eq!(port.shared.frame.load(Ordering::Acquire), 128);
        assert_eq!(port.shared.fault.load(Ordering::Acquire), 8);
        assert!(port.acknowledgments.pop().is_err());
        assert!(port.capture.pop().is_err());
    }
}
#[test]
fn an_invalid_initial_clock_cannot_request_platform_entropy() {
    assert!(
        Renderer::at_frame(8000, u64::MAX, |_| panic!("invalid clock reached entropy")).is_err()
    );
}
