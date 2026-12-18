//! Make's capture::fit path using a piano-like fixture synthesized outside
//! NOTE. Replay the saved instrument through the real file-zone renderer,
//! changing only the zone audio between the original and fitted cuts.
mod support;
use note_instrument_lab::capture::{self, fit};
use note_instrument_lab::{hearing, render, Audio, Definition};
use std::fs;

fn take(quiet_end: bool) -> Audio {
    let note = support::piano_take(69, 0.7, 1.4);
    let channel = |v: Vec<f32>| {
        let mut out = vec![0.0; 24000]; // true quiet to establish the noise floor
        let len = v.len();
        for (i, x) in v.into_iter().enumerate() {
            let remaining = (len - i) as f32 / 48000.0;
            // A recording with its own dying tail. Applying another broad
            // fade on top removes a portion of that decay.
            let g = if quiet_end {
                (remaining / 0.025).min(1.0).powi(2)
            } else {
                1.0
            };
            out.push(x * g);
        }
        out
    };
    Audio {
        rate: note.rate,
        left: channel(note.left),
        right: channel(note.right),
    }
}

#[test]
fn quiet_tail_is_better_preserved_through_the_saved_playable_instrument() {
    let audio = take(true);
    let report = capture::analyze(&audio, &Default::default());
    assert!(!report.attitude.noise_floor.measured);
    let result = fit::fit(&report, &audio, &Default::default()).unwrap();
    let inst = result.instrument.as_ref().expect("one clean piano note");
    assert_eq!(inst.zones.len(), 1);
    let z = &inst.zones[0];
    let region = report.instrument.notes[z.note].region.as_ref().unwrap();
    assert_eq!(region.ends_in, "end_of_file");
    let edge = result.fit.sample_fades.iter().find(|e| e.edge == "tail");
    eprintln!("region {region:?} fades {:?}", result.fit.sample_fades);
    let edge = edge.expect("a candidate reduced tail error");
    assert!(edge.selected_ms >= 12.0 && edge.selected_ms < edge.original_ms);
    assert!(edge.after < edge.before * 0.9);
    let mut original = result.clone();
    let prior = capture::slice_sample(&audio, region, report.source.stereo);
    assert_eq!(prior[0].len(), z.audio[0].len());
    let unchanged = prior[0].len() - (region.fade_out * audio.rate as f64) as usize;
    for (old, new) in prior.iter().zip(&z.audio) {
        assert_eq!(&old[..unchanged], &new[..unchanged]);
        assert!(new.last().unwrap().abs() < 1e-5);
    }
    original.instrument.as_mut().unwrap().zones[0].audio = prior;
    let dir = std::env::temp_dir().join(format!("note-fit-edge-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let play = |label: &str, data: &fit::CaptureResult| {
        let folder = fit::library::write_library(data, &dir.join(label)).unwrap();
        let def = Definition::Json(fs::read_to_string(folder.join("definition.json")).unwrap());
        let phrase = fit::instrument::replay(&report, audio.rate, 0.0, true);
        let played =
            render::render_with(&def, &phrase, &render::default_samples(), Some(&folder)).unwrap();
        assert_eq!(played.refused, 0);
        let sound = Audio {
            rate: played.rate,
            left: played.left,
            right: played.right,
        };
        let score = hearing::compare(&sound, &audio);
        assert!(score.valid);
        score
    };
    let before = play("before", &original);
    let after = play("after", &result);
    let capture = dir.join("after").join(&result.id).join("capture.json");
    let saved: serde_json::Value = serde_json::from_slice(&fs::read(capture).unwrap()).unwrap();
    assert!(!saved["fit"]["sample_fades"].as_array().unwrap().is_empty());
    fs::remove_dir_all(dir).unwrap();
    eprintln!(
        "rendered distance {:.6} → {:.6}, peak error {:.3} → {:.3} dB",
        before.distance,
        after.distance,
        before.render.peak_db - before.reference.peak_db,
        after.render.peak_db - after.reference.peak_db
    );
    assert!(after.distance < before.distance);
    assert!((after.render.peak_db - before.render.peak_db).abs() < 0.01);
}

#[test]
fn a_loud_cut_retains_its_original_fade() {
    let audio = take(false);
    let report = capture::analyze(&audio, &Default::default());
    assert!(!report.attitude.noise_floor.measured);
    let result = fit::fit(&report, &audio, &Default::default()).unwrap();
    assert!(result.fit.sample_fades.iter().all(|s| s.edge != "tail"));
    let z = &result.instrument.as_ref().unwrap().zones[0];
    let region = report.instrument.notes[z.note].region.as_ref().unwrap();
    let old = capture::slice_sample(&audio, region, report.source.stereo);
    for (old, new) in old.iter().zip(&z.audio) {
        let last = old.len() - (region.fade_out * audio.rate as f64) as usize;
        assert_eq!(&old[last..], &new[last..]);
    }
}
