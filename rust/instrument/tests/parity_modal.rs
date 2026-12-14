//! The modal family (Glass, Waves, Wurlitzer, Vibraphone): hand-written
//! construction versus compiled definitions.
//!
//! Two levels of evidence: every profile field is bit-identical over a dense
//! input grid, and a fixed phrase set renders through `ModalVoice` on both
//! paths at 48 kHz and nulls (worst case reported; threshold -90 dB). The
//! struck pair also delivers its 9 s source end at the same frame.
mod common;
use common::{definition, null_db, Note, RATE, THRESHOLD_DB};
use note_dsp::instrument::{Instrument, InstrumentProfile, ModeSpec, ProfileParts};
use note_dsp::{Command, Error, InstrumentEngine, VoiceId, VoiceParams};
use note_instrument::{bundled, CompiledInstrument};

const INSTRUMENTS: [(&str, Instrument); 4] = [
    ("glass", Instrument::Glass),
    ("waves", Instrument::Waves),
    ("wurlitzer", Instrument::Wurlitzer),
    ("vibraphone", Instrument::Vibraphone),
];
fn struck(kind: Instrument) -> bool {
    matches!(kind, Instrument::Wurlitzer | Instrument::Vibraphone)
}
/// A slot the hand-written code fills but never enables. Vibraphone has three
/// modes and writes a fourth, silent placeholder (ratio 0, level 0, attack
/// 3 ms, decay 0) whose mask bit is always clear. `ModalVoice` and
/// `start_profile` read only enabled slots, so the definition has three modes
/// and its compiled slot 3 is empty. This is the only field not compared bit
/// for bit, and the check below pins both sides exactly.
fn placeholder(kind: Instrument) -> Option<usize> {
    (kind == Instrument::Vibraphone).then_some(3)
}

fn mode_bits(m: &ModeSpec) -> [u64; 5] {
    [m.ratio, m.level, m.attack, m.decay, m.detune].map(f64::to_bits)
}

fn same(kind: Instrument, a: &ProfileParts, b: &ProfileParts) -> Result<(), String> {
    let f = |name: &str, x: f64, y: f64| {
        if x.to_bits() == y.to_bits() {
            Ok(())
        } else {
            Err(format!("{name}: {x:?} != {y:?}"))
        }
    };
    f("attack", a.attack, b.attack)?;
    f("level", a.level, b.level)?;
    f("release", a.release, b.release)?;
    if a.mode_mask != b.mode_mask {
        return Err(format!("mode_mask {} != {}", a.mode_mask, b.mode_mask));
    }
    for (i, (x, y)) in a.modes.iter().zip(&b.modes).enumerate() {
        if placeholder(kind) == Some(i) {
            let hand = ModeSpec {
                attack: 0.003,
                ..ModeSpec::default()
            };
            if a.mode_mask & (1 << i) != 0
                || mode_bits(x) != mode_bits(&hand)
                || x.waveform.is_some()
                || mode_bits(y) != mode_bits(&ModeSpec::default())
                || y.waveform.is_some()
            {
                return Err(format!("placeholder modes[{i}]: {x:?} vs {y:?}"));
            }
            continue;
        }
        f(&format!("modes[{i}].ratio"), x.ratio, y.ratio)?;
        f(&format!("modes[{i}].level"), x.level, y.level)?;
        f(&format!("modes[{i}].attack"), x.attack, y.attack)?;
        f(&format!("modes[{i}].decay"), x.decay, y.decay)?;
        f(&format!("modes[{i}].detune"), x.detune, y.detune)?;
        if x.waveform != y.waveform {
            return Err(format!("modes[{i}].waveform"));
        }
    }
    f("cutoff", a.cutoff, b.cutoff)?;
    f("q", a.q, b.q)?;
    match (a.pan, b.pan) {
        (Some(x), Some(y)) => f("pan", x, y)?,
        (None, None) => {}
        _ => return Err("pan presence".into()),
    }
    if a.tremolo
        .map(|t| [t.0.to_bits(), t.1.to_bits(), t.2.to_bits()])
        != b.tremolo
            .map(|t| [t.0.to_bits(), t.1.to_bits(), t.2.to_bits()])
    {
        return Err("tremolo".into());
    }
    if a.notify_source_end != b.notify_source_end {
        return Err("notify_source_end".into());
    }
    if a.initialize_at_admission != b.initialize_at_admission {
        return Err("initialize_at_admission".into());
    }
    let sweep = |s: Option<note_dsp::instrument::Sweep>| {
        s.map(|s| {
            (
                s.from.to_bits(),
                s.to.to_bits(),
                s.seconds.to_bits(),
                s.q.to_bits(),
            )
        })
    };
    if sweep(a.filter_sweep) != sweep(b.filter_sweep) {
        return Err(format!(
            "filter_sweep {:?} != {:?}",
            a.filter_sweep, b.filter_sweep
        ));
    }
    Ok(())
}

