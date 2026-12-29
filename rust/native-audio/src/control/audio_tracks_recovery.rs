//! A take the app was still recording when it closed is put back into the
//! song that recorded it.
//!
//! - When a take starts, a start note (`take-N.start.json`, beside the take)
//!   says where its first sample sits in the song: its track, song beat and
//!   tempo, worked out as the looper places the take's layer.
//! - When the take folder is set, `.wav.partial` files left behind become
//!   playable takes (`audio_input::recover_partials`). A partial written in
//!   the last few seconds is left for a second pass a few seconds later, so
//!   a relaunch moments after a crash recovers it in that same launch.
//! - Once the open song has loaded, [`Host::place_recovered_takes`] puts each
//!   recovered take no layer names back where it began, as a new part. Only
//!   the song in the start note can receive it. Legacy takes without an
//!   owner can only return to the startup song. A cycle pass that was
//!   already kept is named by its song and stays as it is.
//! - Start notes of takes that finished normally are removed on that same
//!   pass: they are only for takes left behind.
use super::*;
use note_core::loop_format;
use note_core::looper::{self, Command, Response};
use serde_json::json;
use std::time::Duration;

/// A second recovery pass runs this long after the take folder is set
/// (past `recover_partials`'s quiet window).
const LATE_RECOVERY: Duration = Duration::from_secs(4);

fn start_path(dir: &Path, id: &str) -> PathBuf {
    dir.join(format!("{id}.start.json"))
}
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Start {
    track: usize,
    at: f64,
    bpm: f64,
    song: Option<String>,
}

fn read_start(dir: &Path, id: &str) -> Option<Start> {
    let value: Value = serde_json::from_slice(&std::fs::read(start_path(dir, id)).ok()?).ok()?;
    let track = value["track"].as_u64().filter(|&t| (t as usize) < TRACKS)? as usize;
    let at = value["at"].as_f64().filter(|b| b.is_finite())?;
    let bpm = value["bpm"]
        .as_f64()
        .filter(|b| b.is_finite() && *b > 0.0)?;
    if value["id"].as_str()? != id {
        return None;
    }
    let song = match value["version"].as_u64()? {
        1 => None,
        2 => Some(value["song"].as_str().filter(|s| !s.is_empty())?.to_owned()),
        _ => return None,
    };
    Some(Start { track, at, bpm, song })
}

/// The song beat of a take's first sample, as the looper places its layer
/// (`add_audio_layer`): the transport beat, in song beats of the loop's
/// cycle when the song loops.
pub(in crate::control) fn first_sample_at(
    beat: f64,
    publication: Option<&looper::Publication>,
) -> f64 {
    let Some(p) = publication.filter(|p| p.r#loop && p.beats > 0.0) else {
        return beat;
    };
    let (lo, len) = if p.cycle.end - p.cycle.start > 1e-9 {
        (p.cycle.start, p.cycle.end - p.cycle.start)
    } else {
        (0.0, p.beats)
    };
    beat + lo - (beat / len).floor().max(0.0) * len
}

