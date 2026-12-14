//! Real capture transport and subscription edges, without opening a device.
use super::*;
use crate::render::{Renderer, BLOCK};
use std::sync::atomic::Ordering;
#[test]
fn meters_use_audio_frames_preserve_capture_and_reopening_cannot_show_queued_old_readings() {
    let (mut a, port) = Renderer::new(48000).unwrap();
    let mut ah = Host::interactive(port, 48000, Some(3.0)).unwrap();
    let (mut b, port) = Renderer::new(48000).unwrap();
    let mut bh = Host::interactive(port, 48000, Some(3.0)).unwrap();
    let settings = ah.music_settings();
    let revision = ah.settings_revision();
    ah.set_metering(true);
    assert_eq!(ah.music_settings(), settings);
    assert_eq!(ah.settings_revision(), revision);
    ah.player_on_normalized(60, 0.7).unwrap();
    bh.player_on_normalized(60, 0.7).unwrap();
    let mut observed = false;
    let mut previous = 0;
    for block in 0..180 {
        if block == 60 {
            ah.set_metering(false);
        }
        if block == 80 {
            ah.set_metering(true);
        }
        a.output(&mut [0.0_f32; BLOCK * 2], 2, false);
        b.output(&mut [0.0_f32; BLOCK * 2], 2, false);
        ah.pump(ah.now()).unwrap();
        bh.pump(bh.now()).unwrap();
        assert_eq!(ah.capture.full_samples(), bh.capture.full_samples());
        assert!(bh.snapshot().mixer_meters.is_none());
        if (60..80).contains(&block) {
            assert!(ah.snapshot().mixer_meters.is_none());
        }
        if let Some(frame) = ah.snapshot().mixer_meters {
            assert!(frame.frame >= previous);
            assert!(frame.frame <= ah.port.shared.frame.load(Ordering::Acquire));
            previous = frame.frame;
            assert_eq!(frame.strips[1].peak, f64::NEG_INFINITY);
            // The tracks the song does not use read silent too.
            let master = crate::render::TRACKS as usize;
            assert!(frame.strips[1..master].iter().all(|s| s.peak == f64::NEG_INFINITY));
            observed |= frame.strips[0].peak.is_finite() && frame.strips[master].peak.is_finite();
            for r in frame.strips {
                assert!(r.rms <= r.peak + 1e-12);
            }
        }
    }
    assert!(observed);
    // Leave old publications in the bounded capture queue, then resubscribe.
    for _ in 0..12 {
        a.output(&mut [0.0_f32; BLOCK * 2], 2, false);
    }
    let cutoff = ah.port.shared.frame.load(Ordering::Acquire);
    ah.set_metering(false);
    ah.set_metering(true);
    ah.collect().unwrap();
    assert!(ah.snapshot().mixer_meters.is_none());
    for _ in 0..12 {
        a.output(&mut [0.0_f32; BLOCK * 2], 2, false);
        ah.pump(ah.now()).unwrap();
    }
    assert!(ah.snapshot().mixer_meters.unwrap().frame > cutoff);
    ah.stop("meter-test").unwrap();
    ah.set_metering(true);
    assert!(!ah.port.shared.meters_requested.load(Ordering::Acquire));
    assert!(ah.snapshot().mixer_meters.is_none());
}

#[test]
fn publication_cadence_does_not_drift_with_device_block_quantization() {
    for rate in [8000, 22050, 48000] {
        let (mut renderer, mut port) = Renderer::new(rate).unwrap();
        port.shared.meters_requested.store(true, Ordering::Release);
        let mut reads = 0;
        let mut frame = 0;
        while frame < rate * 2 {
            let n = (rate * 2 - frame).min(BLOCK as u32);
            renderer.output(&mut vec![0.0_f32; n as usize * 2], 2, false);
            while let Ok(pcm) = port.capture.pop() {
                reads += usize::from(pcm.meters.is_some());
            }
            while port.acknowledgments.pop().is_ok() {}
            frame += n;
        }
        assert!(
            (40..=41).contains(&reads),
            "{rate}: {reads} publications in two seconds"
        );
    }
}

#[test]
fn master_reduction_follows_the_music_without_consuming_the_export_maximum() {
    use note_core::{loop_format::RackStrip, rack::RackAction};
    let (mut render, port) = Renderer::new(48000).unwrap();
    let mut host = Host::interactive(port, 48000, Some(3.0)).unwrap();
    host.set_metering(true);
    // Force the final limiter to work without sending anything to a device.
    host.rack(RackAction::Add {
        strip: RackStrip::Master, unit_type: "compressor".into(), at: None,
    }, None).unwrap();
    host.rack(RackAction::Set {
        strip: RackStrip::Master, unit: "compressor".into(),
        param: "makeup_db".into(), value: 24.0,
    }, None).unwrap();
    for midi in [48, 52, 55, 60, 64, 67, 72] {
        host.player_on_normalized(midi, 1.0).unwrap();
    }
    host.rack(RackAction::Set {
        strip: RackStrip::Master, unit: "compressor".into(),
        param: "threshold_db".into(), value: -30.0,
    }, None).unwrap();
    let mut deepest = 0.0f32;
    let mut compressed = 0.0f32;
    let mut last = 0.0;
    for block in 0..500 {
        if block == 80 {
            host.rack(RackAction::SetOn {
                strip: RackStrip::Master, unit: "compressor".into(), on: false,
            }, None).unwrap();
        }
        if block == 110 {
            host.set_mixer(crate::render::TRACKS as usize, note_core::mixer::Key::Level, -60.0).unwrap();
        }
        render.output(&mut [0.0_f32; BLOCK * 2], 2, false);
        host.pump(host.now()).unwrap();
        if let Some(frame) = host.snapshot().mixer_meters {
            last = frame.output_reduction_db;
            assert!(last.is_finite() && last >= 0.0);
            deepest = deepest.max(last);
            let insert = frame.rack_reductions_db.last().unwrap()[0];
            assert!(frame.rack_reductions_db[0].iter().all(|v| *v == 0.0));
            compressed = compressed.max(insert);
            if block > 105 {
                assert_eq!(insert, 0.0, "a bypassed insert has no reduction");
            }
        }
    }
    assert!(compressed > 0.0, "the Master compressor was metered independently");
    assert!(deepest > 1.0, "the overloaded mix was detected");
    assert!(last < 0.05, "the readout recovered after the fade, got {last}");
    let global = f32::from_bits(host.port.shared.output_reduction.load(Ordering::Acquire));
    assert_eq!(deepest, global);
}