fn compare_profile(kind: Instrument, def: &CompiledInstrument, rate: f64, p: VoiceParams) {
    let hand = InstrumentProfile::new(kind, rate, p);
    let compiled = def.profile(rate, &p, &def.default_controls());
    match (hand, compiled) {
        (Ok(a), Ok(b)) => {
            if let Err(e) = same(kind, &a.parts(), &b.parts()) {
                panic!("{kind:?} at rate {rate}, {p:?}: {e}");
            }
        }
        (Err(a), Err(b)) => assert_eq!(a, b, "{kind:?} {p:?}"),
        (a, b) => panic!(
            "{kind:?} {p:?}: hand {:?} vs compiled {:?}",
            a.err(),
            b.err()
        ),
    }
}

#[test]
fn profiles_are_bit_identical_over_a_dense_grid() {
    let mut cases = 0u64;
    for (id, kind) in INSTRUMENTS {
        let def = definition(id);
        assert_eq!(def.id(), kind.id());
        for rate in [32000.0, 44100.0, 48000.0, 88200.0, 96000.0, 192000.0] {
            for half_key in 0..=254 {
                for velocity in [0.0, 0.005, 0.05, 0.4, 0.7, 0.8, 1.0, 1.2] {
                    for brightness in [0.05, 0.4, 1.0, 1.6, 3.0] {
                        compare_profile(
                            kind,
                            &def,
                            rate,
                            VoiceParams {
                                midi: half_key as f64 * 0.5,
                                velocity,
                                brightness,
                                ..VoiceParams::default()
                            },
                        );
                        cases += 1;
                    }
                }
            }
            for midi in [21.0, 60.0, 108.0] {
                for release in [0.0, 0.05, 0.3, 0.615, 0.7, 2.0, 10.0] {
                    for attack in [0.0, 0.016, 0.12, 0.3, 1.0, 4.0] {
                        compare_profile(
                            kind,
                            &def,
                            rate,
                            VoiceParams {
                                midi,
                                release,
                                attack,
                                ..VoiceParams::default()
                            },
                        );
                        cases += 1;
                    }
                }
            }
        }
        // Invalid inputs fail the same way on both paths.
        for (rate, p) in [
            (0.0, VoiceParams::default()),
            (f64::NAN, VoiceParams::default()),
            (
                RATE,
                VoiceParams {
                    midi: f64::NAN,
                    ..Default::default()
                },
            ),
            (
                RATE,
                VoiceParams {
                    velocity: f64::INFINITY,
                    ..Default::default()
                },
            ),
            (
                RATE,
                VoiceParams {
                    brightness: f64::NAN,
                    ..Default::default()
                },
            ),
            (
                RATE,
                VoiceParams {
                    volume: 1e300,
                    ..Default::default()
                },
            ),
            (
                RATE,
                VoiceParams {
                    midi: 1e6,
                    ..Default::default()
                },
            ),
        ] {
            compare_profile(kind, &def, rate, p);
        }
        if struck(kind) {
            // Every mode dropped: both paths refuse the note.
            for (rate, midi) in [(8000.0, 108.0), (8000.0, 127.0), (16000.0, 127.0)] {
                let p = VoiceParams {
                    midi,
                    ..VoiceParams::default()
                };
                assert_eq!(
                    InstrumentProfile::new(kind, rate, p).err(),
                    Some(Error::InvalidParameter),
                    "{id} {rate} {midi}"
                );
                compare_profile(kind, &def, rate, p);
            }
        }
    }
    eprintln!("profile grid: {cases} cases bit-identical");
}

