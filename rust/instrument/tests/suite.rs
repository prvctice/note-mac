//! The stock suite: definitions with their player controls and
//! their metadata, all compiling, and the old-id table pointing at them.
use note_instrument::chain::{character, character_section, compile_track_sound_for};
use note_instrument::{
    bundled, compile, is_signature_id, live::Plan, migrate, signature, suite, ChainControls,
    CONTROL_NAMES, MIGRATIONS, SUITE,
};

#[test]
fn stock_instruments_compile_in_panel_order_with_their_controls() {
    let names: Vec<&str> = SUITE.iter().map(|(id, _)| *id).collect();
    assert_eq!(
        names,
        [
            "note-overtone",
            "note-piano",
            "note-phase-77",
            "note-electric-piano",
            "note-organ",
            "note-clav",
            "note-bells",
            "note-waves",
            "note-bass",
            "note-synth",
            "note-strings",
            "note-star-saw",
            "note-reed-71",
            "note-pocket-bass",
            "note-parlor-poly",
        ]
    );
    for (id, json) in SUITE {
        let def = compile(json).unwrap_or_else(|e| panic!("{id}: {e}"));
        assert_eq!(def.id(), id);
        match id {
            "note-piano" => assert_eq!(def.metadata().name, "Piano"),
            "note-overtone" => assert_eq!(def.metadata().name, "Studio Piano"),
            "note-reed-71" => assert_eq!(def.metadata().name, "Reed 71"),
            "note-pocket-bass" => assert_eq!(def.metadata().name, "Pocket Bass"),
            "note-parlor-poly" => assert_eq!(def.metadata().name, "Parlor Poly"),
            _ => {}
        }
        let controls: Vec<&str> = def
            .macros()
            .iter()
            .filter(|m| m.is_player_control())
            .map(|m| m.name.as_str())
            .collect();
        // The pad and three knobs: every stock instrument built as one has
        // them; Phase 77 has none of its own: its Sound square moves its own fields.
        // Three synths add Glide (the Analog synth's is its second knob).
        if id == "note-phase-77" {
            assert!(controls.is_empty(), "{id}");
        } else if ["note-star-saw", "note-parlor-poly", "note-waves"].contains(&id) {
            assert_eq!(controls, CONTROL_NAMES, "{id}");
        } else {
            assert_eq!(controls, CONTROL_NAMES[..5], "{id}");
        }
        for m in def.macros().iter().filter(|m| m.is_player_control()) {
            assert!(!m.label.is_empty(), "{id} {}", m.name);
            assert_eq!(
                m.name.starts_with("pad_"),
                m.poles.is_some(),
                "{id} {}",
                m.name
            );
            assert!((0.0..=1.0).contains(&m.default));
        }
        // Each plays on a custom bus (a plan), with its own chain.
        let noise = vec![0.5; def.noise_frames(48000.0)];
        Plan::new(0, 1, def.clone(), 48000.0, &noise).unwrap_or_else(|e| panic!("{id}: {e:?}"));
        assert!(def.chain().is_some(), "{id} has attitude and environment");
        assert!(
            is_signature_id(id),
            "{id} is reserved in the user's library"
        );
        assert!(bundled(id).is_none() && signature(id).is_none());
    }
}

#[test]
fn every_old_id_opens_on_the_suite() {
    let olds: Vec<&str> = MIGRATIONS.iter().map(|m| m.from).collect();
    for id in [
        "glass",
        "waves",
        "wurlitzer",
        "vibraphone",
        "piano",
        "lofi",
        "organ",
        "rhodes",
        "ice",
    ] {
        assert!(bundled(id).is_some());
        assert!(olds.contains(&id), "{id}");
    }
    for m in MIGRATIONS {
        let def = compile(suite(m.to).unwrap()).unwrap();
        for (name, value) in m.controls {
            assert!(
                def.macros().iter().any(|s| s.name == *name),
                "{} {name}",
                m.from
            );
            assert!((0.0..=1.0).contains(value));
        }
    }
    assert_eq!(migrate("lofi").unwrap().to, "note-piano");
    assert!(
        migrate("lofi").unwrap().controls[0].1 < 0.5,
        "felt sits at the felt end"
    );
    // The old Piano opens on the stock Piano at rest, not at the open end with a hard hammer,
    // which sounds like a harpsichord.
    assert_eq!(migrate("piano").unwrap().to, "note-piano");
    assert!(
        migrate("piano").unwrap().controls.is_empty(),
        "the old Piano opens on the stock Piano at rest"
    );
    assert!(migrate("note-piano").is_none());
    assert!(suite("note-overtone-ii").is_none());
    assert_eq!(migrate("note-overtone-ii").unwrap().to, "note-overtone");
}

/// A MIDI track's sound slot stands for its instrument's own bus chain, so
/// the instrument's body (the Organ's drawbars, amp and rotary cabinet)
/// comes first and reads the instrument's macros; without a chosen field
/// there is no slot chain at all, body or not.
#[test]
fn a_track_sound_slot_keeps_the_instruments_body() {
    let organ = compile(suite("note-organ").unwrap()).unwrap();
    let section = |id: &str| {
        let doc: serde_json::Value = serde_json::from_str(character(id).unwrap()).unwrap();
        character_section(&doc).unwrap()
    };
    let doc = serde_json::json!({
        "attitude": section("worn-cassette"),
        "environment": section("small-wood-room"),
    });
    let chain = compile_track_sound_for(&doc, Some(&organ))
        .unwrap()
        .expect("a chain");
    let ids: Vec<&str> = chain.blocks().iter().map(|b| b.id.as_str()).collect();
    assert_eq!(
        &ids[..4],
        ["drawbars", "scanner", "amp", "cabinet"],
        "{ids:?}"
    );
    assert!(chain.field(note_instrument::Field::Attitude).is_some());
    assert!(chain.field(note_instrument::Field::Environment).is_some());
    // The cabinet's speed follows the pad (`speed: pad_y`).
    let speed = chain.parameter("body.cabinet.speed").expect("body ids");
    let mut controls = ChainControls::new(&chain, 48000.0);
    let rest = controls.values()[speed.index];
    let mut macros = organ.default_controls().macros();
    let pad_y = organ
        .macros()
        .iter()
        .position(|m| m.name == "pad_y")
        .unwrap();
    macros[pad_y] = 1.0;
    controls.set_macros(&chain, macros);
    assert!(
        controls.values()[speed.index] > rest,
        "{rest} -> {}",
        controls.values()[speed.index]
    );
    // Characters only: no body (an audio track, a built-in, no instrument).
    let plain = compile_track_sound_for(&doc, None).unwrap().unwrap();
    assert!(plain.parameter("body.cabinet.speed").is_none());
    assert_eq!(plain.blocks().len() + 4, chain.blocks().len());
    // A definition without a body adds nothing.
    let piano = compile(suite("note-piano").unwrap()).unwrap();
    assert!(piano.body().is_none());
    let same = compile_track_sound_for(&doc, Some(&piano))
        .unwrap()
        .unwrap();
    assert_eq!(same.blocks().len(), plain.blocks().len());
    // No field chosen: no slot chain, even with a body.
    assert!(
        compile_track_sound_for(&serde_json::json!({}), Some(&organ))
            .unwrap()
            .is_none()
    );
}
