//! Export MIDI on the desktop and on the web (docs/web/WEB-EXPORT.md).
//!
//! The song is `tests/web/fixtures/midi-export-song.json`: a document
//! loaded into the web song control (`note_core::web_control`), then page
//! messages (tempo, a track renamed, a track muted, a drum groove on a kit
//! that is not the default). The desktop exports it as its Export MIDI…
//! does (`bounce::document_midi`, with the stock suite installed in the
//! session's instrument set, the title the file's stem); its bytes are
//! `tests/web/fixtures/midi-export.mid`. `NOTE_WRITE_MIDI_FIXTURE=1` writes
//! that file (done once, before the MIDI code moved to `note_core`); every
//! other run holds the desktop to it, so the move left the desktop's bytes
//! as they were. The web's export (the same song control's `export_midi`)
//! must give the very same bytes; `tests/web/web-control.mjs` holds the
//! WebAssembly build to the same file.
use note_core::web_control::WebControl;
use note_native_audio::bounce;
use note_native_audio::control::Host;
use note_native_audio::render::Renderer;
use std::path::PathBuf;

fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/web/fixtures")
}
fn song() -> serde_json::Value {
    let text = std::fs::read_to_string(fixtures().join("midi-export-song.json")).unwrap();
    serde_json::from_str(&text).unwrap()
}
/// The fixture's song in a web song control, as the page would hold it.
fn control(song: &serde_json::Value) -> WebControl {
    let mut control = WebControl::new(0.0, song["selection"].as_str().unwrap()).unwrap();
    let document =
        note_core::loop_format::sanitize(&song["document"], note_core::config::TRACK_COUNT)
            .unwrap();
    assert!(control.load(document.into()).unwrap(), "the song loads");
    for message in song["messages"].as_array().unwrap() {
        control.at(0.0);
        control
            .message(message)
            .unwrap()
            .expect("a control message");
    }
    control
}
/// The desktop session's instrument set: the stock suite installed.
fn desktop_instruments() -> note_native_audio::control::Instruments {
    let (_renderer, port) = Renderer::new(48000).unwrap();
    let mut host = Host::interactive(port, 48000, None).unwrap();
    for (id, json) in note_native_audio::note_instrument::SUITE {
        host.put_instrument(id, json).unwrap();
    }
    host.instruments().clone()
}
fn desktop_bytes(song: &serde_json::Value) -> Vec<u8> {
    let mut web = control(song);
    let document = web.song_document().unwrap().expect("a song");
    let title = bounce::file_stem(song["name"].as_str().unwrap());
    bounce::document_midi(&document, web.tempo(), &desktop_instruments(), &title).unwrap()
}

#[test]
fn the_desktops_midi_export_of_the_fixture_song_is_unchanged() {
    let song = song();
    let bytes = desktop_bytes(&song);
    assert!(bytes.starts_with(b"MThd"));
    let path = fixtures().join("midi-export.mid");
    if std::env::var_os("NOTE_WRITE_MIDI_FIXTURE").is_some() {
        std::fs::write(&path, &bytes).unwrap();
        println!("wrote {} ({} bytes)", path.display(), bytes.len());
    }
    let pinned = std::fs::read(&path).expect("tests/web/fixtures/midi-export.mid");
    assert_eq!(bytes, pinned, "the desktop's MIDI export changed");
}

/// The names the page gives the export (the engine's stock instruments and
/// kits): the fixture's must be the desktop's own.
fn names(song: &serde_json::Value, key: &str) -> std::collections::BTreeMap<String, String> {
    song[key]
        .as_object()
        .unwrap()
        .iter()
        .map(|(id, name)| (id.clone(), name.as_str().unwrap().to_owned()))
        .collect()
}

#[test]
fn the_webs_midi_export_is_the_desktops_byte_for_byte() {
    let song = song();
    // The page's names are the stock definitions' and kits' own.
    let instruments = names(&song, "instruments");
    assert_eq!(
        instruments.len(),
        note_native_audio::note_instrument::SUITE.len()
    );
    for (id, json) in note_native_audio::note_instrument::SUITE {
        let compiled = note_native_audio::note_instrument::compile(json).unwrap();
        assert_eq!(instruments.get(id), Some(&compiled.metadata().name), "{id}");
    }
    let kits = names(&song, "kits");
    assert_eq!(kits.len(), note_web_session::drum_kits().len());
    for (id, name) in note_web_session::drum_kits() {
        assert_eq!(kits.get(id), Some(name), "{id}");
    }
    let mut web = control(&song);
    let (file, bytes) = web
        .export_midi(song["name"].as_str().unwrap(), &instruments, &kits)
        .unwrap();
    assert_eq!(file, "Night drive.mid");
    assert_eq!(
        bytes,
        desktop_bytes(&song),
        "the web's MIDI differs from the desktop's"
    );
    assert_eq!(
        bytes,
        std::fs::read(fixtures().join("midi-export.mid")).unwrap()
    );
}

#[test]
fn the_web_refuses_an_empty_song_and_a_pass_in_the_desktops_words() {
    let song = song();
    let none = std::collections::BTreeMap::new();
    let mut empty = WebControl::new(0.0, "note-piano").unwrap();
    assert_eq!(
        empty.export_midi("Song", &none, &none).unwrap_err(),
        "Record something before exporting."
    );
    let mut web = control(&song);
    web.at(0.0);
    web.message(&serde_json::json!({"type": "loop", "action": "record", "ticket": 9}))
        .unwrap();
    assert!(web.in_pass(), "recording");
    assert_eq!(
        web.export_midi("Song", &none, &none).unwrap_err(),
        "Stop recording before exporting."
    );
}
