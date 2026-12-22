//! `render_phrase` and `compare_to_reference` through the app's engine path:
//! deterministic renders; a definition's JSON played as a custom plan is the
//! built-in it copies, sample for sample; reports carry every field; a
//! render compared with itself differs nowhere; refusals are clear.
mod support;
use note_instrument_lab::{
    compare_to_reference, list_blocks, render_phrase, Definition, Options, Phrase,
};
use serde_json::Value;

fn phrase() -> Phrase {
    Phrase::from_json(
        r#"{
            "notes": [
                { "key": 57, "velocity": 0.8, "start": 0.0, "duration": 0.4 },
                { "key": 64, "velocity": 0.6, "start": 0.25, "duration": 0.3 },
                { "key": 69, "velocity": 1.0, "start": 0.5, "duration": 0.2 }
            ],
            "pedal": [{ "down": 0.6, "up": 1.1 }],
            "tail": 1.0
        }"#,
    )
    .unwrap()
}
fn json_copy(id: &str, new_id: &str) -> Definition {
    let mut value: Value = serde_json::from_str(note_instrument::bundled(id).unwrap()).unwrap();
    value["id"] = new_id.into();
    Definition::Json(value.to_string())
}

#[test]
fn a_json_copy_renders_exactly_as_the_built_in_and_renders_repeat() {
    let options = Options::default();
    for id in ["rhodes", "ice", "glass"] {
        let builtin = Definition::from_arg(id).unwrap();
        assert!(matches!(builtin, Definition::Builtin(_)));
        let a = render_phrase(&builtin, &phrase(), &options).unwrap();
        let b = render_phrase(&json_copy(id, "copy"), &phrase(), &options).unwrap();
        assert!(a.report.builtin && !b.report.builtin);
        assert!(b.report.bus >= note_dsp::instrument::COUNT);
        assert_eq!(a.report.refused_notes + b.report.refused_notes, 0);
        let energy: f64 = a.audio.left.iter().map(|s| f64::from(*s).powi(2)).sum();
        assert!(energy > 1e-3, "{id} is audible");
        let first = a
            .audio
            .left
            .iter()
            .zip(&b.audio.left)
            .position(|(x, y)| x != y);
        let worst = a
            .audio
            .left
            .iter()
            .zip(&b.audio.left)
            .map(|(x, y)| (x - y).abs())
            .fold(0.0f32, f32::max);
        println!("{id}: first difference {first:?}, worst {worst:e}");
        assert!(
            a.audio == b.audio,
            "{id}: the custom plan differs from the built-in"
        );
        let again = render_phrase(&builtin, &phrase(), &options).unwrap();
        assert!(again.audio == a.audio, "{id}: renders repeat");
        assert_eq!(again.report.to_json(), a.report.to_json());
        println!(
            "{id}: built-in and JSON copy identical over {} frames",
            a.audio.left.len()
        );
    }
}

#[test]
fn the_rhodes_report_has_every_field() {
    let rendered = render_phrase(
        &Definition::from_arg("rhodes").unwrap(),
        &Phrase::single(60.0, 0.8, 1.0),
        &Options::default(),
    )
    .unwrap();
    let report = rendered.report.to_json();
    println!(
        "{}",
        serde_json::to_string_pretty(&report["analysis"]["notes"]).unwrap()
    );
    assert_eq!(report["definition"]["cost"]["units"], 29);
    assert_eq!(report["definition"]["family"], "tine");
    let analysis = &report["analysis"];
    let lufs = analysis["loudness"]["integrated_lufs"].as_f64().unwrap();
    assert!((-40.0..-6.0).contains(&lufs), "{lufs}");
    assert!(
        analysis["loudness"]["true_peak_dbtp"].as_f64().unwrap()
            >= analysis["loudness"]["sample_peak_dbfs"].as_f64().unwrap()
    );
    let note = &analysis["notes"][0];
    assert!(note["fundamental"]["cents"].as_f64().unwrap().abs() < 5.0);
    assert!(note["partials"].as_array().unwrap().len() >= 3);
    assert!(note["onset"]["attack_ms"].as_f64().is_some());
    assert!(note["decay"]["drop_20db_ms"].as_f64().is_some());
    // Released at 1 s: the -20 dB drop comes after the key goes up.
    assert!(note["decay"]["drop_20db_ms"].as_f64().unwrap() > 800.0);
    let centroid = analysis["centroid_hz"]["values"].as_array().unwrap();
    assert!(centroid[2].as_f64().unwrap() > 200.0);
    assert_eq!(rendered.audio.rate, 48000);
}

