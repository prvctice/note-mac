//! Drum kit files (`.notekit`): one of the person's kits with the samples
//! its pads play, opened and imported as a song file's samples are
//! (checked, named by hash, never copied twice), and refused when it is not
//! one.
mod common;
use common::*;
use note_core::drum_machine::{KitSound, PadSample};
use note_file::{
    apply_import, inspect, inspect_kit, kit_of, pack_kit, plan_import, Action, Error, Kind,
    Memory, Place, Role,
};
use std::io::Cursor;

/// A kit whose kick and snare pads play samples (`with_samples`), else
/// the stock kit's voices with a few controls moved.
fn sound(with_samples: bool) -> KitSound {
    let mut sound = KitSound::read(&serde_json::json!({"kit": "", "voices": []})).unwrap();
    sound.voices[0].level = 0.61;
    sound.voices[2].tune = 0.27;
    if with_samples {
        sound.voices[0].sample = PadSample::new(&sample_hash(), "Kick.wav");
        sound.voices[2].sample = PadSample::new(&second_hash(), "Snare.wav");
    }
    sound
}
fn second() -> Vec<u8> {
    wav(44100, 2205, 180.0)
}
fn second_hash() -> String {
    note_file::hash::sha256(&second())
}
/// Folder A with a second sample kept.
fn folder() -> Memory {
    let mut a = folder_a();
    a.put(&Place::Sample(second_hash()), second());
    a
}
fn packed(with_samples: bool) -> Vec<u8> {
    let mut out = Vec::new();
    pack_kit("Basement kit", &sound(with_samples), &folder(), &about(), &mut out).unwrap();
    out
}
/// Import kit file `bytes` into `store`: the kit, and how many files
/// were written.
fn import(bytes: &[u8], store: &mut Memory) -> (note_file::kinds::kit::Kit, usize) {
    let mut file = inspect_kit(Cursor::new(bytes.to_vec())).unwrap();
    file.verify().unwrap();
    let kit = kit_of(&file).unwrap().clone();
    let plan = plan_import(&file, store).unwrap();
    let done = apply_import(&mut file, &plan, store).unwrap();
    (kit, done.installed)
}

#[test]
fn a_kit_file_holds_its_samples_and_imports_them_once() {
    let bytes = packed(true);
    let file = inspect_kit(Cursor::new(bytes.clone())).unwrap();
    assert_eq!(file.manifest.kind, Kind::Kit);
    assert!(file.manifest.assets.iter().all(|a| a.role == Role::Sample));
    let mut paths: Vec<String> = file.manifest.assets.iter().map(|a| a.path.clone()).collect();
    paths.sort();
    let mut want = vec![
        format!("samples/{}.wav", sample_hash()),
        format!("samples/{}.wav", second_hash()),
    ];
    want.sort();
    assert_eq!(paths, want);
    let kit = kit_of(&file).unwrap();
    assert_eq!(kit.name, "Basement kit");
    assert_eq!(kit.sound, sound(true), "the sound, value for value");
    let mut again = Vec::new();
    pack_kit("Basement kit", &sound(true), &folder(), &about(), &mut again).unwrap();
    assert_eq!(again, bytes, "the same kit packs to the same bytes");
    // Into an empty data folder: both samples, byte for byte.
    let mut b = Memory::default();
    let (kit, written) = import(&bytes, &mut b);
    assert_eq!((kit.name.as_str(), written), ("Basement kit", 2));
    for hash in [sample_hash(), second_hash()] {
        let place = Place::Sample(hash).key();
        assert_eq!(b.files[&place], folder().files[&place]);
    }
    // Again: nothing written.
    let before = b.files.clone();
    let (_, written) = import(&bytes, &mut b);
    assert_eq!(written, 0, "the same file twice writes nothing");
    assert_eq!(b.files, before);
}

#[test]
fn a_kit_without_samples_is_its_document_alone() {
    let bytes = packed(false);
    let file = inspect_kit(Cursor::new(bytes.clone())).unwrap();
    assert!(file.manifest.assets.is_empty());
    assert_eq!(kit_of(&file).unwrap().sound, sound(false));
    let mut b = Memory::default();
    let (_, written) = import(&bytes, &mut b);
    assert_eq!(written, 0);
    assert!(b.files.is_empty());
}

