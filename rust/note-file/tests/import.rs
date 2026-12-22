//! Packing and importing against the in-memory store: every collision
//! case of the import plan, a second import that reuses everything, and an
//! import stopped at every step that harms nothing and succeeds on retry.
mod common;
use common::*;
use note_file::{
    apply_import, inspect, plan_import, Action, Error, Memory, Place, Role, SongAction,
};
use serde_json::{json, Value};
use std::io::Cursor;

fn open(bytes: &[u8]) -> note_file::SongFile<Cursor<Vec<u8>>> {
    inspect(Cursor::new(bytes.to_vec())).unwrap()
}
fn action(plan: &note_file::Plan, role: Role) -> Vec<(String, String, Action)> {
    plan.items
        .iter()
        .filter(|i| i.role == role)
        .map(|i| (i.from.clone(), i.to.clone(), i.action))
        .collect()
}
fn take_id() -> String {
    format!("h{}", &note_file::hash::sha256(&take())[..16])
}
/// Import the packed song into `store` and keep it as a song (as the app
/// does with what the import gives back).
fn import(store: &mut Memory) -> (note_file::Plan, note_file::Imported) {
    let bytes = packed();
    let mut file = open(&bytes);
    let plan = plan_import(&file, store).unwrap();
    let imported = apply_import(&mut file, &plan, store).unwrap();
    if imported.song == SongAction::Add {
        let id = format!("song-{}", store.songs.len() + 1);
        store.songs.push((id, imported.document.clone()));
    }
    (plan, imported)
}

#[test]
fn the_packed_file_holds_the_song_and_everything_it_uses() {
    let bytes = packed();
    let mut file = open(&bytes);
    let m = &file.manifest;
    assert_eq!((m.title.as_str(), m.document_version), ("Night bus", 5));
    let paths: Vec<&str> = m.assets.iter().map(|a| a.path.as_str()).collect();
    let take_sha = note_file::hash::sha256(&take());
    assert_eq!(
        paths,
        [
            format!("audio/{take_sha}.json").as_str(),
            &format!("audio/{take_sha}.wav"),
            "characters/my-plate.json",
            "instruments/my-reed/definition.json",
            "instruments/my-reed/samples/a4.wav",
            &format!("samples/{}.wav", sample_hash()),
        ]
    );
    assert_eq!(file.document, song(), "the song exactly as stored");
    assert_eq!(file.verify().unwrap(), 6);
    let mut again = Vec::new();
    note_file::pack_song(&song(), &folder_a(), &about(), &mut again).unwrap();
    assert_eq!(again, bytes, "the same song packs to the same bytes");
}

#[test]
fn built_ins_missing_files_and_broken_library_items_are_not_packed() {
    let mut a = folder_a();
    a.files.remove(&Place::Take(TAKE.into()).key());
    a.put(
        &Place::Character(CHARACTER.into()),
        b"{\"not\": \"a character\"}".to_vec(),
    );
    let mut out = Vec::new();
    let packed = note_file::pack_song(&song(), &a, &about(), &mut out).unwrap();
    assert_eq!(packed.left_out, ["characters/my-plate.json"]);
    let roles: Vec<Role> = packed.manifest.assets.iter().map(|a| a.role).collect();
    assert_eq!(roles, [Role::Instrument, Role::Instrument, Role::Sample]);
    assert!(open(&out).document["sound"]["tracks"][1]["attitude"]["character"] == "worn-cassette");
}

#[test]
fn into_an_empty_folder_everything_installs_under_its_own_name() {
    let mut b = Memory::default();
    let (plan, imported) = import(&mut b);
    assert_eq!(
        action(&plan, Role::Instrument),
        [(INSTRUMENT.into(), INSTRUMENT.into(), Action::Install)]
    );
    assert_eq!(
        action(&plan, Role::Character),
        [(CHARACTER.into(), CHARACTER.into(), Action::Install)]
    );
    assert_eq!(
        action(&plan, Role::Take),
        [(TAKE.into(), take_id(), Action::Install)]
    );
    assert_eq!(imported.song, SongAction::Add);
    assert_eq!(
        imported.document["layers"][1]["audio"]["id"],
        json!(take_id())
    );
    assert_eq!(imported.document["instruments"][0], json!(INSTRUMENT));
    let a = folder_a();
    let key = |p: Place| p.key();
    assert_eq!(
        b.files[&key(instrument_place(INSTRUMENT, "definition.json"))],
        a.files[&key(instrument_place(INSTRUMENT, "definition.json"))]
    );
    assert_eq!(b.files[&key(Place::Take(take_id()))], take());
    let notes: Value = serde_json::from_slice(&b.files[&key(Place::TakeNotes(take_id()))]).unwrap();
    assert_eq!(
        (notes["id"].as_str(), notes["drift"].as_f64()),
        (Some(take_id().as_str()), Some(1.0))
    );
    assert_eq!(b.files[&key(Place::Sample(sample_hash()))], sample());
    assert!(!b.staging());
}

