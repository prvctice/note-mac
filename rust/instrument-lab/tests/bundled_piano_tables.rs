//! The version 3 stock Piano shipped the historical damper bake byte for
//! byte. The version 7 table includes the subsequent voicing and decay edits
//! documented in `docs/piano/LIVE.md`. Check the fields inherited from the
//! base and reproduce the historical bake from its recorded inputs.
use std::path::{Path, PathBuf};
use std::process::Command;

fn here(path: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(path)
}
fn bake(path: &str) -> PathBuf {
    here("data/piano-study/bake").join(path)
}
fn scratch(name: &str) -> PathBuf {
    let dir =
        std::env::temp_dir().join(format!("note-bundled-piano-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}
fn piano_study(args: &[&str], dir: &Path) {
    let status = Command::new(env!("CARGO_BIN_EXE_piano-study"))
        .args(args)
        .current_dir(dir)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .unwrap();
    assert!(status.success(), "piano-study {args:?}");
}

#[test]
fn the_shipped_tables_preserve_the_base_fields_and_read() {
    let shipped = std::fs::read(here("../instrument/tables/note-grand.json")).unwrap();
    let damper = std::fs::read(bake("off-plain-damper/tables.json")).unwrap();
    // The shipped tables are the damper bake with docs/piano/LIVE.md's
    // edits on top (`data/piano-study/live/*.mjs`: the onset law, the bass
    // level bias, the top keys' two stages, the hammer's contact, pass 6's
    // hammer grid, the damper felt's law). Those own each key's `rise_s`,
    // `delay_s`, `excitation`, `hammer`, its partials' levels, T60s and
    // mode gains, and its damper's felt rates (`damper.partials`,
    // `damper.body`); since section 27 the ring's levels (`body`) and the
    // knock's noise levels where the bake's were not the recording's; and
    // since pass 10's decay refit (`decay-apply.mjs
    // --fit3`) a fitted key's partials' modes (their count, detunes and
    // phases: the string's three components) and the image's per-mode pans
    // (each microphone's components); everything else is the bake's.
    let v: serde_json::Value = serde_json::from_slice(&shipped).unwrap();
    let d: serde_json::Value = serde_json::from_slice(&damper).unwrap();
    for f in ["format", "reference_velocity"] {
        assert_eq!(v[f], d[f], "{f}");
    }
    let (vk, dk) = (v["keys"].as_array().unwrap(), d["keys"].as_array().unwrap());
    assert_eq!(vk.len(), dk.len());
    for (a, b) in vk.iter().zip(dk) {
        let midi = &a["midi"];
        for (f, x) in a.as_object().unwrap() {
            if f == "knock" {
                // The knock's velocity law (knock-bake.mjs) is LIVE.md's,
                // and so are its noise bands' levels (section 27,
                // knock-top.mjs: C3's from 4 kHz); the rest of the knock is
                // the bake's.
                let mut x = x.clone();
                let mut y = b[f].clone();
                for v in [&mut x, &mut y] {
                    if let Some(o) = v.as_object_mut() {
                        o.remove("velocity_law");
                        if let Some(noise) = o.get_mut("noise").and_then(|n| n.as_array_mut()) {
                            for band in noise {
                                band[1] = serde_json::Value::Null;
                            }
                        }
                    }
                }
                assert_eq!(x, y, "key {midi}: knock is not the bake's");
            } else if f == "body" {
                // The ring's levels are LIVE.md's where the bake's were
                // not the recording's (section 27, ring-bound.mjs: C3's
                // 160 Hz ring was its "tom"); its modes, frequencies and
                // velocity terms are the bake's.
                let (ra, rb) = (x.as_array().unwrap(), b[f].as_array().unwrap());
                assert_eq!(ra.len(), rb.len(), "key {midi}: ring count");
                for (p, q) in ra.iter().zip(rb) {
                    let (mut p, mut q) = (p.clone(), q.clone());
                    p[1] = serde_json::Value::Null;
                    q[1] = serde_json::Value::Null;
                    assert_eq!(p, q, "key {midi}: ring entry is not the bake's");
                }
            } else if !["rise_s", "delay_s", "excitation", "hammer", "voicing", "strip", "strip_contact", "voicing_contact", "partials", "damper", "image"].contains(&f.as_str()) {
                assert_eq!(x, &b[f], "key {midi}: {f} is not the bake's");
            }
        }
        let (da, db) = (a["damper"].as_object().unwrap(), b["damper"].as_object().unwrap());
        assert_eq!(da.len(), db.len(), "key {midi}: damper fields");
        for (f, x) in da {
            if ["partials", "body"].contains(&f.as_str()) {
                let n = |v: &serde_json::Value| v.as_array().map(Vec::len);
                assert_eq!(n(x), n(&db[f]), "key {midi}: damper {f} count");
            } else {
                assert_eq!(x, &db[f], "key {midi}: damper {f} is not the bake's");
            }
        }
        let (pa, pb) = (a["partials"].as_array().unwrap(), b["partials"].as_array().unwrap());
        assert_eq!(pa.len(), pb.len(), "key {midi}: partial count");
        for (p, q) in pa.iter().zip(pb) {
            let (p, q) = (p.as_array().unwrap(), q.as_array().unwrap());
            // Frequency and velocity term (the modes are the decay refit's).
            let x = |v: &serde_json::Value| v.as_f64().unwrap();
            assert_eq!((x(&p[0]), x(&p[2])), (x(&q[0]), x(&q[2])), "key {midi}: partial");
        }
    }
    // The app's reader and the lab's are one.
    let (tables, roles) = note_instrument_lab::piano_fit::tables::from_json(&v).unwrap();
    assert_eq!(tables.keys().len(), 88);
    assert_eq!(roles.len(), 88);
    let bundled = note_instrument::piano_tables::prepare("note-grand").unwrap();
    assert_eq!(bundled.keys(), tables.keys());
}

#[test]
fn adding_dampers_reproduces_the_version_3_base() {
    let out = scratch("damper");
    let input = bake("off-plain/tables.json");
    piano_study(
        &[
            "damper",
            "--tables",
            input.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
        ],
        &out,
    );
    let rebaked = std::fs::read(out.join("tables.json")).unwrap();
    let historical = std::fs::read(bake("off-plain-damper/tables.json")).unwrap();
    assert!(
        rebaked == historical,
        "the damper bake differs from the version 3 base"
    );
    std::fs::remove_dir_all(out).unwrap();
}

/// Minutes in a release build:
/// `cargo test --release --test bundled_piano_tables -- --ignored`.
#[test]
#[ignore = "original fit requires external NOTE_PIANO_ASSETS"]
fn the_plain_bake_rebakes_from_its_inputs() {
    let out = scratch("fit");
    let dir = bake("");
    piano_study(
        &[
            "fit",
            "--analysis",
            "analysis.json",
            "--modes",
            "modes.json",
            "--character",
            "off",
            "--bass-levels",
            "off",
            "--damper",
            "off",
            "--out",
            out.to_str().unwrap(),
        ],
        &dir,
    );
    let read = |p: &Path| -> serde_json::Value {
        serde_json::from_slice(&std::fs::read(p).unwrap()).unwrap()
    };
    let rebaked = read(&out.join("tables.json"));
    let shipped = read(&bake("off-plain/tables.json"));
    // Key for key (source.analysis is the path given, PROVENANCE.md).
    assert_eq!(rebaked["keys"], shipped["keys"]);
    assert_eq!(
        std::fs::read(out.join("laws.json")).unwrap(),
        std::fs::read(bake("off-plain/laws.json")).unwrap()
    );
    std::fs::remove_dir_all(out).unwrap();
}
