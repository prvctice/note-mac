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
//!   Each shared channel something is sent to is a file of its own beside
//!   them (`As heard/Shared 1.wav`), and the strips' files leave it out. It
//!   holds what the mix has of it, so the song's mutes and solos count.
//! - `Dry/…`: the same strips without any space: the instrument, its
//!   attitude and its strip's rack only. A shared channel has no dry file.
//! - An import guide in `info.txt` and, for songs with notes, a combined
//!   `<Song>.mid` and matching single-track files in `MIDI/`.
//!
//! Each file is its own render (`2N + 1` for N strips, and one for each
//! shared channel) at the [`Setup`]'s
//! rate, every stem from the same frame as the mix
//! ([`Bounce::render_exact`]). They are written into a staging folder
//! beside the destination, renamed into place once all are on disk.
use super::{
    file_stem, midi::document_options, Bounce, Format, Rendered, Result, Setup, Song, Stop,
    WavFile, STOPPED,
};
use note_core::loop_format::{RackStrip, SharedChannel};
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
    /// A shared channel (its id): its effects on everything sent to it.
    Shared(u32),
}
impl Strip {
    /// The mix of this strip alone, without the master stage, with or
    /// without its space.
    pub(super) fn alone(self, space: bool) -> Mix {
        let mix = Mix { isolate: None, master: false, space, shared: None };
        match self {
            Self::Track(track) => Mix { isolate: Some(track), ..mix },
            Self::Drums => Mix { isolate: Some(crate::render::TRACKS as usize), ..mix },
            Self::Shared(id) => Mix { shared: Some(id), ..mix },
        }
    }
    /// The song its stem renders: every strip heard (`parts`), but a shared
    /// channel that is heard at all with what is sent to it in the mix.
    pub(super) fn source<'a>(self, song: &'a Song, parts: &'a Song) -> &'a Song {
        match self {
            Self::Shared(_) if !silent(song, self) => song,
            _ => parts,
        }
    }
}

/// What a set of stems says when it had to be written as float.
pub(super) const OVER_FULL_SCALE: &str = "Some of these files go over full scale, so all of them are 32-bit float instead of 24-bit: nothing is clipped, and every level is as in NOTE. If your software shows a stem over 0 dB, turn all the stems down by the same amount.";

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
    /// The files' sample format: the one asked for, or float32 where 24-bit
    /// would have clipped one of them ([`settle_depth`]).
    pub format: Format,
    /// Float32 was written though 24-bit was asked for.
    pub raised: bool,
}

/// The stems folder's name for a song called `title`.
pub fn folder_name(title: &str) -> String {
    format!("{} stems", file_stem(title))
}

