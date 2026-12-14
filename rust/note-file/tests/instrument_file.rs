//! Instrument files (`.noteinstrument`): one library instrument packed
//! whole, opened and imported as a song file's instruments are (checked,
//! never overwriting), and refused when it is not one.
mod common;
use common::*;
use note_file::{
    apply_import, inspect, inspect_instrument, instrument_id, pack_instrument, plan_import, Error,
    Kind, Memory, Place, Role,
};
use std::io::Cursor;

fn packed(id: &str) -> Vec<u8> {
    let mut out = Vec::new();
    pack_instrument(id, &folder_a(), &about(), &mut out).unwrap();
    out
}
fn import(bytes: &[u8], store: &mut Memory) -> String {
    let mut file = inspect_instrument(Cursor::new(bytes.to_vec())).unwrap();
    let plan = plan_import(&file, store).unwrap();
    let imported = apply_import(&mut file, &plan, store).unwrap();
    instrument_id(&imported.document).unwrap()
}

#[test]
fn an_instrument_file_holds_its_folder_and_imports_whole_without_overwriting() {
    let bytes = packed("my-reed");
    let file = inspect_instrument(Cursor::new(bytes.clone())).unwrap();
    assert_eq!(file.manifest.kind, Kind::Instrument);
    let paths: Vec<&str> = file
        .manifest
        .assets
        .iter()
        .map(|a| a.path.as_str())
        .collect();
    assert_eq!(
        paths,
        [
            "instruments/my-reed/definition.json",
            "instruments/my-reed/samples/a4.wav"
        ]
    );
    assert!(file
        .manifest
        .assets
        .iter()
        .all(|a| a.role == Role::Instrument));
    let mut again = Vec::new();
    pack_instrument("my-reed", &folder_a(), &about(), &mut again).unwrap();
    assert_eq!(again, bytes, "the same instrument packs to the same bytes");
    // Into an empty library: under its own id, its files byte for byte.
    let mut b = Memory::default();
    assert_eq!(import(&bytes, &mut b), "my-reed");
    let a = folder_a();
    for file in ["definition.json", "samples/a4.wav"] {
        let place = Place::Instrument {
            id: "my-reed".into(),
            file: file.into(),
        };
        assert_eq!(b.files[&place.key()], a.files[&place.key()], "{file}");
    }
    // Again: the same instrument is reused, nothing is added.
    let before = b.files.len();
    assert_eq!(import(&bytes, &mut b), "my-reed");
    assert_eq!(b.files.len(), before);
    // Into a library whose my-reed is another instrument: kept, and this
    // one arrives as my-reed-2.
    let mut c = Memory::default();
    let other = Place::Instrument {
        id: "my-reed".into(),
        file: "definition.json".into(),
    };
    let mut theirs: serde_json::Value = serde_json::from_slice(&a.files[&other.key()]).unwrap();
    theirs["name"] = "Their reed".into();
    c.put(&other, serde_json::to_vec(&theirs).unwrap());
    c.put(
        &Place::Instrument {
            id: "my-reed".into(),
            file: "samples/a4.wav".into(),
        },
        a.files[&Place::Instrument {
            id: "my-reed".into(),
            file: "samples/a4.wav".into(),
        }
        .key()]
            .clone(),
    );
    assert_eq!(import(&bytes, &mut c), "my-reed-2");
    assert_eq!(
        c.files[&other.key()],
        serde_json::to_vec(&theirs).unwrap(),
        "theirs untouched"
    );
}

#[test]
fn only_a_library_instrument_packs_and_a_file_opens_as_its_own_kind() {
    let mut out = Vec::new();
    let error = pack_instrument("note-piano", &folder_a(), &about(), &mut out).unwrap_err();
    assert!(
        matches!(error, Error::Refused { ref reason, .. } if reason.contains("not an instrument in the library")),
        "{error}"
    );
    let bytes = packed("my-reed");
    assert!(
        inspect(Cursor::new(bytes.clone())).is_err(),
        "an instrument file is not a song file"
    );
    let mut song = Vec::new();
    note_file::pack_song(&common::song(), &folder_a(), &about(), &mut song).unwrap();
    assert!(
        inspect_instrument(Cursor::new(song)).is_err(),
        "a song file is not an instrument file"
    );
}

/// A synthesized instrument (no recordings): its definition alone.
fn synthesized(id: &str) -> Vec<u8> {
    let mut doc: serde_json::Value =
        serde_json::from_str(note_instrument::bundled("rhodes").unwrap()).unwrap();
    doc["id"] = id.into();
    doc["name"] = "My tines".into();
    serde_json::to_vec_pretty(&doc).unwrap()
}

