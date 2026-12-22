//! Packing a song: the document and every file it uses that the data
//! folder holds, into one container. Each file is read twice, once to
//! measure it (length, CRC, SHA-256: the manifest comes before the files)
//! and once to copy it, so a long take is never held in memory.
//!
//! What the folder does not hold is left out and plays as it does now: a
//! take whose file is gone stays missing, a built-in stays built in. A
//! library instrument or character the app could not play either (it
//! fails the library's check) is left out too and named in
//! [`Packed::left_out`]: it plays the fallback here and will there.
use crate::container::{self, Body, Crc32, Item};
use crate::error::{Error, Result};
use crate::hash::Sha256;
use crate::kinds::song;
use crate::limits::MAX_JSON;
use crate::manifest::{clean_title, App, Asset, Kind, Manifest, Role};
use crate::store::{read_all, Place, Store};
use crate::validate;
use std::collections::BTreeMap;
use std::io::{Read, Write};

/// Who is packing, for the manifest.
#[derive(Clone, Debug)]
pub struct About {
    pub title: String,
    /// The app's version (shown when the file is inspected).
    pub app_version: String,
}

/// What a pack wrote.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Packed {
    pub manifest: Manifest,
    /// The file's length.
    pub bytes: u64,
    /// Library items the song names that were left out because they do
    /// not play (`instruments/<id>`, `characters/<id>.json`).
    pub left_out: Vec<String>,
}

struct Measured {
    bytes: u64,
    crc: u32,
    sha256: String,
}
fn measure(store: &dyn Store, place: &Place) -> Result<Option<Measured>> {
    let Some(mut reader) = store.open(place)? else {
        return Ok(None);
    };
    let (mut crc, mut sha, mut bytes) = (Crc32::new(), Sha256::new(), 0u64);
    let mut buffer = vec![0u8; 64 * 1024];
    loop {
        let n = reader
            .read(&mut buffer)
            .map_err(|e| Error::io(place.key(), e))?;
        if n == 0 {
            break;
        }
        crc.update(&buffer[..n]);
        sha.update(&buffer[..n]);
        bytes += n as u64;
    }
    Ok(Some(Measured {
        bytes,
        crc: crc.value(),
        sha256: sha.finish(),
    }))
}

/// The assets, each with where it is read from and how it measured.
struct Gathered {
    assets: BTreeMap<String, (Asset, Place, u32)>,
    left_out: Vec<String>,
}
impl Gathered {
    fn add(&mut self, path: String, role: Role, id: Option<&str>, place: Place, m: Measured) {
        let asset = Asset {
            path: path.clone(),
            role,
            id: id.map(str::to_owned),
            sha256: m.sha256,
            bytes: m.bytes,
        };
        self.assets.insert(path, (asset, place, m.crc));
    }
}

