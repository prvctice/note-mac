//! The desktop instrument library seen from the frontend: the shared
//! catalog as protocol types, and which instrument ids a selection may
//! name. The library itself (watching, loading, installing) runs in
//! `note_native_audio::library` on the native session's threads.
use note_desktop_protocol as wire;
use note_native_audio::control::player_controls::PlayerControl;
use note_native_audio::control::Choice;
use note_native_audio::library::{
    Budget, Catalog, CharacterEntry, Entry, Issue, Library, Paths, State, Status, Timing,
};
use std::path::Path;

/// Start the library in `<data dir>/instruments` (or `NOTE_LIBRARY_DIR`).
/// QA runs point the data dir at their own folder, so they never touch the
/// user's library. A library that cannot start leaves the app playing
/// built-ins.
pub fn start(data_dir: &Path) -> Option<Library> {
    let paths = Paths::resolve(data_dir);
    // Create the folders so people (and tools) can find where to put things.
    let _ = std::fs::create_dir_all(&paths.instruments);
    let _ = std::fs::create_dir_all(&paths.characters);
    match Library::start(paths, Budget::DEFAULT, Timing::default()) {
        Ok(library) => Some(library),
        Err(error) => {
            note_native_audio::report!("NOTE library: {error}");
            None
        }
    }
}

fn issue(issue: &Issue) -> wire::LibraryIssue {
    wire::LibraryIssue {
        file: issue.file.clone(),
        path: issue.path.clone(),
        message: issue.message.clone(),
    }
}
fn instrument(entry: &Entry) -> wire::LibraryInstrument {
    wire::LibraryInstrument {
        id: entry.id.clone(),
        name: entry.name.clone(),
        description: entry.description.clone(),
        words: entry.words.clone(),
        family: entry.family.clone(),
        status: match entry.status {
            Status::Loading => wire::LibraryStatus::Loading,
            Status::Ready => wire::LibraryStatus::Ready,
            Status::Error => wire::LibraryStatus::Error,
        },
        playing: entry.playing,
        errors: entry.errors.iter().map(issue).collect(),
        warnings: entry.warnings.iter().map(issue).collect(),
        generation: entry.generation,
        zones: entry.zones,
        bytes: entry.bytes,
        load_seconds: entry.load_seconds,
        bundled: entry.bundled,
        controls: entry.controls.iter().map(control).collect(),
        origin: entry.origin.into(),
    }
}
/// A player control on the wire.
pub fn control(c: &PlayerControl) -> wire::InstrumentControl {
    wire::InstrumentControl {
        name: c.name.clone(),
        label: c.label.clone(),
        default: c.default,
        poles: c.poles.clone(),
        readout: c.readout.as_ref().map(|r| wire::ControlReadout {
            from: r.from,
            to: r.to,
            unit: r.unit.clone(),
            exponential: r.exponential,
        }),
    }
}
fn character(entry: &CharacterEntry) -> wire::LibraryCharacter {
    wire::LibraryCharacter {
        id: entry.id.clone(),
        field: entry.field.clone(),
        name: entry.name.clone(),
        description: entry.description.clone(),
        words: entry.words.clone(),
        errors: entry.errors.iter().map(issue).collect(),
    }
}
pub fn state(state: &State) -> wire::LibraryState {
    let budget = state.budget.unwrap_or_default();
    wire::LibraryState {
        revision: state.revision,
        root: state.root.display().to_string(),
        instruments: state.instruments.iter().map(instrument).collect(),
        characters: state.characters.iter().map(character).collect(),
        bytes: state.bytes,
        instrument_budget: budget.instrument_bytes,
        library_budget: budget.library_bytes,
        notice: state
            .notice
            .as_ref()
            .map(|n| wire::LibraryNotice { serial: n.serial, text: n.text.clone() }),
    }
}

/// The instrument a selection names: a built-in, or a library instrument
/// the library lists (loading, ready, or failed with an earlier version
/// playing; a song may still name others, which play the fallback).
pub fn choice(catalog: Option<&Catalog>, id: &str) -> Result<Choice, String> {
    match Choice::from_id(id) {
        Some(Choice::Builtin(instrument)) => Ok(Choice::Builtin(instrument)),
        Some(Choice::Custom(id)) => {
            let listed = catalog.is_some_and(|catalog| catalog.snapshot().entry(&id).is_some());
            if listed {
                Ok(Choice::Custom(id))
            } else {
                Err(format!("No library instrument is called '{id}'."))
            }
        }
        None => Err("Unknown instrument".into()),
    }
}
