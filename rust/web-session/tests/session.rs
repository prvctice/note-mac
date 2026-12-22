//! One web session (the browser build's engine): the stock instruments
//! compile, install and bind inside one instance and play through the
//! desktop renderer; scripted renders are deterministic.
use note_web_session::{prepare, run_script, Event, WebSession as SuiteEngine, BLOCK, SUITE};

fn phrase(rate: u32) -> Vec<Event> {
    let notes = [
        (48.0, 0.7, 0.0, 0.9),
        (55.0, 0.55, 0.0, 0.9),
        (64.0, 0.6, 0.05, 0.8),
        (72.0, 0.9, 0.5, 0.4),
        (38.0, 0.8, 0.6, 0.3),
        (42.0, 0.5, 0.75, 0.2),
    ];
    let frame = |s: f64| (s * f64::from(rate)).round() as u64;
    let mut events = Vec::new();
    for (note, (key, velocity, start, duration)) in notes.into_iter().enumerate() {
        events.push(Event::On {
            at: frame(start),
            note,
            key,
            velocity,
        });
        events.push(Event::Off {
            at: frame(start + duration),
            note,
        });
    }
    events
}

#[test]
fn every_stock_instrument_binds_on_its_own_bus() {
    let mut engine = SuiteEngine::new(48000, 0, 1).unwrap();
    assert_eq!(engine.install_suite().unwrap(), SUITE.len());
    engine.ready_drum_pads().unwrap();
    for _ in 0..4 {
        assert_eq!(engine.step(BLOCK), 0);
    }
    let mut buses: Vec<usize> = (0..engine.instruments())
        .map(|i| {
            engine
                .bound(i)
                .unwrap_or_else(|_| panic!("{:?} did not bind", engine.instrument_id(i)))
        })
        .collect();
    buses.sort_unstable();
    buses.dedup();
    assert_eq!(buses.len(), SUITE.len());
    assert_eq!(engine.drum_kit_failure(), None);
    assert_eq!(engine.drum_kit(), Some("note-kit-basement"));
}

#[test]
fn every_stock_instrument_sounds_and_renders_the_same_twice() {
    for instrument in 0..SUITE.len() {
        let a = run_script(48000, 7, instrument, &phrase(48000), 48000, BLOCK).unwrap();
        let peak = a.iter().fold(0f32, |m, v| m.max(v.abs()));
        assert!(peak > 1e-3, "instrument {instrument} is silent");
        assert!(a.iter().all(|v| v.is_finite()));
        let b = run_script(48000, 7, instrument, &phrase(48000), 48000, BLOCK).unwrap();
        assert!(a == b, "instrument {instrument} is not deterministic");
    }
}

#[test]
fn the_pedal_holds_a_released_note_until_it_lifts() {
    let rate = 48000;
    let on = |at| Event::On {
        at,
        note: 0,
        key: 60.0,
        velocity: 0.7,
    };
    let dry = vec![on(0), Event::Off { at: 4800, note: 0 }];
    let mut held = dry.clone();
    held.push(Event::Pedal { at: 0, down: true });
    held.push(Event::Pedal {
        at: 72000,
        down: false,
    });
    let energy = |x: &[f32], from: usize, to: usize| -> f64 {
        x[from * 2..to * 2]
            .iter()
            .map(|v| f64::from(*v).powi(2))
            .sum()
    };
    // The Electric piano: a voice that ends once released.
    let electric = suite_index("note-electric-piano");
    let a = run_script(rate, 3, electric, &dry, 96000, BLOCK).unwrap();
    let b = run_script(rate, 3, electric, &held, 96000, BLOCK).unwrap();
    // 1.0–1.4 s: long after the dry note's release, still under the pedal.
    let (from, to) = (48000, 67200);
    assert!(
        energy(&b, from, to) > 100.0 * energy(&a, from, to).max(1e-12),
        "the pedal did not hold the note"
    );
}

