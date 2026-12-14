//! The container: what it writes reads back exactly, the same input gives
//! the same bytes, and every archive that breaks a rule is refused, with
//! the entry named. The bad archives are built by hand here (the crate's
//! own writer cannot make them).
use note_file::container::{crc32, write, Archive, Body, Item};
use note_file::Error;
use std::io::Cursor;

/// One entry of a hand-built archive, every field open to abuse.
#[derive(Clone)]
struct Raw {
    name: Vec<u8>,
    data: Vec<u8>,
    method: u16,
    flags: u16,
    needed: u16,
    made_by: u16,
    attributes: u32,
    crc: Option<u32>,
    extra: Vec<u8>,
    /// Sizes the directory claims (default: the data's).
    claims: Option<u32>,
    /// Where the directory says the local header is (default: where it is).
    offset: Option<u32>,
}
fn raw(name: &str, data: &[u8]) -> Raw {
    Raw {
        name: name.as_bytes().to_vec(),
        data: data.to_vec(),
        method: 0,
        flags: 0x0800,
        needed: 20,
        made_by: 0x0314,
        attributes: 0o100644 << 16,
        crc: None,
        extra: Vec::new(),
        claims: None,
        offset: None,
    }
}
fn build(entries: &[Raw]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for e in entries {
        let crc = e.crc.unwrap_or_else(|| crc32(&e.data));
        let size = e.claims.unwrap_or(e.data.len() as u32);
        let offset = e.offset.unwrap_or(out.len() as u32);
        let header = |out: &mut Vec<u8>, central: bool| {
            out.extend_from_slice(
                &(if central { 0x0201_4b50u32 } else { 0x0403_4b50 }).to_le_bytes(),
            );
            if central {
                out.extend_from_slice(&e.made_by.to_le_bytes());
            }
            for v in [e.needed, e.flags, e.method, 0, 0x21] {
                out.extend_from_slice(&v.to_le_bytes());
            }
            for v in [crc, size, size] {
                out.extend_from_slice(&v.to_le_bytes());
            }
            out.extend_from_slice(&(e.name.len() as u16).to_le_bytes());
            out.extend_from_slice(&(e.extra.len() as u16).to_le_bytes());
            if central {
                for v in [0u16, 0, 0] {
                    out.extend_from_slice(&v.to_le_bytes());
                }
                out.extend_from_slice(&e.attributes.to_le_bytes());
                out.extend_from_slice(&offset.to_le_bytes());
            }
            out.extend_from_slice(&e.name);
            out.extend_from_slice(&e.extra);
        };
        header(&mut central, true);
        if e.offset.is_none() {
            header(&mut out, false);
            out.extend_from_slice(&e.data);
        }
    }
    let at = out.len() as u32;
    out.extend_from_slice(&central);
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    for v in [0u16, 0, entries.len() as u16, entries.len() as u16] {
        out.extend_from_slice(&v.to_le_bytes());
    }
    out.extend_from_slice(&(central.len() as u32).to_le_bytes());
    out.extend_from_slice(&at.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}
fn mimetype() -> Raw {
    raw("mimetype", b"application/vnd.note.song")
}
fn open(bytes: Vec<u8>) -> note_file::Result<Archive<Cursor<Vec<u8>>>> {
    Archive::open(Cursor::new(bytes))
}
/// `entries` (after a mimetype) are refused, naming `entry`, for a reason
/// containing `why`.
#[track_caller]
fn refused(entries: Vec<Raw>, entry: &str, why: &str) {
    let mut all = vec![mimetype()];
    all.extend(entries);
    match open(build(&all)) {
        Err(Error::Refused { entry: e, reason }) => {
            assert_eq!(e, entry, "{reason}");
            assert!(reason.contains(why), "{e}: {reason}");
        }
        Err(other) => panic!("refused as {other:?}, not for '{why}'"),
        Ok(_) => panic!("accepted an archive that should be refused for '{why}'"),
    }
}

fn items(take: &[u8]) -> Vec<Item<'_>> {
    vec![
        Item {
            name: "mimetype".into(),
            body: Body::Bytes(b"application/vnd.note.song".to_vec()),
        },
        Item {
            name: "song.json".into(),
            body: Body::Bytes(b"{\"version\":2}".to_vec()),
        },
        Item {
            name: "audio/abc.wav".into(),
            body: Body::Stream {
                bytes: take.len() as u64,
                crc: crc32(take),
                open: Box::new(move || Ok(Box::new(take) as Box<dyn std::io::Read>)),
            },
        },
    ]
}

#[test]
fn what_is_written_reads_back_and_the_same_input_gives_the_same_bytes() {
    let take: Vec<u8> = (0..200_000u32).map(|i| (i * 31 % 251) as u8).collect();
    let mut first = Vec::new();
    let length = write(&mut first, &items(&take)).unwrap();
    assert_eq!(length, first.len() as u64);
    let mut again = Vec::new();
    write(&mut again, &items(&take)).unwrap();
    assert_eq!(first, again, "deterministic");

    let mut archive = open(first).unwrap();
    let names: Vec<&str> = archive.entries().iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names, ["mimetype", "song.json", "audio/abc.wav"]);
    assert_eq!(archive.read("song.json").unwrap().0, b"{\"version\":2}");
    let mut copied = Vec::new();
    let sha = archive.copy("audio/abc.wav", &mut copied).unwrap();
    assert_eq!(copied, take);
    assert_eq!(sha, note_file::hash::sha256(&take));
}

