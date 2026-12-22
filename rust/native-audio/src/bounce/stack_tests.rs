//! The export's stack. The app exports on a thread of its own (an ordinary
//! 2 MiB Rust thread, `note-export`), and debug builds keep every temporary
//! in its own stack slot, so a large value moved by value through the
//! export's preparation (the renderer, its click route, the host) costs its
//! size again in every frame it passes. A whole export, preparation to the
//! file's finish, must fit a quarter of that in debug and far less in
//! release; the types that travel by value stay small (their bulk on the
//! heap, allocated when they are built, never on the audio thread).
use super::rack_tests::racked;
use super::tests::{fixture, scratch, with_drums};
use super::*;
use crate::control::Host;
use crate::stack_paint::on_stack;
use std::fs;

/// The whole export's stack, thread start included. Measured on this song:
/// 675 KiB unoptimized (2207 KiB before the fix, past the export thread's
/// 2 MiB) and 224 KiB in release (755 KiB before). What remains is single
/// constructions (the instrument engine with its inline voice slots, the
/// Piano's resonator voices of about 40 KiB each, the mixer), each paid
/// once, no longer multiplied by every layer it passes through. Unoptimized
/// gets half the export thread.
#[cfg(debug_assertions)]
const BUDGET: usize = 1024 * 1024;
#[cfg(not(debug_assertions))]
const BUDGET: usize = 320 * 1024;

/// A song with every part the export prepares: a note track and an audio
/// track with attitudes, the song's environment, the drums and racks on
/// two tracks and the master, written out as a 24-bit WAV.
#[test]
fn a_whole_export_fits_a_small_thread_stack() {
    let dir = scratch("stack");
    let (mut song, setup) = fixture(&dir, 2);
    with_drums(&mut song);
    let song = racked(&song);
    let path = dir.join("song.wav");
    let target = path.clone();
    let (rendered, used) = on_stack("note-export-stack-budget", BUDGET, move || {
        write_audio_stoppable(
            song,
            &setup,
            Codec::Wav(Format::Pcm24),
            &target,
            None,
            &mut |_| {},
        )
        .map(|r| r.frames)
    });
    assert!(rendered.unwrap() > 0, "the export rendered");
    assert!(path.is_file(), "the file is there");
    if let Some(used) = used {
        eprintln!(
            "export stack high-water: {} KiB of {} KiB",
            used / 1024,
            BUDGET / 1024
        );
        assert!(used < BUDGET, "{used} bytes of {BUDGET}");
    }
    fs::remove_dir_all(dir).unwrap();
}

/// The stems export (its own `note-export-stems` thread, an ordinary 2 MiB
/// one) prepares and renders the same bounce once per stem, one after
/// another, so it keeps to the same budget as a single export.
#[test]
fn a_stems_export_fits_the_same_stack() {
    let dir = scratch("stack-stems");
    let (mut song, setup) = fixture(&dir, 2);
    with_drums(&mut song);
    let song = racked(&song);
    let folder = dir.join("Song stems");
    let target = folder.clone();
    let (written, used) = on_stack("note-export-stems-stack-budget", BUDGET, move || {
        super::stems::write_stems(
            song,
            &setup,
            Format::Pcm24,
            "Song",
            &target,
            None,
            &mut |_, _| {},
        )
        .map(|s| s.strips.len())
    });
    assert!(written.unwrap() > 0, "the stems were written");
    assert!(folder.is_dir(), "the folder is there");
    if let Some(used) = used {
        eprintln!(
            "stems stack high-water: {} KiB of {} KiB",
            used / 1024,
            BUDGET / 1024
        );
        assert!(used < BUDGET, "{used} bytes of {BUDGET}");
    }
    fs::remove_dir_all(dir).unwrap();
}

/// An export whose tracks play library pianos (the stock Piano's voice
/// under the player's own ids, loaded from the library folder: the
/// resonator voices, about 40 KiB each, built on the heap) keeps to the
/// same budget.
#[test]
fn a_library_piano_export_fits_the_same_stack() {
    let dir = scratch("stack-library-piano");
    let (mut song, mut setup) = fixture(&dir, 2);
    for id in ["lib-grand-a", "lib-grand-b"] {
        let mut doc: serde_json::Value =
            serde_json::from_str(note_instrument::suite("note-piano").unwrap()).unwrap();
        doc["id"] = id.into();
        let folder = dir.join("library").join("instruments").join(id);
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("definition.json"), doc.to_string()).unwrap();
    }
    setup.library = Some(crate::library::Paths::at(dir.join("library")));
    with_drums(&mut song);
    let mut song = racked(&song);
    // (Set last: the fixture's racked copy names no instruments.)
    song.document.instruments[0] = Some("lib-grand-a".into());
    // The export plays it (not a fallback): the resonator family.
    let mut check = Bounce::prepare(song.clone(), &setup).unwrap();
    let family = check.host.instruments().read(|set| {
        set.custom("lib-grand-a").map(|c| format!("{:?}", c.compiled().family()))
    });
    assert_eq!(family.as_deref(), Some("Resonator"));
    assert_eq!(check.host.track_instrument(0).unwrap().id(), "lib-grand-a");
    drop(check);
    let path = dir.join("song.wav");
    let target = path.clone();
    let (rendered, used) = on_stack("note-export-stack-budget", BUDGET, move || {
        write_audio_stoppable(song, &setup, Codec::Wav(Format::Pcm24), &target, None, &mut |_| {})
            .map(|r| r.frames)
    });
    assert!(rendered.unwrap() > 0, "the export rendered");
    if let Some(used) = used {
        eprintln!("library piano export stack high-water: {} KiB of {} KiB", used / 1024, BUDGET / 1024);
        assert!(used < BUDGET, "{used} bytes of {BUDGET}");
    }
    fs::remove_dir_all(dir).unwrap();
}

/// The values the export and the session move by value stay small: each
/// was tens of KiB (the host 47 KiB, the engine's renderer 60 KiB, its
/// click route 87 KiB, the mixer 20 KiB) and every move cost that much
/// stack again, several times over in an unoptimized frame.
#[test]
fn the_values_that_travel_by_value_stay_small() {
    use std::mem::size_of;
    let sizes = [
        ("Host", size_of::<Host>(), 8 * 1024),
        ("Bounce", size_of::<Bounce>(), 8 * 1024),
        ("render::Renderer", size_of::<crate::render::Renderer>(), 64),
        (
            "note_audio_render::Renderer",
            size_of::<note_audio_render::Renderer>(),
            12 * 1024,
        ),
        (
            "note_audio_render::Port",
            size_of::<note_audio_render::Port>(),
            3 * 1024,
        ),
        (
            "click route",
            size_of::<note_dsp::click_route::Route<64, 256, 1024>>(),
            1024,
        ),
        ("Mixer", size_of::<note_dsp::mixer::Mixer>(), 8 * 1024),
    ];
    for (name, size, most) in sizes {
        eprintln!("{name}: {size} bytes");
        assert!(size <= most, "{name} is {size} bytes, more than {most}");
    }
}
