//! The song as a Standard MIDI File: its note tracks ([`song_midi`],
//! [`document_midi`] for a song that is not open), its drums on channel
//! 10, and where the file ends ([`midi_end`]). The rules are shared with
//! the web (`note_core::session::song_midi`); this host gives them its
//! snapshot, its instruments' names and its kits' names.
use super::song::custom_ids;
use super::Result;
use crate::control::{Host, Instrument, Instruments, LoopSnapshot};
use crate::library;
use crate::render::Renderer;
use note_core::looper::{self, Command};
use note_core::session::{song_midi as shared, MidiOptions};

/// The song's notes as a Standard MIDI File: one track per note track (an
/// audio track has none), named for its track and instrument, with the
/// instrument's General MIDI program (`note_core::session::song_midi`).
pub fn song_midi(view: &LoopSnapshot, instruments: &Instruments, title: &str) -> Result<Vec<u8>> {
    song_options(view, instruments, title)?.encode_song()
}

fn song_options(
    view: &LoopSnapshot,
    instruments: &Instruments,
    title: &str,
) -> Result<MidiOptions> {
    let tracks: Vec<shared::TrackMidi> = (0..view.instruments.len())
        .map(|track| {
            let builtin = view.instruments[track].unwrap_or(Instrument::Glass);
            let name = view
                .instrument_ids
                .get(track)
                .cloned()
                .flatten()
                .and_then(|id| {
                    instruments.read(|set| {
                        set.custom(&id)
                            .map(|c| library::info(c.compiled()).name.clone())
                    })
                });
            shared::TrackMidi {
                program: builtin.id().to_owned(),
                name,
            }
        })
        .collect();
    shared::song_midi_options(
        &view.state,
        view.document.as_ref().as_ref(),
        view.tempo,
        &tracks,
        &kit_name,
        title,
    )
}
/// A drum machine's kit as the file names it: the stock kit it plays.
fn kit_name(kit: &str) -> String {
    crate::control::drum_kits()
        .iter()
        .find(|(id, _)| id == crate::control::drum_kit_for(kit))
        .map_or_else(|| "Drums".to_owned(), |(_, name)| name.clone())
}
/// Where a MIDI export of `view`'s song ends (`note_core::session::song_midi::midi_end`).
pub fn midi_end(view: &LoopSnapshot, drums: Option<&note_core::session::DrumPart>) -> f64 {
    shared::midi_end(view.state.beats, view.document.as_ref().as_ref(), drums)
}
/// The song's drums as a MIDI export's channel-10 part
/// (`note_core::session::song_midi::drum_part`), named for its kit.
#[cfg(test)]
pub(super) fn drum_part(
    machine: &note_core::drum_machine::DrumMachine,
    beats: f64,
) -> note_core::session::DrumPart {
    shared::drum_part(machine, beats, kit_name(&machine.kit))
}

/// [`song_midi`] for a saved document (a song that is not open): it is
/// read through a scratch host (no device, nothing rendered), which takes
/// out the takes it does not play exactly as the session does.
pub fn document_midi(
    document: &looper::Document,
    tempo: f64,
    instruments: &Instruments,
    title: &str,
) -> Result<Vec<u8>> {
    document_options(document, tempo, instruments, title)?.encode_song()
}

pub(super) fn document_options(
    document: &looper::Document,
    tempo: f64,
    instruments: &Instruments,
    title: &str,
) -> Result<MidiOptions> {
    let customs = custom_ids(document);
    let (_renderer, port) = Renderer::new(48000)?;
    let set = instruments.detached_with(|id| customs.iter().any(|c| c == id));
    let mut host = Host::interactive_with_instruments(port, 48000, None, set.clone())?;
    if !matches!(
        host.loop_command(Command::Load(document.clone(), String::new()))?,
        looper::Response::Bool(true)
    ) {
        return Err("This song could not be read.".into());
    }
    host.set_loop_tempo(tempo)?;
    let view = host
        .snapshot()
        .looper
        .ok_or("This song could not be read.")?;
    song_options(&view, &set, title)
}