#[test]
fn a_second_import_reuses_everything_and_opens_the_same_song() {
    let mut b = Memory::default();
    import(&mut b);
    let before = b.files.clone();
    let (plan, imported) = import(&mut b);
    assert!(plan.reuses_everything());
    assert!(plan.items.iter().all(|i| i.action == Action::Reuse
        && (i.from == i.to || i.role == Role::Take || i.role == Role::TakeNotes)));
    assert_eq!(imported.song, SongAction::Existing("song-1".into()));
    assert_eq!((b.files, b.songs.len()), (before, 1), "nothing duplicated");
}

#[test]
fn a_different_instrument_under_the_same_id_installs_renamed() {
    let mut c = Memory::default();
    let theirs = definition(INSTRUMENT);
    c.put(
        &instrument_place(INSTRUMENT, "definition.json"),
        theirs.clone(),
    );
    c.put(
        &instrument_place(INSTRUMENT, "samples/a4.wav"),
        wav(48000, 12000, 220.0),
    );
    let (plan, imported) = import(&mut c);
    let renamed = format!("{INSTRUMENT}-2");
    assert_eq!(
        action(&plan, Role::Instrument),
        [(INSTRUMENT.into(), renamed.clone(), Action::Install)]
    );
    let doc = &imported.document;
    assert_eq!(doc["instruments"][0], json!(renamed));
    assert_eq!(
        doc["sound"]["tracks"][0]["attitude"]["character"],
        json!(renamed)
    );
    assert_eq!(
        doc["sound"]["tracks"][0]["controls"]["instrument"],
        json!(renamed)
    );
    let installed: Value =
        serde_json::from_slice(&c.files[&instrument_place(&renamed, "definition.json").key()])
            .unwrap();
    assert_eq!(installed["id"], json!(renamed));
    assert_eq!(
        c.files[&instrument_place(INSTRUMENT, "definition.json").key()],
        theirs,
        "theirs untouched"
    );
    // Again: the renamed copy is found identical and reused.
    let (plan, imported) = import(&mut c);
    assert_eq!(
        action(&plan, Role::Instrument),
        [(INSTRUMENT.into(), renamed.clone(), Action::Reuse)]
    );
    assert_eq!(imported.song, SongAction::Existing("song-1".into()));
    // With -2 taken by yet another instrument, it becomes -3.
    let mut d = Memory::default();
    for id in [INSTRUMENT.to_owned(), renamed] {
        d.put(&instrument_place(&id, "definition.json"), definition(&id));
    }
    let (plan, _) = import(&mut d);
    assert_eq!(
        action(&plan, Role::Instrument)[0].1,
        format!("{INSTRUMENT}-3")
    );
}

#[test]
fn a_renamed_instrument_keeps_its_envelope_and_other_instruments_keep_theirs() {
    let mut library = Memory::default();
    library.put(
        &instrument_place(INSTRUMENT, "definition.json"),
        b"different".to_vec(),
    );
    let mut file = open(&packed());
    file.document["mix"] =
        json!({"sounds":{"my-reed":{"attackMs":87},"my-reed-2":{"attackMs":22}}});
    let plan = plan_import(&file, &library).unwrap();
    let song = apply_import(&mut file, &plan, &mut library)
        .unwrap()
        .document;
    assert_eq!(song["instruments"][0], "my-reed-3");
    assert_eq!(
        song["mix"]["sounds"],
        json!({"my-reed-3":{"attackMs":87},"my-reed-2":{"attackMs":22}})
    );
}

#[test]
fn a_different_character_under_the_same_id_installs_renamed() {
    let mut c = Memory::default();
    c.put(
        &Place::Character(CHARACTER.into()),
        character(CHARACTER, 0.9),
    );
    let (plan, imported) = import(&mut c);
    let renamed = format!("{CHARACTER}-2");
    assert_eq!(
        action(&plan, Role::Character),
        [(CHARACTER.into(), renamed.clone(), Action::Install)]
    );
    assert_eq!(
        imported.document["sound"]["environment"]["character"],
        json!(renamed)
    );
    let doc: Value = serde_json::from_slice(&c.files[&Place::Character(renamed).key()]).unwrap();
    assert_eq!(doc["id"], json!(format!("{CHARACTER}-2")));
    // The same character already there is reused under its own name.
    let mut same = Memory::default();
    same.put(
        &Place::Character(CHARACTER.into()),
        character(CHARACTER, 0.5),
    );
    let (plan, _) = import(&mut same);
    assert_eq!(
        action(&plan, Role::Character),
        [(CHARACTER.into(), CHARACTER.into(), Action::Reuse)]
    );
}

