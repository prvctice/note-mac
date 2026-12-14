//! Native graph integration through the public ordered queues and host. Device
//! output is an in-memory buffer; these tests never open or play to a device.
use note_dsp::{live_timing::VoiceToken, strip::Field, VoiceParams};
use note_native_audio::{
    control::Host,
    render::{Control, Message, MixerControl, Renderer, BLOCK, DRAIN_SECONDS},
};
use std::sync::atomic::Ordering;

#[test]
fn held_music_capture_is_independent_of_live_monitor_volume() {
    let (mut a, port) = Renderer::new(48000).unwrap();
    let mut ah = Host::interactive(port, 48000, None).unwrap();
    let (mut b, port) = Renderer::new(48000).unwrap();
    let mut bh = Host::interactive(port, 48000, None).unwrap();
    ah.player_on_normalized(60, 0.7).unwrap();
    bh.player_on_normalized(60, 0.7).unwrap();
    let mut heard_after_change = false;
    for block in 0..220 {
        if block == 40 {
            let mut sound = ah.snapshot().sound;
            sound.volume = 0.0;
            ah.set_sound(sound).unwrap();
        }
        let mut x = [0.0f32; BLOCK * 2];
        let mut y = x;
        a.output(&mut x, 2, true);
        b.output(&mut y, 2, true);
        let ac = ah.port.capture.pop().unwrap();
        let bc = bh.port.capture.pop().unwrap();
        assert_eq!(ac.frame, bc.frame);
        assert_eq!(
            ac.left, bc.left,
            "monitor volume changed recorded left channel"
        );
        assert_eq!(
            ac.right, bc.right,
            "monitor volume changed recorded right channel"
        );
        if block > 180 {
            assert!(x.iter().all(|v| *v == 0.0));
            heard_after_change |= y.iter().any(|v| v.abs() > 0.0001);
        }
        ah.pump(ah.now()).unwrap();
        bh.pump(bh.now()).unwrap();
        assert_eq!(ah.port.shared.fault.load(Ordering::Acquire), 0);
        assert_eq!(bh.port.shared.fault.load(Ordering::Acquire), 0);
    }
    assert!(heard_after_change);
    assert_eq!(ah.snapshot().held, 1);
    assert_eq!(ah.music_settings().sound.volume, 0.0);
}

#[test]
fn native_track_strip_silences_its_own_source_without_touching_the_other_track() {
    let (mut a, mut ap) = Renderer::new(48000).unwrap();
    let (mut b, mut bp) = Renderer::new(48000).unwrap();
    ap.commands
        .mixer(MixerControl::Strip {
            strip: 0,
            field: Field::Gain,
            value: 0.0,
        })
        .unwrap();
    for (slot, destination) in [(1, 0), (2, 1)] {
        let message = Message {
            token: VoiceToken {
                slot,
                generation: 1,
            },
            control: Control::Start {
                params: VoiceParams {
                    midi: if slot == 1 { 60.0 } else { 67.0 },
                    start_time: 0.012,
                    ..Default::default()
                },
                destination,
            },
        };
        ap.commands.push(message).unwrap();
        if slot == 2 {
            bp.commands.push(message).unwrap();
        }
    }
    let mut heard = false;
    for _ in 0..120 {
        a.output(&mut [0.0f32; BLOCK * 2], 2, false);
        b.output(&mut [0.0f32; BLOCK * 2], 2, false);
        let ac = ap.capture.pop().unwrap();
        let bc = bp.capture.pop().unwrap();
        assert_eq!(ac.left, bc.left);
        assert_eq!(ac.right, bc.right);
        heard |= ac.left.iter().any(|v| v.abs() > 0.0001);
        while ap.acknowledgments.pop().is_ok() {}
        while bp.acknowledgments.pop().is_ok() {}
    }
    assert!(heard);
    assert_eq!(ap.shared.active.load(Ordering::Acquire), 2);
    assert_eq!(bp.shared.active.load(Ordering::Acquire), 1);
}

#[test]
fn close_keeps_rendering_room_history_after_the_last_voice_retires() {
    let (mut renderer, port) = Renderer::new(48000).unwrap();
    let mut host = Host::interactive(port, 48000, None).unwrap();
    host.player_on_normalized(60, 0.7).unwrap();
    let mut output = [0.0f32; BLOCK * 2];
    for _ in 0..40 {
        renderer.output(&mut output, 2, false);
        host.pump(host.now()).unwrap();
    }
    host.stop("tail-test").unwrap();
    let mut voice_ended_before_room = false;
    for _ in 0..(DRAIN_SECONDS * 48000.0 / BLOCK as f64).ceil() as usize {
        renderer.output(&mut output, 2, false);
        host.pump(host.now()).unwrap();
        if host.port.shared.active.load(Ordering::Acquire) == 0
            && host.port.shared.mixer_tail_frames.load(Ordering::Acquire) > 0
        {
            voice_ended_before_room = true;
            assert!(!host.drained());
        }
        if host.drained() {
            break;
        }
    }
    assert!(voice_ended_before_room);
    assert!(host.drained(), "{}", host.cleanup());
    assert_eq!(host.cleanup()["mixerTailFrames"], 0);
    assert_eq!(host.cleanup()["forcedLeaseTeardown"], 0);
}

#[test]
fn saved_monitor_and_backing_levels_and_captured_player_destination_stay_independent() {
    let (mut renderer, port) = Renderer::new(48000).unwrap();
    let mut host = Host::interactive(port, 48000, None).unwrap();
    let mut settings = host.music_settings();
    settings.sound.volume = 0.2;
    settings.sound.reverb = 0.7;
    settings.accompaniment_volume = 0.6;
    host.restore_music_settings(settings.clone()).unwrap();
    host.loop_command(note_core::looper::Command::Arm(1.0))
        .unwrap();
    host.player_on_normalized(64, 0.7).unwrap();
    host.loop_command(note_core::looper::Command::Arm(0.0))
        .unwrap();
    let score = serde_json::from_str::<note_native_audio::control::InputScore>(
        r#"{"bpm":120,"events":[[0,1,60,0.7],[0.25,0,60,0]]}"#,
    )
    .unwrap()
    .into_score(10.0)
    .unwrap();
    host.start(score).unwrap();
    host.pump(0.025).unwrap();
    renderer.output(&mut [0.0f32; BLOCK * 2], 2, false);
    host.collect().unwrap();
    let starts = &host.commands;
    let player = starts
        .iter()
        .find(|r| r["intent"]["kind"] == "start" && r["intent"]["midi"] == 64.0)
        .unwrap();
    let backing = starts
        .iter()
        .find(|r| r["intent"]["kind"] == "start" && r["intent"]["midi"] == 60.0)
        .unwrap();
    assert_eq!(player["intent"]["volume"], 1.0);
    assert_eq!(player["intent"]["destination"], 1);
    assert_eq!(backing["intent"]["volume"], 0.6);
    // The backing comes after every track.
    assert_eq!(backing["intent"]["destination"], note_native_audio::render::TRACKS);
    assert_eq!(host.music_settings().sound, settings.sound);
    assert_eq!(host.music_settings().accompaniment_volume, 0.6);
}
