//! The player controls contract (`pad_x`, `pad_y`, `k1`, `k2`, `k3`): eight
//! macros, their UI metadata, and that both the voice and the chains read
//! them (smoothly in the chain).
mod common;
use note_dsp::{InstrumentEngine, VoiceId, VoiceParams};
use note_instrument::{
    bundled, compile_value, ChainControls, ErrorKind, CONTROL_NAMES, MAX_MACROS,
};
use serde_json::{json, Value};

/// Glass with the five player controls and three more macros (eight), the
/// voice reading `pad_x` and the eighth macro, a chain reading `pad_y`, `k1`.
fn eight() -> Value {
    let mut doc: Value = serde_json::from_str(bundled("glass").unwrap()).unwrap();
    doc["id"] = json!("glass_eight");
    doc["macros"] = json!([
        {"name": "pad_x", "label": "Strike", "poles": ["struck", "bloom"], "default": 0.3},
        {"name": "pad_y", "label": "Space", "poles": ["close", "shimmer"], "default": 0.4},
        {"name": "k1", "label": "Mallet", "default": 0.5, "readout": {"from": 0, "to": 100, "unit": "%"}},
        {"name": "k2", "label": "Decay", "default": 0.5,
         "readout": {"from": 0.5, "to": 8, "unit": "s", "curve": "exponential"}},
        {"name": "k3", "label": "Space", "default": 0.2},
        {"name": "m6"}, {"name": "m7"}, {"name": "m8", "min": 0, "max": 2, "default": 1}
    ]);
    doc["voice"]["chain"][0]["cutoff"] =
        json!("min(clamp(hz * (12 + 18 * v) * b * lerp(0.4, 1.6, pad_x), 500, 16000), 0.45 * sr)");
    doc["voice"]["sources"][0]["modes"][1]["level"] = json!("0.17 * m8");
    doc["attitude"] = json!({"chain": [
        {"type": "gain", "id": "push", "gain_db": "lerp(-6, 6, k1)"},
        {"type": "eq", "id": "tilt", "bands": [{"shape": "high_shelf", "frequency": 4000, "gain_db": "lerp(-6, 3, pad_y)"}]}
    ]});
    doc
}

#[test]
fn eight_macros_with_player_metadata_compile() {
    assert_eq!(MAX_MACROS, 8);
    assert_eq!(
        CONTROL_NAMES,
        ["pad_x", "pad_y", "k1", "k2", "k3", "glide"]
    );
    let def = compile_value(&eight()).unwrap();
    assert_eq!(def.macros().len(), 8);
    let pad_x = &def.macros()[0];
    assert!(pad_x.is_player_control());
    assert_eq!(
        pad_x.poles.as_ref().unwrap(),
        &["struck".to_string(), "bloom".into()]
    );
    assert!(!def.macros()[5].is_player_control());
    let k2 = &def.macros()[3];
    let r = k2.readout.as_ref().unwrap();
    assert!(r.exponential && r.unit == "s");
    assert!((r.shown(k2, 0.0) - 0.5).abs() < 1e-12);
    assert!((r.shown(k2, 1.0) - 8.0).abs() < 1e-12);
    assert!((r.shown(k2, 0.5) - 2.0).abs() < 1e-12);
    let k1 = &def.macros()[2];
    assert_eq!(k1.readout.as_ref().unwrap().shown(k1, 0.25), 25.0);
    // The listing form round-trips the metadata.
    let d = def.macros()[3].describe();
    assert_eq!(d["readout"]["curve"], "exponential");
    assert_eq!(
        def.macros()[0].describe()["poles"],
        json!(["struck", "bloom"])
    );
    assert!(def.macros()[4].describe().get("poles").is_none());
    // Defaults are the resting position.
    let c = def.default_controls();
    assert_eq!(def.macro_value(&c, "pad_x"), Some(0.3));
    assert_eq!(c.macros()[7], 1.0);
}

