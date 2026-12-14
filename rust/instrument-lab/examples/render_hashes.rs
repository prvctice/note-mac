//! Fingerprints of what NOTE's shipped sounds render: every built-in,
//! signature, suite and kit definition playing a short phrase through the
//! app's engine path (`render_phrase`), and every shipped character
//! applied to the Rhodes at its default axes and the four corners. Prints
//! one line per render: its name and the FNV-1a hash of its samples' bits.
//! Run it before and after an engine change and diff the two outputs: a
//! change that must leave existing sounds alone prints the same lines.
//! The three retired sampled sounds exercise the sampler with generated test signals.
//! Nothing is played.
//!
//! `RENDER_DUMP=<dir>`: also writes each render's samples to
//! `<dir>/<line number>.f32` (the left channel then the right, f32 little
//! endian), for `null_test` to compare two builds sample by sample.
//!
//! ```text
//! cargo run --release --manifest-path rust/instrument-lab/Cargo.toml --example render_hashes
//! ```
#[path = "../../audio-assets/tests/support/piano_bank.rs"]
mod piano_bank;

use note_instrument::chain::{apply_character, ApplyMode, CHARACTERS};
use note_instrument_lab::{render_phrase, Definition, Options, Phrase};

const PHRASE: &str = r#"{"notes": [
  {"key": 48, "velocity": 0.7, "start": 0.0, "duration": 0.9},
  {"key": 55, "velocity": 0.55, "start": 0.0, "duration": 0.9},
  {"key": 64, "velocity": 0.6, "start": 0.05, "duration": 0.8},
  {"key": 72, "velocity": 0.9, "start": 0.5, "duration": 0.4},
  {"key": 38, "velocity": 0.8, "start": 0.6, "duration": 0.3},
  {"key": 42, "velocity": 0.5, "start": 0.75, "duration": 0.2}
], "tail": 0.6"#;

fn fnv(left: &[f32], right: &[f32]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for s in left.iter().chain(right) {
        for byte in s.to_bits().to_le_bytes() {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
    }
    hash
}

static LINE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

fn line(name: &str, json: &str, controls: &str) {
    let number = LINE.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
    let phrase = format!("{PHRASE}{controls}}}");
    let phrase = Phrase::from_json(&phrase).unwrap();
    let options = Options {
        samples: piano_bank::directory(),
        ..Default::default()
    };
    // The tonewheel's scanner and rotary cabinet live on its built-in bus.
    // A custom JSON plan cannot instantiate them.
    let definition = if name == "bundled organ" {
        Definition::from_arg("organ").expect("built-in Organ")
    } else {
        Definition::Json(json.to_owned())
    };
    match render_phrase(
        &definition,
        &phrase,
        &options,
    ) {
        Ok(r) => {
            if let Ok(dir) = std::env::var("RENDER_DUMP") {
                let bytes: Vec<u8> = r.audio.left.iter().chain(&r.audio.right).flat_map(|s| s.to_le_bytes()).collect();
                std::fs::write(format!("{dir}/{number:03}.f32"), bytes).unwrap();
            }
            println!(
                "{name:<48} {:016x} {}",
                fnv(&r.audio.left, &r.audio.right),
                r.audio.left.len()
            )
        }
        Err(e) => panic!("failed to render {name}: {e}"),
    }
}

fn main() {
    let mut definitions: Vec<(String, String)> = Vec::new();
    for (id, json) in note_instrument::BUNDLED {
        definitions.push((
            format!("bundled {id}"),
            json.replacen(
                &format!("\"id\": \"{id}\""),
                &format!("\"id\": \"{id}_hash\""),
                1,
            ),
        ));
    }
    for (id, json) in note_instrument::SIGNATURE {
        definitions.push((format!("signature {id}"), json.to_owned()));
    }
    for (id, json) in note_instrument::suite::SUITE {
        definitions.push((format!("suite {id}"), json.to_owned()));
    }
    for (id, json) in note_instrument::KITS {
        definitions.push((format!("kit {id}"), json.to_owned()));
    }
    for (name, json) in &definitions {
        line(name, json, "");
    }
    let rhodes = note_instrument::bundled("rhodes").unwrap().replacen(
        "\"id\": \"rhodes\"",
        "\"id\": \"rhodes_hash\"",
        1,
    );
    for (id, character) in CHARACTERS {
        let dressed = apply_character(&rhodes, character, ApplyMode::Replace).unwrap();
        let doc: serde_json::Value = serde_json::from_str(character).unwrap();
        let field = doc["field"].as_str().unwrap().to_owned();
        for (x, y) in [(-1.0, -1.0), (0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
            let controls = if x < 0.0 {
                String::new()
            } else {
                format!(r#", "controls": {{"{field}": {{"x": {x}, "y": {y}}}}}"#)
            };
            line(&format!("character {id} {x} {y}"), &dressed, &controls);
        }
    }
}
