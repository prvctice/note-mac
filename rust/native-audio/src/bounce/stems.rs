//! Stems: a song as one file per strip, to carry into another studio. A
//! folder (`<Song> stems/`, see [`folder_name`]) that appears whole or not
//! at all:
//!
//! - `Mix.wav`: the song as [`write_wav`](super::write_wav) bounces it,
//!   master stage and ring-out included. Shorter WAVs are padded with
//!   silence if a muted part outlasts the reference.
//! - `As heard/01 <Track>.wav` … `As heard/Drums.wav`: every strip with
//!   parts (each track that has any, then the drums, one stem), its mute
//!   and solo ignored, with its share of the space (the song room, its own
//!   environment) and without the master stage (master rack, limiter).
//!   While the mix's limiter rests, the set adds up to the mix.
//! - `Dry/…`: the same strips without any space: the instrument, its
//!   attitude and its strip's rack only.
//! - An import guide in `info.txt` and, for songs with notes, a combined
//!   `<Song>.mid` and matching single-track files in `MIDI/`.
//!
//! Each file is its own render (`2N + 1` for N strips) at the [`Setup`]'s
//! rate, every stem from the same frame as the mix
//! ([`Bounce::render_exact`]). They are written into a staging folder
//! beside the destination, renamed into place once all are on disk.
use super::{
    file_stem, midi::document_options, Bounce, Format, Rendered, Result, Setup, Song, Stop,
    WavFile, STOPPED,
};
use note_core::{looper, session};
use note_dsp::mixer::Mix;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// The folder of stems with their space.
const AS_HEARD: &str = "As heard";
/// The folder of stems without it.
const DRY: &str = "Dry";

/// A strip that becomes a stem.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Strip {
    /// A track (its index).
    Track(usize),
    /// The drums: one stem, every voice of the kit.
    Drums,
}
impl Strip {
    /// The mixer destination it plays through ([`Mix::isolate`]).
    pub(super) fn destination(self) -> usize {
        match self {
            Self::Track(track) => track,
            Self::Drums => crate::render::TRACKS as usize,
        }
    }
}

/// What [`write_stems`] wrote.
#[derive(Clone, Debug, PartialEq)]
pub struct Stems {
    /// The folder, in place.
    pub folder: PathBuf,
    pub rate: u32,
    /// Every audio file's length (frames).
    pub frames: u64,
    /// The strips, in file order.
    pub strips: Vec<Strip>,
    /// Takes the song plays whose files are gone (silence, as in the mix).
    pub missing_takes: u32,
}

/// The stems folder's name for a song called `title`.
pub fn folder_name(title: &str) -> String {
    format!("{} stems", file_stem(title))
}

/// The strips of `document` with parts: each track with a part (muted or
/// not), then the drums when they have a beat.
pub fn strips(document: &looper::Document) -> Vec<Strip> {
    let mut strips: Vec<Strip> = (0..crate::render::TRACKS as usize)
        .filter(|&track| document.layers.iter().any(|l| l.track as usize == track))
        .map(Strip::Track)
        .collect();
    if document.drums.as_ref().is_some_and(|d| d.has_beat()) {
        strips.push(Strip::Drums);
    }
    strips
}

