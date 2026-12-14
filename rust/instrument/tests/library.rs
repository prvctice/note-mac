//! The library contract (`note_instrument::library`): one plain-path rule
//! in the format, both schemas and every walker; one playability check
//! with its file and JSON path for every refusal; the link and depth rules.
//! Everything runs on temporary folders.
use note_instrument::library::{
    self, check, check_folder, Candidate, Limits, Memory, Rejection, PATH_PATTERN,
};
use note_instrument::{bundled, compile, compile_character, SCHEMA};
use serde_json::{json, Value};
use std::path::PathBuf;

const CHARACTER_SCHEMA: &str = include_str!("../schema/note.character-1.schema.json");

fn temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("note-library-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A 16-bit PCM WAV of `frames` frames of a quiet ramp.
fn wav(rate: u32, channels: u16, frames: usize) -> Vec<u8> {
    let data: Vec<u8> = (0..frames * usize::from(channels))
        .flat_map(|i| (((i % 200) as i16 - 100) * 50).to_le_bytes())
        .collect();
    let align = channels * 2;
    let mut b = Vec::new();
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&((36 + data.len()) as u32).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&channels.to_le_bytes());
    b.extend_from_slice(&rate.to_le_bytes());
    b.extend_from_slice(&(rate * u32::from(align)).to_le_bytes());
    b.extend_from_slice(&align.to_le_bytes());
    b.extend_from_slice(&16u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&(data.len() as u32).to_le_bytes());
    b.extend_from_slice(&data);
    b
}

fn zoned(id: &str, files: &[&str]) -> Value {
    let mut d: Value = serde_json::from_str(bundled("piano").unwrap()).unwrap();
    d["id"] = json!(id);
    d["name"] = json!("Zoned");
    let n = files.len().max(1);
    d["voice"]["sources"] = json!([{
        "type": "samples",
        "zones": files.iter().enumerate().map(|(i, file)| {
            let lo = i * 128 / n;
            let hi = (i + 1) * 128 / n - 1;
            json!({"file": file, "root_key": (lo + hi) / 2, "keys": {"lowest": lo, "highest": hi}})
        }).collect::<Vec<_>>()
    }]);
    d["voice"]["chain"] = json!([]);
    d
}

fn verdict(
    id: &str,
    def: &Value,
    files: &[(&str, &[u8])],
    limits: Limits,
) -> Result<library::Playable, Rejection> {
    let text = def.to_string();
    let candidate = Candidate {
        id,
        definition: Some(&text),
        attitude: None,
        environment: None,
    };
    let memory = Memory {
        files: files.to_vec(),
        base: None,
    };
    check(&candidate, &memory, limits)
}

#[test]
fn the_schemas_say_the_path_rule_the_format_applies() {
    let instrument: Value = serde_json::from_str(SCHEMA).unwrap();
    let zone =
        &instrument["$defs"]["sample_source"]["properties"]["zones"]["items"]["properties"]["file"];
    let zone = if zone.is_null() {
        // Wherever the zone item lives, find its "file" property.
        fn find(v: &Value) -> Option<&Value> {
            if let Some(f) = v.get("required").and_then(Value::as_array) {
                if f.iter().any(|x| x == "root_key") {
                    return v["properties"].get("file");
                }
            }
            match v {
                Value::Object(m) => m.values().find_map(find),
                Value::Array(a) => a.iter().find_map(find),
                _ => None,
            }
        }
        find(&instrument).expect("a zone item")
    } else {
        zone
    };
    assert_eq!(zone["pattern"], PATH_PATTERN, "zone file pattern");
    assert_eq!(zone["maxLength"], library::MAX_PATH);
    let impulse = &instrument["$defs"]["chain_impulse"]["properties"]["impulse"]["oneOf"][0]
        ["properties"]["path"];
    assert_eq!(impulse["pattern"], PATH_PATTERN, "impulse path pattern");
    assert_eq!(impulse["maxLength"], library::MAX_PATH);
    let character: Value = serde_json::from_str(CHARACTER_SCHEMA).unwrap();
    assert_eq!(
        character["$defs"]["chain_impulse"]["properties"]["impulse"]["oneOf"][0]["properties"]
            ["path"]["pattern"],
        PATH_PATTERN
    );
}