#[test]
fn a_note_needs_a_bound_instrument() {
    let mut engine = SuiteEngine::new(48000, 0, 1).unwrap();
    assert!(engine.note_on(0, 60.0, 0.5, 0).is_err());
    engine.install_suite().unwrap();
    assert!(
        engine.note_on(0, 60.0, 0.5, 0).is_err(),
        "not bound before a pull"
    );
    let mut engine = SuiteEngine::new(48000, 0, 1).unwrap();
    let origin = prepare(&mut engine, 2).unwrap();
    assert!(engine.note_on(0, 60.0, 0.5, origin).is_ok());
    assert!(engine.note_on(9, 60.0, 0.5, origin).is_err());
}

/// The phrase with the player's hands on the pad and knobs (and, with
/// `square`, the Sound square), as `tests/dsp/suite-engine.js`'s
/// `movedScript` plays it.
fn moved(rate: u32, square: bool) -> Vec<Event> {
    let frame = |s: f64| (s * f64::from(rate)).round() as u64;
    let mut events = phrase(rate);
    for (at, control, value) in [
        (0.02, 0, 0.2),
        (0.1, 1, 0.85),
        (0.2, 0, 0.7),
        (0.3, 2, 0.9),
        (0.45, 3, 0.15),
        (0.55, 4, 1.0),
        (0.7, 2, 0.3),
        (0.8, 1, 0.4),
        (0.9, 3, 0.6),
        (1.0, 4, 0.25),
        (1.1, 0, 0.5),
    ] {
        events.push(Event::Control {
            at: frame(at),
            control,
            value,
        });
    }
    if square {
        for (at, x, y) in [
            (0.05, 0.3, 0.6),
            (0.25, 0.8, 0.2),
            (0.6, 0.55, 0.9),
            (0.95, 0.1, 0.35),
        ] {
            events.push(Event::Square {
                at: frame(at),
                x,
                y,
            });
        }
    }
    events.push(Event::Volume {
        at: frame(1.2),
        value: 0.6,
    });
    events
}

#[test]
fn the_pad_knobs_and_square_change_every_stock_instrument_deterministically() {
    let rate = 48000;
    for instrument in 0..SUITE.len() {
        // Place an already-up pedal at the first move in the reference.
        // The scheduler stops note-on lookahead at each control. Without
        // a matching event it queues the next strike before the pad moves.
        let mut still_events = phrase(rate);
        still_events.push(Event::Pedal {
            at: (0.02 * f64::from(rate)) as u64,
            down: false,
        });
        let still = run_script(rate, 7, instrument, &still_events, 76800, BLOCK).unwrap();
        let mut engine = SuiteEngine::new(rate, 0, 7).unwrap();
        engine.install_suite().unwrap();
        let declared = engine.declared_mask(instrument);
        let script = |square| -> Vec<Event> {
            moved(rate, square)
                .into_iter()
                .filter(|e| !matches!(e, Event::Control { control, .. } if declared & 1 << control == 0))
                .collect()
        };
        for square in [false, true] {
            let a = run_script(rate, 7, instrument, &script(square), 76800, BLOCK)
                .unwrap_or_else(|e| panic!("instrument {instrument} (square {square}): {e}"));
            assert!(a.iter().all(|v| v.is_finite()));
            let peak = a.iter().fold(0f32, |m, v| m.max(v.abs()));
            assert!(peak > 1e-3, "instrument {instrument} is silent");
            let b = run_script(rate, 7, instrument, &script(square), 76800, BLOCK).unwrap();
            assert!(a == b, "instrument {instrument} is not deterministic");
            // Script::apply sends controls at the start of their containing
            // block. All stereo samples before the 20 ms move's block must agree.
            let first = (0.02 * f64::from(rate)) as usize / BLOCK * BLOCK * 2;
            assert!(a[..first] == still[..first], "instrument {instrument}");
            assert!(
                a != still,
                "instrument {instrument}: the moves change nothing"
            );
        }
    }
}

#[test]
fn a_control_the_instrument_does_not_declare_is_refused_and_changes_nothing() {
    let mut engine = SuiteEngine::new(48000, 0, 1).unwrap();
    prepare(&mut engine, 0).unwrap();
    assert!(engine.set_control(0, 5, 0.5).is_err());
    assert!(engine.set_controls(0, &[("nothing".into(), 0.5)]).is_err());
    assert!(engine.set_control(0, 0, f64::NAN).is_err());
    assert!(engine.square(0, f64::NAN, 0.5).is_err());
    assert!(engine.set_control(0, 0, 2.0).is_ok(), "clamped to 0..1");
    assert!(engine.square(0, 0.5, 0.5).is_ok());
    assert!(engine.square_reset(0).is_ok());
}