/// A sample that came in a song file is the same sample a kit file
/// brings: the kit's import reuses it.
#[test]
fn a_kit_after_the_song_that_carried_its_samples_reuses_them() {
    let mut b = Memory::default();
    let mut song = inspect(Cursor::new(packed_song())).unwrap();
    let plan = plan_import(&song, &b).unwrap();
    apply_import(&mut song, &plan, &mut b).unwrap();
    assert!(b.files.contains_key(&Place::Sample(sample_hash()).key()));
    let bytes = packed(true);
    let file = inspect_kit(Cursor::new(bytes.clone())).unwrap();
    let plan = plan_import(&file, &b).unwrap();
    let kick = plan.items.iter().find(|p| p.from == sample_hash()).unwrap();
    assert_eq!(kick.action, Action::Reuse, "the song's kick is the kit's");
    let snare = plan.items.iter().find(|p| p.from == second_hash()).unwrap();
    assert_eq!(snare.action, Action::Install);
    let (_, written) = import(&bytes, &mut b);
    assert_eq!(written, 1, "only the sample the song did not have");
}
fn packed_song() -> Vec<u8> {
    common::packed()
}

#[track_caller]
fn refused(bytes: Vec<u8>, why: &str) {
    let mut store = Memory::default();
    let result = inspect_kit(Cursor::new(bytes)).and_then(|mut file| {
        file.verify()?;
        let plan = plan_import(&file, &store)?;
        apply_import(&mut file, &plan, &mut store).map(|_| ())
    });
    match result {
        Err(Error::Refused { entry, reason }) => {
            assert!(reason.contains(why), "{entry}: {reason}");
            assert!(!reason.contains('\n') && !entry.is_empty(), "{entry}: {reason}");
        }
        other => panic!("not refused for '{why}': {other:?}"),
    }
    assert!(store.files.is_empty(), "nothing was written");
}
/// Where entry `name`'s central directory record and local header are.
fn records(bytes: &[u8], name: &str) -> (usize, usize) {
    let (mut central, mut local) = (None, None);
    for at in 0..bytes.len().saturating_sub(46) {
        let sig = u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
        let offset = match sig {
            0x0201_4b50 => 46,
            0x0403_4b50 => 30,
            _ => continue,
        };
        let len_at = if offset == 46 { 28 } else { 26 };
        let len = u16::from_le_bytes(bytes[at + len_at..at + len_at + 2].try_into().unwrap()) as usize;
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

#[test]
fn a_damaged_kit_file_is_refused_and_nothing_is_written() {
    let bytes = packed(true);
    let name = format!("samples/{}.wav", sample_hash());
    let (_, local) = records(&bytes, &name);
    let mut damaged = bytes.clone();
    damaged[local + 30 + name.len() + 200] ^= 0x55;
    refused(damaged, "damaged");
    match inspect_kit(Cursor::new(b"not a zip at all".to_vec())) {
        Err(Error::Refused { reason, .. }) => assert!(!reason.is_empty() && !reason.contains('\n')),
        other => panic!("{:?}", other.err()),
    }
    // A song file is not a kit file, nor a kit file a song file.
    assert!(matches!(inspect_kit(Cursor::new(packed_song())), Err(Error::Refused { .. })));
    assert!(matches!(inspect(Cursor::new(bytes)), Err(Error::Refused { .. })));
}

#[test]
fn an_oversized_kit_document_is_refused_before_it_is_read() {
    let bytes = packed(true);
    let (central, _) = records(&bytes, "kit.json");
    let mut big = bytes.clone();
    let claim = (note_file::limits::MAX_JSON + 1) as u32;
    for at in [central + 20, central + 24] {
        big[at..at + 4].copy_from_slice(&claim.to_le_bytes());
    }
    refused(big, "at most");
}

#[test]
fn a_sample_name_that_climbs_out_is_refused() {
    let bytes = packed(true);
    let (from, to) = (b"samples/", b"../../x/");
    let mut evil = bytes.clone();
    let mut at = 0;
    while let Some(i) = evil[at..].windows(from.len()).position(|w| w == from) {
        evil[at + i..at + i + to.len()].copy_from_slice(to);
        at += i + to.len();
    }
    refused(evil, "'..'");
}

#[test]
fn a_newer_or_strange_kit_document_is_refused() {
    use note_file::kinds::kit::read;
    assert!(matches!(
        read(br#"{"format":"note.kit-file","version":2,"name":"X","sound":{"voices":[]}}"#),
        Err(Error::Newer { .. })
    ));
    for bad in [
        &br#"{"format":"note.kit-file","version":1,"sound":{"voices":[]}}"#[..],
        br#"{"format":"note.kit-file","version":1,"name":"X"}"#,
        br#"{"format":"note.song","version":1,"name":"X","sound":{"voices":[]}}"#,
        br#"[1, 2]"#,
    ] {
        assert!(matches!(read(bad), Err(Error::Refused { .. })), "{}", String::from_utf8_lossy(bad));
    }
    let ok = read(br#"{"format":"note.kit-file","version":1,"name":"  My  kit ","sound":{"voices":[]}}"#).unwrap();
    assert_eq!(ok.name, "My kit");
}
