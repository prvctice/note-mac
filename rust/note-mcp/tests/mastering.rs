//! A stereo master made by the real bounce worker, measured again from disk.
mod common;
use note_instrument_lab::{analysis, wav};
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};

fn work(job: &Value) -> Value {
    let mut child = Command::new(env!("CARGO_BIN_EXE_note-mcp"))
        .arg("--worker")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    writeln!(input, "{job}").unwrap();
    input.flush().unwrap();
    let mut answer = String::new();
    BufReader::new(child.stdout.take().unwrap())
        .read_line(&mut answer)
        .unwrap();
    let _ = child.wait();
    serde_json::from_str(&answer).expect("worker returned a receipt")
}

#[test]
fn master_uses_the_song_mixer_and_verifies_the_encoded_file() {
    let dir = common::temp_dir("mastered-song");
    let path = dir.join("export.wav");
    let notes = (0..8)
        .map(|i| json!({"id":i+1,"midi":55+i%4,"beat":i,"duration":0.65,"velocity":0.85}))
        .collect::<Vec<_>>();
    let mut job = json!({"job":"master","target_lufs":-17.0,"ceiling_dbtp":-2.0,"data":dir,"library":dir,"wav":path,
        "max_bytes":8_000_000,"mix":[{"strip":"track0","level_db":-5,"pan":-0.9}],
        "song":{"document":{"version":2,"length":8,"layers":[{"track":0,"notes":notes}],"instruments":["glass","glass"]},
            "tempo":120,"fallback":"glass","preferences":{"reverb":0}}});
    let outcome = work(&job);
    let result = &outcome["ok"];
    assert!(result.is_object(), "{outcome}");
    let audio = wav::read(&path).unwrap();
    assert_eq!(audio.rate, 48000);
    assert_eq!(audio.left.len() as u64, result["frames"].as_u64().unwrap());
    let measured =
        analysis::integrated_loudness(&audio.left, &audio.right, f64::from(audio.rate)).unwrap();
    let peak = analysis::true_peak_db(&audio.left, &audio.right);
    assert!((measured + 17.).abs() < 0.5 && peak <= -2., "{outcome}");
    assert!((result["integrated_lufs"].as_f64().unwrap() - measured).abs() < 1e-6);
    assert!((result["true_peak_dbtp"].as_f64().unwrap() - peak).abs() < 1e-6);
    let energy = |channel: &[f32]| channel.iter().map(|&x| f64::from(x).powi(2)).sum::<f64>();
    assert!(
        energy(&audio.left) > 2. * energy(&audio.right),
        "the output must reflect the export pan"
    );

    // A deliberately tight ceiling exercises actual limiting and encoded
    // true-peak measurement, including when the loudness request cannot fit.
    let tight = dir.join("peak-protected.wav");
    job["wav"] = json!(tight);
    job["target_lufs"] = json!(-8.);
    job["ceiling_dbtp"] = json!(-9.);
    let receipt = work(&job);
    assert!(receipt["ok"].is_object(), "{receipt}");
    let limited = wav::read(&tight).unwrap();
    let true_peak = analysis::true_peak_db(&limited.left, &limited.right);
    assert!(true_peak <= -9., "{true_peak}");
    assert!(
        true_peak >= -10.5,
        "ceiling is actually reached: {true_peak}"
    );

    // The worker never replaces an existing file.
    let bytes = std::fs::read(&tight).unwrap();
    let error = work(&job);
    assert!(error["error"].is_string(), "{error}");
    assert_eq!(std::fs::read(tight).unwrap(), bytes);
    let fade = dir.join("faded.wav");
    job["song"]["document"]["endSet"] = json!(true);
    job["wav"] = json!(fade);
    job["target_lufs"] = json!(-16.);
    job["ceiling_dbtp"] = json!(-1.);
    job["fade_in_seconds"] = json!(0.75);
    job["fade_out_seconds"] = json!(1.5);
    let receipt = work(&job);
    let faded = wav::read(&fade).unwrap();
    assert_eq!(receipt["ok"]["seconds"], 4.);
    assert_eq!(faded.left.len(), 4 * 48000);
    assert!(faded.left[0].abs() < 0.00001 && faded.left.last().unwrap().abs() < 0.00001);
    assert!(analysis::true_peak_db(&faded.left, &faded.right) <= -1.);
    std::fs::remove_dir_all(dir).unwrap();
}