fn suite_index(id: &str) -> usize {
    SUITE.iter().position(|(s, _)| *s == id).unwrap()
}

/// A session with the suite bound and `id` on track 0, after `prepare`.
fn ready(id: &str) -> SuiteEngine {
    let mut engine = SuiteEngine::new(48000, 0, 5).unwrap();
    prepare(&mut engine, suite_index(id)).unwrap();
    engine
}
fn blocks(engine: &mut SuiteEngine, n: usize) -> Vec<f32> {
    let mut out = Vec::new();
    for _ in 0..n {
        assert_eq!(engine.step(BLOCK), 0);
        out.extend_from_slice(&engine.output[..BLOCK * 2]);
    }
    out
}

#[test]
fn mute_gates_retry_the_latest_mix_and_preserve_held_keys() {
    let mut s = ready("note-organ");
    s.play(0, 60.0, 0.8).unwrap();
    blocks(&mut s, 50);
    assert!(s.meter_frame().unwrap().strips[0].peak.is_finite());

    // A burst on an unrelated strip fills the bounded command queue.
    assert!((0..65_536).any(|_| s.set_strip(1, 0, -1.0).is_err()));
    s.set_mute_gates(2, false).unwrap();
    s.set_mute_gates(1, false).unwrap();
    assert!(s.set_mute_gates(1 << (note_web_session::TRACKS + 1), false).is_err());
    blocks(&mut s, 50);
    assert_eq!(s.meter_frame().unwrap().strips[0].peak, f64::NEG_INFINITY);
    s.set_mute_gates(0, false).unwrap();
    blocks(&mut s, 50);
    assert!(s.meter_frame().unwrap().strips[0].peak.is_finite());
    s.refresh_state();
    assert_eq!(s.state[4], 1.0, "the held voice survived the mute");
}

#[test]
fn muted_parts_leave_a_quarter_of_the_voices_for_audible_parts() {
    let mut s = ready("note-electric-piano");
    s.select(1, suite_index("note-organ")).unwrap();
    blocks(&mut s, 4);
    s.set_mute_gates(1, false).unwrap();
    let at = Some(s.now() + 0.1);
    let limit = note_audio_render::VOICES * 3 / 4;
    for i in 0..=limit {
        s.song_on(0, 24.0 + i as f64, 0.7, at).unwrap();
    }
    assert_eq!(s.song_pending(), limit);
    s.song_on(1, 60.0, 0.7, at).unwrap();
    assert_eq!(s.song_pending(), limit + 1, "the audible attack was admitted");
}

#[test]
fn a_mono_instrument_takes_its_held_voice_over_and_slides_back() {
    // The stock synths, when their Glide knob is up
    // (`"mono": "clamp(glide * 1000, 0, 1)"`; the Analog synth's is k2).
    for (id, knob) in [
        ("note-synth", "k2"),
        ("note-star-saw", "glide"),
        ("note-parlor-poly", "glide"),
        ("note-waves", "glide"),
    ] {
        let mut s = ready(id);
        s.set_controls(0, &[(knob.to_owned(), 0.5)]).unwrap();
        let first = s.play(0, 36.0, 0.8).unwrap();
        blocks(&mut s, 8);
        // A second key while the first is down: the same voice, legato.
        assert_eq!(s.play(0, 40.0, 0.8).unwrap(), first, "{id}: legato");
        blocks(&mut s, 8);
        s.refresh_state();
        assert_eq!(s.state[4], 1.0, "{id}: one voice sounds");
        // The sounding key comes up with the first still down: the voice
        // plays on (sliding back to 36), not released.
        s.release(0, 40.0).unwrap();
        let on = blocks(&mut s, 40);
        let tail = &on[on.len() - 2 * BLOCK..];
        assert!(tail.iter().any(|v| v.abs() > 1e-4), "{id}: plays on");
        s.refresh_state();
        assert_eq!(s.state[4], 1.0, "{id}: still the one voice");
        // The last key releases the voice; a new key then starts a new one.
        s.release(0, 36.0).unwrap();
        blocks(&mut s, 4);
        let next = s.play(0, 38.0, 0.8).unwrap();
        assert_ne!(next, first, "{id}: a new voice after the release");
        // Restruck while it sounds (under the pedal): the earlier voice
        // goes and a new one starts, as the desktop's note bus retriggers.
        s.pedal(0, true).unwrap();
        s.release(0, 38.0).unwrap();
        let again = s.play(0, 38.0, 0.8).unwrap();
        assert_ne!(again, next, "{id}: retriggered");
    }
    // A polyphonic instrument: every key its own voice.
    let mut s = ready("note-electric-piano");
    let a = s.play(0, 50.0, 0.8).unwrap();
    let b = s.play(0, 53.0, 0.8).unwrap();
    assert_ne!(a, b);
}