fn gather(document: &serde_json::Value, store: &dyn Store) -> Result<Gathered> {
    let refs = song::references(document);
    let mut out = Gathered {
        assets: BTreeMap::new(),
        left_out: Vec::new(),
    };
    let mut takes = refs.takes.clone();
    for id in &refs.takes {
        let notes = Place::TakeNotes(id.clone());
        if let Some(bytes) = read_all(store, &notes, MAX_JSON)? {
            takes.extend(song::source_take(&bytes));
        }
    }
    for id in &takes {
        let place = Place::Take(id.clone());
        let Some(take) = measure(store, &place)? else {
            continue;
        };
        let mut stem = take.sha256.clone();
        for n in 2.. {
            if !out.assets.contains_key(&format!("audio/{stem}.wav")) {
                break;
            }
            stem = format!("{}-{n}", take.sha256);
        }
        out.add(
            format!("audio/{stem}.wav"),
            Role::Take,
            Some(id),
            place,
            take,
        );
        let notes = Place::TakeNotes(id.clone());
        if let Some(m) = measure(store, &notes)? {
            out.add(
                format!("audio/{stem}.json"),
                Role::TakeNotes,
                Some(id),
                notes,
                m,
            );
        }
    }
    for hash in &refs.samples {
        let place = Place::Sample(hash.clone());
        match measure(store, &place)? {
            Some(m) if m.sha256 == *hash => {
                out.add(format!("samples/{hash}.wav"), Role::Sample, None, place, m)
            }
            Some(_) => out.left_out.push(place.key()),
            None => {}
        }
    }
    for id in &refs.instruments {
        let Some(files) = store.instrument_files(id)? else {
            continue;
        };
        let read = |file: &str| {
            let place = Place::Instrument {
                id: id.clone(),
                file: file.to_owned(),
            };
            read_all(store, &place, crate::limits::MAX_WAV)
        };
        if validate::instrument(id, &read).is_err() {
            out.left_out.push(format!("instruments/{id}"));
            continue;
        }
        for file in files {
            let place = Place::Instrument {
                id: id.clone(),
                file: file.clone(),
            };
            if let Some(m) = measure(store, &place)? {
                out.add(
                    format!("instruments/{id}/{file}"),
                    Role::Instrument,
                    Some(id),
                    place,
                    m,
                );
            }
        }
    }
    for id in &refs.characters {
        let place = Place::Character(id.clone());
        let Some(bytes) = read_all(store, &place, MAX_JSON)? else {
            continue;
        };
        if validate::character(id, &bytes).is_err() {
            out.left_out.push(place.key());
            continue;
        }
        let mut sha = Sha256::new();
        sha.update(&bytes);
        let m = Measured {
            bytes: bytes.len() as u64,
            crc: container::crc32(&bytes),
            sha256: sha.finish(),
        };
        out.add(
            format!("characters/{id}.json"),
            Role::Character,
            Some(id),
            place,
            m,
        );
    }
    Ok(out)
}

/// Pack `document` (a stored song, `bpm` and `mix` beside its music) with
/// everything it uses from `store` into `out`. The same song and files
/// always give the same bytes.
pub fn pack_song(
    document: &serde_json::Value,
    store: &dyn Store,
    about: &About,
    out: &mut dyn Write,
) -> Result<Packed> {
    let kind = Kind::Song;
    let version = song::check(document)?;
    let gathered = gather(document, store)?;
    let manifest = Manifest {
        kind,
        document_version: version,
        app: App {
            name: "NOTE".into(),
            version: clean_title(&about.app_version),
        },
        title: clean_title(&about.title),
        assets: gathered
            .assets
            .values()
            .map(|(asset, ..)| asset.clone())
            .collect(),
    };
    let mut items = vec![
        Item {
            name: "mimetype".into(),
            body: Body::Bytes(kind.mimetype().as_bytes().to_vec()),
        },
        Item {
            name: "manifest.json".into(),
            body: Body::Bytes(manifest.to_json()),
        },
        Item {
            name: kind.document().into(),
            body: Body::Bytes(serde_json::to_vec(document).map_err(|e| Error::io("song.json", e))?),
        },
    ];
    for (path, (asset, place, crc)) in gathered.assets {
        items.push(Item {
            name: path,
            body: Body::Stream {
                bytes: asset.bytes,
                crc,
                open: Box::new(move || {
                    store
                        .open(&place)
                        .map_err(std::io::Error::other)?
                        .ok_or_else(|| std::io::Error::other("is gone"))
                }),
            },
        });
    }
    let bytes = container::write(out, &items)?;
    Ok(Packed {
        manifest,
        bytes,
        left_out: gathered.left_out,
    })
}

