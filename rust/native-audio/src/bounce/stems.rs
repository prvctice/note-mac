//! Stems: a song as one file per strip, to carry into another studio. A
//! folder (`<Song> stems/`, see [`folder_name`]) that appears whole or not
//! at all:
//!
//! - `Mix.wav`: the song as [`write_wav`](super::write_wav) bounces it,
//!   master stage and ring-out included. Its length, L frames, is every
//!   other file's.
//! - `As heard/01 <Track>.wav` … `As heard/Drums.wav`: every strip with
//!   parts (each track that has any, then the drums, one stem), its mute
//!   and solo ignored, with its share of the space (the song room, its own
//!   environment) and without the master stage (master rack, limiter).
//!   While the mix's limiter rests, the set adds up to the mix.
//! - `Dry/…`: the same strips without any space: the instrument, its
//!   attitude and its strip's rack only.
//! - `<Song>.mid` ([`document_midi`]) and `info.txt`.
//!
//! Each file is its own render (`2N + 1` for N strips) at the [`Setup`]'s
//! rate, every stem from the same frame as the mix
//! ([`Bounce::render_exact`]). They are written into a staging folder
//! beside the destination, renamed into place once all are on disk.
use super::{
    document_midi, file_stem, Bounce, Format, Rendered, Result, Setup, Song, Stop, WavFile,
};
use note_core::looper;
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
    let mix = render_into(&staging.0.join("Mix.wav"), format, setup.rate, |sink| {
        Bounce::prepare_stoppable(song.clone(), setup, stop.clone())?.render(sink, &mut |_| {})
    })?;
    progress(1, total);
    let frames = mix.frames;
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
            render_into(&path, format, setup.rate, |sink| {
                Bounce::prepare_mix(parts.clone(), setup, stop.clone(), keep)?.render_exact(
                    frames,
                    sink,
                    &mut |_| {},
                )
            })?;
            done += 1;
            progress(done, total);
        }
    }
    let midi = document_midi(&song.document, song.tempo, &setup.instruments, title)?;
    write_file(&staging.0.join(format!("{}.mid", file_stem(title))), &midi)?;
    let info = info(title, song.tempo, setup.rate, format, frames);
    write_file(&staging.0.join("info.txt"), info.as_bytes())?;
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

/// What the folder holds, in words.
fn info(title: &str, tempo: f64, rate: u32, format: Format, frames: u64) -> String {
    let seconds = frames as f64 / f64::from(rate);
    let depth = match format {
        Format::Pcm24 => "24-bit",
        Format::Float32 => "32-bit float",
    };
    format!(
        "{title}\n\n\
         Tempo: {tempo} BPM\n\
         Sample rate: {rate} Hz\n\
         Bit depth: {depth}\n\
         Length: {}:{:06.3} ({frames} frames, every file)\n\n\
         {AS_HEARD}: each track and the drums with its share of the room, without the \
         master rack and limiter. Together they make the mix before its limiter.\n\
         {DRY}: the same without any room: each instrument and its sound alone.\n\
         Every file starts at bar 1.\n",
        (seconds / 60.0).floor(),
        seconds % 60.0,
    )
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