#[test]
fn a_scheduled_key_up_lands_where_a_live_one_does() {
    // The mono slide back is sent when the key comes up (the first block at
    // or after its frame, as a live key-up reaches the desktop host), not
    // ahead of it: the script and the live calls render the same bits.
    for (id, glide) in [("note-synth", true), ("note-electric-piano", false)] {
        let mut live = ready(id);
        let mut scripted = ready(id);
        if glide {
            for s in [&mut live, &mut scripted] {
                s.set_controls(0, &[("k2".to_owned(), 0.5)]).unwrap();
            }
        }
        let origin = live.frame();
        assert_eq!(origin, scripted.frame());
        let at = |block: u64| origin + block * BLOCK as u64;
        // Notes scheduled to sound where a live press made at a block
        // boundary sounds; key-ups 1 frame after a boundary (delivered at
        // the next one, as live).
        let ons = [(0u64, 50.0), (10, 53.0)];
        let offs = [(30u64, 53.0), (60, 50.0)];
        let mut events = Vec::new();
        for (n, (b, key)) in ons.iter().enumerate() {
            events.push(note_web_session::Event::On {
                at: at(*b),
                note: n,
                key: *key,
                velocity: 0.8,
            });
        }
        for (b, key) in offs {
            let note = ons.iter().position(|(_, k)| *k == key).unwrap();
            events.push(note_web_session::Event::Off {
                at: at(b) - (BLOCK as u64 - 1),
                note,
            });
        }
        scripted.set_script(0, events);
        let mut a = Vec::new();
        let mut b = Vec::new();
        let mut ids = Vec::new();
        for block in 0..120u64 {
            // Live: each note sent ahead to sound at the script's frame (as
            // the script sends it); each key-up as it happens, at the block.
            // (a legato takeover at its block, as it slides at once).
            for (b, key) in ons {
                if ids.iter().any(|(k, _)| *k == key) || block > b {
                    continue;
                }
                if block == b || !live.takes_over(0, key, 0.8) {
                    ids.push((key, live.note_on(0, key, 0.8, at(b)).unwrap()));
                }
            }
            for (_, key) in offs.iter().filter(|(b, _)| *b == block) {
                let id = ids.iter().find(|(k, _)| k == key).unwrap().1;
                let now = live.frame();
                live.key_up(id, *key, now).unwrap();
            }
            a.extend(blocks(&mut live, 1));
            b.extend(blocks(&mut scripted, 1));
        }
        assert!(a.iter().any(|v| v.abs() > 1e-3), "{id} sounds");
        assert!(a == b, "{id}: the scripted key-ups differ from live ones");
    }
}