#[test]
fn a_stream_that_changes_while_it_is_written_fails_the_write() {
    let take = vec![1u8; 1000];
    let changed = vec![2u8; 1000];
    let mut list = items(&take);
    list[2].body = Body::Stream {
        bytes: 1000,
        crc: crc32(&take),
        open: Box::new(|| Ok(Box::new(changed.as_slice()) as Box<dyn std::io::Read>)),
    };
    let error = write(&mut Vec::new(), &list).unwrap_err();
    assert!(error.to_string().contains("changed"), "{error}");
}

#[test]
fn the_writer_refuses_what_the_reader_would() {
    let mut list = items(&[]);
    list.push(Item {
        name: "../x.json".into(),
        body: Body::Bytes(vec![]),
    });
    assert!(
        matches!(write(&mut Vec::new(), &list), Err(Error::Refused { entry, .. }) if entry == "../x.json")
    );
    let mut list = items(&[]);
    list.remove(0);
    assert!(write(&mut Vec::new(), &list).is_err(), "mimetype first");
}

#[test]
fn every_rule_is_enforced_with_the_entry_named() {
    let song = |f: &dyn Fn(&mut Raw)| {
        let mut e = raw("song.json", b"{}");
        f(&mut e);
        e
    };
    refused(vec![song(&|e| e.method = 8)], "song.json", "compressed");
    refused(vec![song(&|e| e.flags |= 1)], "song.json", "encrypted");
    refused(
        vec![song(&|e| e.flags |= 8)],
        "song.json",
        "data descriptor",
    );
    refused(vec![raw("../song.json", b"{}")], "../song.json", "'..'");
    refused(
        vec![raw("audio/../../x.wav", b"")],
        "audio/../../x.wav",
        "'..'",
    );
    refused(vec![raw("/song.json", b"{}")], "/song.json", "absolute");
    refused(vec![raw("C:/song.json", b"{}")], "C:/song.json", "absolute");
    refused(vec![raw("audio\\x.wav", b"")], "audio\\x.wav", "backslash");
    refused(vec![raw("audio/", b"")], "audio/", "folder");
    refused(vec![raw("readme.txt", b"hi")], "readme.txt", "not a name");
    refused(
        vec![raw("song.json", b"{}"), raw("song.json", b"{}")],
        "song.json",
        "twice",
    );
    refused(
        vec![raw("audio/a.wav", b""), raw("audio/A.wav", b"")],
        "audio/A.wav",
        "twice",
    );
    refused(
        vec![song(&|e| e.attributes = 0o120777 << 16)],
        "song.json",
        "symbolic link",
    );
    refused(
        vec![song(&|e| e.attributes = 0o060644 << 16)],
        "song.json",
        "regular file",
    );
    refused(vec![song(&|e| e.attributes = 0x10)], "song.json", "folder");
    refused(
        vec![song(&|e| e.extra = vec![1, 0, 0, 0])],
        "song.json",
        "ZIP64",
    );
    refused(vec![song(&|e| e.needed = 45)], "song.json", "version");
    refused(vec![raw("mimetype", &[b'x'; 65])], "mimetype", "at most 64");
    let big = vec![b' '; (note_file::limits::MAX_JSON + 1) as usize];
    refused(
        vec![raw("characters/big.json", &big)],
        "characters/big.json",
        "at most",
    );
    // Two entries claiming 3 GiB each: over 4 GiB in all.
    let claim = |name: &str| {
        let mut e = raw(name, b"");
        e.claims = Some(3 << 30);
        e
    };
    refused(
        vec![claim("audio/a.wav"), claim("audio/b.wav")],
        "archive",
        "4 GiB",
    );
    // An entry whose local header sits inside another's content.
    let inner = build(&[raw("audio/b.wav", b"hidden")]);
    let local = inner[..30 + 11 + 6].to_vec();
    let outer = raw("audio/a.wav", &local);
    let mut hidden = raw("audio/b.wav", b"hidden");
    let start = build(&[mimetype()]).len() as u32 - 22 - 46 - 8;
    hidden.offset = Some(start + 30 + 11);
    refused(vec![outer, hidden], "audio/b.wav", "overlaps");
}

#[test]
fn a_bad_crc_is_found_when_the_entry_is_read() {
    let mut song = raw("song.json", b"{}");
    song.crc = Some(1234);
    let mut archive = open(build(&[mimetype(), song])).unwrap();
    let error = archive.read("song.json").unwrap_err();
    assert!(
        matches!(&error, Error::Refused { entry, reason } if entry == "song.json" && reason.contains("CRC")),
        "{error}"
    );
}

#[test]
fn archives_that_are_not_note_files_are_refused() {
    assert!(matches!(
        open(b"not a zip".to_vec()),
        Err(Error::Refused { .. })
    ));
    // The first entry must be the mimetype.
    let swapped = build(&[raw("song.json", b"{}"), mimetype()]);
    assert!(
        matches!(open(swapped), Err(Error::Refused { reason, .. }) if reason.contains("mimetype"))
    );
    // More than 4096 entries.
    let mut many = vec![mimetype()];
    many.extend((0..4096).map(|n| raw(&format!("instruments/x/f{n}.json"), b"")));
    assert!(
        matches!(open(build(&many)), Err(Error::Refused { reason, .. }) if reason.contains("4097 entries"))
    );
    // The end record announcing ZIP64.
    let mut zip64 = build(&[mimetype()]);
    let end = zip64.len() - 22;
    zip64[end + 8..end + 12].copy_from_slice(&[0xff; 4]);
    assert!(matches!(open(zip64), Err(Error::Refused { reason, .. }) if reason.contains("ZIP64")));
    // A ZIP64 end locator before the end record.
    let mut located = build(&[mimetype()]);
    let end = located.len() - 22;
    let mut locator = vec![0u8; 20];
    locator[..4].copy_from_slice(&0x0706_4b50u32.to_le_bytes());
    located.splice(end..end, locator);
    assert!(open(located).is_err());
}