#[test]
fn takes_and_samples_already_there_are_reused_and_a_clash_is_refused() {
    let mut c = Memory::default();
    c.put(&Place::Take(take_id()), take());
    c.put(
        &Place::TakeNotes(take_id()),
        b"{\"their\": \"notes\"}".to_vec(),
    );
    c.put(&Place::Sample(sample_hash()), sample());
    let (plan, _) = import(&mut c);
    assert_eq!(
        action(&plan, Role::Take),
        [(TAKE.into(), take_id(), Action::Reuse)]
    );
    assert_eq!(action(&plan, Role::TakeNotes)[0].2, Action::Reuse);
    assert_eq!(action(&plan, Role::Sample)[0].2, Action::Reuse);
    assert_eq!(
        c.files[&Place::TakeNotes(take_id()).key()],
        b"{\"their\": \"notes\"}",
        "notes kept"
    );
    // A different take under the content name: refused, nothing written.
    let mut clash = Memory::default();
    clash.put(&Place::Take(take_id()), wav(48000, 100, 100.0));
    let bytes = packed();
    let error = plan_import(&open(&bytes), &clash).unwrap_err();
    assert!(
        matches!(error, Error::Refused { ref reason, .. } if reason.contains("conflicts")),
        "{error}"
    );
}

#[test]
fn two_takes_with_the_same_bytes_install_once() {
    let mut a = folder_a();
    a.put(&Place::Take("take-2".into()), take());
    let mut doc = song();
    doc["layers"]
        .as_array_mut()
        .unwrap()
        .push(json!({"track": 1, "notes": [], "span": [4, 8], "audio": {"id": "take-2", "at": 4}}));
    let mut out = Vec::new();
    let packed = note_file::pack_song(&doc, &a, &about(), &mut out).unwrap();
    let sha = note_file::hash::sha256(&take());
    assert!(packed
        .manifest
        .assets
        .iter()
        .any(|x| x.path == format!("audio/{sha}-2.wav")));
    let mut b = Memory::default();
    let mut file = open(&out);
    let plan = plan_import(&file, &b).unwrap();
    let imported = apply_import(&mut file, &plan, &mut b).unwrap();
    assert_eq!(
        imported.document["layers"][1]["audio"]["id"],
        imported.document["layers"][2]["audio"]["id"]
    );
    assert_eq!(
        b.files
            .keys()
            .filter(|k| k.ends_with(".wav") && k.starts_with("audio/h"))
            .count(),
        1
    );
}

#[test]
fn an_import_stopped_at_any_step_changes_nothing_that_was_there_and_a_retry_succeeds() {
    // C: its own instrument under the song's id (so a renamed install),
    // and the song's sample already.
    let mut c = Memory::default();
    c.put(
        &instrument_place(INSTRUMENT, "definition.json"),
        definition(INSTRUMENT),
    );
    c.put(&Place::Sample(sample_hash()), sample());
    let original = c.files.clone();
    let mut clean = c.clone();
    let (_, expected) = import(&mut clean);
    let bytes = packed();
    let mut step = 0;
    loop {
        let mut store = c.clone();
        store.fail_at = Some(step);
        let mut file = open(&bytes);
        let plan = plan_import(&file, &store).unwrap();
        let Err(error) = apply_import(&mut file, &plan, &mut store) else {
            break;
        };
        assert!(error.to_string().contains("on purpose"), "{error}");
        for (key, bytes) in &original {
            assert_eq!(
                store.files.get(key),
                Some(bytes),
                "step {step}: {key} changed"
            );
        }
        for key in store.files.keys() {
            assert!(
                clean.files.contains_key(key),
                "step {step}: {key} is not what the import adds"
            );
        }
        // The retry, from a fresh plan.
        store.fail_at = None;
        let mut file = open(&bytes);
        let plan = plan_import(&file, &store).unwrap();
        let imported = apply_import(&mut file, &plan, &mut store).unwrap();
        assert_eq!(imported.document, expected.document, "step {step}");
        assert_eq!(store.files, clean.files, "step {step}");
        assert!(!store.staging());
        step += 1;
    }
    assert!(step > 8, "every step was tried ({step})");
}

