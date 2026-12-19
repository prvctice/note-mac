use super::*;
use note_instrument::SUITE;

#[test]
fn host_programs_match_stock_order_controls_and_labels() {
    assert_eq!(PATCHES.len(), SUITE.len());
    let old_ids = [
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
    ];
    for (expected, patch) in old_ids.iter().zip(&PATCHES) {
        assert_eq!(patch.id, *expected);
    }
    assert_eq!(PATCHES[catalog::STUDIO].id, "note-overtone");
    for (i, (id, json)) in SUITE.into_iter().enumerate() {
        let patch = &PATCHES[(catalog::STUDIO + i) % PATCHES.len()];
        assert_eq!(patch.id, id);
        let compiled = compile(json).unwrap();
        assert_eq!(patch.name.to_str().unwrap(), compiled.metadata().name);
        if id == "note-phase-77" {
            let inputs = compiled.chain().unwrap().default_inputs();
            for (i, field) in [Field::Attitude, Field::Environment]
                .into_iter()
                .enumerate()
            {
                assert_eq!(
                    patch.defaults[2 * i..2 * i + 2],
                    inputs.axes(field).map(|x| x as f32)
                );
            }
        } else {
            for (i, name) in CONTROL_NAMES.into_iter().enumerate() {
                let spec = compiled.macros().iter().find(|m| m.name == name).unwrap();
                assert_eq!(spec.label, patch.labels[i].to_str().unwrap());
                assert_eq!(spec.default as f32, patch.defaults[i]);
            }
        }
    }
}

fn held(p: &Player) -> Vec<u8> {
    p.keys
        .iter()
        .flatten()
        .filter(|k| k.held)
        .map(|k| k.key)
        .collect()
}

#[test]
fn analog_glide_slides_to_latest_key_then_back_without_reattacking() {
    let mut p = Player::new(48000.).unwrap();
    p.select(8);
    p.event(0x90, 60, 100);
    p.event(0x90, 64, 100);
    assert_eq!(held(&p), [60, 64]); // Polyphonic until Glide is raised.
    p.reset();
    p.controls([0.35, 0.35, 0.4, 0.8, 0.25]);
    p.event(0x90, 60, 100);
    let id = p.keys[0].as_ref().unwrap().id;
    p.render(&mut [0.; 512], &mut [0.; 512]);
    p.event(0x90, 64, 100);
    p.event(0x90, 72, 100);
    assert_eq!(held(&p), [72]);
    p.event(0x80, 64, 0);
    assert_eq!(held(&p), [72]);
    p.event(0x80, 72, 0);
    assert_eq!(held(&p), [60]);
    assert_eq!(p.keys[0].as_ref().unwrap().id, id);
    p.event(0x90, 60, 0);
    assert!(held(&p).is_empty());
}

#[test]
fn overlapping_keys_and_pedals_are_independent_across_channels() {
    let mut p = Player::new(44100.).unwrap();
    p.select(3);
    p.event(0xb2, 64, 127);
    for status in [0x92, 0x92, 0x94] {
        p.event(status, 65, 100);
    }
    p.event(0x82, 65, 64);
    assert_eq!(held(&p), [65, 65]);
    p.event(0x92, 65, 0);
    assert_eq!(held(&p), [65]);
    p.event(0xb4, 123, 0);
    assert!(held(&p).is_empty());
    assert_eq!(p.keys.iter().flatten().filter(|k| k.released).count(), 1);
    p.event(0xb2, 64, 0);
    assert!(p.keys.iter().flatten().all(|k| k.released));
    p.event(0x92, 65, 100);
    p.event(0xb2, 120, 0);
    assert_eq!(p.engine.active_voices(), 0);
    assert!(p.keys.iter().all(Option::is_none));
}

#[test]
fn changing_controls_moves_the_bus_and_voices_without_another_attack() {
    let mut p = Player::new(48000.).unwrap();
    for (slot, patch) in PATCHES.iter().enumerate() {
        p.select(slot);
        p.event(0x90, 60, 98);
        p.render(&mut [0.; 1024], &mut [0.; 1024]);
        let id = p.keys.iter().flatten().next().unwrap().id;
        let bank = &p.buses[slot];
        let before = (bank.mapping.values().to_vec(), bank.values);
        p.controls([0.10, 0.85, 0.90, 0.75, 0.95]);
        assert_ne!(
            before,
            (
                p.buses[slot].mapping.values().to_vec(),
                p.buses[slot].values
            ),
            "{} mapping",
            patch.id
        );
        assert_eq!(p.engine.active_voices(), 1);
        assert!(!p.engine.state(id).unwrap().released);
        p.event(0xe0, 0, 127);
        p.event(0xe0, 0, 64);
        p.event(0x80, 60, 0);
    }
}

#[test]
fn released_voices_reclaim_slots_without_filling_the_pool() {
    let mut p = Player::new(48000.).unwrap();
    for (slot, patch) in PATCHES.iter().enumerate() {
        p.select(slot);
        p.event(0x90, 60, 98);
        p.render(&mut [0.; 1024], &mut [0.; 1024]);
        p.event(0x80, 60, 0);
        // The factory Studio damper lets C4 ring below -80 dBFS before
        // the modeled string retires at ~16.5 s. Check both audible decay
        // and cleanup inside the tail reported to the host.
        let blocks = if slot == catalog::STUDIO {
            48_000 * 18 / 1024
        } else {
            500
        };
        for block in 0..blocks {
            let (mut left, mut right) = ([0.; 1024], [0.; 1024]);
            p.render(&mut left, &mut right);
            if slot == catalog::STUDIO && block >= 500 {
                assert!(left.iter().chain(&right).all(|n| n.abs() < 0.0001));
            }
            if p.keys.iter().all(Option::is_none) {
                break;
            }
        }
        assert!(p.keys.iter().all(Option::is_none), "{}", patch.id);
        assert_eq!(p.engine.active_voices(), 0, "{}", patch.id);
    }
}