impl AudioTracks {
    /// A take began: note where its first sample sits in the song.
    pub(in crate::control) fn note_start(&mut self, number: f64, track: usize, at: f64, bpm: f64) {
        let Ok(dir) = self.store() else { return };
        let id = format!("take-{}", number as u64);
        if let Some(recording) = self.recording.as_mut().filter(|r| r.id == id) {
            recording.bpm = bpm;
        }
        let mut note = json!({"version": 1, "id": id, "track": track, "at": at, "bpm": bpm});
        if let Some(source) = &self.song_source {
            // A missing desktop owner is deliberately not a legacy take.
            note["version"] = json!(2);
            note["song"] = json!(source());
        }
        // The take still records; only putting it back after a crash is lost,
        // which is worth saying. (The writer thread syncs the note.)
        let path = start_path(&dir, &id);
        let written = serde_json::to_vec(&note)
            .map_err(std::io::Error::from)
            .and_then(|bytes| std::fs::write(&path, bytes));
        if let Err(error) = written {
            let _ = std::fs::remove_file(&path);
            self.notice = Notice::Said(format!(
                "This take is recording, but NOTE could not note where it began, so it would not come back after a crash: {error}"
            ));
            self.changed();
        }
    }
    /// Recover the partials in `dir` that are quiet now, and drop the start
    /// notes of takes that are no longer being written.
    pub(super) fn recover_from(&mut self, dir: &Path) {
        // The takes a recorder writes now (the live one and any still
        // closing) are never recovered from under it.
        let live: Vec<&str> = self
            .recording
            .iter()
            .chain(&self.closing)
            .map(|r| r.id.as_str())
            .collect();
        let importing: Vec<String> = self.imports.live().map(str::to_owned).collect();
        crate::audio_import::sweep(dir, &importing);
        let found = audio_input::recover_partials(dir, &live);
        for r in &found {
            if let Some(start) = read_start(dir, &r.id) {
                crate::audio_follow::count_at(dir, &r.id, start.bpm);
            }
            self.recovered.push(RecoveredTake {
                id: r.id.clone(),
                seconds: r.frames as f64 / f64::from(r.rate.max(1)),
                recorded_ms: std::fs::metadata(&r.path)
                    .and_then(|m| m.modified())
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|d| d.as_millis() as f64),
                track: None,
                start: read_start(dir, &r.id),
                settled: false,
            });
        }
        let recording = self.recording.as_ref().map(|r| r.id.clone());
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let name = entry.file_name();
            let Some(id) = name.to_str().and_then(|n| n.strip_suffix(".start.json")) else {
                continue;
            };
            let unfinished = dir.join(format!("{id}.wav.partial")).exists();
            let waiting = self.recovered.iter().any(|r| r.id == id && !r.settled);
            if !unfinished && !waiting && recording.as_deref() != Some(id) {
                let _ = std::fs::remove_file(entry.path());
            }
        }
        if !found.is_empty() {
            self.changed();
        }
    }
    /// The second pass, once, a few seconds after the folder was set.
    fn recover_late(&mut self) {
        let due = self
            .late_recovery
            .is_some_and(|at| at.elapsed() >= LATE_RECOVERY);
        if !due {
            return;
        }
        self.late_recovery = None;
        if let Some(dir) = self.dir.clone() {
            self.recover_from(&dir);
        }
    }
    fn settle_recovered(&mut self, id: &str, track: Option<usize>) {
        if let Some(r) = self.recovered.iter_mut().find(|r| r.id == id) {
            r.track = track;
            r.settled = true;
            self.changed();
        }
        if track.is_some() {
            if let Some(dir) = self.dir.clone() {
                let _ = std::fs::remove_file(start_path(&dir, id));
            }
        }
    }
}

/// The open song with `take` (track, first-sample beat, tempo, seconds)
/// added as a part, or why it cannot be: the track holds notes.
fn with_part(
    doc: Option<looper::Document>,
    id: &str,
    (track, at, bpm): (usize, f64, f64),
    seconds: f64,
    bar: f64,
) -> Option<looper::Document> {
    let mut doc = doc.unwrap_or_else(|| looper::Document {
        version: 0,
        length: 0.0,
        end_set: false,
        cycle: None,
        meter: None,
        layers: vec![],
        muted: vec![false; TRACKS],
        soloed: vec![false; TRACKS],
        quantize: vec![0.0; TRACKS],
        strength: vec![],
        instruments: vec![None; TRACKS],
        kinds: vec![TrackKind::Midi; TRACKS],
        sound: None,
        drums: None,
        // As a song saved before songs chose their count reads.
        tracks: None,
        names: Vec::new(),
        racks: None,
    });
    doc.kinds.resize(TRACKS, TrackKind::Midi);
    let notes = doc
        .layers
        .iter()
        .any(|l| l.track == track as f64 && l.audio.is_none() && !l.notes.is_empty());
    if notes {
        return None;
    }
    let end = at + seconds * bpm / 60.0;
    let start = at.max(0.0);
    if end - start < 1.0 / 64.0 {
        return None;
    }
    doc.kinds[track] = TrackKind::Audio;
    doc.layers.push(loop_format::Layer {
        track: track as f64,
        span: Some([start, end]),
        audio: Some(loop_format::AudioClip::new(id.to_owned(), at)),
        ..Default::default()
    });
    if end > doc.length {
        doc.length = loop_format::bar_length(end, bar).min(loop_format::MAX_BEATS);
    }
    // A take recovered onto a track past the song's count puts it in use.
    doc.tracks = doc.tracks.map(|n| n.max(track + 1));
    let tracks = doc.tracks.unwrap_or_else(|| {
        loop_format::inferred_tracks(&doc.kinds, &doc.layers, doc.sound.as_deref())
    });
    let version = loop_format::version_for(
        &doc.kinds,
        &doc.layers,
        doc.sound.as_deref(),
        doc.drums.as_deref(),
        tracks,
    );
    let version = loop_format::with_racks(version, doc.racks.as_deref());
    doc.version = loop_format::with_editing(version, &doc.quantize, &doc.strength, &doc.layers, doc.meter, doc.drums.as_deref());
    Some(doc)
}

