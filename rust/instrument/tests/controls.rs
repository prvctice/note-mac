//! Standard-control mappings, macros, variations and the schema contract.
mod common;
use note_dsp::{InstrumentEngine, VoiceId, VoiceParams};
use note_instrument::compile::{
    BUS_TYPES, CHAIN_TYPES, COMPRESSOR_PRESETS, END_RULES, ENVELOPE_CURVES, NOISE_FADES,
    NOISE_ROUNDING, SOURCE_TYPES, STANDARD_CONTROLS,
};
use note_instrument::{
    bundled, compile, compile_value, ControlError, StandardControl, FORMAT, SCHEMA,
};
use serde_json::{json, Value};

/// `rust/src/instrument_catalog.rs` (JS Math.max semantics), copied as the
/// reference: Glass = max(0.2, 0.65 r), Waves = max(0.4, r), and inverses.
fn catalog_maximum(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a == 0.0 && b == 0.0 {
        0.0
    } else {
        a.max(b)
    }
}
fn catalog_release_seconds(id: &str, r: f64) -> f64 {
    match id {
        "glass" => catalog_maximum(0.2, r * 0.65),
        _ => catalog_maximum(0.4, r),
    }
}
fn catalog_release_from_display(id: &str, seconds: f64) -> f64 {
    (match id {
        "glass" => seconds / 0.65,
        _ => seconds,
    }) * 1000.0
}

#[test]
fn release_display_mapping_matches_the_catalog_and_round_trips() {
    for id in ["glass", "waves"] {
        let def = compile(bundled(id).unwrap()).unwrap();
        for i in 0..=2000 {
            let r = i as f64 * 0.005;
            let heard = def.heard_release(r).unwrap();
            assert_eq!(
                heard.to_bits(),
                catalog_release_seconds(id, r).to_bits(),
                "{id} r={r}"
            );
            let ms = r * 1000.0;
            assert_eq!(
                def.release_time(ms).unwrap().to_bits(),
                catalog_release_seconds(id, catalog_maximum(0.05, ms / 1000.0)).to_bits()
            );
            // The inverse recovers the heard value on the mapping's image...
            let setting = def.release_setting(heard).unwrap();
            let again = def.heard_release(setting).unwrap();
            assert!((again - heard).abs() <= 1e-12 * heard, "{id} r={r}");
            // ...and the setting itself wherever the floor does not apply.
            if heard > if id == "glass" { 0.2 } else { 0.4 } {
                assert!(
                    (setting - r).abs() <= 1e-12 * r.max(1.0),
                    "{id} r={r} -> {setting}"
                );
            }
            let seconds = 0.2 + i as f64 * 0.003;
            assert_eq!(
                def.release_from_display(seconds).unwrap().to_bits(),
                catalog_release_from_display(id, seconds).to_bits()
            );
        }
    }
}

#[test]
fn attack_mapping_and_shown_controls() {
    let glass = compile(bundled("glass").unwrap()).unwrap();
    let waves = compile(bundled("waves").unwrap()).unwrap();
    assert_eq!(glass.heard_attack(1.0), Some(0.004));
    assert_eq!(waves.heard_attack(0.05), Some(0.12));
    assert_eq!(waves.heard_attack(0.5), Some(0.5));
    assert_eq!(waves.min_attack_ms(), 120.0);
    assert_eq!(glass.shown_controls(), [StandardControl::Release]);
    assert_eq!(
        waves.shown_controls(),
        [StandardControl::Attack, StandardControl::Release]
    );
    assert_eq!(glass.metadata().gm_program, 8);
    assert_eq!(waves.metadata().gm_program, 89);
}

/// Glass with a tone macro, a shimmer macro and a hidden stretch value.
fn tone_glass() -> Value {
    let mut doc: Value = serde_json::from_str(bundled("glass").unwrap()).unwrap();
    doc["id"] = json!("glass_tone");
    doc["macros"] = json!([
        {"name": "tone", "label": "Tone", "min": 0, "max": 1, "default": 0.5},
        {"name": "shimmer", "label": "Shimmer", "min": 0, "max": 2, "default": 1}
    ]);
    doc["values"] = json!({"stretch": 1.0});
    doc["variations"] = json!([
        {"name": "dark", "label": "Dark", "macros": {"tone": 0.1}},
        {"name": "bell", "label": "Bell", "macros": {"tone": 0.9, "shimmer": 2}, "values": {"stretch": 1.01}}
    ]);
    doc["voice"]["chain"][0]["cutoff"] =
        json!("min(clamp(hz * (12 + 18 * v) * b * lerp(0.25, 2, tone), 500, 16000), 0.45 * sr)");
    doc["voice"]["sources"][0]["modes"][1]["level"] = json!("0.17 * shimmer");
    doc["voice"]["sources"][0]["modes"][3]["ratio"] = json!("6.02 * stretch");
    doc
}

