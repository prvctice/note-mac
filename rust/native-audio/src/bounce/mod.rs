//! Offline song bounce: the saved song (its document with notes, audio
//! takes and sound fields, its mix: the song's own mixer and room when it
//! was saved with them, else the session's) through a fresh
//! desktop renderer and an interactive host of its own, on a simulated
//! clock, faster than real time. The live session, its renderer and its
//! device are never touched: the bounce shares no state with them (a
//! detached copy of the instrument set, its own library installs, a
//! private folder of links to the takes, so nothing is recovered or
//! written where the session records).
//!
//! What comes out is the renderer's `pre_master` tap (music without the
//! click, before the monitor gate and the device conversion) from the frame
//! the song's beat 0 reaches it (bar 1 stays at 0:00) to where its music
//! ends ([`note_core::looper::Document::music_end`]: the last part, note or
//! drum bar that sounds, not the timeline's end, which may lie long after),
//! plus the ring-out of notes, chains and room until it stays under
//! [`SILENCE_DBFS`] for [`TAIL_HOLD_SECONDS`] (the quiet remainder is not
//! written), at most [`TAIL_CAP_SECONDS`] (a ring still sounding there
//! fades out over [`CAP_FADE_SECONDS`]). It is what the song plays in the live session,
//! sample for sample: the `bounce_equals_a_real_time_play` test holds the
//! bounce to a simulated real-time play's capture, bit for bit.
//!
//! Determinism: preparation waits without rendering (the clock stays at 0
//! however long files take to load: [`crate::render::Renderer::service`]),
//! host noise is seeded ([`crate::render::SeededEntropy`]), then a fixed
//! pre-roll lets every glide settle before Play. The same song renders the
//! same bytes.
//!
//! The parts, one job each:
//!
//! - `song.rs`: what is bounced ([`Song`]) and where its resources are
//!   ([`Setup`]).
//! - `prepare.rs`: a fresh renderer and host load the song
//!   ([`Bounce::prepare`]).
//! - `render.rs`: the render itself ([`Bounce::render`]).
//! - `finish.rs`: the mastering an export may wear ([`Finish`]: As is,
//!   Warm, Loud) and the loudness step it shares with the assistant's tool.
//! - `takes.rs`: the takes the song plays, linked into a private folder.
//! - `wav.rs`: [`write_wav`] (24-bit with TPDF dither, the policy of
//!   `src/record/note-wav.ts`, or float32).
//! - `encode.rs`, `mp3.rs`: [`write_audio`] (WAV, AIFF, FLAC, M4A or MP3
//!   from the same render).
//! - `midi.rs`: [`song_midi`] (one track per note track) and the drums.
//! - `stems.rs`: a folder of stems, each strip with and without its space,
//!   beside the mix ([`write_stems`]).
//! - `publish.rs`: every file is published atomically ([`publish`]).
use crate::render::Renderer;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

#[cfg(target_vendor = "apple")]
pub mod aac;
mod dawproject;
mod encode;
mod film;
mod finish;
mod midi;
pub mod mp4;
mod mp3;
mod prepare;
mod publish;
mod render;
mod song;
mod stems;
mod takes;
mod wav;

#[cfg(target_vendor = "apple")]
pub use encode::M4aFile;
pub use dawproject::write_dawproject;
pub use encode::{write_audio, write_audio_finished, write_audio_stoppable, AiffFile, Codec, FlacFile, Stage};
pub use finish::{limiter, previews, apply as apply_master, plan as plan_master, Excerpts, Finish, Plan, Take, CEILING_DBTP, EXCERPT_SECONDS, LOSSY_CEILING_DBTP};
pub use film::{film_frames, render_film_sound, FilmBatch, FilmEvent, FilmFrame, FilmPicture, FilmPlan, FilmSize, FilmSound, SOUND_SHARE};
#[cfg(target_vendor = "apple")]
pub use film::{write_film, write_film_finished};
pub use midi::{document_midi, midi_end, song_midi};
pub use mp3::{Mp3Addon, Mp3File, MISSING as MP3_MISSING};
pub use publish::{file_stem, publish, publish_bytes, publish_new};
#[cfg(target_os = "macos")]
pub use publish::copy_new;
pub use song::{recording, Setup, Song};
pub use stems::{folder_name, strips, write_stems, Stems, Strip};
pub use wav::{write_wav, Dither, Format, WavFile, DITHER_SEED};