/// Bounce `song` (called `title`) into the stems folder `folder` (refused
/// if anything is there already) as `format`. `progress` hears (renders
/// done, renders in all) before the first and after each; `stop` ends it
/// with [`super::STOPPED`] at its next step, leaving nothing behind. An
/// ordinary worker thread.
pub fn write_stems(
    song: Song,
    setup: &Setup,
    format: Format,
    title: &str,
    folder: &Path,
    stop: Option<Stop>,
    progress: &mut dyn FnMut(usize, usize),
) -> Result<Stems> {
    if fs::symlink_metadata(folder).is_ok() {
        return Err(
            "Something with this name is already there. Choose another name for the stems.".into(),
        );
    }
    let strips = strips(&song.document);
    let total = 1 + 2 * strips.len();
    progress(0, total);
    let staging = Staging::new(folder)?;
    let reference = staging.0.join("Mix.wav");
    let mut mix = render_into(&reference, format, setup.rate, |sink| {
        Bounce::prepare_stoppable(song.clone(), setup, stop.clone())?.render(sink, &mut |_| {})
    })?;
    progress(1, total);
    let mut lengths = vec![(reference, mix.frames)];
    let soloed = any_solo(&song);
    let parts = unmuted(song.clone());
    let mut done = 1;
    for (space, dir) in [(true, AS_HEARD), (false, DRY)] {
        let dir = staging.0.join(dir);
        fs::create_dir(&dir).map_err(|e| format!("The stems folder could not be written: {e}"))?;
        for &strip in &strips {
            let keep = Mix {
                isolate: Some(strip.destination()),
                master: false,
                space,
            };
            let path = dir.join(format!("{}.wav", file_name(&song.document, strip)));
            let rendered = render_into(&path, format, setup.rate, |sink| {
                let bounce = Bounce::prepare_mix(parts.clone(), setup, stop.clone(), keep)?;
                let (mute, solo) = strip_flags(&song, strip);
                if mute || (soloed && !solo) {
                    // An excluded part can start after the reference has ended.
                    bounce.render(sink, &mut |_| {})
                } else {
                    bounce.render_exact(mix.frames, sink, &mut |_| {})
                }
            })?;
            lengths.push((path, rendered.frames));
            done += 1;
            progress(done, total);
        }
    }
    let frames = lengths
        .iter()
        .map(|(_, len)| *len)
        .max()
        .unwrap_or(mix.frames);
    for (path, len) in lengths {
        check_stop(stop.as_ref())?;
        if len < frames {
            WavFile::pad_to(&path, format, setup.rate, frames)?;
        }
    }
    mix.frames = frames;
    let score = document_options(&song.document, song.tempo, &setup.instruments, title)?;
    let midi = write_midi(&staging.0, &song.document, score, stop.as_ref())?;
    let info = info(title, &song, &mix, format, &strips, midi.as_deref());
    write_file(&staging.0.join("info.txt"), info.as_bytes())?;
    check_stop(stop.as_ref())?;
    staging.commit(folder)?;
    Ok(Stems {
        folder: folder.to_path_buf(),
        rate: setup.rate,
        frames,
        strips,
        missing_takes: mix.missing_takes,
    })
}

/// A strip's file name: `01 <Track>` (the track's own name, or "Track N"),
/// or `Drums`.
fn file_name(document: &looper::Document, strip: Strip) -> String {
    match strip {
        Strip::Track(track) => {
            let name = document
                .names
                .get(track)
                .cloned()
                .flatten()
                .unwrap_or_else(|| format!("Track {}", track + 1));
            format!("{:02} {}", track + 1, file_stem(&name))
        }
        Strip::Drums => "Drums".into(),
    }
}

/// The song with every strip heard: no track or drums muted or soloed.
pub(super) fn unmuted(mut song: Song) -> Song {
    let document = &mut song.document;
    document.muted.iter_mut().for_each(|m| *m = false);
    document.soloed.iter_mut().for_each(|s| *s = false);
    if let Some(drums) = document.drums.as_mut() {
        drums.strip.mute = false;
        drums.strip.solo = false;
    }
    song
}

pub(super) fn strip_flags(song: &Song, strip: Strip) -> (bool, bool) {
    let d = &song.document;
    match strip {
        Strip::Track(i) => (
            d.muted.get(i) == Some(&true),
            d.soloed.get(i) == Some(&true),
        ),
        Strip::Drums => d
            .drums
            .as_ref()
            .map_or((false, false), |m| (m.strip.mute, m.strip.solo)),
    }
}

pub(super) fn any_solo(song: &Song) -> bool {
    song.document.soloed.iter().any(|s| *s)
        || song.document.drums.as_ref().is_some_and(|m| m.strip.solo)
}

pub(super) fn check_stop(stop: Option<&Stop>) -> Result<()> {
    if stop.is_some_and(|s| s.load(Ordering::Acquire)) {
        Err(STOPPED.into())
    } else {
        Ok(())
    }
}

/// Render the same score as a multitrack file and as individual Type 0
/// files, retaining each part's lead-in, tempo, end tick and MIDI channel.
fn write_midi(
    folder: &Path,
    document: &looper::Document,
    mut score: session::MidiOptions,
    stop: Option<&Stop>,
) -> Result<Option<String>> {
    if score.tracks.iter().all(|track| track.events.is_empty()) {
        return Ok(None);
    }
    let combined = format!("{}.mid", file_stem(&score.name));
    write_file(&folder.join(&combined), &session::midi(&score))?;
    let dir = folder.join("MIDI");
    fs::create_dir(&dir).map_err(|e| e.to_string())?;
    score.format = 0.0;
    for track in std::mem::take(&mut score.tracks) {
        if track.events.is_empty() {
            continue;
        }
        check_stop(stop)?;
        // The score uses channels 1–6 for NOTE tracks and 10 for drums.
        let strip = if track.channel == 9.0 {
            Strip::Drums
        } else {
            Strip::Track(track.channel as usize)
        };
        let path = dir.join(format!("{}.mid", file_name(document, strip)));
        score.name.clone_from(&track.name);
        score.tracks.push(track);
        write_file(&path, &session::midi(&score))?;
        score.tracks.clear();
    }
    Ok(Some(combined))
}

