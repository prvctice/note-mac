//! A film's sound and what its picture plays to: the song bounced exactly as
//! the audio export bounces it (the same preparation, render, mix, master
//! and tail rule: the same samples), while the bounce's host publishes the
//! visual events the song sends, as the live session's host publishes them
//! for its page (lights on and off, voices, drum hits). Each event is placed
//! at the song time it sounds at the `pre_master` tap, so the page can play
//! the scene to the film's clock.
//!
//! Timing: the host hears a note when its pump reaches it, after the pull
//! that renders past it, so an event's frame is up to one pull late. Each is
//! placed half a pull earlier, within ±half a pull (±5.3 ms at 48 kHz) of
//! where it sounds, well inside one film frame (16.7 ms at 60 fps).
use super::finish::{self, Finish, Scratch, LOSSY_CEILING_DBTP};
use super::render::pull_frames;
use super::{Bounce, Rendered, Result, Setup, Song, Stop};
use note_dsp::mixer::Mix;
use crate::control::{VisualEvent, VisualEventKind};
use std::sync::mpsc::{self, Receiver, TryRecvError};

/// The most visual events waiting between two pulls (a pull is 10.7 ms: a
/// dense chord on every track is a few dozen).
const LANE: usize = 4096;

/// A visual event at the song time it sounds (seconds from beat 0: the
/// film's frame N shows what sounds up to N / fps).
#[derive(Clone, Copy, Debug)]
pub struct FilmEvent {
    pub seconds: f64,
    pub kind: VisualEventKind,
}
/// The sound bounced for a film, and its visual events in order.
#[derive(Debug)]
pub struct FilmSound {
    pub rendered: Rendered,
    pub events: Vec<FilmEvent>,
}

/// The bounce's visual events as they arrive.
pub(crate) struct Capture {
    lane: Receiver<VisualEvent>,
    /// Renderer frame of beat 0, once Play was pressed (events before it
    /// are the preparation's: none play).
    beat0: Option<u64>,
    events: Vec<FilmEvent>,
    rate: f64,
    /// Half a pull, in frames: the placement's correction.
    half_pull: f64,
    fault: Option<&'static str>,
}
impl Capture {
    pub(crate) fn play(&mut self, beat0: u64) {
        self.beat0 = Some(beat0);
    }
    /// Take what the last pump published.
    pub(crate) fn collect(&mut self) {
        loop {
            match self.lane.try_recv() {
                Ok(event) => {
                    if matches!(event.kind, VisualEventKind::Reset { .. }) {
                        // The lane overflowed: an event was lost. Never at
                        // this capacity; said rather than filmed wrongly.
                        self.fault = Some("The film lost some of the song's events.");
                    }
                    let Some(beat0) = self.beat0 else { continue };
                    let seconds = ((event.audio_frame as f64 - self.half_pull - beat0 as f64) / self.rate).max(0.0);
                    self.events.push(FilmEvent { seconds, kind: event.kind });
                }
                Err(TryRecvError::Empty | TryRecvError::Disconnected) => return,
            }
        }
    }
}

/// Bounce `song` for a film: its frames go to `sink` exactly as the audio
/// export's do (the same samples); its visual events come back with what
/// was rendered. `stop` ends it with [`super::STOPPED`]; `progress` hears
/// the fraction of the song rendered. An ordinary worker thread.
pub fn render_film_sound(
    song: Song,
    setup: &Setup,
    stop: Option<Stop>,
    sink: &mut dyn FnMut(&[[f32; 2]]) -> Result<()>,
    progress: &mut dyn FnMut(f64),
) -> Result<FilmSound> {
    let (sender, lane) = mpsc::sync_channel(LANE);
    let range = song.range.map(|beats| beats.map(|b| b * 60.0 / song.tempo));
    let mut bounce = Bounce::prepare_with(song, setup, stop, Mix::FULL, Some(sender))?;
    bounce.film = Some(Box::new(Capture {
        lane,
        beat0: None,
        events: Vec::new(),
        rate: f64::from(setup.rate),
        half_pull: pull_frames(setup.rate) as f64 / 2.0,
        fault: None,
    }));
    let rendered = bounce.render_in_place(sink, progress, &mut Vec::new())?;
    if let Some(fault) = bounce.host.visual_failure() {
        return Err(format!("The film could not follow the song: {fault}"));
    }
    let mut film = bounce.film.take().ok_or("The film's events are missing.")?;
    film.collect();
    if let Some(fault) = film.fault {
        return Err(fault.into());
    }
    // In order of time (they arrive in order; a stable sort keeps the order
    // of events at one instant).
    if let Some([start, end]) = range {
        film.events.retain_mut(|event| {
            let keep = event.seconds >= start && event.seconds < end;
            event.seconds -= start;
            keep
        });
    }
    film.events.sort_by(|a, b| a.seconds.total_cmp(&b.seconds));
    Ok(FilmSound { rendered, events: film.events })
}

