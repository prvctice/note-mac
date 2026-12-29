//! A song as a Standard MIDI File: the rules both hosts' Export MIDI…
//! follow (the desktop's `note_native_audio::bounce::midi`, the web's
//! `web_control::WebControl::export_midi`). One track per note track (an
//! audio track has none), named for its track and instrument with the
//! instrument's General MIDI program, then the drums on channel 10, ending
//! on the bar line after the music ([`midi_end`]). The file itself is
//! written by [`super::parts_and_drums_midi`]. Moved here from
//! `rust/native-audio/src/bounce/midi.rs` unchanged in what it does
//! (docs/web/WEB-EXPORT.md).
use super::{arrangement::parts_and_drums_options, DrumPart, MidiOptions, MidiPart};
use crate::drum_machine::DrumMachine;
use crate::looper::{Document, DrawnNote, Publication};
use crate::{instrument_catalog, loop_format};

/// The built-in whose program a track carries when its instrument is not a
/// built-in (a stock or library instrument) or it names none: the
/// desktop's fallback, the Glass.
pub const FALLBACK_PROGRAM: &str = "glass";

/// What a host knows of one track's instrument for the file.
#[derive(Clone, Debug, PartialEq)]
pub struct TrackMidi {
    /// The catalog built-in whose General MIDI program the track carries.
    pub program: String,
    /// The instrument's own name (a stock or library instrument's); `None`:
    /// the built-in's catalog name.
    pub name: Option<String>,
}
impl TrackMidi {
    /// The track's part as the file names it.
    fn part(&self, track: Option<String>) -> MidiPart {
        MidiPart {
            name: self.name.clone().unwrap_or_else(|| {
                instrument_catalog::by_id(&self.program)
                    .map_or_else(|| self.program.clone(), |s| s.name.to_owned())
            }),
            program: self.program.clone(),
            track,
        }
    }
}

/// The song (`publication` and `document` as the looper holds them, at
/// `tempo`) as a Standard MIDI File called `title`: `tracks` holds each
/// track place's instrument (the host's track count), `kit_name` names the
/// drums' kit from the machine's kit id.
pub fn song_midi(
    publication: &Publication,
    document: Option<&Document>,
    tempo: f64,
    tracks: &[TrackMidi],
    kit_name: &dyn Fn(&str) -> String,
    title: &str,
) -> Result<Vec<u8>, String> {
    song_midi_options(publication, document, tempo, tracks, kit_name, title)?.encode_song()
}

