//! The resonator piano family in the format: a `resonator_piano` source
//! over the bundled tables compiles (its parameters, chain, end rule and
//! cost), conforms to the schema, refuses what it does not compile at the
//! right path, and plays through an engine: prepared, started, its key up
//! landing the damper, its source ending.
mod common;
use common::schema::validate;
use note_dsp::{InstrumentEngine, RenderCommand, Route, VoiceId, VoiceParams};
use note_instrument::{compile_value, cost, ErrorKind, Family};
use serde_json::{json, Value};

fn definition() -> Value {
    json!({
        "format": "note.instrument/1",
        "id": "test-grand",
        "name": "Test grand",
        "gm_program": 0,
        "license": "Fitted from Salamander Grand Piano V3 by Alexander Holm, CC BY 3.0",
        "voice": {
            "sources": [{
                "type": "resonator_piano",
                "tables": "note-grand",
                "hardness": "0.5 * (v - 0.5)",
                "damper": 0.2,
                "lift": 0.02,
                "gain": 0.9
            }],
            "chain": [
                {"type": "lowpass", "cutoff": "min(9000, 0.45 * sr)", "q": 0.8},
                {"type": "low_shelf", "frequency": 200, "gain_db": 2}
            ],
            "envelope": {"level": 0.8},
            "ends": "resonator"
        },
        "controls": {
            "attack": {"seconds": 0.002},
            "release": {"seconds": "release", "inverse": "heard"}
        },
        "bus": [
            {"type": "compressor", "preset": "suite"},
            {"type": "trim", "balance_db": 0}
        ]
    })
}

#[test]
fn a_resonator_piano_compiles_with_its_parameters() {
    let doc = definition();
    assert!(validate(&doc).is_empty(), "{:?}", validate(&doc));
    let compiled = compile_value(&doc).unwrap();
    assert_eq!(compiled.family(), Family::Resonator);
    assert_eq!(compiled.piano_tables(), Some("note-grand"));
    assert!(!compiled.needs_waveforms());
    assert!(compiled.noise_burst().is_none());
    // The voice, its two stereo filters and the envelope.
    let units = cost::units(cost::ENVELOPE + cost::RESONATOR + 2);
    assert_eq!(compiled.cost(), units);
    assert!(units <= cost::MAX_VOICE);
    let controls = compiled.default_controls();
    let p = compiled
        .resonator_profile(
            48000.0,
            &VoiceParams {
                midi: 60.0,
                velocity: 0.7,
                ..Default::default()
            },
            &controls,
        )
        .unwrap();
    assert!((p.hardness - 0.1).abs() < 1e-12);
    assert_eq!((p.damper, p.lift), (0.2, 0.02));
    assert!((p.level - 0.72).abs() < 1e-12);
    assert_eq!(p.velocity, 0.7);
    assert_eq!(p.lowpass, Some((9000.0, 0.8)));
    assert_eq!(p.shelf, Some((200.0, 0.707, 2.0)));
    assert_eq!(p.attack, 0.002);
    // No felt strip and the fitted image unless the definition asks (M10).
    assert_eq!((p.felt, p.centre), (0.0, 0.0));
    let mut doc = definition();
    doc["voice"]["sources"][0]["felt"] = json!("0.5 + 0.25 * v");
    doc["voice"]["sources"][0]["centre"] = json!(150);
    let felt = compile_value(&doc)
        .unwrap()
        .resonator_profile(
            48000.0,
            &VoiceParams {
                midi: 60.0,
                velocity: 0.8,
                ..Default::default()
            },
            &controls,
        )
        .unwrap();
    assert!(
        (felt.felt - 0.7).abs() < 1e-12 && felt.centre == 150.0,
        "{felt:?}"
    );
    // The controller's envelope: one source, the backstop release.
    let (envelope, detach) = compiled
        .voice_envelope(48000.0, &VoiceParams::default(), &controls, false)
        .unwrap();
    assert_eq!(envelope.mode_mask, 1);
    assert_eq!(
        envelope.release,
        note_instrument::compile::RESONATOR_TAIL_SECONDS
    );
    assert!(!detach);
    // Other families' profiles are refused for it.
    assert!(compiled
        .sampled_profile(48000.0, &VoiceParams::default(), &controls)
        .is_err());
}