impl Host {
    /// Install the Library's lightweight identity reader before opening the
    /// audio folder. It never locks the song files or the list transaction.
    pub fn set_recording_song_source(
        &mut self,
        source: impl Fn() -> Option<String> + Send + Sync + 'static,
    ) -> Result<()> {
        let audio = self.audio_tracks()?;
        audio.startup_song = source();
        audio.song_source = Some(Box::new(source));
        Ok(())
    }

    /// Put each recovered take that no layer of the open song names back
    /// where it began, as a new part (one step: Load). Call once the open
    /// song has loaded; it waits while the looper records. Returns whether
    /// the song changed.
    pub fn place_recovered_takes(&mut self) -> Result<bool> {
        self.place_recovered_takes_after_restore(true)
    }

    /// A refused restore must never be replaced by a newly recovered part.
    pub fn place_recovered_takes_after_restore(&mut self, ready: bool) -> Result<bool> {
        let Some(audio) = self.audio.as_mut() else {
            return Ok(false);
        };
        audio.recover_late();
        let pending: Vec<RecoveredTake> = audio
            .recovered
            .iter()
            .filter(|r| !r.settled)
            .cloned()
            .collect();
        if pending.is_empty() {
            return Ok(false);
        }
        // Recheck at placement (including the delayed pass). In stand-alone
        // hosts without a Library, only legacy single-song takes apply.
        let library = audio.song_source.is_some();
        let current = audio.song_source.as_ref().and_then(|source| source());
        let startup = audio.startup_song.clone();
        let Some(view) = self.snapshot().looper.filter(|_| ready) else {
            let audio = self.audio.as_mut().unwrap();
            for r in &pending {
                audio.settle_recovered(&r.id, None);
            }
            return Ok(false);
        };
        if view.state.phase.in_pass() {
            return Ok(false);
        }
        let bar = match self.song_meter() {
            Some(meter) => meter.bar(),
            None => match self.click_command(note_core::click_controller::Command::Meter) {
                Ok(note_core::click_controller::Outcome::Number(m)) if m >= 1.0 => m.round(),
                _ => 4.0,
            },
        };
        let mut doc = view.document.as_ref().clone();
        let mut placed = Vec::new();
        for r in &pending {
            let named = doc.as_ref().and_then(|d| {
                d.layers
                    .iter()
                    .find(|l| l.audio.as_ref().is_some_and(|a| a.id == r.id))
                    .map(|l| l.track as usize)
            });
            if let Some(track) = named {
                self.audio
                    .as_mut()
                    .unwrap()
                    .settle_recovered(&r.id, Some(track));
                continue;
            }
            let start = r.start.as_ref().filter(|s| match s.song.as_deref() {
                Some(owner) => current.as_deref() == Some(owner),
                None if library => current.is_some() && current == startup,
                None => true,
            });
            if let Some(s) = start {
                if let Some(next) = with_part(doc.clone(), &r.id, (s.track, s.at, s.bpm), r.seconds, bar) {
                    doc = Some(next);
                    placed.push((r.id.clone(), s.track));
                    continue;
                }
            }
            self.audio.as_mut().unwrap().settle_recovered(&r.id, None);
        }
        if placed.is_empty() {
            return Ok(false);
        }
        let loaded = matches!(
            self.loop_command(Command::Load(doc.unwrap(), String::new()))?,
            Response::Bool(true)
        );
        let audio = self.audio.as_mut().unwrap();
        for (id, track) in placed {
            audio.settle_recovered(&id, loaded.then_some(track));
        }
        Ok(loaded)
    }
}