/// Prepare the score once so the complete file and individual parts
/// share take selection, loop expansion, drum events and beat timing.
pub fn song_midi_options(
    publication: &Publication,
    document: Option<&Document>,
    tempo: f64,
    tracks: &[TrackMidi],
    kit_name: &dyn Fn(&str) -> String,
    title: &str,
) -> Result<MidiOptions, String> {
    let kinds = document.map(|d| d.kinds.clone()).unwrap_or_default();
    // A MIDI track for each track the song uses.
    let parts = (0..tracks
        .len()
        .min(publication.tracks_in_use.unwrap_or(usize::MAX)))
        .map(|track| {
            if kinds.get(track).is_some_and(|k| k.is_audio()) {
                return None;
            }
            // The track's own name, in place of "Track N".
            Some(tracks[track].part(publication.tracks.get(track).and_then(|t| t.name.clone())))
        })
        .collect::<Vec<_>>();
    // What the song plays: active takes, what trims keep, live loops'
    // repeats (the view's note list is the editor's: every take, once).
    let notes: Vec<DrawnNote> = document
        .map(|d| loop_format::song_notes(&d.layers))
        .unwrap_or_default()
        .into_iter()
        .map(|(track, n)| DrawnNote {
            id: Some(n.id),
            beat: n.beat,
            duration: n.duration,
            midi: n.midi,
            velocity: n.velocity,
            track,
            layer: 0,
            raw: None,
            group: None,
            take: None,
            active: None,
            draft: None,
            open: None,
        })
        .collect();
    // Hits wrap round the song's own length, as they sound when it loops;
    // a Pattern-mode beat repeats to the song's end and wraps round it
    // (`Document::pattern_end`), not the timeline's end.
    let bar = document.map_or(4.0, Document::bar);
    let drums = document.and_then(|d| d.drums.as_deref().map(|machine| (d, machine))).map(
        |(d, machine)| {
            let beats = match machine.mode {
                crate::drum_machine::Mode::Pattern => {
                    d.pattern_end(bar).min(publication.beats)
                }
                crate::drum_machine::Mode::Song => publication.beats,
            };
            drum_part(machine, beats, kit_name(&machine.kit))
        },
    );
    let mut score = parts_and_drums_options(
        tempo,
        midi_end(publication.beats, document, drums.as_ref()),
        &notes,
        &parts,
        drums.as_ref(),
        title,
    )?;
    score.signature = document.and_then(|d| d.meter);
    if let Some(doc) = document {
        use super::TrackEvent;
        let frames = score.rate * 60. / tempo;
        for layer in &doc.layers {
            if layer.wheels.is_empty() || (layer.group.is_some() && layer.active != Some(true)) { continue; }
            let source = format!("loop-{}", layer.track as usize);
            let Some(track) = score.tracks.iter_mut().find(|t| t.src == source) else { continue };
            for (offset, [start, end]) in loop_format::instances(layer) {
                if start * frames >= score.end { break; }
                // Chase the value at a trim boundary, then emit changes only.
                let initial = layer.wheel_at(start).map(|mut p| { p.beat = start - offset; p });
                let mut prior = (8192, None);
                for p in initial.into_iter().chain(layer.wheels.iter().copied().filter(|p| {
                    p.beat + offset > start && p.beat + offset < end
                })) {
                    let f = (p.beat + offset) * frames;
                    if f >= score.end { break; }
                    if p.bend != prior.0 {
                        // Inverse of session's SMF encoder, including raw zero.
                        let bend = (f64::from(p.bend) - 8192.) * 2. / 8191.;
                        track.events.push(TrackEvent::Bend { f, bend });
                    }
                    if let Some(y) = p.pad_y.filter(|_| p.pad_y != prior.1) {
                        track.events.push(TrackEvent::Cc { f, cc: 1., value: f64::from(y) });
                    }
                    prior = (p.bend, p.pad_y);
                }
                if prior.0 != 8192 {
                    track.events.push(TrackEvent::Bend { f: (end * frames).min(score.end), bend: 0. });
                }
            }
        }
    }
    Ok(score)
}
/// Where a MIDI export of a song `length` beats long ends: the bar line
/// after its last part, note or drum bar ([`Document::midi_end`], every
/// part, muted or not), or after a late drum hit of `drums` that falls past
/// it; never past the song's length, never an empty tail of bars.
pub fn midi_end(length: f64, document: Option<&Document>, drums: Option<&DrumPart>) -> f64 {
    let Some(document) = document else {
        return length;
    };
    let bar = document.bar();
    let end = document.midi_end(bar).min(length);
    // A Pattern-mode beat ends with the song ([`Document::pattern_end`]):
    // its next repeat is not a late hit.
    let pattern = document
        .drums
        .as_deref()
        .is_some_and(|d| d.mode == crate::drum_machine::Mode::Pattern);
    let late = drums
        .into_iter()
        .filter(|_| !pattern)
        .flat_map(|d| &d.hits)
        .map(|h| h.0)
        .filter(|&beat| beat >= end && beat < length)
        .fold(end, f64::max);
    if late > end {
        // The bar line after it (a hit on a bar line opens that bar).
        (((late / bar).floor() + 1.0) * bar).min(length)
    } else if end > 0.0 {
        end
    } else {
        length
    }
}
/// The song's drums as a MIDI export's channel-10 part, named `kit`: every
/// hit of its `beats`, as one play of the song hears them (conditions and
/// probability by the song's seed). A hit that falls past the end (a
/// late last step) or before the start (a first step's flam) wraps round,
/// as it sounds when the song loops.
pub fn drum_part(machine: &DrumMachine, beats: f64, kit: String) -> DrumPart {
    use crate::drum_machine::{Playback, Repeat, REACH};
    let mut play = Playback::new(machine.bar_beats());
    play.repeat = Some(Repeat {
        lo: 0.0,
        hi: beats,
        cycle: 0,
    });
    let mut hits: Vec<(f64, u8, f64)> = machine
        .hits_between(-REACH, beats + REACH, &play)
        .into_iter()
        .map(|h| (h.beat.rem_euclid(beats.max(1e-9)), h.pad, h.velocity))
        .collect();
    hits.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    DrumPart { name: kit, hits }
}
/// The program a track carries for its instrument id on a host that plays
/// only catalog built-ins and stock (or library) instruments by id, as the
/// desktop resolves them: a catalog built-in carries its own, anything else
/// or none the [`FALLBACK_PROGRAM`]. (The desktop resolves its tracks
/// through its own instrument choice, which may also migrate an old
/// recorded-piano id; the web's tracks only ever name stock instruments.)
pub fn track_program(id: Option<&str>) -> String {
    match id {
        Some(id) if instrument_catalog::by_id(id).is_some() => id.to_owned(),
        _ => FALLBACK_PROGRAM.to_owned(),
    }
}
/// A file name (without its extension) from a name the player gave a song
/// or track: no path separators or control characters, not hidden, at
/// most 120 characters, "Song" if nothing is left. (Moved from
/// `note_native_audio::bounce::publish`, which re-exports it.)
pub fn file_stem(name: &str) -> String {
    let clean: String = name
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '/' | '\\' | ':') {
                ' '
            } else {
                c
            }
        })
        .collect();
    let clean = clean.trim().trim_start_matches('.').trim();
    if clean.is_empty() { "Song" } else { clean }
        .chars()
        .take(120)
        .collect()
}
