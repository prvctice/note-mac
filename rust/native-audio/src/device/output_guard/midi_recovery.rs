//! Exercise the native monitor in memory. No MIDI port, stream or session files.
use super::OutputGuard;
use crate::{
    control::{Choice, Host, MidiPlayer},
    lifecycle::Lifecycle,
    render::{Renderer, SeededEntropy},
};
use std::{sync::atomic::Ordering, time::Duration};

#[test]
fn studio_piano_midi_recovers_after_one_late_callback_without_rearming_sound() {
    check_midi_recovery("note-overtone");
}

#[test]
fn piano_midi_recovers_after_one_late_callback_without_rearming_sound() {
    check_midi_recovery("note-piano");
}

fn check_midi_recovery(instrument: &str) {
    const RATE: u32 = 44_100;
    const FRAMES: usize = 882; // 20 ms at the device rate.
    let _entropy = SeededEntropy::enter(77);
    let (mut renderer, port) = Renderer::new(RATE).unwrap();
    let shared = port.shared.clone();
    shared.monitor_enabled.store(true, Ordering::Release);
    shared
        .callback_frames
        .store(FRAMES as u32, Ordering::Release);
    let mut host = Host::interactive(port, RATE, None).unwrap();
    host.put_instrument(instrument, note_instrument::suite(instrument).unwrap())
        .unwrap();
    host.select_instrument(Choice::Custom(instrument.into()))
        .unwrap();
    let mut midi = MidiPlayer::default();
    let gate = Lifecycle::default();
    let mut guard = OutputGuard::new(gate.clone());
    let mut out = [0.0f32; FRAMES * 2];
    let mut render = |host: &mut Host, ms| {
        renderer.output_to_device_at(&mut out, 2, None);
        assert!(out.iter().all(|x| x.is_finite() && x.abs() < 0.9999));
        let peak = |pcm: &[f32]| pcm.iter().fold(0f32, |a, x| a.max(x.abs()));
        let before = peak(&out);
        let sent = guard.finish(&mut out, 2, RATE, Duration::from_millis(ms), &shared);
        assert!(shared.fault().is_none());
        assert_eq!(gate.monitor_notice(), None);
        assert!(shared.monitor_enabled.load(Ordering::Acquire));
        host.pump(host.now()).unwrap();
        (before, sent, peak(&out))
    };
    for _ in 0..10 {
        render(&mut host, 2);
    }
    for key in [60, 72, 48] {
        assert!(midi.packet_at(&mut host, &[0x90, key, 96], None).unwrap());
        if key == 60 {
            // Make sure we discard real music, not a silent startup buffer.
            for _ in 0..3 {
                render(&mut host, 2);
            }
            let (before, sent, after) = render(&mut host, 41);
            assert!(before > 1e-4);
            assert_eq!((sent, after), (0, 0.0));
        }
        // No new note-on or monitor command to rescue the held first key.
        let (_, sent, after) = render(&mut host, 2);
        assert!(sent > 0 && after > 1e-4, "silent MIDI key {key}");
        assert!(host.snapshot().lit_notes.contains(&f64::from(key)));
        midi.packet(&mut host, &[0x80, key, 0]).unwrap();
        render(&mut host, 2);
        assert!(midi.held().is_empty());
        assert_eq!(host.snapshot().held, 0);
    }
}

/// Optional wall-clock probe. Each run uses the real note policy and
/// renderer. Only the device and the time origin of its block are simulated.
#[test]
#[ignore = "timing probe for idle and live keyboard onset under local load"]
fn compare_first_rendered_midi_onsets() {
    use crate::audio_input::{mono_ns, AnchorCell};
    use std::sync::Arc;
    const RATE: u32 = 44100;
    const FRAMES: usize = 882;
    let mut medians = Vec::new();
    for live in [false, true] {
        let mut results = vec![];
        for pass in 0..5 {
            let _entropy = SeededEntropy::enter(77);
            let (mut renderer, port) = Renderer::new(RATE).unwrap();
            let shared = port.shared.clone();
            shared.monitor_enabled.store(true, Ordering::Release);
            shared
                .callback_frames
                .store(FRAMES as u32, Ordering::Release);
            let mut host = Host::interactive(port, RATE, None).unwrap();
            host.put_instrument(
                "note-overtone",
                note_instrument::suite("note-overtone").unwrap(),
            )
            .unwrap();
            host.select_instrument(Choice::Custom("note-overtone".into()))
                .unwrap();
            let mut midi = MidiPlayer::default();
            let mut pcm = [0.0f32; FRAMES * 2];
            let mut guard = OutputGuard::new(Lifecycle::default());
            let anchor = Arc::new(AnchorCell::new());
            if live {
                host.attach_output_clock(anchor.clone());
            }
            for _ in 0..(10 + pass * 25) {
                renderer.output_to_device_at(&mut pcm, 2, None);
                guard.finish(&mut pcm, 2, RATE, Duration::ZERO, &shared);
                host.pump(host.now()).unwrap();
            }
            let frame = shared.frame.load(Ordering::Acquire);
            let now = mono_ns();
            let middle = now.saturating_sub(10_000_000);
            anchor.write(
                frame - FRAMES as u64,
                middle + 25_000_000,
                middle,
                middle,
                RATE,
            );
            assert!(midi
                .packet_at(&mut host, &[0x90, 60, 96], Some(now))
                .unwrap());
            let mut onset = None;
            for i in 0..8 {
                renderer.output_to_device_at(&mut pcm, 2, None);
                guard.finish(&mut pcm, 2, RATE, Duration::ZERO, &shared);
                host.pump(host.now()).unwrap();
                if let Some(sample) = pcm.iter().position(|x| x.abs() > 1e-4) {
                    onset = Some(i * FRAMES + sample / 2);
                    break;
                }
            }
            assert_eq!(shared.late_starts.load(Ordering::Acquire), 0);
            results.push(onset.unwrap());
        }
        results.sort_unstable();
        eprintln!("Studio Piano live clock={live} onset sample offsets {results:?}");
        medians.push(results[2] as f64);
    }
    eprintln!(
        "median rendered onset advanced {:.2} ms",
        (medians[0] - medians[1]) * 1000. / f64::from(RATE)
    );
    assert!(medians[1] + 400. < medians[0]);
}