fn info(
    title: &str,
    song: &Song,
    mix: &Rendered,
    format: Format,
    strips: &[Strip],
    midi: Option<&str>,
) -> String {
    let tempo = song.tempo;
    let rate = mix.rate;
    let frames = mix.frames;
    let seconds = mix.seconds();
    let depth = match format {
        Format::Pcm24 => "24-bit",
        Format::Float32 => "32-bit float",
    };
    let mut text = format!(
        "{title}\n\n\
         Tempo: {tempo} BPM\n\
         Time signature: 4/4\n\
         Sample rate: {rate} Hz\n\
         Bit depth: {depth}\n\
         Length: {}:{:06.3} ({frames} frames per WAV)\n\n",
        (seconds / 60.0).floor(),
        seconds % 60.0,
    );
    if mix.missing_takes > 0 {
        text.push_str(&format!(
            "Missing recordings: {}. Those sections are silent.\n\n",
            mix.missing_takes
        ));
    }
    text.push_str(&format!(
        "Start with the audio\n\
         1. Set your project to {tempo} BPM and 4/4. Keep the original audio speed.\n\
         2. Drag the WAVs from “{AS_HEARD}” to bar 1, each on its own track.\n\
         3. Solo Mix.wav to compare. Keep it muted while playing the stems.\n\n\
         Ableton Live — Turn off Auto-Warp Long Samples. In Arrangement View,\n\
         hold Command (Mac) or Ctrl (Windows) as you drop the files on separate tracks.\n\
         Logic Pro — Drag below the last track in the Tracks area and choose Create New Tracks.\n\
         Reason — Move the song position to bar 1. Use File > Import Audio File\n\
         and select all the WAVs in “{AS_HEARD}” together.\n\n\
         Mix.wav includes NOTE’s master processing. The stems leave it off.\n\
         “{DRY}” gives you the same tracks without the room sound. Use one version per track.\n"
    ));
    let soloed = any_solo(song);
    for &strip in strips {
        let (mute, solo) = strip_flags(song, strip);
        if mute || (soloed && !solo) {
            text.push_str(&format!(
                "Muted in the reference mix: {}.wav\n",
                file_name(&song.document, strip)
            ));
        }
    }
    if let Some(file) = midi {
        text.push_str(&format!(
            "\nEdit the notes\n\
             Import “{file}” at bar 1 for all parts, or choose individual files from “MIDI”.\n\
             Assign an instrument to each MIDI track and mute its matching WAV.\n\
             Recorded audio and NOTE’s instrument sounds stay in the WAV files.\n"
        ));
    } else {
        text.push_str("\nThere are no notes to edit, so this folder contains audio only.\n");
    }
    text
}

/// Render through `render` into a new WAV at `path`, on disk when it
/// returns.
pub(super) fn render_into(
    path: &Path,
    format: Format,
    rate: u32,
    render: impl FnOnce(&mut dyn FnMut(&[[f32; 2]]) -> Result<()>) -> Result<Rendered>,
) -> Result<Rendered> {
    let file =
        File::create(path).map_err(|e| format!("The stems folder could not be written: {e}"))?;
    let mut wav = WavFile::new(file, format, rate)?;
    let rendered = render(&mut |frames| wav.write(frames))?;
    wav.finish()?.sync_all().map_err(|e| e.to_string())?;
    Ok(rendered)
}
fn write_file(path: &Path, bytes: &[u8]) -> Result<()> {
    let mut file =
        File::create(path).map_err(|e| format!("The stems folder could not be written: {e}"))?;
    file.write_all(bytes).map_err(|e| e.to_string())?;
    file.sync_all().map_err(|e| e.to_string())
}

/// A folder the stems are written into beside their destination: renamed
/// into place once whole, removed with what it holds otherwise.
pub(super) struct Staging(pub(super) PathBuf);
impl Staging {
    pub(super) fn new(destination: &Path) -> Result<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let parent = destination
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let dir = parent.join(format!(
            ".note-stems-{}-{}.tmp",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&dir).map_err(|e| format!("The stems folder could not be written: {e}"))?;
        Ok(Self(dir))
    }
    fn commit(self, destination: &Path) -> Result<()> {
        fs::rename(&self.0, destination).map_err(|e| e.to_string())
    }
}
impl Drop for Staging {
    fn drop(&mut self) {
        // After a commit the staging path is gone: nothing to remove.
        let _ = fs::remove_dir_all(&self.0);
    }
}