/// Render notes on one engine; `compiled` selects the definition path.
fn render(kind: Instrument, def: &CompiledInstrument, notes: &[Note], compiled: bool) -> Vec<f32> {
    render_events(kind, def, notes, compiled).0
}

/// As `render`, also acting as the host for source end: when a voice reports
/// `source_ended`, the host sends `Clean` (the struck family's 9 s rule).
/// Returns the samples and, per note, the frame at which it was cleaned.
fn render_events(
    kind: Instrument,
    def: &CompiledInstrument,
    notes: &[Note],
    compiled: bool,
) -> (Vec<f32>, Vec<Option<usize>>) {
    let mut engine = InstrumentEngine::<8>::new(RATE).unwrap();
    if def.needs_waveforms() || kind == Instrument::Waves {
        engine.prepare_waveforms().unwrap();
    }
    let controls = def.default_controls();
    for (i, note) in notes.iter().enumerate() {
        let id = VoiceId(i as u32 + 1);
        if compiled {
            def.start(&mut engine, id, note.params, &controls, common::on(def))
                .unwrap();
        } else {
            engine
                .command(Command::StartInstrument {
                    id,
                    instrument: kind,
                    params: note.params,
                })
                .unwrap();
        }
    }
    let end = notes
        .iter()
        .map(|n| n.release_at + def.heard_release(n.params.release).unwrap() + 0.05)
        .fold(0.0, f64::max);
    let frames = (end * RATE) as usize;
    let mut released = vec![false; notes.len()];
    let mut cleaned = vec![None; notes.len()];
    let mut out = Vec::with_capacity(frames * 2);
    let mut left = [0.0f32; 128];
    let mut right = [0.0f32; 128];
    let mut frame = 0usize;
    while frame < frames {
        let block_end = (frame + 128) as f64 / RATE;
        for (i, note) in notes.iter().enumerate() {
            if !released[i] && cleaned[i].is_none() && note.release_at < block_end {
                engine
                    .command(Command::Release {
                        id: VoiceId(i as u32 + 1),
                        at: Some(note.release_at.max(engine.current_time())),
                    })
                    .unwrap();
                released[i] = true;
            }
        }
        engine.process(&mut left, &mut right).unwrap();
        for (l, r) in left.iter().zip(&right) {
            out.push(*l);
            out.push(*r);
        }
        frame += 128;
        for (i, clean) in cleaned.iter_mut().enumerate() {
            let id = VoiceId(i as u32 + 1);
            if clean.is_none() && engine.state(id).is_some_and(|s| s.source_ended && !s.ended) {
                engine.command(Command::Clean { id }).unwrap();
                *clean = Some(frame);
            }
        }
    }
    (out, cleaned)
}