#[test]
fn player_control_rules_are_enforced() {
    let refuse = |doc: &Value, kind: ErrorKind, path: &str| {
        let e = compile_value(doc).unwrap_err();
        assert_eq!((e.kind, e.path.as_str()), (kind, path), "{e}");
    };
    let mut doc = eight();
    doc["macros"][0]["max"] = json!(2);
    refuse(&doc, ErrorKind::Range, "$.macros[0]");
    let mut doc = eight();
    doc["macros"][0]["poles"] = json!(["only one"]);
    refuse(&doc, ErrorKind::Type, "$.macros[0].poles");
    let mut doc = eight();
    doc["macros"][0]["poles"] = json!(["", "bloom"]);
    refuse(&doc, ErrorKind::Type, "$.macros[0].poles[0]");
    let mut doc = eight();
    doc["macros"][0]["poles"] = json!(["a very long pole word indeed", "bloom"]);
    refuse(&doc, ErrorKind::Range, "$.macros[0].poles[0]");
    let mut doc = eight();
    doc["macros"][3]["readout"] = json!({"from": 0, "to": 8, "curve": "exponential"});
    refuse(&doc, ErrorKind::Range, "$.macros[3].readout");
    let mut doc = eight();
    doc["macros"][3]["readout"] = json!({"from": 1, "to": 8, "curve": "log"});
    refuse(&doc, ErrorKind::Type, "$.macros[3].readout.curve");
    let mut doc = eight();
    doc["macros"][3]["readout"] = json!({"from": 1, "to": 8, "units": "s"});
    refuse(&doc, ErrorKind::UnknownField, "$.macros[3].readout.units");
    let mut doc = eight();
    doc["macros"][2]["readout"]["unit"] = json!("much too long");
    refuse(&doc, ErrorKind::Range, "$.macros[2].readout.unit");
    // A macro that is not a player control may keep any range.
    compile_value(&eight()).unwrap();
}

#[test]
fn the_voice_reads_every_macro_slot() {
    let def = compile_value(&eight()).unwrap();
    let rate = 48000.0;
    let p = VoiceParams::default();
    let base = def
        .profile(rate, &p, &def.default_controls())
        .unwrap()
        .parts();
    let mut c = def.default_controls();
    def.set_macro(&mut c, "pad_x", 1.0).unwrap();
    assert!(def.profile(rate, &p, &c).unwrap().parts().cutoff > base.cutoff);
    // The eighth slot.
    let mut c = def.default_controls();
    def.set_macro(&mut c, "m8", 2.0).unwrap();
    assert_eq!(
        def.profile(rate, &p, &c).unwrap().parts().modes[1].level,
        0.17 * 2.0
    );
    let render = |controls| {
        let mut engine = InstrumentEngine::<2>::new(rate).unwrap();
        def.start(&mut engine, VoiceId(1), p, &controls, common::on(&def))
            .unwrap();
        let mut left = vec![0.0f32; 4800];
        let mut right = left.clone();
        engine.process(&mut left, &mut right).unwrap();
        left
    };
    assert_ne!(render(def.default_controls()), render(c));
}

#[test]
fn the_chain_reads_macros_and_glides_to_them() {
    let def = compile_value(&eight()).unwrap();
    let chain = def.chain().unwrap();
    let rate = 48000.0;
    let mut controls = ChainControls::new(chain, rate);
    let before = controls.values().to_vec();
    let mut c = def.default_controls();
    def.set_macro(&mut c, "k1", 1.0).unwrap();
    def.set_macro(&mut c, "pad_y", 0.0).unwrap();
    controls.set_macros(chain, c.macros());
    let after = controls.values().to_vec();
    let states = controls.describe(chain);
    let push = states
        .iter()
        .find(|s| s.id == "attitude.push.gain_db")
        .unwrap();
    assert!(push.mapped);
    assert_eq!(after[push.index], 6.0);
    assert!(before[push.index] < after[push.index]);
    let tilt = states
        .iter()
        .find(|s| s.id == "attitude.tilt.bands.0.gain_db")
        .unwrap();
    assert_eq!(after[tilt.index], -6.0);
    // Every macro-mapped parameter glides (no stepped change, so no click).
    for s in states.iter().filter(|s| s.mapped) {
        assert!(s.smoothing > 0.0, "{} does not glide", s.id);
    }
    let mut sets = 0;
    assert_eq!(controls.take_updates(|_| sets += 1), 2);
    assert_eq!(sets, 1);
}