type Result<T> = std::result::Result<T, String>;

/// The ring-out ends once the output stays below this for
/// [`TAIL_HOLD_SECONDS`]; the file ends at its last frame above it.
pub const SILENCE_DBFS: f64 = -70.0;
/// The most ring-out after the music's end (a long pedalled note or room,
/// or a noise floor that never falls silent, stops here, faded).
pub const TAIL_CAP_SECONDS: f64 = 10.0;
pub const TAIL_HOLD_SECONDS: f64 = 0.5;
/// A ring-out the cap cuts while still audible fades to silence over this
/// (its last frames), never a step.
pub const CAP_FADE_SECONDS: f64 = 0.05;
/// What a bounce asked to stop ends with (`Stop`): the page tells it from a
/// failure. Nothing is left behind (the file is published only once whole).
pub const STOPPED: &str = "The export was stopped.";
/// A bounce's stop: set from any thread, it ends the bounce at its next
/// preparation step or pull (a few milliseconds).
pub type Stop = Arc<AtomicBool>;
/// The bounce host's bar in beats: a song is in 4/4, so its click reports
/// 4/4.

/// What a bounce rendered.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rendered {
    pub rate: u32,
    /// Frames delivered: the music and its ring-out.
    pub frames: u64,
    /// The music's own frames (beat 0 to where its music ends, which may
    /// be before the song's length: [`Song::music_beats`]).
    pub song_frames: u64,
    /// The largest sample magnitude.
    pub peak: f32,
    /// The output limiter's deepest gain reduction over the song and its
    /// tail, in dB (0: it never touched the bounce).
    pub reduction_db: f32,
    /// Takes the song plays whose files are gone: they bounce as silence,
    /// as the live session plays them.
    pub missing_takes: u32,
    /// A set of files asked for in 24-bit was written as float32 because
    /// one went over full scale (stems, DAWproject).
    pub float_for_headroom: bool,
    /// An audio file's integrated loudness (LUFS, none when silent) and true
    /// peak (dBTP) as written to it, where the writer measured them.
    pub loudness: Option<f32>,
    pub true_peak: Option<f32>,
}
impl Rendered {
    pub fn seconds(&self) -> f64 {
        self.frames as f64 / f64::from(self.rate)
    }
}

/// Where the song sits in the renderer's frames once Play is pressed.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Span {
    /// The first frame of beat 0 at the `pre_master` tap.
    pub start: u64,
    /// The song's end there (its tail follows).
    pub end: u64,
}

/// A prepared bounce: a renderer and host of its own holding the song,
/// every resource it plays resident, the clock at 0. Ordinary thread.
pub struct Bounce {
    renderer: Renderer,
    // Allocate once during export setup so moving a Bounce between
    // preparation and rendering does not copy the whole host on the stack.
    pub(crate) host: Box<crate::control::Host>,
    rate: u32,
    frame: u64,
    /// Where the music ends ([`Song::music_beats`]): the span's end.
    beats: f64,
    /// The most ring-out ([`TAIL_CAP_SECONDS`]; tests shorten it).
    cap_seconds: f64,
    /// First beat to keep, when printing an exact range without a tail.
    from_beat: Option<f64>,
    tempo: f64,
    output: Vec<f32>,
    _takes: Option<takes::Links>,
    /// Takes the song plays that are missing (silence).
    missing: Vec<String>,
    /// Asked to stop (None: it cannot be).
    stop: Option<Stop>,
    /// A film's bounce: the visual events the song sends, as the live
    /// session's page hears them (`film.rs`). None for every other bounce.
    pub(crate) film: Option<Box<film::Capture>>,
}

#[cfg(test)]
mod controls_heard_tests;
#[cfg(test)]
mod file_tests;
#[cfg(all(test, target_vendor = "apple"))]
mod film_file_tests;
#[cfg(test)]
mod level_tests;
#[cfg(test)]
mod live_tests;
#[cfg(test)]
mod rack_tests;
#[cfg(test)]
mod lane_tests;
#[cfg(test)]
mod stems_tests;
#[cfg(test)]
mod span_tests;
#[cfg(test)]
mod stack_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod track_chain_tests;
#[cfg(test)]
mod midi_import_tests;
#[cfg(test)]
mod save_sound_tests;
#[cfg(test)]
mod finish_tests;