/// A live phrase with the Sound square: its first move, moves, a reset, a
/// first move again, an instrument change with the fields kept and moved
/// there, and back. `ahead`: fields compiled and prepared ahead (the
/// session's way), else built when chosen.
fn square_phrase(id: &str, other: usize, ahead: bool) -> Vec<f32> {
    let mut s = SuiteEngine::new(48000, 0, 5).unwrap();
    if !ahead {
        s.build_fields_when_chosen();
    }
    let index = SUITE.iter().position(|(x, _)| *x == id).unwrap();
    prepare(&mut s, index).unwrap();
    let mut out = blocks(&mut s, 8);
    s.play(0, 52.0, 0.8).unwrap();
    s.play(0, 59.0, 0.6).unwrap();
    out.extend(blocks(&mut s, 20));
    s.square(0, 0.8, 0.7).unwrap();
    out.extend(blocks(&mut s, 30));
    s.square(0, 0.2, 0.9).unwrap();
    out.extend(blocks(&mut s, 30));
    s.square_reset(0).unwrap();
    s.release(0, 52.0).unwrap();
    out.extend(blocks(&mut s, 30));
    s.release(0, 59.0).unwrap();
    // Long enough for the tails to end (the first move is prepared again).
    out.extend(blocks(&mut s, 500));
    s.play(0, 55.0, 0.7).unwrap();
    s.square(0, 0.6, 0.3).unwrap();
    out.extend(blocks(&mut s, 30));
    // Another instrument: the fields stay, rebuilt for it.
    s.release_all(0).unwrap();
    s.select(0, other).unwrap();
    s.play(0, 57.0, 0.7).unwrap();
    out.extend(blocks(&mut s, 30));
    s.square(0, 0.9, 0.1).unwrap();
    out.extend(blocks(&mut s, 30));
    s.release_all(0).unwrap();
    s.select(0, index).unwrap();
    s.play(0, 60.0, 0.7).unwrap();
    out.extend(blocks(&mut s, 30));
    s.release_all(0).unwrap();
    out.extend(blocks(&mut s, 20));
    out
}

#[test]
fn fields_made_ahead_sound_as_fields_built_when_chosen() {
    for (n, (id, _)) in SUITE.iter().enumerate() {
        let other = (n + 3) % SUITE.len();
        let a = square_phrase(id, other, true);
        let b = square_phrase(id, other, false);
        assert!(a.iter().any(|v| v.abs() > 1e-3), "{id} sounds");
        let same = a.iter().zip(&b).all(|(x, y)| x.to_bits() == y.to_bits());
        assert!(same, "{id}: fields made ahead sound different");
    }
}

#[test]
fn a_track_keeps_its_fields_when_its_instrument_changes() {
    // The Phase 77 (the square's instrument: no pad) moved, then the Bells
    // and back: the fields stay chosen, and the Phase 77 plays through them
    // again (not as it was made).
    let p77 = SUITE
        .iter()
        .position(|(x, _)| *x == "note-phase-77")
        .unwrap();
    let bells = SUITE.iter().position(|(x, _)| *x == "note-bells").unwrap();
    let render = |square: bool, away: bool| {
        let mut s = SuiteEngine::new(48000, 0, 5).unwrap();
        prepare(&mut s, p77).unwrap();
        blocks(&mut s, 8);
        if square {
            s.square(0, 1.0, 1.0).unwrap();
        }
        if away {
            s.select(0, bells).unwrap();
            blocks(&mut s, 4);
            s.select(0, p77).unwrap();
        }
        blocks(&mut s, 4);
        s.play(0, 57.0, 0.8).unwrap();
        blocks(&mut s, 60)
    };
    let made = render(false, false);
    let moved = render(true, false);
    let back = render(true, true);
    let differs = |a: &[f32], b: &[f32]| a.iter().zip(b).any(|(x, y)| x.to_bits() != y.to_bits());
    assert!(differs(&made, &moved), "the square changes the Phase 77");
    assert!(
        differs(&made, &back),
        "back on the Phase 77 its fields still play"
    );
}

#[test]
fn the_sound_panels_release_and_tone_change_the_instrument_playing_only() {
    let p77 = SUITE
        .iter()
        .position(|(x, _)| *x == "note-phase-77")
        .unwrap();
    let piano = SUITE.iter().position(|(x, _)| *x == "note-piano").unwrap();
    let render = |sound: Option<(f64, f64, f64)>, then: usize| {
        let mut s = SuiteEngine::new(48000, 0, 5).unwrap();
        prepare(&mut s, p77).unwrap();
        if let Some((a, r, b)) = sound {
            s.set_sound(0, a, r, b).unwrap();
        }
        s.select(0, then).unwrap();
        blocks(&mut s, 4);
        s.play(0, 57.0, 0.8).unwrap();
        blocks(&mut s, 20);
        s.release(0, 57.0).unwrap();
        blocks(&mut s, 60)
    };
    let differs = |a: &[f32], b: &[f32]| a.iter().zip(b).any(|(x, y)| x.to_bits() != y.to_bits());
    let moved = Some((0.004, 1.6, 0.3));
    assert!(
        differs(&render(None, p77), &render(moved, p77)),
        "the Phase 77 plays with the panel's release and Tone"
    );
    assert!(
        !differs(&render(None, piano), &render(moved, piano)),
        "another instrument keeps its own sound"
    );
    let mut s = SuiteEngine::new(48000, 0, 5).unwrap();
    prepare(&mut s, p77).unwrap();
    assert!(
        s.set_sound(0, 0.004, f64::NAN, 0.5).is_err(),
        "not a number: refused"
    );
}

