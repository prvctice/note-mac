//! The modal family's mode options added for the signature instruments:
//! `phase` (start phase in cycles), inverted modes (a negative `level`)
//! and key-off modes (`"start": "release"`). Validation, the schema, the
//! cost, and what the compiled profile carries.
mod common;
use common::schema::validate;
use note_dsp::VoiceParams;
use note_instrument::{compile_value, ErrorKind};
use serde_json::{json, Value};

fn modal(modes: Value) -> Value {
    json!({
        "format": "note.instrument/1", "id": "modes", "name": "Modes", "gm_program": 7,
        "license": "test", "description": "mode options",
        "voice": {
            "sources": [{ "type": "modal", "modes": modes }],
            "chain": [{ "type": "lowpass", "cutoff": 8000 }],
            "envelope": { "level": 0.5 }
        },
        "controls": {
            "attack": { "seconds": 0.002 },
            "release": { "seconds": "0.1 + release * 0", "inverse": "heard * 0 + 0.1" }
        },
        "bus": [{ "type": "compressor", "preset": "suite" }, { "type": "trim", "balance_db": 0 }]
    })
}
fn params() -> VoiceParams {
    VoiceParams {
        midi: 60.0,
        velocity: 0.8,
        start_time: 0.0,
        release: 0.5,
        brightness: 6200.0,
        volume: 1.0,
        attack: 0.0,
    }
}

#[test]
fn phase_inversion_and_key_off_modes_compile_and_conform() {
    let doc = modal(json!([
        { "ratio": 1, "waveform": "sawtooth", "level": 0.3, "decay": 4 },
        { "ratio": 1, "waveform": "sawtooth", "phase": 0.2, "level": "-0.3 * (0.5 + v)", "decay": 4 },
        { "ratio": 0.8409, "start": "release", "attack": 0.001, "level": 0.2, "decay": 0.1 },
        { "ratio": 2, "start": "onset", "level": 0.1 }
    ]));
    assert!(validate(&doc).is_empty(), "{:?}", validate(&doc));
    let def = compile_value(&doc).unwrap();
    def.profile(48000.0, &params(), &def.default_controls())
        .unwrap();
    // The profile's mode data is opaque outside note-dsp; the compiled
    // definition evaluates, and the options cost nothing extra: two table
    // oscillators and two sines, three decays, the table voice, the lowpass
    // and the envelope, exactly as without them.
    let plain = compile_value(&modal(json!([
        { "ratio": 1, "waveform": "sawtooth", "level": 0.3, "decay": 4 },
        { "ratio": 1, "waveform": "sawtooth", "level": 0.3, "decay": 4 },
        { "ratio": 0.8409, "attack": 0.001, "level": 0.2, "decay": 0.1 },
        { "ratio": 2, "level": 0.1 }
    ])))
    .unwrap();
    assert_eq!(def.cost(), plain.cost());
}

#[test]
fn mode_options_are_checked_with_their_paths() {
    let cases = [
        (
            json!({ "ratio": 1, "level": 0.2, "phase": 1.5 }),
            ErrorKind::Range,
            "phase",
        ),
        (
            json!({ "ratio": 1, "level": 0.2, "phase": -0.1 }),
            ErrorKind::Range,
            "phase",
        ),
        (
            json!({ "ratio": 1, "level": -4.5 }),
            ErrorKind::Range,
            "level",
        ),
        (
            json!({ "ratio": 1, "level": 0.2, "start": "later" }),
            ErrorKind::Type,
            "start",
        ),
    ];
    for (mode, kind, field) in cases {
        let error = compile_value(&modal(json!([mode]))).expect_err("refused");
        assert_eq!(error.kind, kind, "{error}");
        assert_eq!(
            error.path,
            format!("$.voice.sources[0].modes[0].{field}"),
            "{error}"
        );
        // The schema refuses the unknown start (ranges are the validator's).
        if field == "start" {
            assert!(!validate(&modal(json!([mode]))).is_empty());
        }
    }
    // A negative level is in range down to -4.
    assert!(compile_value(&modal(json!([{ "ratio": 1, "level": -4 }]))).is_ok());
}