#[test]
fn zone_files_and_impulse_paths_follow_one_plain_rule() {
    // Zone files: hidden parts, dot parts and five-part paths are refused.
    for bad in [
        "samples/.x.wav",
        "samples/../x.wav",
        "./x.wav",
        "a/b/c/d/e.wav",
        "with space.wav",
    ] {
        let e = compile(&zoned("z", &[bad]).to_string()).unwrap_err();
        assert_eq!(e.path, "$.voice.sources[0].zones[0].file", "{bad}: {e}");
    }
    compile(&zoned("z", &["a/b/c/d.wav"]).to_string()).unwrap();
    // Impulse paths: the same rule (they took spaces, non-ASCII and hidden
    // names, up to 256 characters).
    let character = |path: &str| {
        let mut c: Value =
            serde_json::from_str(note_instrument::chain::character("cathedral").unwrap()).unwrap();
        c["id"] = json!("room");
        c["chain"] = json!([{"type": "reverb", "algorithm": "impulse", "impulse": {"path": path}}]);
        compile_character(&c.to_string())
    };
    for bad in [
        "my room.wav",
        "ünï.wav",
        ".room.wav",
        "rooms/../x.wav",
        "a/b/c/d/e.wav",
    ] {
        let e = character(bad).unwrap_err();
        assert_eq!(e.path, "$.chain[0].impulse.path", "{bad}: {e}");
    }
    character("rooms/room-ir.wav").unwrap();
    assert!(character(&format!("{}.wav", "r".repeat(197))).is_err());
}

#[test]
fn the_check_refuses_what_the_app_cannot_play_with_paths() {
    let tone = wav(48000, 1, 4800);
    // A copy of the built-in Grand: its bank set plays only as the Piano.
    let mut grand: Value = serde_json::from_str(bundled("piano").unwrap()).unwrap();
    grand["id"] = json!("my-grand");
    let r = verdict("my-grand", &grand, &[], Limits::DEFAULT).unwrap_err();
    assert_eq!(r.first().path.as_deref(), Some("$.voice.sources[0].set"));
    // A copy of the organ: no custom tonewheels live.
    let mut organ: Value = serde_json::from_str(bundled("organ").unwrap()).unwrap();
    organ["id"] = json!("my-organ");
    let r = verdict("my-organ", &organ, &[], Limits::DEFAULT).unwrap_err();
    assert_eq!(r.first().path.as_deref(), Some("$.voice"));
    // The id is the folder's name.
    let r = verdict(
        "folder",
        &zoned("other", &["a.wav"]),
        &[("a.wav", &tone)],
        Limits::DEFAULT,
    )
    .unwrap_err();
    assert_eq!(r.first().path.as_deref(), Some("$.id"));
    // A 64-character id is a valid folder.
    let long = format!("l{}", "o".repeat(63));
    verdict(
        &long,
        &zoned(&long, &["a.wav"]),
        &[("a.wav", &tone)],
        Limits::DEFAULT,
    )
    .unwrap();
    // Three channels; an overrun data chunk (incomplete); no audio.
    let three = wav(48000, 3, 100);
    let r = verdict(
        "t",
        &zoned("t", &["a.wav"]),
        &[("a.wav", &three)],
        Limits::DEFAULT,
    )
    .unwrap_err();
    assert!(r.first().message.contains("3 channels"), "{r}");
    assert_eq!(
        r.first().path.as_deref(),
        Some("$.voice.sources[0].zones[0].file")
    );
    let cut = &tone[..tone.len() - 10];
    let r = verdict(
        "t",
        &zoned("t", &["a.wav"]),
        &[("a.wav", cut)],
        Limits::DEFAULT,
    )
    .unwrap_err();
    assert!(r.incomplete, "{r}");
    // Missing files name every zone (up to eight).
    let r = verdict("t", &zoned("t", &["a.wav", "b.wav"]), &[], Limits::DEFAULT).unwrap_err();
    assert_eq!(r.issues.len(), 2);
    assert_eq!(r.issues[1].file, "b.wav");
}

#[test]
fn limits_are_held_at_the_worst_case_engine_rate() {
    // 84 s at 8 kHz: 8.06 M frames at 96 kHz, over the 8 M frame limit
    // there, though it fits at 48 kHz.
    let long = wav(8000, 1, 8000 * 84);
    let def = zoned("long", &["a.wav"]);
    let r = verdict("long", &def, &[("a.wav", &long)], Limits::DEFAULT).unwrap_err();
    assert!(r.first().message.contains("96000 Hz"), "{r}");
    let at_48k = Limits {
        rate: 48000,
        ..Limits::DEFAULT
    };
    verdict("long", &def, &[("a.wav", &long)], at_48k).unwrap();
    // An engine faster than the worst case is held to its own rate.
    assert_eq!(Limits::for_engine(48000, 1).rate, 96000);
    assert_eq!(Limits::for_engine(192000, 1).rate, 192000);
    // The memory budget too: 1 s stereo at 48 kHz needs 768,000 bytes at
    // 96 kHz.
    let one = wav(48000, 2, 48000);
    let tight = Limits {
        rate: 96000,
        instrument_bytes: 1_000_000,
    };
    let def = zoned("two", &["a.wav", "b.wav"]);
    let r = verdict("two", &def, &[("a.wav", &one), ("b.wav", &one)], tight).unwrap_err();
    assert_eq!(r.first().file, "b.wav");
    assert!(r.first().message.contains("memory budget"), "{r}");
}

