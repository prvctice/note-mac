//! The stock Piano's Pedal knob over its whole travel, through the app's
//! own command path (`Host::interactive`, the suite definition, the knob as
//! `SoundAction::Controls`, notes from the player): every value from
//! exactly 0 to exactly 1 is accepted (the renderer never faults), and the
//! more the knob raises the felts, the longer a released note rings, by
//! about equal steps over its travel.
//!
//! A restrike's relift sets each pole to its free radius (`set_felt_share`).
//! Undoing a landing instead would fault the renderer at exactly 1: a key
//! up at full lift marks the damper released without landing it, so every
//! pole would grow past its free radius until the output is not finite.
use note_native_audio::control::sound::{SoundAction, SoundTarget};
use note_native_audio::control::{Choice, Host};
use note_native_audio::note_instrument;
use note_native_audio::render::{Renderer, BLOCK};

const RATE: u32 = 48000;

fn until(host: &mut Host, renderer: &mut Renderer, t: f64) {
    let mut out = [0.0f32; BLOCK * 2];
    while host.now() < t {
        renderer.output(&mut out, 2, false);
        assert!(out.iter().all(|v| v.is_finite()), "a sample is not finite");
        let now = host.now();
        host.pump(now).expect("the renderer accepts every command");
    }
}

/// A C3 at 0.7 tapped (0.15 s), struck again while it sounds (the relift),
/// and let go, the room at `pad_y`; the level 0.7-1.7 s after the last key
/// up, dB.
fn tail_db(k2: f64, pad_y: f64) -> f64 {
    let (mut renderer, port) = Renderer::new(RATE).unwrap();
    let mut host = Host::interactive(port, RATE, Some(10.0)).unwrap();
    host.set_library_characters(note_instrument::signature_characters())
        .unwrap();
    host.put_instrument("note-piano", note_instrument::suite("note-piano").unwrap())
        .unwrap();
    until(&mut host, &mut renderer, 0.05);
    host.select_instrument(Choice::Custom("note-piano".into()))
        .unwrap();
    host.sound(SoundAction::Controls {
        target: SoundTarget::Track(0),
        values: vec![("k2".to_owned(), k2), ("pad_y".to_owned(), pad_y)],
    })
    .unwrap();
    until(&mut host, &mut renderer, 0.6);
    let start = host.now();
    host.positioned_on(48, 0.7, None, None).unwrap();
    until(&mut host, &mut renderer, start + 0.15);
    host.player_off(48).unwrap();
    until(&mut host, &mut renderer, start + 0.4);
    host.positioned_on(48, 0.7, None, None).unwrap();
    until(&mut host, &mut renderer, start + 0.55);
    host.player_off(48).unwrap();
    until(&mut host, &mut renderer, start + 2.4);
    let f = host.capture.frames();
    let (a, b) = (
        ((start + 1.25) * f64::from(RATE)) as usize,
        ((start + 2.25) * f64::from(RATE)) as usize,
    );
    let e: f64 = f[a..b]
        .iter()
        .map(|s| f64::from(s[0]).powi(2) + f64::from(s[1]).powi(2))
        .sum();
    let _ = host.stop("test");
    10.0 * (e / (b - a) as f64 + 1e-30).log10()
}

#[test]
fn the_pedal_knob_works_from_exactly_0_to_exactly_1_and_lengthens_the_release() {
    // The strings' own release, read in the smallest room (pad y 0): every
    // tenth of the knob lengthens it. (Read in the default room,
    // the 0 -> 0.1 step measures -0.41 dB,
    // -53.61 -> -54.02: 0.7-1.7 s after the key up that room's tail of the
    // two strikes, about -54 dB, sits over the strings' ring, about -68 to
    // -77 dB at the bottom of the knob, and moves by a few tenths of a dB on
    // its own. In the small room the same step is +9.9 dB, and the windows
    // before and after that one rise at every step in both rooms: the
    // release lengthens; the reading was the room's.)
    let dry: Vec<f64> = (0..=10).map(|i| tail_db(f64::from(i) / 10.0, 0.0)).collect();
    eprintln!("small room {dry:.1?}");
    for w in dry.windows(2) {
        assert!(w[1] > w[0] + 0.5, "the release did not lengthen as the knob rose: {dry:?}");
    }
    // At the default room (pad y 0.5), where the knob's curve was set:
    // never shorter by more than the room's own wander, and no sudden jump
    // over its travel: no tenth of the knob does more than three times the
    // mean tenth's change. The knob also sets how firmly the felt returns, so
    // its lowest fifth stops the strings before this window opens and only
    // the room is left in it (about -51 dB). The tenth below the default then
    // measures 6.3 dB, the largest step.
    let tails: Vec<f64> = (0..=10).map(|i| tail_db(f64::from(i) / 10.0, 0.5)).collect();
    eprintln!("default room {tails:.1?}");
    for w in tails.windows(2) {
        assert!(w[1] >= w[0] - 0.6, "the release shortened as the knob rose: {tails:?}");
    }
    assert!(tails[10] > tails[0] + 15.0, "{tails:?}");
    let mean = (tails[10] - tails[0]) / 10.0;
    for w in tails.windows(2) {
        assert!(w[1] - w[0] <= 3.0 * mean, "an uneven step: {tails:?}");
    }
}