#[test]
fn an_instrument_without_recordings_is_one_definition_and_imports_the_same() {
    let mut a = Memory::default();
    a.put(
        &instrument_place("my-tines", "definition.json"),
        synthesized("my-tines"),
    );
    let mut bytes = Vec::new();
    pack_instrument("my-tines", &a, &about(), &mut bytes).unwrap();
    let file = inspect_instrument(Cursor::new(bytes.clone())).unwrap();
    let paths: Vec<&str> = file
        .manifest
        .assets
        .iter()
        .map(|x| x.path.as_str())
        .collect();
    assert_eq!(paths, ["instruments/my-tines/definition.json"]);
    let mut b = Memory::default();
    assert_eq!(import(&bytes, &mut b), "my-tines");
    let place = instrument_place("my-tines", "definition.json").key();
    assert_eq!(b.files[&place], a.files[&place]);
    assert_eq!(b.files.len(), 1, "nothing else is written");
}

/// Where entry `name`'s central directory record and local header are.
fn records(bytes: &[u8], name: &str) -> (usize, usize) {
    let (mut central, mut local) = (None, None);
    for at in 0..bytes.len().saturating_sub(46) {
        let sig = u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
        let (offset, sig_ok) = match sig {
            0x0201_4b50 => (46, true),
            0x0403_4b50 => (30, true),
            _ => (0, false),
        };
        if !sig_ok {
            continue;
        }
        let len_at = if offset == 46 { 28 } else { 26 };
        let len =
            u16::from_le_bytes(bytes[at + len_at..at + len_at + 2].try_into().unwrap()) as usize;
        if bytes.get(at + offset..at + offset + len) == Some(name.as_bytes()) {
            if offset == 46 {
                central = Some(at)
            } else {
                local = Some(at)
            }
        }
    }
    (central.unwrap(), local.unwrap())
}
#[track_caller]
fn refused_plainly(bytes: Vec<u8>, why: &str) {
    let mut store = Memory::default();
    let result = inspect_instrument(Cursor::new(bytes)).and_then(|mut file| {
        file.verify()?;
        let plan = plan_import(&file, &store)?;
        apply_import(&mut file, &plan, &mut store).map(|_| ())
    });
    match result {
        Err(Error::Refused { entry, reason }) => {
            assert!(reason.contains(why), "{entry}: {reason}");
            assert!(
                !reason.contains('\n') && !entry.is_empty(),
                "{entry}: {reason}"
            );
        }
        other => panic!("not refused for '{why}': {other:?}"),
    }
    assert!(store.files.is_empty(), "nothing was written");
}

#[test]
fn a_damaged_file_is_refused_in_plain_words_and_nothing_is_written() {
    let bytes = packed("my-reed");
    let (_, local) = records(&bytes, "instruments/my-reed/samples/a4.wav");
    let mut damaged = bytes.clone();
    damaged[local + 30 + 34 + 200] ^= 0x55;
    refused_plainly(damaged, "damaged");
    // Not a NOTE file at all.
    match inspect_instrument(Cursor::new(b"not a zip at all".to_vec())) {
        Err(Error::Refused { reason, .. }) => assert!(!reason.is_empty() && !reason.contains('\n')),
        other => panic!("{:?}", other.err()),
    }
}

#[test]
fn an_oversized_entry_is_refused_before_it_is_read() {
    let bytes = packed("my-reed");
    let name = "instruments/my-reed/definition.json";
    let (central, _) = records(&bytes, name);
    let mut big = bytes.clone();
    let claim = (note_file::limits::MAX_JSON + 1) as u32;
    for at in [central + 20, central + 24] {
        big[at..at + 4].copy_from_slice(&claim.to_le_bytes());
    }
    refused_plainly(big, "at most");
}

#[test]
fn a_name_that_climbs_out_of_its_folder_is_refused() {
    let bytes = packed("my-reed");
    let from = b"samples/a4.wav";
    let to = b"../../../a.wav";
    assert_eq!(from.len(), to.len());
    let mut evil = bytes.clone();
    let mut at = 0;
    while let Some(i) = evil[at..].windows(from.len()).position(|w| w == from) {
        evil[at + i..at + i + to.len()].copy_from_slice(to);
        at += i + to.len();
    }
    refused_plainly(evil, "'..'");
    // An id that is not a plain id is refused too (the document names it).
    assert!(note_file::kinds::instrument::read(
        br#"{"format":"note.instrument-file","version":1,"id":"../x"}"#
    )
    .is_err());
    assert!(matches!(
        note_file::kinds::instrument::read(
            br#"{"format":"note.instrument-file","version":9,"id":"x"}"#
        ),
        Err(Error::Newer { .. })
    ));
}
