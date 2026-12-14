//! Long, offline release check. No device, external MIDI port, files or live session.
//! Run with cargo test --lib six_track_playback_soak -- --ignored --nocapture
//! from rust/native-audio. Audio goes only to the stack buffer below.

use super::{output_guard::OutputGuard, Lifecycle};
use crate::{
    control::{Host, MidiPlayer},
    render::{Renderer, SeededEntropy, BLOCK, DRAIN_SECONDS},
};
use note_core::{
    loop_format::{self, RackStrip},
    looper::Command,
    midi_input::NativeConfiguration,
    mixer::Key,
    rack::RackAction,
};
use serde_json::json;
use std::{sync::atomic::Ordering, time::Duration};

const RATE: u32 = 48_000;
const TRACKS: usize = 6;
const PASSES: usize = 24;
const BLOCKS: usize = 8 * RATE as usize / BLOCK;

fn song(host: &mut Host) {
    host.put_instrument("note-piano", note_instrument::suite("note-piano").unwrap())
        .unwrap();
    let layers: Vec<_> = (0..TRACKS)
        .map(|track| {
            let notes: Vec<_> = (0..16)
                .map(|i| {
                    let key = i % 4;
                    let group = i / 4;
                    json!({
                        "id": 1 + 16 * track + i,
                        "midi": 40 + track * 4 + [0,4,7,11][key] + [0,5,2,7][group],
                        "beat": 4. * group as f64 + 0.0625 * key as f64 + 0.025 * track as f64,
                        "duration": 3.25, "velocity": 0.7
                    })
                })
                .collect();
            json!({"track": track,"notes":notes})
        })
        .collect();
    let doc = loop_format::sanitize_audio(
        &json!({
            "version": 6, "length": 16, "tracks": TRACKS,
            "instruments": vec!["note-piano"; TRACKS], "layers": layers,
        }),
        TRACKS,
    )
    .unwrap();
    host.loop_command(Command::Load(doc.into(), String::new()))
        .unwrap();
    host.set_loop_tempo(120.).unwrap();
    host.loop_command(Command::SetLoop(true)).unwrap();
    for track in 0..TRACKS {
        for kind in ["tape", "plate", "delay"] {
            host.rack(
                RackAction::Add {
                    strip: RackStrip::Track(track),
                    unit_type: kind.into(),
                    at: None,
                },
                None,
            )
            .unwrap();
        }
    }
    host.rack(
        RackAction::Load {
            strip: RackStrip::Master,
            chain: "master-tape-glue".into(),
        },
        None,
    )
    .unwrap();
    for strip in [RackStrip::Track(0), RackStrip::Master] {
        host.rack(
            RackAction::Volume {
                strip,
                revision: host.loop_revision(),
                // Dip inside musical material, then fade through the loop seam.
                points: vec![
                    [0., 1.],
                    [1., 1.],
                    [1.1, 0.25],
                    [1.9, 0.25],
                    [2., 1.],
                    [15., 1.],
                    [16., 0.],
                ],
            },
            None,
        )
        .unwrap();
    }
    let mut sound = host.snapshot().sound;
    sound.volume = 1.;
    host.set_sound(sound).unwrap();
    host.set_metering(true);
}