/// One encoded picture frame from the page (an H.264 access unit in AVCC
/// form), its index in the film and whether it is a key frame.
#[derive(Clone, Debug)]
pub struct FilmFrame {
    pub index: u32,
    pub key: bool,
    pub data: Vec<u8>,
}
/// What the picture's source hands over next.
#[derive(Debug)]
pub enum FilmBatch {
    Frames(Vec<FilmFrame>),
    /// Every frame is in: the encoder's AVCDecoderConfigurationRecord.
    Done { avcc: Vec<u8> },
}
/// The picture to film once the sound is bounced: `frames` frames at `fps`
/// (the sound's length, to the nearest frame), played to `events`.
#[derive(Debug)]
pub struct FilmPlan<'a> {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub frames: u32,
    pub events: &'a [FilmEvent],
}
/// Where a film's picture comes from (the main window's page, through
/// src-tauri/src/export/video.rs; a fixture in tests).
pub trait FilmPicture {
    /// The sound is bounced: film `plan`.
    fn start(&mut self, plan: &FilmPlan) -> Result<()>;
    /// The next frames, in order, or the end. May wait; a picture that
    /// stops answering ends with an error of its own.
    fn next(&mut self) -> Result<FilmBatch>;
}
/// A film's picture as asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FilmSize {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
}
/// The share of a film's progress that is its sound (the bounce is far
/// faster than the picture).
pub const SOUND_SHARE: f64 = 0.1;

/// The frames a film of `sound_frames` at `rate` has at `fps`: the sound's
/// length to the nearest frame (at least one).
pub fn film_frames(sound_frames: u64, rate: u32, fps: u32) -> u32 {
    ((sound_frames as f64 * f64::from(fps) / f64::from(rate)).round() as u32).max(1)
}

/// Write a film of `song` at `path`, atomically (nothing is there until the
/// whole file is): its sound bounced as the audio export bounces it, AAC
/// through the OS's encoder, and `picture`'s H.264 frames, which play the
/// song's visual events at the film's clock. `stop` ends it with
/// [`super::STOPPED`] and nothing left behind. An ordinary worker thread.
#[cfg(target_vendor = "apple")]
pub fn write_film(
    song: Song,
    setup: &Setup,
    size: FilmSize,
    path: &std::path::Path,
    stop: Option<Stop>,
    picture: &mut dyn FilmPicture,
    progress: &mut dyn FnMut(super::Stage),
) -> Result<Rendered> {
    write_film_finished(song, setup, size, Finish::AsIs, path, stop, picture, progress)
}

