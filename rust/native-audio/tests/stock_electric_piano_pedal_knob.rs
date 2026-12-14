//! The stock Electric piano's Pedal knob over its whole travel, through the
//! app's own command path (`Host::interactive`, the suite definition, the
//! knob as `SoundAction::Controls`, notes from the player): every value from
//! exactly 0 to exactly 1 is accepted (the renderer never faults), and the
//! higher the knob lifts the damper felts, the longer a released note rings,
//! by about equal steps over its travel (docs/instruments/electric-piano.md,
//! "The Pedal"). The sustain pedal holds the felts off too (the greater lift
//! wins) and catches a note already let go.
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

/// A D3 at 0.7 tapped (0.15 s), struck again while it sounds (the relift),
/// and let go; the level 0.7-1.7 s after the last key up, dB.
fn tail_db(k2: f64) -> f64 {
    tail_with(k2, None)
}

/// `tail_db`, with the sustain pedal pressed at `pedal` seconds after the
/// first strike (and lifted 1.5 s after it).
fn tail_with(k2: f64, pedal: Option<f64>) -> f64 {
    let (mut renderer, port) = Renderer::new(RATE).unwrap();
    let mut host = Host::interactive(port, RATE, Some(10.0)).unwrap();
    host.set_library_characters(note_instrument::signature_characters())
        .unwrap();
    host.put_instrument(
        "note-electric-piano",
        note_instrument::suite("note-electric-piano").unwrap(),
    )
    .unwrap();
    until(&mut host, &mut renderer, 0.05);
    host.select_instrument(Choice::Custom("note-electric-piano".into()))
        .unwrap();
    host.sound(SoundAction::Controls {
        target: SoundTarget::Track(0),
        values: vec![("k2".to_owned(), k2)],
    })
    .unwrap();
    until(&mut host, &mut renderer, 0.6);
    let start = host.now();
    host.positioned_on(50, 0.7, None, None).unwrap();
    until(&mut host, &mut renderer, start + 0.15);
    host.player_off(50).unwrap();
    until(&mut host, &mut renderer, start + 0.4);
    host.positioned_on(50, 0.7, None, None).unwrap();
    until(&mut host, &mut renderer, start + 0.55);
    host.player_off(50).unwrap();
    if let Some(at) = pedal {
        until(&mut host, &mut renderer, start + at);
        host.set_sustain(true).unwrap();
        until(&mut host, &mut renderer, start + at + 1.5);
        host.set_sustain(false).unwrap();
    }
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
fn the_electric_pianos_pedal_works_from_exactly_0_to_exactly_1_and_lengthens_the_release() {
    let tails: Vec<f64> = (0..=10).map(|i| tail_db(f64::from(i) / 10.0)).collect();
    eprintln!("{tails:.1?}");
    for w in tails.windows(2) {
        assert!(
            w[1] >= w[0] - 0.2,
            "the release shortened as the knob rose: {tails:?}"
        );
    }
    assert!(tails[10] > tails[0] + 15.0, "{tails:?}");
    // Evenly over the travel: no tenth of the knob does more than twice the
    // mean tenth's change (the definition's curve, LIVE.md problem 12b).
    let mean = (tails[10] - tails[0]) / 10.0;
    for w in tails.windows(2) {
        assert!(w[1] - w[0] <= 2.0 * mean, "an uneven step: {tails:?}");
    }
}

/// The sustain pedal pressed after the key is up catches the note still
/// sounding: its felt lifts again (what it took stays taken, so the tail
/// sits between the damped note's and the free one's), and the knob at 0
/// with no pedal is the damper as before.
#[test]
fn the_sustain_pedal_catches_a_released_tine() {
    let damped = tail_db(0.0);
    let free = tail_db(1.0);
    let caught = tail_with(0.0, Some(0.6));
    eprintln!("damped {damped:.1}, caught {caught:.1}, free {free:.1}");
    assert!(caught > damped + 15.0, "{damped} {caught}");
    assert!(caught < free + 1.0, "{caught} {free}");
}

/// No pile-up: D4 struck ten times a second for six seconds at full pedal
/// (each earlier strike still ringing free when the next lands). The
/// player's voice control retires a key's earlier voice when the key is
/// struck again, so the renderer holds one ringing voice for the tine plus
/// the few just retired (6 at most, measured), not one per strike (60);
/// nothing is refused and no release tail is cut for want of voices.
#[test]
fn a_restruck_tine_holds_one_voice() {
    let (mut renderer, port) = Renderer::new(RATE).unwrap();
    let mut host = Host::interactive(port, RATE, Some(20.0)).unwrap();
    host.set_library_characters(note_instrument::signature_characters())
        .unwrap();
    host.put_instrument(
        "note-electric-piano",
        note_instrument::suite("note-electric-piano").unwrap(),
    )
    .unwrap();
    until(&mut host, &mut renderer, 0.05);
    host.select_instrument(Choice::Custom("note-electric-piano".into()))
        .unwrap();
    host.sound(SoundAction::Controls {
        target: SoundTarget::Track(0),
        values: vec![("k2".to_owned(), 1.0)],
    })
    .unwrap();
    until(&mut host, &mut renderer, 0.6);
    let start = host.now();
    let mut most = 0;
    for i in 0..60 {
        let at = start + 0.1 * f64::from(i);
        until(&mut host, &mut renderer, at);
        host.positioned_on(62, 0.7, None, None).unwrap();
        until(&mut host, &mut renderer, at + 0.05);
        host.player_off(62).unwrap();
        let voices = host.cleanup()["renderVoices"].as_u64().unwrap();
        most = most.max(voices);
    }
    until(&mut host, &mut renderer, start + 7.0);
    let c = host.cleanup();
    eprintln!("most render voices {most}; {c}");
    assert!(most <= 8, "{most} voices for one tine");
    assert_eq!(c["refusedVoiceStarts"].as_u64(), Some(0));
    assert_eq!(c["stoppedReleaseTails"].as_u64(), Some(0));
    let _ = host.stop("test");
}