fn phrase_cases(kind: Instrument) -> Vec<(String, Vec<Note>)> {
    let start = 0.0103; // between samples
    let note = |midi: f64, velocity: f64, hold: f64| Note {
        params: VoiceParams {
            midi,
            velocity,
            start_time: start,
            ..VoiceParams::default()
        },
        release_at: start + hold,
    };
    let mut cases = Vec::new();
    let mut keys = vec![36.0, 48.0, 60.0, 72.0, 84.0, 96.0, 108.0];
    if struck(kind) {
        // The top of the register, where the struck modes drop at 48 kHz
        // (Vibraphone's 9.8 ratio from key 96 and 4 from 112; Wurlitzer's 4
        // from 112, 3 from 117 and 2 from 124).
        keys.extend([100.0, 112.0, 118.0, 124.0, 127.0]);
    }
    for velocity in [0.05, 0.4, 0.8, 1.0] {
        for &midi in &keys {
            for (label, hold) in [("short", 0.15), ("held", 1.5)] {
                cases.push((
                    format!("v={velocity} key={midi} {label}"),
                    vec![note(midi, velocity, hold)],
                ));
            }
        }
    }
    for brightness in [0.4, 1.6] {
        for midi in [48.0, 84.0, 108.0] {
            for velocity in [0.4, 1.0] {
                let mut n = note(midi, velocity, 1.0);
                n.params.brightness = brightness;
                cases.push((format!("b={brightness} v={velocity} key={midi}"), vec![n]));
            }
        }
    }
    for release in [0.05, 2.0, 5.0] {
        for midi in [60.0, 96.0] {
            for (label, hold) in [("short", 0.15), ("held", 1.5)] {
                let mut n = note(midi, 0.8, hold);
                n.params.release = release;
                cases.push((format!("release={release} key={midi} {label}"), vec![n]));
            }
        }
    }
    if kind == Instrument::Waves {
        for attack in [0.0, 0.3, 1.0] {
            for midi in [48.0, 72.0] {
                for velocity in [0.4, 1.0] {
                    let mut n = note(midi, velocity, 1.5);
                    n.params.attack = attack;
                    cases.push((format!("attack={attack} v={velocity} key={midi}"), vec![n]));
                }
            }
        }
    }
    if struck(kind) {
        // Held past the 9 s end rule (and just short of it): the sources stop,
        // the voice reports source end and the host cleans it.
        for (midi, velocity) in [(36.0, 0.05), (48.0, 0.8), (84.0, 1.0), (127.0, 0.4)] {
            for hold in [8.9, 9.5, 12.0] {
                cases.push((
                    format!("v={velocity} key={midi} held {hold} s"),
                    vec![note(midi, velocity, hold)],
                ));
            }
        }
        // A chord held through the end rule while a melody plays over it.
        let phrase = [
            (43.0, 0.7, 0.0, 10.5),
            (50.0, 0.6, 0.0, 10.5),
            (59.0, 0.65, 0.01, 10.5),
            (74.0, 0.9, 2.0, 0.4),
            (76.0, 0.5, 2.3, 0.4),
            (79.0, 1.0, 8.7, 2.0),
            (74.0, 0.3, 9.3, 0.25),
        ]
        .map(|(midi, velocity, at, hold)| Note {
            params: VoiceParams {
                midi,
                velocity,
                start_time: start + at,
                ..VoiceParams::default()
            },
            release_at: start + at + hold,
        });
        cases.push(("chord through the end rule".into(), phrase.to_vec()));
    }
    // A short overlapping phrase: chord, melody, a staccato top note.
    let phrase = [
        (48.0, 0.6, 0.0, 1.6),
        (55.0, 0.5, 0.0, 1.6),
        (64.0, 0.7, 0.02, 1.2),
        (67.0, 0.9, 0.4, 0.5),
        (72.0, 1.0, 0.8, 0.12),
        (108.0, 0.8, 1.0, 0.3),
    ]
    .map(|(midi, velocity, at, hold)| Note {
        params: VoiceParams {
            midi,
            velocity,
            start_time: start + at,
            brightness: 0.9,
            ..VoiceParams::default()
        },
        release_at: start + at + hold,
    });
    cases.push(("polyphonic phrase".into(), phrase.to_vec()));
    cases
}

#[test]
fn phrase_set_renders_null_against_hand_written_voices() {
    for (id, kind) in INSTRUMENTS {
        let def = definition(id);
        let cases = phrase_cases(kind);
        let mut worst = (f64::NEG_INFINITY, String::new());
        let mut exact = 0;
        let mut seconds = 0.0;
        let mut nine_second_ends = 0;
        for (label, notes) in &cases {
            let (hand, hand_clean) = render_events(kind, &def, notes, false);
            let (compiled, compiled_clean) = render_events(kind, &def, notes, true);
            assert_eq!(hand_clean, compiled_clean, "{id} {label}: source end");
            for (note, clean) in notes.iter().zip(&hand_clean) {
                // Struck sources stop 9 s after onset, or 20 ms after the end
                // of a release that starts earlier (which moves the stop). The
                // voice then reports source end and the host cleans it at the
                // end of that 128-frame block. Other kinds never report it.
                let onset = note.params.start_time;
                let by_rule = note.release_at >= onset + 9.0;
                let stop = if by_rule {
                    onset + 9.0
                } else {
                    note.release_at + def.heard_release(note.params.release).unwrap() + 0.02
                };
                match clean {
                    Some(frame) => {
                        assert!(struck(kind), "{id} {label}: unexpected source end");
                        let frame = *frame as f64;
                        assert!(
                            frame > stop * RATE && frame <= stop * RATE + 129.0,
                            "{id} {label}: source end at frame {frame}, expected {}",
                            stop * RATE
                        );
                        if by_rule {
                            nine_second_ends += 1;
                        }
                    }
                    None => assert!(!struck(kind), "{id} {label}: no source end"),
                }
            }
            seconds += hand.len() as f64 / 2.0 / RATE;
            let db = null_db(&hand, &compiled);
            if db == f64::NEG_INFINITY {
                exact += 1;
            }
            if db > worst.0 || worst.1.is_empty() {
                worst = (db, label.clone());
            }
            assert!(db < THRESHOLD_DB, "{id} {label}: null {db:.1} dB");
        }
        eprintln!(
            "{id}: {} cases, {seconds:.1} s rendered per path, {exact} bit-exact, worst null {} dB ({}), {nine_second_ends} ended by the 9 s rule",
            cases.len(),
            worst.0,
            worst.1
        );
        if struck(kind) {
            assert!(
                nine_second_ends >= 10,
                "{id}: 9 s rule exercised {nine_second_ends} times"
            );
        }
    }
}

