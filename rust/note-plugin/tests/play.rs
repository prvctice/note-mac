//! Exercise the same C calls as the native wrapper, offline.
use note_plugin::*;

fn block(player: *mut Player, size: usize) -> [f32; 2] {
    let mut samples = [[f32::NAN; 1024]; 2];
    assert!(size <= 1024);
    unsafe {
        note_render(
            player,
            samples[0].as_mut_ptr(),
            samples[1].as_mut_ptr(),
            size as u32,
        );
    }
    samples.map(|channel| {
        assert!(channel[size..].iter().all(|x| x.is_nan()));
        assert!(channel[..size]
            .iter()
            .all(|x| x.is_finite() && x.abs() <= 1.));
        channel[..size].iter().map(|x| x.abs()).fold(0., f32::max)
    })
}

#[test]
fn all_stock_instruments_play_in_stereo() {
    for rate in [48000., 44100., 96000., 192000., 32000.] {
        let p = note_create(rate);
        assert!(!p.is_null(), "{rate} Hz");
        unsafe {
            let latency = note_latency(p);
            assert!(latency > 0);
            for index in 0..note_count() {
                note_instrument(p, index);
                assert_eq!(note_latency(p), latency);
                assert_eq!(block(p, 500), [0.; 2]);
                note_event(p, 0x90, 60, 100);
                let mut peak = [0.0_f32; 2];
                for _ in 0..(rate as usize / 1024) {
                    for (max, x) in peak.iter_mut().zip(block(p, 512)) {
                        *max = max.max(x);
                    }
                }
                assert!(
                    peak.iter().all(|&x| x > 0.0001),
                    "{rate} Hz, instrument {index}, peaks {peak:?}"
                );
                note_event(p, 0x80, 60, 0);
                note_reset(p);
                assert_eq!(block(p, 1024), [0.; 2]);
            }
            note_destroy(p);
        }
    }
}

#[test]
fn invalid_rates_and_messages_do_not_emit_audio() {
    for rate in [f64::NAN, 0., -1., f64::INFINITY] {
        assert!(note_create(rate).is_null());
    }
    assert_eq!(block(std::ptr::null_mut(), 97), [0.; 2]);
    let p = note_create(48_000.);
    assert!(!p.is_null());
    unsafe {
        note_instrument(p, u32::MAX);
        note_controls(p, f32::NAN, 0., 0., 0., 0., 0.);
        note_event(p, 0x90, 128, 100);
        note_event(p, 0x90, 60, 128);
        note_event(p, 0x90, 60, 0);
        note_event(p, 0xf8, 0, 0);
        assert_eq!(block(p, 997), [0.; 2]);
        note_destroy(p);
    }
}

#[test]
fn one_instance_cannot_sound_or_reset_another() {
    let a = note_create(48_000.);
    let b = note_create(48_000.);
    assert!(!a.is_null() && !b.is_null());
    unsafe {
        note_instrument(a, 3);
        note_event(a, 0x90, 60, 100);
        note_event(a, 0xb0, 64, 127);
        block(a, 1024);
        note_event(a, 0x80, 60, 0);
        for _ in 0..100 {
            block(a, 509);
            assert_eq!(block(b, 509), [0.; 2]);
        }
        note_reset(b);
        let held = block(a, 1024)[0];
        assert!(held > 0.001);
        note_event(a, 0xb0, 64, 0);
        for _ in 0..150 {
            block(a, 1024);
        }
        assert!(block(a, 1024)[0] < held * 0.05);
        note_event(a, 0xb0, 120, 0);
        assert_eq!(block(a, 1024), [0.; 2]);
        note_destroy(a);
        note_destroy(b);
    }
}