#[test]
fn macros_and_variations_parse_and_apply() {
    let def = compile_value(&tone_glass()).unwrap();
    assert_eq!(def.macros().len(), 2);
    assert_eq!(def.macros()[1].label, "Shimmer");
    assert_eq!(def.values()[0].name, "stretch");
    assert_eq!(def.variations().len(), 2);
    let p = VoiceParams::default();
    let rate = 48000.0;
    let mut controls = def.default_controls();
    assert_eq!(def.macro_value(&controls, "tone"), Some(0.5));
    let base = def.profile(rate, &p, &controls).unwrap().parts();

    def.set_macro(&mut controls, "tone", 1.0).unwrap();
    let bright = def.profile(rate, &p, &controls).unwrap().parts();
    assert!(bright.cutoff > base.cutoff);
    // Knobs clamp to their range.
    def.set_macro(&mut controls, "tone", 7.0).unwrap();
    assert_eq!(def.macro_value(&controls, "tone"), Some(1.0));
    assert_eq!(
        def.set_macro(&mut controls, "nope", 0.0),
        Err(ControlError::UnknownMacro("nope".into()))
    );
    assert_eq!(
        def.set_macro(&mut controls, "tone", f64::NAN),
        Err(ControlError::NonFinite)
    );

    // A variation resets to defaults, then applies its own settings.
    def.set_macro(&mut controls, "shimmer", 0.0).unwrap();
    def.apply_variation(&mut controls, "dark").unwrap();
    assert_eq!(def.macro_value(&controls, "tone"), Some(0.1));
    assert_eq!(def.macro_value(&controls, "shimmer"), Some(1.0));
    let dark = def.profile(rate, &p, &controls).unwrap().parts();
    assert!(dark.cutoff < base.cutoff);
    assert_eq!(dark.modes[3].ratio, base.modes[3].ratio);

    def.apply_variation(&mut controls, "bell").unwrap();
    let bell = def.profile(rate, &p, &controls).unwrap().parts();
    assert_eq!(bell.modes[1].level, 0.17 * 2.0);
    assert_eq!(bell.modes[3].ratio, 6.02 * 1.01);
    // Moving a knob after picking a variation adjusts from there.
    def.set_macro(&mut controls, "shimmer", 0.5).unwrap();
    let adjusted = def.profile(rate, &p, &controls).unwrap().parts();
    assert_eq!(adjusted.modes[1].level, 0.17 * 0.5);
    assert_eq!(adjusted.modes[3].ratio, bell.modes[3].ratio);
    assert_eq!(
        def.apply_variation(&mut controls, "nope"),
        Err(ControlError::UnknownVariation("nope".into()))
    );

    // Macro values reach the rendered voice.
    let render = |controls| {
        let mut engine = InstrumentEngine::<2>::new(rate).unwrap();
        def.start(&mut engine, VoiceId(1), p, &controls, common::on(&def))
            .unwrap();
        let mut left = vec![0.0f32; 4800];
        let mut right = left.clone();
        engine.process(&mut left, &mut right).unwrap();
        left
    };
    let mut dark_controls = def.default_controls();
    def.apply_variation(&mut dark_controls, "dark").unwrap();
    assert_ne!(render(def.default_controls()), render(dark_controls));
    // Macros default when the definition is unmodified, so Glass parity holds.
    let glass = compile(bundled("glass").unwrap()).unwrap();
    assert!(glass.macros().is_empty() && glass.variations().is_empty());
}

#[test]
fn macros_are_probed_over_their_whole_range() {
    let mut doc = tone_glass();
    // Fine at the default tone, NaN when the knob is turned down.
    doc["voice"]["envelope"]["level"] = json!("0.28 + 0.32 * v * pow(tone - 0.2, 0.5)");
    let error = compile_value(&doc).unwrap_err();
    assert_eq!(error.path, "$.voice.envelope.level");
    assert!(error.message.contains("tone=0"), "{error}");
}

fn schema_enum(schema: &Value, pointer: &str) -> Vec<String> {
    let node = schema
        .pointer(pointer)
        .unwrap_or_else(|| panic!("{pointer}"));
    let list = node
        .get("enum")
        .unwrap_or_else(|| panic!("{pointer} has no enum"));
    list.as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().to_string())
        .collect()
}