#[test]
fn drop_rule_hits_the_top_glass_mode_at_key_108() {
    let def = definition("glass");
    let p = VoiceParams {
        midi: 108.0,
        ..VoiceParams::default()
    };
    let parts = def
        .profile(RATE, &p, &def.default_controls())
        .unwrap()
        .parts();
    assert_eq!(parts.mode_mask, 0b0111);
    let p = VoiceParams {
        midi: 96.0,
        ..VoiceParams::default()
    };
    let parts = def
        .profile(RATE, &p, &def.default_controls())
        .unwrap()
        .parts();
    assert_eq!(parts.mode_mask, 0b1111);
}

#[test]
fn bus_profiles_match_the_hand_written_bus() {
    for (id, kind) in INSTRUMENTS {
        let def = definition(id);
        let a = kind.bus_profile();
        let b = def.bus_profile();
        assert_eq!(a.input_gain.to_bits(), b.input_gain.to_bits(), "{id}");
        assert_eq!(
            a.lowpass.map(f64::to_bits),
            b.lowpass.map(f64::to_bits),
            "{id}"
        );
        assert_eq!(a.compressor, b.compressor, "{id}");
        assert_eq!(a.output_gain.to_bits(), b.output_gain.to_bits(), "{id}");
    }
}

#[test]
fn table_sources_need_prepared_waveforms() {
    let def = definition("waves");
    assert!(def.needs_waveforms());
    let mut engine = InstrumentEngine::<2>::new(RATE).unwrap();
    let result = def.start(
        &mut engine,
        VoiceId(1),
        VoiceParams::default(),
        &def.default_controls(),
        common::on(&def),
    );
    assert_eq!(result, Err(Error::NotPrepared));
    assert_eq!(engine.active_voices(), 0);
    assert!(!definition("glass").needs_waveforms());
}

#[test]
fn null_measurement_detects_a_small_definition_change() {
    // Negative control: a 0.04% level change must not pass as a null.
    let mut doc: serde_json::Value = serde_json::from_str(bundled("glass").unwrap()).unwrap();
    doc["voice"]["envelope"]["level"] = serde_json::json!("0.2801 + 0.32 * v");
    let changed = note_instrument::compile_value(&doc).unwrap();
    let original = definition("glass");
    let notes = [Note {
        params: VoiceParams {
            midi: 60.0,
            velocity: 0.8,
            start_time: 0.0103,
            ..VoiceParams::default()
        },
        release_at: 0.5,
    }];
    let db = null_db(
        &render(Instrument::Glass, &original, &notes, false),
        &render(Instrument::Glass, &changed, &notes, true),
    );
    eprintln!("negative control: {db:.1} dB");
    assert!(db > THRESHOLD_DB && db < -40.0, "{db}");
}