/// The strips of `document` with parts: each track with a part (muted or
/// not), then the drums when they have a beat, then the shared channels any
/// of those send to.
pub fn strips(document: &looper::Document) -> Vec<Strip> {
    let mut strips: Vec<Strip> = (0..crate::render::TRACKS as usize)
        .filter(|&track| document.layers.iter().any(|l| l.track as usize == track))
        .map(Strip::Track)
        .collect();
    if document.drums.as_ref().is_some_and(|d| d.has_beat()) {
        strips.push(Strip::Drums);
    }
    let racks = document.racks.as_deref();
    for channel in racks.map_or(&[][..], |r| &r.shared) {
        let sent = |strip: &Strip| match strip {
            Strip::Track(t) => racks.is_some_and(|r| r.sends(RackStrip::Track(*t), channel.id)),
            Strip::Drums => racks.is_some_and(|r| r.sends(RackStrip::Drums, channel.id)),
            Strip::Shared(_) => false,
        };
        if strips.iter().any(sent) {
            strips.push(Strip::Shared(channel.id));
        }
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
    let shared = |s: &&Strip| matches!(s, Strip::Shared(_));
    let total = 1 + 2 * strips.len() - strips.iter().filter(shared).count();
    progress(0, total);
    let staging = Staging::new(folder)?;
    let reference = staging.0.join("Mix.wav");
    // Every file is rendered in float, then made 24-bit if asked and none
    // goes over full scale: the set keeps one level and one depth.
    let mut peak = 0.0f32;
    let mut mix = render_into(&reference, Format::Float32, setup.rate, |sink| {
        Bounce::prepare_stoppable(song.clone(), setup, stop.clone())?.render(&mut heard(sink, &mut peak), &mut |_| {})
    })?;
    progress(1, total);
    let mut lengths = vec![(reference, mix.frames)];
    let parts = unmuted(song.clone());
    let mut done = 1;
    for (space, dir) in [(true, AS_HEARD), (false, DRY)] {
        let dir = staging.0.join(dir);
        fs::create_dir(&dir).map_err(|e| format!("The stems folder could not be written: {e}"))?;
        for &strip in strips.iter().filter(|s| space || !shared(s)) {
            let path = dir.join(format!("{}.wav", file_name(&song.document, strip)));
            let rendered = render_into(&path, Format::Float32, setup.rate, |sink| {
                let sink = &mut heard(sink, &mut peak);
                let source = strip.source(&song, &parts).clone();
                let bounce = Bounce::prepare_mix(source, setup, stop.clone(), strip.alone(space))?;
                if silent(&song, strip) {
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
    let paths: Vec<&Path> = lengths.iter().map(|(path, _)| path.as_path()).collect();
    let asked = format;
    let format = settle_depth(&paths, asked, peak, setup.rate, stop.as_ref())?;
    let raised = format != asked;
    for (path, len) in lengths {
        check_stop(stop.as_ref())?;
        if len < frames {
            WavFile::pad_to(&path, format, setup.rate, frames)?;
        }
    }
    mix.frames = frames;
    let score = document_options(&song.document, song.tempo, &setup.instruments, title)?;
    let midi = write_midi(&staging.0, &song.document, score, stop.as_ref())?;
    let mut info = info(title, &song, &mix, format, &strips, midi.as_deref());
    if raised {
        info.push_str(&format!("\n{OVER_FULL_SCALE}\n"));
    }
    write_file(&staging.0.join("info.txt"), info.as_bytes())?;
    check_stop(stop.as_ref())?;
    staging.commit(folder)?;
    Ok(Stems {
        folder: folder.to_path_buf(),
        rate: setup.rate,
        frames,
        strips,
        missing_takes: mix.missing_takes,
        format,
        raised,
    })
}

/// `sink`, noting the largest sample that goes through it.
pub(super) fn heard<'a>(
    sink: &'a mut dyn FnMut(&[[f32; 2]]) -> Result<()>,
    peak: &'a mut f32,
) -> impl FnMut(&[[f32; 2]]) -> Result<()> + 'a {
    move |frames| {
        for frame in frames {
            *peak = peak.max(frame[0].abs()).max(frame[1].abs());
        }
        sink(frames)
    }
}

/// The depth a set of float32 renders is kept in, converting them if it is
/// 24-bit: 24-bit when asked for and nothing is over full scale (a 24-bit
/// file holds no more than that), else float32.
pub(super) fn settle_depth(
    paths: &[&Path],
    asked: Format,
    peak: f32,
    rate: u32,
    stop: Option<&Stop>,
) -> Result<Format> {
    if asked == Format::Float32 || peak > 1.0 {
        return Ok(Format::Float32);
    }
    for path in paths {
        check_stop(stop)?;
        WavFile::float_to_pcm24(path, rate)?;
    }
    Ok(Format::Pcm24)
}

/// A strip's file name: `01 <Track>` (the track's own name, or "Track N"),
/// `Drums`, or a shared channel's name (its number after it when another
/// file has that name).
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
        Strip::Shared(id) => {
            let name = file_stem(&shared_name(document, id));
            let same = |c: &&SharedChannel| file_stem(&c.name).eq_ignore_ascii_case(&name);
            let channels = document.racks.as_deref().map_or(&[][..], |r| &r.shared);
            if name.eq_ignore_ascii_case("Drums") || channels.iter().filter(same).count() > 1 {
                format!("{name} (Shared {id})")
            } else {
                name
            }
        }
    }
}
pub(super) fn shared_name(document: &looper::Document, id: u32) -> String {
    let channel = document.racks.as_deref().and_then(|r| r.channel(id));
    channel.map_or_else(|| format!("Shared {id}"), |c| c.name.clone())
}

/// The song with every strip heard: nothing muted or soloed.
pub(super) fn unmuted(mut song: Song) -> Song {
    let document = &mut song.document;
    document.muted.iter_mut().for_each(|m| *m = false);
    document.soloed.iter_mut().for_each(|s| *s = false);
    if let Some(drums) = document.drums.as_mut() {
        drums.strip.mute = false;
        drums.strip.solo = false;
    }
    for channel in document.racks.iter_mut().flat_map(|r| &mut r.shared) {
        channel.mute = false;
        channel.solo = false;
    }
    song
}

/// Whether `strip` is muted and whether it is soloed. A shared channel plays
/// on beside a soloed strip that sends to it, so it counts as soloed then.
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
        Strip::Shared(id) => d
            .racks
            .as_deref()
            .and_then(|r| r.channel(id))
            .map_or((false, false), |c| (c.mute, c.solo || strip_solo(song))),
    }
}
/// `strip` is not in the reference mix.
pub(super) fn silent(song: &Song, strip: Strip) -> bool {
    let (mute, solo) = strip_flags(song, strip);
    mute || (any_solo(song) && !solo)
}

pub(super) fn any_solo(song: &Song) -> bool {
    strip_solo(song) || song.document.racks.as_deref().is_some_and(|r| r.shared_solo())
}
/// A track or the drums are soloed.
fn strip_solo(song: &Song) -> bool {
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
    let (beats, unit) = song.document.meter.unwrap_or_default().parts();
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
         Time signature: {beats}/{unit}\n\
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
         1. Set your project to {tempo} BPM and {beats}/{unit}. Keep the original audio speed.\n\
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
    if strips.iter().any(|s| matches!(s, Strip::Shared(_))) {
        text.push_str(
            "Shared effects are files of their own in “As heard”, and the other files leave them out.\n",
        );
    }
    for &strip in strips {
        if silent(song, strip) {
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