/// Pack library instrument `id` (its folder whole, as a song file packs
/// the instruments it plays) into `out` as an instrument file
/// (`.noteinstrument`, [`crate::kinds::instrument`]). Refused when `id` is
/// not a library instrument (stock ones ship with every NOTE) or does not
/// pass the library's check.
pub fn pack_instrument(
    id: &str,
    store: &dyn Store,
    about: &About,
    out: &mut dyn Write,
) -> Result<Packed> {
    let kind = Kind::Instrument;
    let gathered = gather(&crate::kinds::instrument::carrier(id), store)?;
    if !gathered.left_out.is_empty() {
        return Err(Error::refused(
            format!("instruments/{id}"),
            "does not pass the library's check, so it cannot be saved as a file",
        ));
    }
    if gathered.assets.is_empty() {
        return Err(Error::refused(
            format!("instruments/{id}"),
            "is not an instrument in the library (stock instruments ship with every NOTE)",
        ));
    }
    let manifest = Manifest {
        kind,
        document_version: crate::kinds::instrument::VERSION,
        app: App {
            name: "NOTE".into(),
            version: clean_title(&about.app_version),
        },
        title: clean_title(&about.title),
        assets: gathered
            .assets
            .values()
            .map(|(asset, ..)| asset.clone())
            .collect(),
    };
    let mut items = vec![
        Item {
            name: "mimetype".into(),
            body: Body::Bytes(kind.mimetype().as_bytes().to_vec()),
        },
        Item {
            name: "manifest.json".into(),
            body: Body::Bytes(manifest.to_json()),
        },
        Item {
            name: kind.document().into(),
            body: Body::Bytes(
                serde_json::to_vec(&crate::kinds::instrument::document(id))
                    .map_err(|e| Error::io("instrument.json", e))?,
            ),
        },
    ];
    for (path, (asset, place, crc)) in gathered.assets {
        items.push(Item {
            name: path,
            body: Body::Stream {
                bytes: asset.bytes,
                crc,
                open: Box::new(move || {
                    store
                        .open(&place)
                        .map_err(std::io::Error::other)?
                        .ok_or_else(|| std::io::Error::other("is gone"))
                }),
            },
        });
    }
    let bytes = container::write(out, &items)?;
    Ok(Packed {
        manifest,
        bytes,
        left_out: Vec::new(),
    })
}

/// Pack drum kit `name` playing `sound` into `out` as a kit file
/// (`.notekit`, [`crate::kinds::kit`]): its document and every sample its
/// pads play that `store` holds. A sample the store does not hold (or whose
/// bytes no longer match its name) is left out and named in
/// [`Packed::left_out`]: its pad plays the stock kit's sound, here and
/// there. The same kit and samples always give the same bytes.
pub fn pack_kit(
    name: &str,
    sound: &note_core::drum_machine::KitSound,
    store: &dyn Store,
    about: &About,
    out: &mut dyn Write,
) -> Result<Packed> {
    let kind = Kind::Kit;
    let name = note_core::drum_machine::sanitize_name(name)
        .ok_or_else(|| Error::refused("kit.json", "does not name the kit"))?;
    let gathered = gather(&crate::kinds::kit::carrier(sound), store)?;
    let manifest = Manifest {
        kind,
        document_version: crate::kinds::kit::VERSION,
        app: App {
            name: "NOTE".into(),
            version: clean_title(&about.app_version),
        },
        title: clean_title(&about.title),
        assets: gathered
            .assets
            .values()
            .map(|(asset, ..)| asset.clone())
            .collect(),
    };
    let document = serde_json::to_vec(&crate::kinds::kit::document(&name, sound))
        .map_err(|e| Error::io("kit.json", e))?;
    if document.len() as u64 > MAX_JSON {
        return Err(Error::refused("kit.json", "is larger than a kit can be"));
    }
    let mut items = vec![
        Item {
            name: "mimetype".into(),
            body: Body::Bytes(kind.mimetype().as_bytes().to_vec()),
        },
        Item {
            name: "manifest.json".into(),
            body: Body::Bytes(manifest.to_json()),
        },
        Item {
            name: kind.document().into(),
            body: Body::Bytes(document),
        },
    ];
    for (path, (asset, place, crc)) in gathered.assets {
        items.push(Item {
            name: path,
            body: Body::Stream {
                bytes: asset.bytes,
                crc,
                open: Box::new(move || {
                    store
                        .open(&place)
                        .map_err(std::io::Error::other)?
                        .ok_or_else(|| std::io::Error::other("is gone"))
                }),
            },
        });
    }
    let bytes = container::write(out, &items)?;
    Ok(Packed {
        manifest,
        bytes,
        left_out: gathered.left_out,
    })
}