#[test]
fn struck_drop_rule_excludes_the_limit_and_thins_the_top_keys() {
    let mask = |id: &str, midi: f64| {
        let def = definition(id);
        let p = VoiceParams {
            midi,
            ..VoiceParams::default()
        };
        def.profile(RATE, &p, &def.default_controls())
            .map(|profile| profile.parts().mode_mask)
    };
    assert_eq!(mask("wurlitzer", 108.0), Ok(0b1111));
    assert_eq!(mask("wurlitzer", 112.0), Ok(0b0111));
    assert_eq!(mask("wurlitzer", 118.0), Ok(0b0011));
    assert_eq!(mask("wurlitzer", 127.0), Ok(0b0001));
    assert_eq!(mask("vibraphone", 95.0), Ok(0b111));
    assert_eq!(mask("vibraphone", 96.0), Ok(0b011));
    assert_eq!(mask("vibraphone", 108.0), Ok(0b011));
    assert_eq!(mask("vibraphone", 127.0), Ok(0b001));
    // At the exact limit the struck family drops the mode (Glass keeps it):
    // key 69 at 440 * 4 / 0.42 Hz puts Vibraphone's ratio-4 mode on the limit.
    let def = definition("vibraphone");
    let rate = 440.0 * 4.0 / 0.42;
    let p = VoiceParams {
        midi: 69.0,
        ..VoiceParams::default()
    };
    assert_eq!(440.0 * 4.0, rate * 0.42);
    let parts = def
        .profile(rate, &p, &def.default_controls())
        .unwrap()
        .parts();
    assert_eq!(parts.mode_mask, 0b001);
    compare_profile(Instrument::Vibraphone, &def, rate, p);
    let mut doc: serde_json::Value = serde_json::from_str(bundled("vibraphone").unwrap()).unwrap();
    doc["voice"]["sources"][0]["drop_above"]["at_limit"] = serde_json::json!("keep");
    let keep = note_instrument::compile_value(&doc).unwrap();
    let parts = keep
        .profile(rate, &p, &keep.default_controls())
        .unwrap()
        .parts();
    assert_eq!(parts.mode_mask, 0b011);
}

#[test]
fn struck_profiles_carry_tremolo_and_the_end_rule() {
    for (id, rate, base, depth) in [("wurlitzer", 4.7, 0.9, 0.1), ("vibraphone", 5.2, 0.8, 0.2)] {
        let def = definition(id);
        let parts = def
            .profile(RATE, &VoiceParams::default(), &def.default_controls())
            .unwrap()
            .parts();
        assert_eq!(parts.tremolo, Some((rate, base, depth)), "{id}");
        assert!(parts.notify_source_end, "{id}");
        assert!(!def.needs_waveforms(), "{id}");
    }
    for id in ["glass", "waves"] {
        let def = definition(id);
        let parts = def
            .profile(RATE, &VoiceParams::default(), &def.default_controls())
            .unwrap()
            .parts();
        assert!(parts.tremolo.is_none() && !parts.notify_source_end, "{id}");
    }
}

#[test]
fn null_measurement_detects_small_struck_changes() {
    // Negative control: a 0.02% tremolo rate change must not pass as a null.
    let mut doc: serde_json::Value = serde_json::from_str(bundled("wurlitzer").unwrap()).unwrap();
    doc["voice"]["chain"][1]["rate"] = serde_json::json!(4.701);
    let changed = note_instrument::compile_value(&doc).unwrap();
    let original = definition("wurlitzer");
    let held = |hold: f64| {
        [Note {
            params: VoiceParams {
                midi: 60.0,
                velocity: 0.8,
                start_time: 0.0103,
                ..VoiceParams::default()
            },
            release_at: 0.0103 + hold,
        }]
    };
    let db = null_db(
        &render(Instrument::Wurlitzer, &original, &held(1.5), false),
        &render(Instrument::Wurlitzer, &changed, &held(1.5), true),
    );
    eprintln!("struck negative control (tremolo rate): {db:.1} dB");
    assert!(db > THRESHOLD_DB && db < -40.0, "{db}");

    // The end rule is a host event, not an audible change (the modes are far
    // below -100 dB at 9 s), so its control is the event itself: without
    // max_length no source end is delivered.
    doc["voice"]["chain"][1]["rate"] = serde_json::json!(4.7);
    doc["voice"]["ends"] = serde_json::json!("release");
    let no_rule = note_instrument::compile_value(&doc).unwrap();
    let (_, hand) = render_events(Instrument::Wurlitzer, &original, &held(10.0), false);
    let (_, without) = render_events(Instrument::Wurlitzer, &no_rule, &held(10.0), true);
    assert!(hand[0].is_some());
    assert_eq!(without, [None]);
}