#[test]
fn a_file_that_brings_what_the_song_does_not_use_is_refused() {
    let mut a = folder_a();
    a.put(
        &instrument_place("other", "definition.json"),
        definition("other"),
    );
    a.put(
        &instrument_place("other", "samples/a4.wav"),
        wav(48000, 4800, 440.0),
    );
    let mut doc = song();
    doc["instruments"][1] = json!("other");
    let mut out = Vec::new();
    note_file::pack_song(&doc, &a, &about(), &mut out).unwrap();
    // Point the document back at the first instrument only: "other" is
    // now an asset nothing uses.
    let mut archive = note_file::container::Archive::open(Cursor::new(out)).unwrap();
    let names: Vec<String> = archive.entries().iter().map(|e| e.name.clone()).collect();
    let mut items = Vec::new();
    for name in names {
        let (mut bytes, _) = if name.ends_with(".wav") {
            let mut v = Vec::new();
            archive.copy(&name, &mut v).unwrap();
            (v, String::new())
        } else {
            archive.read(&name).unwrap()
        };
        if name == "song.json" {
            bytes = serde_json::to_vec(&song()).unwrap();
        }
        items.push(note_file::container::Item {
            name,
            body: note_file::container::Body::Bytes(bytes),
        });
    }
    let mut forged = Vec::new();
    note_file::container::write(&mut forged, &items).unwrap();
    let error = inspect(Cursor::new(forged)).err().unwrap();
    assert!(
        matches!(&error, Error::Refused { entry, reason } if entry.starts_with("instruments/other/") && reason.contains("not used")),
        "{error}"
    );
}

#[test]
fn a_damaged_asset_is_refused_by_name() {
    let mut bytes = packed();
    // Flip one byte inside the take's audio (CRC and SHA no longer match).
    let take = take();
    let at = bytes
        .windows(64)
        .position(|w| w == &take[1000..1064])
        .unwrap();
    bytes[at] ^= 0xff;
    let mut file = open(&bytes);
    let error = file.verify().unwrap_err();
    assert!(
        matches!(&error, Error::Refused { entry, reason } if entry.starts_with("audio/") && reason.contains("damaged")),
        "{error}"
    );
    let plan = plan_import(&file, &Memory::default()).unwrap();
    let mut b = Memory::default();
    assert!(apply_import(&mut file, &plan, &mut b).is_err());
    assert!(b.files.is_empty(), "nothing installed");
}

#[test]
fn newer_files_and_songs_are_refused_as_newer() {
    let rewrite = |entry: &str, edit: &dyn Fn(&mut Value)| {
        let mut archive = note_file::container::Archive::open(Cursor::new(packed())).unwrap();
        let names: Vec<String> = archive.entries().iter().map(|e| e.name.clone()).collect();
        let mut items = Vec::new();
        for name in names {
            let mut bytes = Vec::new();
            archive.copy(&name, &mut bytes).unwrap();
            if name == entry {
                let mut v: Value = serde_json::from_slice(&bytes).unwrap();
                edit(&mut v);
                bytes = serde_json::to_vec(&v).unwrap();
            }
            items.push(note_file::container::Item {
                name,
                body: note_file::container::Body::Bytes(bytes),
            });
        }
        let mut out = Vec::new();
        note_file::container::write(&mut out, &items).unwrap();
        inspect(Cursor::new(out)).err()
    };
    assert_eq!(
        rewrite("manifest.json", &|m| m["format"] = json!("note.file/2")),
        Some(Error::Newer {
            what: "file".into()
        })
    );
    assert_eq!(
        rewrite("manifest.json", &|m| m["documentFormat"] =
            json!("note.song/99")),
        Some(Error::Newer {
            what: "song".into()
        })
    );
    let newer = rewrite("song.json", &|s| s["version"] = json!(99)).unwrap();
    assert_eq!(
        newer,
        Error::Newer {
            what: "song".into()
        }
    );
    assert!(newer.to_string().contains("newer NOTE"));
}

#[test]
fn a_stretched_takes_original_travels_with_the_song_and_keeps_its_link() {
    let original = wav(48000, 24000, 220.0);
    let mut a = folder_a();
    a.put(&Place::Take("take-7".into()), original.clone());
    a.put(&Place::TakeNotes("take-7".into()), take_notes("take-7"));
    let mut notes: Value = serde_json::from_slice(&take_notes(TAKE)).unwrap();
    notes["from"] = json!("take-7");
    notes["speed"] = json!(1.2);
    a.put(
        &Place::TakeNotes(TAKE.into()),
        serde_json::to_vec(&notes).unwrap(),
    );
    let mut bytes = Vec::new();
    note_file::pack_song(&song(), &a, &about(), &mut bytes).unwrap();
    let mut b = Memory::default();
    let mut file = open(&bytes);
    let plan = plan_import(&file, &b).unwrap();
    apply_import(&mut file, &plan, &mut b).unwrap();
    let kept = format!("h{}", &note_file::hash::sha256(&original)[..16]);
    assert_eq!(b.files[&Place::Take(kept.clone()).key()], original);
    let notes: Value =
        serde_json::from_slice(&b.files[&Place::TakeNotes(take_id()).key()]).unwrap();
    assert_eq!(notes["from"], json!(kept));
}
