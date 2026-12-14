//! The mixer packets and the state poll's meters follow the engine's track
//! capacity (`note_audio_render::TRACKS`): a capacity change must move both
//! sides of the wire together (the JavaScript side checks the same numbers
//! against the generated `ENGINE_TRACK_COUNT`).
use note_audio_render::TRACKS;
use note_browser_audio::{
    wire::{self, MASTER_STRIP, STRIPS, STRIPS_FIRST, STRIPS_INITIAL, STRIP_FIELDS},
    BrowserAudio, COMMAND_FIELDS, STATE_FIELDS, STATE_METERS,
};
const RATE: u32 = 8000;
fn host() -> BrowserAudio {
    BrowserAudio::new(RATE, 128, vec![0.5; 480]).unwrap()
}
fn command(h: &mut BrowserAudio, op: u32, fields: &[(usize, f64)]) -> u32 {
    h.command.fill(0.0);
    h.command[0] = op as f64;
    for &(i, v) in fields {
        h.command[i] = v;
    }
    h.submit()
}
/// A `Strips` packet: every strip at unity, then `initial`.
fn strips(initial: f64) -> Vec<(usize, f64)> {
    let mut fields: Vec<_> = (0..STRIPS)
        .map(|strip| (STRIPS_FIRST + strip * STRIP_FIELDS, 1.0))
        .collect();
    fields.push((STRIPS_INITIAL, initial));
    fields
}
#[test]
fn the_layout_follows_the_engine_capacity() {
    assert_eq!(STRIPS, TRACKS as usize + 1);
    assert_eq!(MASTER_STRIP, TRACKS as usize);
    assert_eq!(STRIPS_INITIAL, STRIPS_FIRST + STRIP_FIELDS * STRIPS);
    const { assert!(STRIPS_INITIAL < COMMAND_FIELDS) };
    assert_eq!(STATE_FIELDS, STATE_METERS + 2 * STRIPS);
    // The numbers the processor and the JavaScript layout check read.
    assert_eq!(note_browser_audio_fields(3), STRIPS as u32);
    assert_eq!(note_browser_audio_fields(4), STATE_METERS as u32);
    assert_eq!(note_browser_audio_fields(2), STATE_FIELDS as u32);
}
fn note_browser_audio_fields(kind: u32) -> u32 {
    extern "C" {
        fn note_browser_audio_fields(kind: u32) -> u32;
    }
    unsafe { note_browser_audio_fields(kind) }
}
#[test]
fn strip_packets_address_every_track_and_the_master() {
    let mut h = host();
    for strip in 0..=MASTER_STRIP {
        assert_eq!(
            command(&mut h, 11, &[(3, strip as f64), (4, 0.0), (5, 1.0)]),
            wire::OK
        );
    }
    assert_eq!(
        command(&mut h, 11, &[(3, (MASTER_STRIP + 1) as f64), (4, 0.0)]),
        wire::INVALID
    );
    assert_eq!(command(&mut h, 12, &strips(1.0)), wire::OK);
    assert_eq!(command(&mut h, 12, &strips(0.0)), wire::OK);
    // `initial` sits after the last strip: anything but 0/1 there refuses.
    assert_eq!(command(&mut h, 12, &strips(2.0)), wire::INVALID);
}
/// Render a Glass note on `destination` with meters on and the master's gain
/// at `master_gain`; returns the state poll and whether the output sounded.
fn render(destination: usize, master_gain: f64) -> ([f64; STATE_FIELDS], bool) {
    let mut h = host();
    assert_eq!(command(&mut h, 15, &[(3, 1.0)]), wire::OK);
    assert_eq!(command(&mut h, 16, &[(3, 1.0)]), wire::OK);
    let mut packet = strips(1.0);
    packet[MASTER_STRIP] = (STRIPS_FIRST + MASTER_STRIP * STRIP_FIELDS, master_gain);
    assert_eq!(command(&mut h, 12, &packet), wire::OK);
    assert_eq!(
        command(
            &mut h,
            0,
            &[
                (1, 1.0),
                (2, 1.0),
                (3, 0.0),
                (4, destination as f64),
                (5, 60.0),
                (6, 0.8),
                (7, 0.028),
                (8, 0.4),
                (9, 1.0),
                (10, 0.5),
                (11, 0.004),
                (13, 1.0),
                (14, 0.016),
            ]
        ),
        wire::OK
    );
    let mut sounded = false;
    for block in 0..20 {
        assert_eq!(h.pull(128 + block * 128, 128), 0);
        sounded |= h.output.iter().any(|x| *x != 0.0);
        while h.next_event() {}
    }
    h.refresh_state();
    (h.state, sounded)
}
fn peak(state: &[f64; STATE_FIELDS], strip: usize) -> f64 {
    state[STATE_METERS + strip * 2]
}
#[test]
fn each_meter_reads_its_own_strip_and_the_master_reads_last() {
    for track in 0..TRACKS as usize {
        let (state, sounded) = render(track, 1.0);
        assert!(sounded);
        for strip in 0..TRACKS as usize {
            assert_eq!(
                peak(&state, strip).is_finite(),
                strip == track,
                "track {track}: strip {strip} meter {}",
                peak(&state, strip)
            );
        }
        assert!(peak(&state, MASTER_STRIP).is_finite());
    }
    // The backing bus (destination TRACKS) reaches only the master.
    let (state, sounded) = render(MASTER_STRIP, 1.0);
    assert!(sounded);
    assert!((0..TRACKS as usize).all(|strip| peak(&state, strip) == f64::NEG_INFINITY));
    assert!(peak(&state, MASTER_STRIP).is_finite());
}
#[test]
fn the_master_strip_is_the_last_one() {
    // Master gain 0 silences track 0's note at the output; unity sounds.
    assert!(render(0, 1.0).1);
    assert!(!render(0, 0.0).1);
}
