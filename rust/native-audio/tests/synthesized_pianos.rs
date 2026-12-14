//! The desktop app synthesizes its pianos (docs/piano/LIVE.md, problem 0):
//! with `synthesized_pianos_only`, every id that would play the Salamander
//! recordings (the built-in Piano and Felt, the signature Bedroom felt)
//! resolves to the suite Piano, through an id and through a selection.
//! Its own test binary: the switch is process-wide.
use note_native_audio::control::{
    synthesized_pianos_only, Choice, Host, RECORDED_PIANO_IDS,
};
use note_native_audio::note_instrument;
use note_native_audio::render::{Renderer, BLOCK};
use note_dsp::instrument::Instrument;

#[test]
fn no_id_or_selection_plays_recorded_piano() {
    assert_eq!(Choice::from_id("piano"), Some(Choice::Builtin(Instrument::Piano)));
    synthesized_pianos_only();
    for id in RECORDED_PIANO_IDS {
        assert_eq!(
            Choice::from_id(id),
            Some(Choice::Custom("note-piano".into())),
            "{id}"
        );
    }
    assert_eq!(Choice::from_id("organ"), Some(Choice::Builtin(Instrument::Organ)));

    let (mut renderer, port) = Renderer::new(48000).unwrap();
    let mut host = Host::interactive(port, 48000, Some(1.0)).unwrap();
    host.set_library_characters(note_instrument::signature_characters())
        .unwrap();
    host.put_instrument("note-piano", note_instrument::suite("note-piano").unwrap())
        .unwrap();
    let mut out = [0.0f32; BLOCK * 2];
    while host.now() < 0.05 {
        renderer.output(&mut out, 2, false);
        let now = host.now();
        host.pump(now).unwrap();
    }
    for instrument in [Instrument::Piano, Instrument::Felt] {
        host.select_instrument(instrument).unwrap();
        assert_eq!(host.selected_choice(), Choice::Custom("note-piano".into()));
    }
    let _ = host.stop("test");
}