#[test]
#[ignore = "Renders 192 seconds of six-track piano, automation and effects off device"]
fn six_track_playback_soak() {
    let _entropy = SeededEntropy::enter(77);
    let (mut renderer, port) = Renderer::new(RATE).unwrap();
    let shared = port.shared.clone();
    shared.monitor_enabled.store(true, Ordering::Release);
    shared
        .callback_frames
        .store(BLOCK as u32, Ordering::Release);
    let gate = Lifecycle::default();
    let mut guard = OutputGuard::new(gate.clone());
    let mut host = Host::interactive(port, RATE, None).unwrap();
    song(&mut host);
    let mut midi = MidiPlayer::default();
    midi.configure(
        &mut host,
        NativeConfiguration {
            channel: Some(1),
            ..Default::default()
        },
    )
    .unwrap();
    let mut out = [0f32; BLOCK * 2];
    let mut render = |host: &mut Host| {
        renderer.output_to_device_at(&mut out, 2, None);
        assert!(out.iter().all(|s| s.is_finite()));
        // This verifies the signal path and Stop. An offline render's wall
        // clock is not an audio deadline. output_guard tests inject delays.
        guard.finish(&mut out, 2, RATE, Duration::ZERO, &shared);
        assert!(
            shared.fault().is_none() && gate.monitor_notice().is_none(),
            "at {}s",
            host.now()
        );
        assert!(shared.monitor_enabled.load(Ordering::Acquire));
        if gate.output_cut() {
            assert!(out.iter().all(|&v| v == 0.));
        }
        host.pump(host.now()).unwrap();
        out.iter().fold(0f32, |a, v| a.max(v.abs()))
    };
    for _ in 0..100 {
        render(&mut host);
    }
    let racks = host.rack_state();
    assert!(host.racks_settled() && racks.notice.is_none());
    for track in 0..TRACKS {
        assert_eq!(racks.strip(RackStrip::Track(track)).unwrap().units.len(), 3);
    }
    assert_eq!(
        racks.strip(RackStrip::Master).unwrap().chain.as_deref(),
        Some("master-tape-glue")
    );
    let start_frame = shared.frame.load(Ordering::Acquire);
    host.loop_command(Command::Play).unwrap();
    let mut peak = 0f32;
    let (mut toggles, mut seeks, mut controls, mut restarts) = (0, 0, 0, 0);
    for pass in 0..PASSES {
        let strip = pass % TRACKS;
        let mut pass_peak = 0f32;
        for i in 0..BLOCKS {
            match i {
                42 => {
                    assert!(!midi.packet_at(&mut host, &[0x90, 84, 95], None).unwrap());
                    assert!(midi.held().is_empty());
                    assert!(midi.packet_at(&mut host, &[0x91, 84, 95], None).unwrap());
                    assert!(midi.packet_at(&mut host, &[88, 90], None).unwrap());
                }
                64 => {
                    midi.packet(&mut host, &[0xb1, 64, 127, 0x81, 84, 0, 88, 0])
                        .unwrap();
                    assert_eq!(midi.pedalled().len(), 2);
                }
                104 => {
                    midi.packet(&mut host, &[0xb1, 64, 0]).unwrap();
                    assert!(midi.held().is_empty() && midi.pedalled().is_empty());
                }
                // Many toggles between scheduled note attacks.
                120..=215 if i % 3 == 0 => {
                    let before = host.cleanup()["allocatedVoices"].as_u64().unwrap();
                    let cmd = match (i / 3) % 4 {
                        0 => Command::Solo(strip as f64, true),
                        1 => Command::Solo(strip as f64, false),
                        2 => Command::Mute(strip as f64, true),
                        _ => Command::Mute(strip as f64, false),
                    };
                    host.loop_command(cmd).unwrap();
                    assert_eq!(host.cleanup()["allocatedVoices"], before);
                    toggles += 1;
                }
                220..=309 => {
                    let f = (i % 18) as f64 / 17.;
                    let (key, value) = match i % 5 {
                        0 => (Key::Level, -12. + 12. * f),
                        1 => (Key::Pan, f - 0.5),
                        2 => (Key::High, 4. * f - 2.),
                        3 => (Key::Mid, 4. * f - 2.),
                        _ => (Key::Low, 4. * f - 2.),
                    };
                    host.set_mixer(strip, key, value).unwrap();
                    controls += 1;
                }
                // Alternate uninterrupted loops, rapid seeks and restarts.
                540..=587 if pass % 3 != 0 && i % 2 == 0 => {
                    let beat = ((i / 2 * 7 + pass) % 15) as f64 + 0.625;
                    host.loop_command(Command::Locate(beat)).unwrap();
                    seeks += 1;
                }
                588 if pass % 3 != 0 => {
                    host.loop_command(Command::Locate(0.)).unwrap();
                    seeks += 1;
                }
                950 if pass % 3 == 2 => gate.cut_output(),
                952 if pass % 3 == 2 => {
                    host.loop_command(Command::Stop(String::new())).unwrap();
                    host.loop_command(Command::Locate(0.)).unwrap();
                }
                965 if pass % 3 == 2 => {
                    host.loop_command(Command::Play).unwrap();
                    gate.resume_output_after(u64::MAX);
                    restarts += 1;
                }
                _ => {}
            }
            pass_peak = pass_peak.max(render(&mut host));
        }
        assert!(
            pass_peak > 0.01 && pass_peak < 0.9999,
            "pass {pass}: peak {pass_peak}"
        );
        peak = peak.max(pass_peak);
        if (pass + 1) % 4 == 0 {
            println!(
                "Rendered {} seconds, peak {:.5}, {} starts, {} refused",
                (pass + 1) * 8,
                peak,
                host.cleanup()["allocatedVoices"],
                host.cleanup()["refusedVoiceStarts"]
            );
        }
    }
    let frames = shared.frame.load(Ordering::Acquire) - start_frame;
    assert_eq!(frames, (BLOCKS * BLOCK * PASSES) as u64);
    assert_eq!(shared.late_starts.load(Ordering::Acquire), 0);
    assert_eq!(shared.capture_dropped.load(Ordering::Acquire), 0);
    assert_eq!(host.cleanup()["refusedVoiceStarts"], 0);
    midi.release(&mut host).unwrap();
    host.stop("soak").unwrap();
    for _ in 0..(DRAIN_SECONDS * f64::from(RATE) / BLOCK as f64).ceil() as usize {
        render(&mut host);
    }
    assert!(host.drained_but_tails(), "{}", host.cleanup());
    println!("Six-track soak: {frames} stereo frames, {toggles} Solo/Mute changes, {seeks} seeks, {controls} mixer changes, {restarts} restarts, {PASSES} MIDI pedal cycles. No late or refused starts, dropped capture frames or renderer faults. All voices drained.");
}