#[test]
fn overload_relief_stops_the_oldest_tails_and_never_a_held_key() {
    let mut s = ready("note-electric-piano");
    // Three keys let go (three tails), two held.
    for key in [48.0, 52.0, 55.0, 60.0, 64.0] {
        s.play(0, key, 0.8).unwrap();
    }
    blocks(&mut s, 4);
    for key in [48.0, 52.0, 55.0] {
        s.release(0, key).unwrap();
    }
    blocks(&mut s, 1);
    assert_eq!(s.tails(), 3);
    assert_eq!(s.shed_tails(2).unwrap(), 2, "the two oldest tails");
    assert_eq!(s.tails(), 1);
    assert_eq!(
        s.shed_tails(5).unwrap(),
        1,
        "only tails, never the held keys"
    );
    assert_eq!(s.tails(), 0);
    blocks(&mut s, 40);
    s.refresh_state();
    assert_eq!(s.state[4], 2.0, "the two held keys still sound");
    assert_eq!(s.relief_shed(), (3, 4), "three of the player's tails");
}

/// With a song playing, relief takes this order: the song's tails on
/// the tracks the player is not playing, then the song's tails on the
/// armed track, then the song's notes still held on the other tracks, then
/// the player's own tails; never a key the player holds (nor one the pedal
/// holds) or a song note held on the armed track.
#[test]
fn overload_relief_shortens_the_songs_tails_first_and_never_the_players_keys() {
    let mut s = ready("note-electric-piano");
    let electric = suite_index("note-electric-piano");
    s.select(1, electric).unwrap();
    s.select(2, electric).unwrap();
    blocks(&mut s, 4);
    // The player (track 0, armed): a key held, a key under the pedal, a tail.
    s.play(0, 60.0, 0.8).unwrap();
    s.play(0, 62.0, 0.8).unwrap();
    s.play(0, 64.0, 0.8).unwrap();
    s.release(0, 64.0).unwrap();
    s.pedal(0, true).unwrap();
    s.release(0, 62.0).unwrap();
    // The song: on track 1 a tail and a held note; on the armed track a
    // tail and a held note; on track 2 an older held note.
    s.song_on(2, 40.0, 0.7, None).unwrap();
    blocks(&mut s, 2);
    for (track, midi) in [(1, 50.0), (1, 52.0), (0, 55.0), (0, 57.0)] {
        s.song_on(track, midi, 0.7, None).unwrap();
    }
    blocks(&mut s, 4);
    s.song_off(1, 50.0, None).unwrap();
    s.song_off(0, 55.0, None).unwrap();
    blocks(&mut s, 2);
    s.refresh_state();
    assert_eq!(s.state[4], 8.0, "eight voices sound");
    let mut order = Vec::new();
    while s.shed_tails(1).unwrap() == 1 {
        order.push(s.relief_shed().1);
        blocks(&mut s, 1);
    }
    // 1 the song's tail on track 1; 2 on the armed track; 3 the held song
    // notes on tracks 2 and 1 (the older first); 4 the player's tail.
    assert_eq!(order, [1, 2, 3, 3, 4]);
    blocks(&mut s, 40);
    s.refresh_state();
    assert_eq!(
        s.state[4], 3.0,
        "the player's held key, the pedal's key and the armed track's held song note sound on"
    );
    assert_eq!(s.relief_shed(), (5, 4));
}