#[test]
fn impulse_files_are_checked_and_named_by_their_json_path() {
    let tone = wav(48000, 1, 4800);
    let mut def = zoned("roomy", &["a.wav"]);
    def["environment"] = json!({"chain": [{"type": "reverb", "algorithm": "impulse",
                                           "impulse": {"path": "rooms/ir.wav"}}]});
    let r = verdict("roomy", &def, &[("a.wav", &tone)], Limits::DEFAULT).unwrap_err();
    assert_eq!(r.first().file, "rooms/ir.wav");
    assert_eq!(
        r.first().path.as_deref(),
        Some("$.environment.chain[0].impulse.path")
    );
    let ir: Vec<u8> = wav(44100, 2, 4410);
    let ok = verdict(
        "roomy",
        &def,
        &[("a.wav", &tone), ("rooms/ir.wav", &ir)],
        Limits::DEFAULT,
    )
    .unwrap();
    assert_eq!(ok.impulses, ["rooms/ir.wav"]);
    // A silent response is the chain's refusal, still at its path.
    let silent = {
        let mut w = wav(44100, 1, 100);
        let n = w.len();
        w[44..n].fill(0);
        w
    };
    let r = verdict(
        "roomy",
        &def,
        &[("a.wav", &tone), ("rooms/ir.wav", &silent)],
        Limits::DEFAULT,
    )
    .unwrap_err();
    assert_eq!(
        r.first().path.as_deref(),
        Some("$.environment.chain[0].impulse.path"),
        "{r}"
    );
}

#[test]
fn standalone_characters_need_no_files_and_their_own_ids() {
    let plate = note_instrument::chain::character("seventies-plate").unwrap();
    let e = library::check_character("seventies-plate.json", plate).unwrap_err();
    assert!(e.message.contains("shipped"), "{e}");
    let mut mine: Value = serde_json::from_str(plate).unwrap();
    mine["id"] = json!("mine");
    library::check_character("mine.json", &mine.to_string()).unwrap();
    assert_eq!(
        library::check_character("other.json", &mine.to_string())
            .unwrap_err()
            .path
            .as_deref(),
        Some("$.id")
    );
    mine["chain"] =
        json!([{"type": "reverb", "algorithm": "impulse", "impulse": {"path": "ir.wav"}}]);
    let e = library::check_character("mine.json", &mine.to_string()).unwrap_err();
    assert_eq!(e.path.as_deref(), Some("$.chain[0].impulse.path"));
}

#[test]
fn folders_walk_to_the_path_depth_and_links_follow_one_rule() {
    let dir = temp("walk");
    let folder = dir.join("walked");
    for f in [
        "a/b/c/four.wav",
        "a/b/c/d/five.wav",
        ".hidden/x.wav",
        "keep.tmp/x.wav",
        "a/.x.wav",
        "a/x.wav.tmp",
    ] {
        let path = folder.join(f);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, b"x").unwrap();
    }
    let seen: Vec<String> = library::walk(&folder).into_iter().map(|f| f.path).collect();
    assert_eq!(seen, ["a/b/c/four.wav", "keep.tmp/x.wav"]);
    #[cfg(unix)]
    {
        // An instrument folder may be a link (another drive); it plays.
        let real = dir.join("drive/linked");
        std::fs::create_dir_all(real.join("samples")).unwrap();
        std::fs::write(real.join("samples/a.wav"), wav(48000, 1, 4800)).unwrap();
        std::fs::write(
            real.join("definition.json"),
            zoned("linked", &["samples/a.wav"]).to_string(),
        )
        .unwrap();
        let instruments = dir.join("instruments");
        std::fs::create_dir_all(&instruments).unwrap();
        std::os::unix::fs::symlink(&real, instruments.join("linked")).unwrap();
        let listed = library::instrument_folders(&instruments);
        assert_eq!(listed.len(), 1);
        check_folder(&listed[0].1, Limits::DEFAULT).unwrap();
        // A link inside an instrument folder is refused.
        std::fs::rename(real.join("samples/a.wav"), dir.join("a.wav")).unwrap();
        std::os::unix::fs::symlink(dir.join("a.wav"), real.join("samples/a.wav")).unwrap();
        let r = check_folder(&listed[0].1, Limits::DEFAULT).unwrap_err();
        assert!(r.first().message.contains("symbolic link"), "{r}");
        assert!(library::walk(&real)
            .iter()
            .all(|f| f.path != "samples/a.wav"));
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// The signature instruments' ids, and their fields' character ids, are
/// reserved in the user's library; the signature characters are valid
/// standalone characters of their field.
#[test]
fn signature_ids_are_reserved_and_their_characters_compile() {
    use note_instrument::library::check_character;
    for (id, _) in note_instrument::SIGNATURE {
        assert!(note_instrument::is_signature_id(id));
    }
    let documents = note_instrument::signature_characters();
    assert_eq!(documents.len(), 8, "an attitude and an environment each");
    for document in &documents {
        let compiled = note_instrument::chain::compile_character_value(document).unwrap();
        assert!(note_instrument::is_signature_id(&compiled.id));
        let file = format!("{}.json", compiled.id);
        let error = check_character(&file, &document.to_string()).unwrap_err();
        assert!(error.message.contains("signature"), "{}", error.message);
    }
}