#[test]
fn schema_lists_what_the_compiler_accepts() {
    let schema: Value = serde_json::from_str(SCHEMA).unwrap();
    assert_eq!(schema["properties"]["format"]["const"], FORMAT);
    assert_eq!(schema["properties"]["macros"]["maxItems"], 8);
    assert_eq!(
        schema_enum(&schema, "/$defs/waveform"),
        note_instrument::compile::SourceWaveform::NAMES
    );
    assert_eq!(
        schema_enum(&schema, "/$defs/controls/properties/shown/items"),
        STANDARD_CONTROLS
    );
    assert_eq!(
        schema_enum(&schema, "/$defs/voice/properties/envelope/properties/curve"),
        ENVELOPE_CURVES
    );
    assert_eq!(
        schema_enum(&schema, "/$defs/voice/properties/ends"),
        END_RULES
    );
    assert_eq!(
        schema_enum(&schema, "/$defs/bus/items/oneOf/2/properties/preset"),
        COMPRESSOR_PRESETS
    );
    assert_eq!(
        schema_enum(&schema, "/$defs/noise/properties/burst/properties/round"),
        NOISE_ROUNDING
    );
    let fades: Vec<String> = schema
        .pointer("/$defs/noise/properties/burst/properties/fade/oneOf")
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["required"][0].as_str().unwrap().to_string())
        .collect();
    assert_eq!(fades, NOISE_FADES);
    let consts = |pointer: &str| -> Vec<String> {
        schema
            .pointer(pointer)
            .unwrap()
            .as_array()
            .unwrap()
            .iter()
            .map(|item| {
                let item = match item.get("$ref") {
                    Some(r) => schema
                        .pointer(r.as_str().unwrap().trim_start_matches('#'))
                        .unwrap(),
                    None => item,
                };
                item["properties"]["type"]["const"]
                    .as_str()
                    .unwrap()
                    .to_string()
            })
            .collect()
    };
    assert_eq!(consts("/$defs/source/oneOf"), SOURCE_TYPES);
    assert_eq!(consts("/$defs/chain_block/oneOf"), CHAIN_TYPES);
    assert_eq!(consts("/$defs/bus/items/oneOf"), BUS_TYPES);
    // The reserved-name list matches the expression language's built-ins.
    let reserved = schema_enum(&schema, "/$defs/name/not");
    let mut builtins: Vec<String> = note_instrument::expr::INPUTS
        .iter()
        .map(|(n, _)| n.to_string())
        .chain(
            note_instrument::expr::FUNCTIONS
                .iter()
                .map(|(n, _)| n.to_string()),
        )
        // A character chain's axes are reserved too.
        .chain(
            note_instrument::expr::AXES
                .iter()
                .map(|(n, _)| n.to_string()),
        )
        .collect();
    let mut sorted = reserved.clone();
    sorted.sort();
    builtins.sort();
    assert_eq!(sorted, builtins);
}

/// The struck pair's catalog rules: linear heard release and its inverse.
fn struck_release(id: &str) -> (f64, f64) {
    match id {
        "wurlitzer" => (0.08, 0.22),
        _ => (0.07, 0.28),
    }
}

#[test]
fn struck_release_mapping_matches_the_catalog_and_round_trips() {
    for id in ["wurlitzer", "vibraphone"] {
        let def = compile(bundled(id).unwrap()).unwrap();
        let (offset, scale) = struck_release(id);
        for i in 0..=2000 {
            let r = i as f64 * 0.005;
            let heard = def.heard_release(r).unwrap();
            assert_eq!(
                heard.to_bits(),
                (offset + r * scale).to_bits(),
                "{id} r={r}"
            );
            let ms = r * 1000.0;
            assert_eq!(
                def.release_time(ms).unwrap().to_bits(),
                (offset + catalog_maximum(0.05, ms / 1000.0) * scale).to_bits()
            );
            let setting = def.release_setting(heard).unwrap();
            assert!((setting - r).abs() <= 1e-12 * r.max(1.0), "{id} r={r}");
            let seconds = 0.08 + i as f64 * 0.003;
            assert_eq!(
                def.release_from_display(seconds).unwrap().to_bits(),
                ((seconds - offset) / scale * 1000.0).to_bits()
            );
        }
        assert_eq!(def.heard_attack(1.0), Some(0.004));
        assert_eq!(def.min_attack_ms(), 0.0);
        assert_eq!(def.shown_controls(), [StandardControl::Release]);
    }
    let gm = |id: &str| compile(bundled(id).unwrap()).unwrap().metadata().gm_program;
    assert_eq!(gm("wurlitzer"), 5);
    assert_eq!(gm("vibraphone"), 11);
}

#[test]
fn sound_controls_take_the_override_then_the_definition_default_then_the_host_sound() {
    use note_instrument::{voice_params, SoundOverrides, BRIGHTNESS_HZ};
    let base = VoiceParams {
        midi: 62.0,
        velocity: 0.7,
        start_time: 1.5,
        attack: 0.03,
        release: 0.4,
        brightness: 1.1,
        volume: 0.8,
    };
    // Glass has no sound defaults: the host's sound.
    let glass = compile(bundled("glass").unwrap()).unwrap();
    let p = voice_params(&glass, base, SoundOverrides::default());
    assert_eq!(format!("{p:?}"), format!("{base:?}"));
    // Ice has them: they replace the host's sound...
    let ice = compile(bundled("ice").unwrap()).unwrap();
    let p = voice_params(&ice, base, SoundOverrides::default());
    assert_eq!(
        (p.attack, p.release, p.brightness),
        (0.008, 0.9, 6200.0 / BRIGHTNESS_HZ)
    );
    assert_eq!(
        (p.midi, p.velocity, p.start_time, p.volume),
        (62.0, 0.7, 1.5, 0.8)
    );
    // ...and explicit values win over both.
    let p = voice_params(
        &ice,
        base,
        SoundOverrides {
            attack: Some(0.2),
            release: None,
            brightness: Some(0.5),
        },
    );
    assert_eq!((p.attack, p.release, p.brightness), (0.2, 0.9, 0.5));
}