fn refused(edit: impl FnOnce(&mut Value)) -> note_instrument::DefinitionError {
    let mut doc = definition();
    edit(&mut doc);
    compile_value(&doc).expect_err("refused")
}

#[test]
fn what_the_family_does_not_compile_is_refused_where_it_is() {
    let e = refused(|d| d["voice"]["sources"][0]["tables"] = json!("upright"));
    assert_eq!(e.kind, ErrorKind::Unsupported);
    assert_eq!(e.path, "$.voice.sources[0].tables");
    let e = refused(|d| {
        d["voice"]["sources"]
            .as_array_mut()
            .unwrap()
            .push(json!({"type": "resonator_piano", "tables": "note-grand"}))
    });
    assert_eq!(e.kind, ErrorKind::Unsupported);
    let e = refused(|d| d["voice"]["ends"] = json!("samples"));
    assert_eq!(e.kind, ErrorKind::Unsupported);
    assert_eq!(e.path, "$.voice.ends");
    let e = refused(|d| {
        d["voice"].as_object_mut().unwrap().remove("ends");
    });
    assert_eq!(e.kind, ErrorKind::Missing);
    let e =
        refused(|d| d["voice"]["chain"] = json!([{"type": "tremolo", "rate": 4, "depth": 0.2}]));
    assert_eq!(e.kind, ErrorKind::Unsupported);
    let e = refused(|d| {
        d["voice"]["chain"] = json!([
            {"type": "low_shelf", "frequency": 200, "gain_db": 2},
            {"type": "lowpass", "cutoff": 9000}
        ])
    });
    assert_eq!(e.kind, ErrorKind::Unsupported);
    let e = refused(|d| d["voice"]["chain"][0]["sweep"] = json!({"to": 900, "seconds": 1}));
    assert_eq!(e.kind, ErrorKind::Unsupported);
    let e = refused(|d| d["voice"]["sources"][0]["lift"] = json!(1.5));
    assert_eq!(e.kind, ErrorKind::Range);
    let e = refused(|d| d["voice"]["sources"][0]["hardness"] = json!("3 * k9"));
    assert_eq!(e.kind, ErrorKind::UnknownIdentifier);
    let e = refused(|d| d["voice"]["sources"][0]["strip"] = json!(1));
    assert_eq!(e.path, "$.voice.sources[0].strip");
    let e = refused(|d| d["voice"]["sources"][0]["felt"] = json!(1.5));
    assert_eq!(e.kind, ErrorKind::Range);
    let e = refused(|d| d["voice"]["sources"][0]["centre"] = json!(600));
    assert_eq!(e.kind, ErrorKind::Range);
}

#[test]
fn a_note_plays_lands_its_damper_and_ends() {
    let compiled = compile_value(&definition()).unwrap();
    let mut engine = Box::new(InstrumentEngine::<4>::new(48000.0).unwrap());
    compiled.prepare(&mut engine, &[]).unwrap();
    let controls = compiled.default_controls();
    let params = VoiceParams {
        midi: 48.0,
        velocity: 0.7,
        ..Default::default()
    };
    compiled
        .start(&mut engine, VoiceId(1), params, &controls, Route::default())
        .unwrap();
    let mut peak = 0.0f32;
    let frame = |engine: &mut InstrumentEngine<4>| {
        let mut sum = [0.0f32; 2];
        engine
            .render_routed(|_, _, s| {
                sum[0] += s[0];
                sum[1] += s[1];
            })
            .unwrap();
        assert!(sum[0].is_finite() && sum[1].is_finite());
        sum[0].abs().max(sum[1].abs())
    };
    for _ in 0..24000 {
        peak = peak.max(frame(&mut engine));
    }
    assert!(peak > 0.01, "{peak}");
    let (envelope, _) = compiled
        .voice_envelope(48000.0, &params, &controls, false)
        .unwrap();
    let now = engine.current_time();
    engine
        .render_command(
            VoiceId(1),
            RenderCommand::Envelope {
                at: now,
                held: envelope.level,
                duration: envelope.release,
            },
        )
        .unwrap();
    let mut ended = false;
    for _ in 0..(5 * 48000) {
        frame(&mut engine);
        if engine.state(VoiceId(1)).unwrap().source_ended {
            ended = true;
            break;
        }
    }
    assert!(ended, "the damped note ends well before its backstop");
}