#[test]
fn the_pedal_holds_a_released_note_until_it_lifts() {
    let options = Options::default();
    let definition = Definition::from_arg("glass").unwrap();
    let dry = Phrase::from_json(r#"{ "notes": [{ "key": 72, "velocity": 0.9, "start": 0, "duration": 0.2 }], "tail": 1.5, "controls": { "release": 0.1 } }"#).unwrap();
    let held = Phrase::from_json(r#"{ "notes": [{ "key": 72, "velocity": 0.9, "start": 0, "duration": 0.2 }], "pedal": [{ "down": 0.1, "up": 1.0 }], "tail": 0.7, "controls": { "release": 0.1 } }"#).unwrap();
    let a = render_phrase(&definition, &dry, &options).unwrap();
    let b = render_phrase(&definition, &held, &options).unwrap();
    let rms = |r: &note_instrument_lab::PhraseRender, t: f64| {
        let i = (t * 48000.0) as usize;
        let s = &r.audio.left[i..i + 2400];
        (s.iter().map(|v| f64::from(*v).powi(2)).sum::<f64>() / s.len() as f64).sqrt()
    };
    // At 0.6 s the unpedalled note has released; the pedalled one sounds.
    assert!(
        rms(&b, 0.6) > 10.0 * rms(&a, 0.6),
        "{} vs {}",
        rms(&b, 0.6),
        rms(&a, 0.6)
    );
}

#[test]
fn a_render_compared_with_itself_differs_nowhere() {
    let options = Options::default();
    let definition = Definition::from_arg("vibraphone").unwrap();
    let rendered = render_phrase(&definition, &phrase(), &options).unwrap();
    let comparison =
        compare_to_reference(&definition, &phrase(), &rendered.audio, &options).unwrap();
    let d = comparison.differences();
    assert_eq!(d["loudness"]["integrated_lu"], 0.0);
    assert_eq!(d["loudness"]["true_peak_db"], 0.0);
    assert_eq!(d["centroid"]["mean_abs_hz"], 0.0);
    assert_eq!(d["rms"]["mean_abs_db"], 0.0);
    for note in d["notes"].as_array().unwrap() {
        assert!(note["missing_in_render"].as_array().unwrap().is_empty());
        for p in note["partials"].as_array().unwrap() {
            assert_eq!(p["ratio_difference"], 0.0);
            assert_eq!(p["level_difference_db"], 0.0);
        }
    }
    let (rendered_notes, reference_notes) = (
        &comparison.render.report.analysis.notes,
        &comparison.reference.notes,
    );
    assert_eq!(rendered_notes.len(), reference_notes.len());
    for ((_, a), (_, b)) in rendered_notes.iter().zip(reference_notes) {
        assert_eq!(a.decay.t60_ms, b.decay.t60_ms);
    }
    // A different definition differs: Glass against the Vibraphone clip.
    let other = compare_to_reference(
        &Definition::from_arg("glass").unwrap(),
        &phrase(),
        &rendered.audio,
        &options,
    )
    .unwrap();
    let d = other.differences();
    assert!(d["centroid"]["mean_abs_hz"].as_f64().unwrap() > 0.0);
    // A 44.1 kHz reference renders at 44.1 kHz.
    let slow = render_phrase(
        &definition,
        &Phrase {
            rate: 44100,
            ..phrase()
        },
        &options,
    )
    .unwrap();
    let c = compare_to_reference(&definition, &phrase(), &slow.audio, &options).unwrap();
    assert_eq!(c.render.audio.rate, 44100);
    assert_eq!(c.differences()["loudness"]["integrated_lu"], 0.0);
}

#[test]
fn the_organ_and_sampled_built_ins_render() {
    let options = support::sampled_options();
    let organ = Phrase::from_json(r#"{ "notes": [{ "key": 60, "velocity": 0.8, "start": 0, "duration": 0.5 }, { "key": 64, "velocity": 0.8, "start": 0.1, "duration": 0.4 }], "controls": { "variation": "jazz" }, "tail": 0.5 }"#).unwrap();
    let r = render_phrase(&Definition::from_arg("organ").unwrap(), &organ, &options).unwrap();
    assert_eq!(r.report.refused_notes, 0);
    assert!(r.audio.left.iter().any(|s| s.abs() > 1e-3));
    let piano = render_phrase(
        &Definition::from_arg("piano").unwrap(),
        &Phrase::single(60.0, 0.7, 0.5),
        &options,
    )
    .unwrap();
    assert_eq!(piano.report.refused_notes, 0);
    assert!(piano.audio.left.iter().any(|s| s.abs() > 1e-3));
    let cents = piano.report.analysis.notes[0].1.fundamental_cents.unwrap();
    assert!(cents.abs() < 10.0, "{cents}");
}

#[test]
fn migrated_piano_aliases_render_without_an_external_bank() {
    let phrase = Phrase::single(60.0, 0.7, 0.2);
    let options = Options {
        samples: Default::default(),
        folder: None,
    };
    let stock = Definition::from_arg("note-piano").unwrap();
    let original = render_phrase(&stock, &phrase, &options).unwrap().audio;

    for id in ["piano", "lofi", "bedroom-felt"] {
        let definition = note_instrument_lab::render::migrated_piano(id).unwrap();
        let rendered = render_phrase(&definition, &phrase, &options).unwrap().audio;
        assert!(rendered.left.iter().any(|sample| sample.abs() > 0.001), "{id}");
        assert_eq!(rendered == original, id == "piano", "{id}");
    }
}

#[test]
fn refusals_name_the_problem() {
    let options = Options::default();
    let organ_copy = json_copy("organ", "my-organ");
    let e = render_phrase(&organ_copy, &phrase(), &options).unwrap_err();
    assert!(e.contains("tonewheel"), "{e}");
    let e = render_phrase(
        &Definition::Json("{\"format\": \"note.instrument/1\"}".into()),
        &phrase(),
        &options,
    )
    .unwrap_err();
    assert!(e.starts_with("$"), "{e}");
    let mut p = phrase();
    p.controls.macros.push(("bark".into(), 0.5));
    let e = render_phrase(&Definition::from_arg("rhodes").unwrap(), &p, &options).unwrap_err();
    assert!(e.contains("no macros"), "{e}");
    assert!(Definition::from_arg("no-such-thing").is_err());
    for bad in [
        r#"{ "notes": [] }"#,
        r#"{ "notes": [{ "key": 60, "velocity": 2, "start": 0, "duration": 1 }] }"#,
        r#"{ "notes": [{ "key": 60, "velocity": 1, "start": 0 }] }"#,
        r#"{ "notes": [{ "key": 60, "velocity": 1, "start": 0, "duration": 1 }], "tempo": 3 }"#,
    ] {
        let e = Phrase::from_json(bad).unwrap_err();
        assert!(e.starts_with("phrase"), "{e}");
    }
    let blocks = list_blocks();
    assert_eq!(blocks["builtins"].as_array().unwrap().len(), 9);
    assert!(blocks["schema"]["$defs"].is_object());
}

#[test]
fn a_custom_tine_definition_releases_over_its_own_release_mapping() {
    // One note held 0.5 s with the release setting at 1 s. The bundled
    // Rhodes mapping hears 0.61 s (capped at 0.72 s); "release * 2" hears
    // 2 s, so the note still sounds 0.75-0.9 s after its key up.
    let mut value: Value =
        serde_json::from_str(note_instrument::bundled("rhodes").unwrap()).unwrap();
    value["id"] = "long-ep".into();
    let stock = Definition::Json(value.to_string());
    value["controls"]["release"] =
        serde_json::json!({ "seconds": "release * 2", "inverse": "heard / 2" });
    let long = Definition::Json(value.to_string());
    let phrase = Phrase::from_json(
        r#"{ "notes": [{ "key": 60, "velocity": 0.9, "start": 0.0, "duration": 0.5 }],
             "controls": { "release": 1.0 }, "tail": 2.5 }"#,
    )
    .unwrap();
    let options = Options::default();
    let energy = |d: &Definition| {
        let r = render_phrase(d, &phrase, &options).unwrap();
        let rate = f64::from(r.audio.rate);
        let window = &r.audio.left[((0.5 + 0.75) * rate) as usize..((0.5 + 0.9) * rate) as usize];
        window.iter().map(|s| f64::from(*s).powi(2)).sum::<f64>() / window.len() as f64
    };
    let (stock, long) = (energy(&stock), energy(&long));
    println!("mean square 0.75-0.9 s after the key up: stock {stock:e}, release * 2 {long:e}");
    assert!(long > 1e-7, "the long release still sounds: {long:e}");
    assert!(long > stock * 1e3, "stock {stock:e}, long {long:e}");
}
