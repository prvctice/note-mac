use super::*;
use note_instrument::SUITE;

#[path = "../tests/synthetic/mod.rs"]
mod synthetic;

#[test]
fn host_programs_match_stock_order_controls_and_labels() {
    // DAW automation uses the plug-in's own stable program count and order.
    // The desktop suite can append sounds before they ship as host programs.
    assert_eq!((PATCHES.len(), SUITE.len()), (LOADED, LOADED));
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
        let patch = &PATCHES[seat(i)];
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
                let spec = compiled.macros().iter().find(|m| m.name == name);
                let (label, default) = spec.map_or(("", 0.0), |s| (&s.label, s.default));
                assert_eq!(label, patch.labels[i].to_str().unwrap());
                assert_eq!(default as f32, patch.defaults[i]);
                assert!(spec.is_some() || name == "glide");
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
fn glide_slides_every_synth_to_the_latest_key_then_back_without_reattacking() {
    // The seat, and which of its controls is Glide.
    for (id, glide) in [
        ("note-synth", 3),
        ("note-star-saw", 5),
        ("note-parlor-poly", 5),
        ("note-waves", 5),
    ] {
        let at = PATCHES.iter().position(|p| p.id == id).unwrap();
        glides(at, glide);
    }
}
fn glides(seat: usize, glide: usize) {
    let mut p = Player::new(48000.).unwrap();
    p.select(seat);
    p.event(0x90, 60, 100);
    p.event(0x90, 64, 100);
    assert_eq!(held(&p), [60, 64]); // Polyphonic until Glide is raised.
    p.reset();
    let mut values = PATCHES[seat].defaults;
    values[glide] = 0.8;
    p.controls(values);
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
        let before = (
            bank.mapping.as_ref().unwrap().values().to_vec(),
            bank.values,
        );
        p.controls([0.10, 0.85, 0.90, 0.75, 0.95, 0.0]);
        assert_ne!(
            before,
            (
                p.buses[slot].mapping.as_ref().unwrap().values().to_vec(),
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

/// The host seat of the suite's `i`th instrument: Studio Piano leads the
/// suite, and the three newest follow the twelve a project may have saved.
fn seat(i: usize) -> usize {
    if i < 12 {
        (catalog::STUDIO + i) % 12
    } else {
        i
    }
}

const RATE: f64 = 48_000.;

fn noise(n: usize) -> Vec<f64> {
    (0..n)
        .map(|i| (i as f64 * 0.618_033_988_749_895).fract())
        .collect()
}

/// One second of one note from note-instrument itself, through the bus the
/// definition asks for.
fn reference(json: &str) -> Vec<[f32; 2]> {
    let compiled = compile(json).unwrap();
    let mut engine = Engine::boxed(RATE).unwrap();
    engine.prepare_routing(1).unwrap();
    let rhodes = compile(note_instrument::bundled("rhodes").unwrap()).unwrap();
    rhodes
        .prepare(&mut engine, &vec![0.5; rhodes.noise_frames(RATE)])
        .unwrap();
    engine.prepare_waveforms().unwrap();
    engine.prepare_resonator_voices().unwrap();
    engine.prepare_bowed_voices().unwrap();
    engine.prepare_partial_voices().unwrap();
    engine.prepare_organ_with(None).unwrap();
    let values = compiled.default_controls();
    let params = VoiceParams {
        midi: 60.,
        velocity: 100. / 127.,
        start_time: 0.,
        ..voice_params(&compiled, VoiceParams::default(), SoundOverrides::default())
    };
    let uniforms = noise(compiled.noise_frames(RATE));
    let plan = Plan::new(0, 1, compiled, RATE, &uniforms).unwrap();
    let mut plans = Plans::new(RATE);
    let mut bound = None;
    plans.install(&mut engine, Box::new(plan), &mut |outcome| {
        if let Outcome::Bound {
            bus,
            profile,
            chain,
            ..
        } = outcome
        {
            bound = Some((bus, profile, chain.unwrap()));
        }
    });
    let (bus, profile, mut chain) = bound.unwrap();
    if let Some(levels) = chain.drawbar_levels() {
        engine.set_bus_drawbars(bus, levels).unwrap();
    }
    plans
        .start(&mut engine, VoiceId(1), 0, 1, params, &values, false, 0)
        .unwrap();
    let mut compressor = Compressor::new(RATE, profile.compressor).unwrap();
    let mut lowpass = profile
        .lowpass
        .map(|hz| [Biquad::new(Coefficients::new(Kind::Lowpass, RATE, hz, 1.0, 0.0).unwrap()); 2]);
    let mut out = Vec::new();
    let mut attack = params.velocity as f32;
    for _ in 0..100 {
        if let Some(levels) = chain.drawbar_levels() {
            engine.set_bus_drawbars(bus, levels).unwrap();
        }
        engine.set_bus_motor(bus, chain.bar_motor()).unwrap();
        let (mut l, mut r) = ([0.; 480], [0.; 480]);
        engine.set_render_end(engine.frame() + 480);
        engine.process(&mut l, &mut r).unwrap();
        for (x, y) in l.into_iter().zip(r) {
            let mut s = [x, y].map(|x| x * profile.input_gain as f32);
            if let Some(filters) = &mut lowpass {
                for (x, f) in s.iter_mut().zip(filters) {
                    *x = f.process(*x);
                }
            }
            s = compressor
                .process(s)
                .map(|x| x * profile.output_gain as f32);
            let keys = Keys {
                notes: std::mem::take(&mut attack),
                ..Keys::NONE
            };
            out.push(chain.process(s, &keys).map(|x| x.clamp(-1., 1.)));
        }
    }
    out
}

/// A note held, lifted and left to finish, on the selected instrument.
fn phrase(p: &mut Player) -> Vec<[f32; 2]> {
    let mut out = Vec::new();
    for block in 0..300 {
        match block {
            0 => p.event(0x90, 60, 100),
            100 => p.event(0x80, 60, 0),
            _ => (),
        }
        let (mut l, mut r) = ([0.; 480], [0.; 480]);
        p.render(&mut l, &mut r);
        out.extend(l.into_iter().zip(r).map(|(l, r)| [l, r]));
    }
    out
}

#[test]
fn every_instrument_the_app_has_plays_as_note_instrument_renders_it() {
    for (i, (id, json)) in SUITE.into_iter().enumerate() {
        let slot = seat(i);
        // Its own seat from rest: no earlier instrument's tail.
        let mut p = Player::new(RATE).unwrap();
        p.select(slot);
        let bank = &p.buses[slot];
        let late = p.latency as usize - bank.latency();
        let ours = phrase(&mut p);
        let theirs = reference(json);
        let mut peak = 0.0_f32;
        for (frame, expected) in theirs.iter().take(48_000 - late).enumerate() {
            let got = ours[frame + late];
            for (got, expected) in got.iter().zip(expected) {
                assert!(got.is_finite());
                assert_eq!(got.to_bits(), expected.to_bits(), "{id} frame {frame}");
                peak = peak.max(got.abs());
            }
        }
        assert!(peak > 0.001, "{id} is silent: {peak}");
    }
}

// A few stock sounds follow their own id (the two grands' pedal, three
// noise seeds), so a copy is held to what note-instrument renders for it.
#[test]
fn a_copy_in_the_library_plays_as_note_instrument_renders_it_and_finishes() {
    let root = synthetic::scratch("copies");
    for (i, (id, json)) in SUITE.into_iter().enumerate() {
        let copy = format!("copy-{i}");
        synthetic::copy_of(&root, &copy, json);
        let bytes = loaded::pack_from(root.clone(), &copy).unwrap();
        let source = Source::open(&bytes).unwrap_or_else(|e| panic!("{id}: {e}"));
        let mut p = Player::build(RATE, Some(&source)).unwrap();
        p.select(LOADED);
        let late = p.latency as usize - p.buses[LOADED].latency();
        let definition =
            std::fs::read_to_string(root.join(format!("instruments/{copy}/definition.json")))
                .unwrap();
        let ours = phrase(&mut p);
        for (frame, expected) in reference(&definition)
            .iter()
            .take(48_000 - late)
            .enumerate()
        {
            for (got, expected) in ours[frame + late].iter().zip(expected) {
                assert!(
                    (got - expected).abs() < 1e-6,
                    "{id} frame {frame}: {got} {expected}"
                );
            }
        }
        for _ in 0..1500 {
            p.render(&mut [0.; 480], &mut [0.; 480]);
        }
        assert!(p.keys.iter().all(Option::is_none), "{id} keeps its voice");
    }
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_recorded_instrument_plays_with_its_room_and_impulse() {
    let root = synthetic::scratch("recorded");
    synthetic::recorded(&root);
    let bytes = loaded::pack_from(root.clone(), synthetic::RECORDED).unwrap();
    let source = Source::open(&bytes).unwrap();
    assert_eq!(source.name.to_str().unwrap(), "Tape Bell");
    for rate in [48_000., 96_000.] {
        let mut p = Player::build(rate, Some(&source)).unwrap();
        p.select(LOADED);
        // A low and a high key take the two recordings.
        for key in [40, 90] {
            p.event(0x90, key, 100);
            let mut peak = 0.0_f32;
            for _ in 0..50 {
                let (mut l, mut r) = ([0.; 480], [0.; 480]);
                p.render(&mut l, &mut r);
                peak = l.iter().chain(&r).fold(peak, |m, x| {
                    assert!(x.is_finite());
                    m.max(x.abs())
                });
            }
            assert!(peak > 0.001, "key {key} at {rate}: {peak}");
            p.event(0x80, key, 0);
            for _ in 0..2000 {
                p.render(&mut [0.; 480], &mut [0.; 480]);
            }
            assert!(
                p.keys.iter().all(Option::is_none),
                "key {key} keeps its voice"
            );
        }
    }
    // The impulse is part of the sound: a different one gives another hash.
    synthetic::write(
        &root,
        "instruments/tape-bell/ir.wav",
        &synthetic::wav(48_000, 1, 2400, 90.),
    );
    let changed = Source::open(&loaded::pack_from(root.clone(), synthetic::RECORDED).unwrap());
    assert_ne!(changed.unwrap().hash, source.hash);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn bad_and_oversize_files_are_refused_and_an_empty_seat_is_silent() {
    let root = synthetic::scratch("refused");
    synthetic::recorded(&root);
    let good = loaded::pack_from(root.clone(), synthetic::RECORDED).unwrap();
    let refused = |bytes: &[u8]| Source::open(bytes).err().expect("accepted a bad file");
    assert_eq!(refused(b"not a zip"), "This is not a NOTE instrument file.");
    refused(&good[..good.len() / 2]);
    let mut damaged = good.clone();
    damaged[good.len() / 2] ^= 0x40;
    refused(&damaged);
    let mut huge = vec![0; loaded::MAX_FILE_BYTES as usize + 1];
    huge[..2].copy_from_slice(b"PK");
    assert!(refused(&huge).contains("too large"));
    std::fs::remove_dir_all(root).unwrap();

    let mut p = Player::new(RATE).unwrap();
    p.select(LOADED);
    p.event(0x90, 60, 100);
    p.controls([0.; CONTROL_NAMES.len()]);
    assert!(phrase(&mut p).iter().all(|s| *s == [0.; 2]));
    p.select(catalog::STUDIO);
    assert!(phrase(&mut p).iter().any(|s| *s != [0.; 2]));
}

#[test]
fn a_loaded_instrument_of_every_family_falls_silent_and_frees_its_voices() {
    let root = synthetic::scratch("families");
    synthetic::recorded(&root);
    let mut ids = vec![synthetic::RECORDED];
    for (id, definition) in synthetic::families() {
        synthetic::copy_of(&root, id, definition);
        ids.push(id);
    }
    let mut seen = Vec::new();
    for id in ids {
        let source = Source::open(&loaded::pack_from(root.clone(), id).expect(id))
            .unwrap_or_else(|e| panic!("{id}: {e}"));
        seen.push(source.compiled.family());
        let mut p = Player::build(RATE, Some(&source)).expect(id);
        p.select(LOADED);
        let (mut l, mut r) = ([0.; 480], [0.; 480]);
        let mut peak = 0.0_f32;
        // A chord under the pedal, then everything let go.
        p.event(0xb0, 64, 127);
        for key in [36, 38, 60] {
            p.event(0x90, key, 100);
        }
        for _ in 0..100 {
            p.render(&mut l, &mut r);
            peak = l.iter().fold(peak, |m, x| m.max(x.abs()));
        }
        assert!(peak > 0.001, "{id} is silent while played: {peak}");
        let voices: Vec<_> = p.keys.iter().flatten().map(|k| k.id).collect();
        for key in [36, 38, 60] {
            p.event(0x80, key, 0);
        }
        p.event(0xb0, 64, 0);
        for _ in 0..4000 {
            p.render(&mut l, &mut r);
            if p.keys.iter().all(Option::is_none) {
                break;
            }
        }
        assert!(p.keys.iter().all(Option::is_none), "{id} keeps a voice");
        for voice in voices {
            assert!(
                p.engine.state(voice).is_none_or(|s| s.ended),
                "{id} left a voice sounding"
            );
        }
        // The rooms die away while the plug-in is still rendering them.
        for _ in 0..800 {
            p.render(&mut l, &mut r);
        }
        assert!(p.remaining > 0);
        let tail = l.iter().chain(&r).fold(0.0_f32, |m, x| m.max(x.abs()));
        assert!(tail < 0.0001, "{id} still sounds: {tail}");
    }
    for family in [
        Family::Modal,
        Family::Sampled,
        Family::Tonewheel,
        Family::Tine,
        Family::Strings,
        Family::Resonator,
        Family::Percussion,
    ] {
        assert!(seen.contains(&family), "{family:?} is not covered");
    }
    std::fs::remove_dir_all(root).unwrap();
}