/// [`write_film`] with its sound wearing `finish`, mastered as the audio
/// export masters it before the AAC encoder.
#[cfg(target_vendor = "apple")]
#[allow(clippy::too_many_arguments)]
pub fn write_film_finished(
    song: Song,
    setup: &Setup,
    size: FilmSize,
    finish: Finish,
    path: &std::path::Path,
    stop: Option<Stop>,
    picture: &mut dyn FilmPicture,
    progress: &mut dyn FnMut(super::Stage),
) -> Result<Rendered> {
    use super::aac::{audio_specific_config, AacEncoder, BIT_RATE};
    use super::mp4::{Mp4Writer, Picture, Sound};
    use super::Stage;
    let stopped = || match &stop {
        Some(s) if s.load(std::sync::atomic::Ordering::Acquire) => Err(super::STOPPED.to_owned()),
        _ => Ok(()),
    };
    super::publish::publish_at(path, |temp| {
        let file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(temp)
            .map_err(|e| format!("The film could not be written: {e}"))?;
        let mut mp4 = Mp4Writer::create(file)?;
        let mut aac = AacEncoder::new(setup.rate)?;
        let sound = {
            let (aac, mp4) = (&mut aac, &mut mp4);
            let mut raw = (finish != Finish::AsIs).then(|| Scratch::new(stop.clone())).transpose()?;
            let sound = render_film_sound(
                song,
                setup,
                stop.clone(),
                &mut |frames| match raw.as_mut() {
                    Some(raw) => raw.write(frames),
                    None => aac.write(frames, &mut |p| mp4.sound(p)),
                },
                &mut |done| progress(Stage::Rendering(done * SOUND_SHARE)),
            )?;
            if let Some(raw) = raw.as_mut() {
                finish::master(raw, finish, setup.rate, LOSSY_CEILING_DBTP, &mut |frames| aac.write(frames, &mut |p| mp4.sound(p)), &mut |_| {})?;
            }
            sound
        };
        let priming = aac.priming();
        let sound_frames = aac.frames();
        aac.finish(&mut |p| mp4.sound(p))?;
        stopped()?;
        let frames = film_frames(sound.rendered.frames, setup.rate, size.fps);
        picture.start(&FilmPlan { width: size.width, height: size.height, fps: size.fps, frames, events: &sound.events })?;
        let mut reported = 0u32;
        let avcc = loop {
            stopped()?;
            match picture.next()? {
                FilmBatch::Frames(batch) => {
                    for frame in batch {
                        if frame.index != mp4.frames() || frame.index >= frames {
                            return Err(format!("The film's frames arrived out of order (frame {} after {}).", frame.index, mp4.frames()));
                        }
                        mp4.video(&frame.data, frame.key)?;
                    }
                    // Every 1 % of the picture.
                    if mp4.frames() * 100 / frames > reported * 100 / frames || mp4.frames() == frames {
                        reported = mp4.frames();
                        progress(Stage::Rendering(SOUND_SHARE + (1.0 - SOUND_SHARE) * f64::from(reported) / f64::from(frames)));
                    }
                }
                FilmBatch::Done { avcc } => break avcc,
            }
        };
        if mp4.frames() != frames {
            return Err(format!("The film has {} of its {frames} frames.", mp4.frames()));
        }
        stopped()?;
        progress(Stage::Finishing);
        let file = mp4.finish(
            &Picture { width: size.width, height: size.height, fps: size.fps, avcc },
            &Sound { rate: setup.rate, priming, frames: sound_frames, config: audio_specific_config(setup.rate).ok_or("No AAC at this rate.")?, bit_rate: BIT_RATE },
        )?;
        drop(file);
        Ok(sound.rendered)
    })
}

#[cfg(test)]
mod tests {
    use super::super::tests::{fixture, scratch, with_drums};
    use super::*;
    use std::fs;

    /// The film's sound is the audio export's, sample for sample (the
    /// published events change nothing in it), and every note the song
    /// plays lights at the time it sounds.
    #[test]
    fn a_films_sound_is_the_audio_exports_and_its_lights_fall_on_the_notes() {
        let dir = scratch("film-sound");
        let (mut song, setup) = fixture(&dir, 2);
        with_drums(&mut song);
        let mut plain = Vec::new();
        Bounce::prepare(song.clone(), &setup)
            .unwrap()
            .render(&mut |f| {
                plain.extend_from_slice(f);
                Ok(())
            }, &mut |_| {})
            .unwrap();
        let mut filmed = Vec::new();
        let film = render_film_sound(song.clone(), &setup, None, &mut |f| {
            filmed.extend_from_slice(f);
            Ok(())
        }, &mut |_| {})
        .unwrap();
        assert_eq!(film.rendered.frames as usize, filmed.len());
        assert!(plain == filmed, "the film's sound is the bounce's, bit for bit");
        let lights: Vec<f64> = film
            .events
            .iter()
            .filter(|e| matches!(e.kind, VisualEventKind::LightOn { .. }))
            .map(|e| e.seconds)
            .collect();
        assert!(!lights.is_empty(), "the song lights the scene");
        // Every note in the document lights within half a pull of its time.
        let rate = f64::from(setup.rate);
        let tolerance = pull_frames(setup.rate) as f64 / rate / 2.0 + 1e-6;
        let beats = (0..2).flat_map(|bar| {
            let bar = f64::from(bar) * 4.0;
            [bar, bar + 0.5, bar + 1.5, bar + 2.5, bar + 3.5]
        });
        for at in beats.map(|b| b * 60.0 / super::super::tests::TEMPO) {
            let near = lights.iter().map(|l| (l - at).abs()).fold(f64::INFINITY, f64::min);
            assert!(near <= tolerance, "a note at {at:.4}s lit {near:.4}s away (tolerance {tolerance:.4})");
        }
        fs::remove_dir_all(dir).unwrap();
    }
}