#[test]
fn the_panels_sound_set_on_a_first_visit_is_kept_when_another_is_chosen_and_back() {
    // A first visit: the suite's first instrument plays as a placeholder
    // (the page never chose it, its saved choice being the same). The
    // panel's attack, release and Tone are the instrument's from then on,
    // as the desktop host's stash keeps the selection's sound.
    let mut s = SuiteEngine::new(48000, 0, 3).unwrap();
    s.install_suite().unwrap();
    let set = [0.004, 1.6, 0.35];
    s.set_sound(0, set[0], set[1], set[2]).unwrap();
    assert_eq!(s.instrument_sound(0), Some(set));
    s.select(0, suite_index("note-electric-piano")).unwrap();
    s.select(0, 0).unwrap();
    assert_eq!(s.instrument_sound(0), Some(set), "the panel's sound was lost");
    // An instrument only routed to another track is not the player's
    // choice: it plays at its starting sound from the player's now.
    let phase = suite_index("note-phase-77");
    s.select(2, phase).unwrap();
    s.select(0, phase).unwrap();
    let chosen = s.instrument_sound(phase).unwrap();
    assert_eq!([chosen[0], chosen[1]], [set[0], set[1]], "the Phase 77 starts from the sound playing");
}

#[test]
fn overload_relief_never_cuts_the_drums() {
    // Ringing drum hits (a crash, an open hat, a ride: long tails) and the
    // song's tails beside them: relief stops the song's tails and leaves
    // every drum hit to ring out (docs/web/WEB-DRUMS.md).
    let mut s = ready("note-electric-piano");
    s.select(1, suite_index("note-electric-piano")).unwrap();
    s.ready_drum_pads().unwrap();
    blocks(&mut s, 30);
    assert_eq!(s.drum_kit(), Some("note-kit-basement"));
    let sound = |choke: u8| note_web_session::HitSound {
        level: 0.8,
        pan: 0.0,
        tune: 0.0,
        decay: 1.0,
        tone: 0.5,
        drive: 0.0,
        choke,
        sample: None,
    };
    for (n, (voice, pad)) in [(9usize, 49u8), (5, 46), (10, 51)].into_iter().enumerate() {
        let when = s.now() + 0.05 + n as f64 * 0.01;
        s.hit(voice, pad, 0.9, when, n as u8, &sound(u8::from(voice == 5))).unwrap();
    }
    for midi in [50.0, 53.0] {
        s.song_on(1, midi, 0.7, None).unwrap();
    }
    blocks(&mut s, 30);
    for midi in [50.0, 53.0] {
        s.song_off(1, midi, None).unwrap();
    }
    blocks(&mut s, 2);
    assert_eq!(s.drum_voices().1, 3, "three drum hits ring");
    let mut shed = 0;
    while s.shed_tails(1).unwrap() == 1 {
        shed += 1;
    }
    assert_eq!(shed, 2, "the song's two tails, nothing else");
    assert_eq!(s.drum_voices().1, 3, "the drums ring on");
    assert!(s.hits_seen() >= 3, "the hits were seen");
}

/// The Sound square's first move is made ready ahead (on the audio thread,
/// between quanta) only for an instrument whose square the page shows: one
/// that declares no player controls (the Phase 77). For the others it was
/// work nobody sees (docs/web/WEB-SPEED.md, "Square preparation").
#[test]
fn the_square_is_prepared_ahead_only_where_the_page_shows_it() {
    let mut engine = SuiteEngine::new(48000, 0, 1).unwrap();
    engine.install_suite().unwrap();
    let shown: Vec<usize> = (0..engine.instruments())
        .filter(|&i| engine.declared_mask(i) == 0)
        .collect();
    assert_eq!(
        shown.iter().map(|&i| engine.instrument_id(i).unwrap()).collect::<Vec<_>>(),
        ["note-phase-77"]
    );
    let pad = (0..engine.instruments()).find(|i| !shown.contains(i)).unwrap();
    assert_eq!(engine.prepared_tracks(), 0, "track 0 plays a pad instrument after install: nothing prepared");
    engine.select(1, shown[0]).unwrap();
    engine.select(2, pad).unwrap();
    engine.set_control(2, 2, 0.8).unwrap();
    while engine.prepare_step().unwrap() {}
    assert_eq!(engine.prepared_tracks(), 0b10, "only the Phase 77's track");
}
