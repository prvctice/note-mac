//! The song's control rules: what stands between a message from the song's
//! page (the transport, the tracks, a timeline edit) and the shared
//! [`Looper`](crate::looper::Looper). Every host that runs the looper (the
//! desktop's `Host`, the browser's session) applies these, so a message means
//! the same thing in both. Plain functions: no threads, clocks, files or host
//! state; a host passes in what it read and runs the commands it gets back
//! through its own port (see `docs/web/SONG-CONTROL.md`).
use crate::signature::TimeSignature;
use crate::{
    click_controller,
    config::TRACK_COUNT,
    looper::{self, Clip, Command, Mode, Response},
    timeline_notes::{Commit, NoteAction},
    transport,
};

/// The looper as the app runs it: `TRACK_COUNT` tracks, each song its own
/// number of them (a new song has one; `AddTrack` and `RemoveTrack` change
/// it), the transport's scheduling lead and interval, the click. `audio`:
/// the host records and plays audio tracks (the desktop does; a host without
/// audio input passes false).
pub fn looper_config(audio: bool) -> looper::Config {
    looper::Config {
        tracks: TRACK_COUNT,
        lookahead: transport::TIMING[0],
        lead: transport::TIMING[2],
        interval: transport::TIMING[1],
        click: true,
        audio,
        variable_tracks: true,
        ..looper::Config::default()
    }
}

/// The page's transport and track message (`loop`: `action`, `track`,
/// `value`) as the looper command it asks for. Refused with the reason the
/// page is told: a track the engine does not have, a value out of range, an
/// action that is not connected.
pub fn loop_command(
    action: &str,
    track: Option<u8>,
    value: Option<f64>,
    gesture: Option<u64>,
) -> Result<Command, &'static str> {
    Ok(match action {
        "record" => Command::Record,
        "play" => Command::Play,
        "finish" => Command::Finish(String::new()),
        "stop" => Command::Stop(String::new()),
        "undo" => Command::Undo,
        "redo" => Command::Redo,
        "clear" => Command::Clear,
        // Recorded knob movement off the part that owns layer `value`.
        "clearMovement" => Command::RegionClearMovement(
            value
                .filter(|v| v.is_finite() && *v >= 0.0)
                .ok_or("Invalid part")?,
        ),
        // One track more or fewer in the song (1 up to TRACK_COUNT; the
        // looper refuses past either end, and while recording).
        "addTrack" => Command::AddTrack,
        "duplicateTrack" | "duplicateTrackEmpty" => Command::DuplicateTrack {
            track: track.map(usize::from).filter(|&t| t < TRACK_COUNT).ok_or("Invalid track")?,
            content: action == "duplicateTrack",
        },
        // Any track (`track`: one the engine has; the looper refuses one
        // the song does not use), else the last; later tracks move up.
        "removeTrack" => match track {
            None => Command::RemoveTrack,
            Some(t) if usize::from(t) < TRACK_COUNT => Command::RemoveTrackAt(f64::from(t)),
            Some(_) => return Err("Invalid track"),
        },
        "arm" | "mute" | "solo" | "clearTrack" | "quantize" | "quantizeStrength" => {
            let t = f64::from(
                track
                    .filter(|t| usize::from(*t) < TRACK_COUNT)
                    .ok_or("Invalid track")?,
            );
            match action {
                "arm" => Command::Arm(t),
                "mute" => Command::Mute(t, value == Some(1.0)),
                "solo" => Command::Solo(t, value == Some(1.0)),
                "clearTrack" => Command::ClearTrack(t),
                "quantizeStrength" => Command::QuantizeStrength {
                    track: t,
                    strength: value
                        .filter(|v| (0.0..=1.0).contains(v))
                        .ok_or("Invalid quantize strength")?,
                    gesture,
                },
                _ => Command::Quantize(
                    t,
                    value.filter(|v| v.is_finite()).ok_or("Invalid quantize")?,
                ),
            }
        }
        // Record a MIDI track (`track`) and an audio track (`value`) in one
        // pass; either alone is one target.
        "targets" => Command::RecordTargets {
            midi: track
                .filter(|t| usize::from(*t) < TRACK_COUNT)
                .map(f64::from),
            audio: value.filter(|v| v.is_finite()),
        },
        "loop" => Command::SetLoop(value == Some(1.0)),
        // The time signature as its two numbers: 6/8 is 608.
        "meter" => Command::Meter(
            value
                .filter(|v| v.fract() == 0.0 && (0.0..10_000.0).contains(v))
                .and_then(|v| TimeSignature::new((v / 100.0) as u8, (v % 100.0) as u8))
                .ok_or("Invalid time signature")?,
        ),
        "length" => Command::SetLength(
            value
                .filter(|v| v.is_finite() && *v >= 0.0 && *v <= 4096.0)
                .ok_or("Invalid length")?,
        ),
        "locate" => Command::Locate(
            value
                .filter(|v| v.is_finite() && *v >= 0.0 && *v <= 4096.0)
                .ok_or("Invalid position")?,
        ),
        _ => return Err("Unknown track action"),
    })
}

/// A track's own name (`renameTrack`): a track the engine has, and a name no
/// longer than a few lines of text (the looper cleans it and refuses a track
/// the song does not use). None: not a message the engine takes.
pub fn rename_track(track: u8, name: Option<String>) -> Option<Command> {
    (usize::from(track) < TRACK_COUNT && name.as_ref().is_none_or(|n| n.len() <= 400))
        .then(|| Command::RenameTrack(f64::from(track), name))
}

/// A tempo the page may ask for (`tempo`), in beats a minute.
pub fn admits_tempo(bpm: f64) -> bool {
    bpm.is_finite() && (30.0..=240.0).contains(&bpm)
}

/// A note the timeline's editor auditions (`auditionOn`): a track the
/// engine has, a MIDI key, a velocity 0–1 (the desktop shell's
/// `translate`, and the web control).
pub fn admits_audition(track: u8, midi: u8, velocity: f64) -> bool {
    usize::from(track) < crate::config::TRACK_COUNT
        && midi <= 127
        && velocity.is_finite()
        && (0.0..=1.0).contains(&velocity)
}

/// A count-in the page may ask for (`countIn`), in bars.
pub fn admits_count_in(bars: u8) -> bool {
    bars <= 2
}

/// The page's click message (`click`: `action`, absent for a tap, and
/// `enabled` for `set`) as the click controller's command.
pub fn click_command(
    action: Option<&str>,
    enabled: Option<bool>,
) -> Result<click_controller::Command, &'static str> {
    Ok(match action.unwrap_or("tap") {
        "tap" => click_controller::Command::Tap,
        "tapTempo" => click_controller::Command::TapTempo,
        "set" => click_controller::Command::Set(enabled.ok_or("Missing click state")?),
        "start" => click_controller::Command::Start,
        "stop" => click_controller::Command::Stop,
        "sync" => click_controller::Command::Sync,
        _ => return Err("Unknown click action"),
    })
}

/// The song as it is saved and as the page reads it (`loop.document`): the
/// document's version (4 with drums), its instruments as text, the tracks in
/// use and no more (`LoopData::stored`). Moved from the desktop's file
/// writer (`native-window` `persistence/files.rs`), which calls it.
pub fn public_document(doc: &looper::Document) -> Result<crate::loop_format::LoopData, String> {
    Ok(crate::loop_format::LoopData {
        // A song with drums is version 4: older builds refuse it rather
        // than open it without its drums.
        version: if doc.drums.is_some() {
            doc.version.max(4)
        } else {
            doc.version
        },
        drums: doc.drums.as_deref().cloned(),
        length: doc.length,
        end_set: doc.end_set,
        cycle: doc.cycle,
        meter: doc.meter,
        layers: doc.layers.clone(),
        muted: doc.muted.clone(),
        soloed: doc.soloed.clone(),
        quantize: doc.quantize.clone(),
        strength: doc.strength.clone(),
        kinds: doc.kinds.clone(),
        sound: doc.sound.as_deref().cloned(),
        instruments: doc
            .instruments
            .iter()
            .map(|id| {
                id.as_ref()
                    .map(|id| {
                        String::from_utf16(&id.0)
                            .map_err(|_| "The instrument name is not valid Unicode.".to_owned())
                    })
                    .transpose()
            })
            .collect::<Result<_, _>>()?,
        tracks: doc.tracks,
        // Written only when a track has a name of its own (`stored`).
        names: Some(doc.names.clone()),
        // Written only while a strip has a unit (`stored`, `Document`).
        racks: doc.racks.as_deref().filter(|r| !r.is_empty()).cloned(),
    }
    // The tracks in use, and no more (a two-track song stores what it
    // always stored).
    .stored())
}

/// Why a timeline edit was refused, so the page can say it truly.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditRefusal {
    /// The edit was made against another revision of the song.
    Revision,
    /// A recording pass is under way (its count-in too): edits wait for it.
    Pass,
    /// The engine's own limit: past the song, over a repeat limit, no room.
    Engine,
}

/// Whether a timeline edit (`action`, made against `revision`) may run now,
/// with the looper in `mode` at `current` revision. Edits run while paused
/// or playing. On an empty song, the ruler can establish a range and a
/// paste can establish a part. A locate runs while overdubbing.
/// The cycle and the length wait for the take to end (an open
/// audio take keeps the geometry it began with). None: admitted.
pub fn admit_note_action(
    mode: Mode,
    current: u64,
    revision: u64,
    action: &NoteAction,
) -> Option<EditRefusal> {
    let starts_song = matches!(
        action,
        NoteAction::Cycle { .. }
        | NoteAction::Length { .. }
        | NoteAction::RegionPaste { .. }
        | NoteAction::Place {
            initialize_length: Some(_),
            ..
        }
    );
    let open = (mode == Mode::Empty && starts_song)
        || matches!(action, NoteAction::Locate { .. }) && mode == Mode::Overdubbing
        || matches!(mode, Mode::Paused | Mode::Playing);
    if !open {
        Some(if matches!(mode, Mode::Recording | Mode::Overdubbing) {
            EditRefusal::Pass
        } else {
            EditRefusal::Engine
        })
    } else if current != revision {
        Some(EditRefusal::Revision)
    } else {
        None
    }
}

/// The looper commands an admitted timeline edit runs.
#[derive(Clone, Debug)]
pub enum NotePlan {
    /// One command; [`note_outcome`] reads its response.
    One(Command),
    /// Notes placed as one undo step: the host runs `BatchBegin`, these in
    /// order (each `AddNote` answers its note's id, `OptionalNumber(Some)`,
    /// and anything else stops the placing; a `SetLength` follows the first
    /// note when the edit sets the song's length), then `BatchEnd`.
    /// [`placed`] is the outcome.
    Place(Vec<Command>),
}

/// The looper commands for an admitted timeline edit.
pub fn note_plan(action: &NoteAction) -> NotePlan {
    NotePlan::One(match action {
        NoteAction::Edit(edits) => Command::EditNotes(edits.clone()),
        NoteAction::Delete(ids) => Command::DeleteNotes(ids.clone()),
        NoteAction::RegionCopy { layer } => Command::RegionsCopy(vec![*layer as f64]),
        NoteAction::RegionPaste { clip, track, at } => Command::RegionsPaste {
            clip: Some(looper::PastedClip {
                regions: vec![],
                complete: Some(clip.clone()),
            }),
            track: Some(*track as f64),
            beat: Some(*at),
        },
        NoteAction::RegionDuplicate { layer } => Command::RegionDuplicate {
            index: *layer as f64,
            to: None,
            track: None,
        },
        NoteAction::RegionDuplicateAt { layer, track, at } => Command::RegionDuplicate {
            index: *layer as f64,
            to: Some(*at),
            track: Some(*track as f64),
        },
        NoteAction::RegionDelete { layer } => Command::RegionDelete(*layer as f64),
        NoteAction::AudioShape { layer, gain, fade_in, fade_out, gesture } => Command::AudioShape {
            index: *layer as f64,
            gain: *gain,
            fade_in: *fade_in,
            fade_out: *fade_out,
            gesture: *gesture,
        },
        NoteAction::Section { op, to } => Command::Section { op: *op, to: *to },
        NoteAction::RegionTrim { layer, start, end } => Command::RegionTrim {
            index: *layer as f64,
            start: *start,
            end: *end,
        },
        NoteAction::RegionSplit { layer, at } => Command::RegionSplit(*layer as f64, *at),
        NoteAction::ClearTrack { track } => Command::ClearTrack(*track as f64),
        NoteAction::RegionMove {
            layer,
            delta,
            track,
        } => Command::RegionMove {
            index: *layer as f64,
            delta: *delta,
            track: track.map(|t| t as f64),
        },
        NoteAction::RegionLoop { layer, times } => Command::RegionLoop(*layer as f64, *times),
        NoteAction::Cycle { start, end } => Command::SetCycle(Some(*start), Some(*end)),
        NoteAction::Length { length } => Command::SetLength(*length),
        NoteAction::Locate { at } => Command::Locate(*at),
        NoteAction::ChooseTake { group, take } => Command::ChooseTake(*group, *take),
        NoteAction::DeleteTake { group, take } => Command::DeleteTake(*group, *take),
        NoteAction::Place {
            track,
            initialize_length,
            ..
        } => {
            let mut commands = Vec::new();
            for (index, note) in action.additions().into_iter().enumerate() {
                commands.push(Command::AddNote(*track as f64, note));
                if index == 0 {
                    if let Some(length) = initialize_length {
                        commands.push(Command::SetLength(*length));
                    }
                }
            }
            return NotePlan::Place(commands);
        }
    })
}

/// What an admitted timeline edit did, as the page is told it.
#[derive(Clone, Debug, Default)]
pub struct NoteOutcome {
    /// The engine took it (false: its own limit refused it,
    /// [`EditRefusal::Engine`]).
    pub accepted: bool,
    /// None keeps the selection; Some replaces it.
    pub selection: Option<Vec<f64>>,
    /// An acknowledged destination part, or an explicit cleared region.
    pub region: Option<Option<usize>>,
    pub clipboard: Option<Clip>,
}

/// The outcome of a [`NotePlan::One`] edit from the looper's `response` to
/// its command. A [`NoteAction::Place`] is [`placed`].
pub fn note_outcome(action: &NoteAction, response: Response) -> NoteOutcome {
    let mut out = NoteOutcome {
        accepted: true,
        ..NoteOutcome::default()
    };
    // Each edit the engine answers with a plain yes or no.
    let answered = matches!(response, Response::Bool(true));
    out.selection = match action {
        NoteAction::Edit(_) => None,
        NoteAction::Delete(_) => Some(vec![]),
        NoteAction::RegionCopy { .. } => {
            if let Response::Clip(Some(clip)) = response {
                out.clipboard = Some(clip);
            } else {
                out.accepted = false;
            }
            None
        }
        NoteAction::RegionPaste { .. } => {
            if let Response::Indexes(Some(indexes)) = response {
                out.region = Some(indexes.first().copied());
                Some(vec![])
            } else {
                out.accepted = false;
                None
            }
        }
        NoteAction::RegionDuplicate { .. } | NoteAction::RegionDuplicateAt { .. } => {
            if let Response::OptionalNumber(Some(index)) = response {
                out.region = Some(Some(index as usize));
                Some(vec![])
            } else {
                out.accepted = false;
                None
            }
        }
        NoteAction::RegionDelete { .. }
        | NoteAction::Section { .. }
        | NoteAction::RegionSplit { .. }
        | NoteAction::DeleteTake { .. } => {
            out.accepted = answered;
            out.region = out.accepted.then_some(None);
            out.accepted.then(Vec::new)
        }
        NoteAction::RegionTrim { layer, .. } | NoteAction::AudioShape { layer, .. } => {
            out.accepted = answered;
            out.region = out.accepted.then_some(Some(*layer));
            out.accepted.then(Vec::new)
        }
        NoteAction::ClearTrack { .. } => {
            out.region = Some(None);
            Some(vec![])
        }
        // The engine's word: a move it refuses (onto a track of the other
        // kind, past the song) is not accepted.
        NoteAction::RegionMove { .. }
        | NoteAction::RegionLoop { .. }
        | NoteAction::Cycle { .. }
        | NoteAction::ChooseTake { .. } => {
            out.accepted = answered;
            None
        }
        // A placed edit's outcome is `placed`, not this.
        NoteAction::Length { .. } | NoteAction::Locate { .. } | NoteAction::Place { .. } => None,
    };
    out
}

/// The outcome of a [`NotePlan::Place`] edit: the placed notes' ids become
/// the selection.
pub fn placed(ids: Vec<f64>) -> NoteOutcome {
    NoteOutcome {
        accepted: true,
        selection: Some(ids),
        ..NoteOutcome::default()
    }
}

/// Whether a finished gesture may commit now, by the looper's `mode`: only
/// while paused or playing (never during a recording pass).
pub fn gestures_open(mode: Mode) -> bool {
    matches!(mode, Mode::Paused | Mode::Playing)
}

/// Admit a finished gesture's `commit` only against the revision it
/// previewed: `open` is the song's current revision while
/// [`gestures_open`], else None. A commit that changes nothing is refused.
pub fn admit_commit(open: Option<u64>, commit: &Commit) -> bool {
    open == Some(commit.revision) && !commit.edits.is_empty()
}

/// An output stream's timing reading: `frame` (the first frame of a
/// callback) reaches the speaker at `playback_ns`, on the device's clock;
/// the callback ran at `callback_ns` on that clock and at `mono_ns` on the
/// host's monotonic clock. The desktop reads it from its output anchor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OutputClock {
    pub frame: u64,
    pub playback_ns: u64,
    pub callback_ns: u64,
    pub mono_ns: u64,
    pub rate: u32,
}

/// The renderer-clock seconds of the music a player was hearing at
/// `mono_ns` (on the monotonic clock): the output clock maps the moment to
/// the frame reaching the speaker then (the output latency is in its
/// playback time), and the monitor latency (frames) leads back to the music
/// frame that became it. None for a clock without a rate.
pub fn heard_at(clock: OutputClock, mono_ns: u64, monitor_latency: u64) -> Option<f64> {
    if clock.rate == 0 {
        return None;
    }
    let rate = f64::from(clock.rate);
    // The moment on the device clock, then its distance from the frame the
    // clock says is heard at `playback_ns`.
    let host = i128::from(clock.callback_ns) + (i128::from(mono_ns) - i128::from(clock.mono_ns));
    let since = host - i128::from(clock.playback_ns);
    let heard = clock.frame as f64 + since as f64 * rate / 1e9;
    let at = (heard - monitor_latency as f64) / rate;
    at.is_finite().then_some(at)
}

/// Moments older than this (seconds) are not a played note's (a stale or
/// foreign timestamp): the note records at the current beat instead.
pub const MAX_STRIKE_AGE: f64 = 1.0;

/// A heard moment `at` as the moment a played note records at, the
/// renderer clock now being `now`: None when it is too old to be one.
pub fn strike_moment(at: f64, now: f64) -> Option<f64> {
    (now - at <= MAX_STRIKE_AGE).then_some(at)
}

// ===== The drum machine's messages (docs/web/WEB-DRUMS.md): `drum` (an
// edit), `drumFill` and `drumHit` (a live pad), as the desktop shell and
// host admit them.

/// A drum edit the page may send (`drum`): a live pad is a `drumHit`, never
/// an edit (the desktop shell's refusal, the text the page is told).
pub fn admits_drum_edit(edit: &crate::drum_machine::DrumEdit) -> Result<(), &'static str> {
    if matches!(edit, crate::drum_machine::DrumEdit::RecordHit { .. }) {
        return Err("A live pad is a drumHit, not an edit.");
    }
    Ok(())
}

/// Why a drum edit naming a kit is refused: `SetKit` with a kit the sound
/// host does not have (`known` says which it has: the stock kits). The
/// desktop host's refusal, the text the page is told.
pub fn drum_kit_refusal(
    edit: &crate::drum_machine::DrumEdit,
    known: impl Fn(&str) -> bool,
) -> Option<String> {
    match edit {
        crate::drum_machine::DrumEdit::SetKit { kit } if !known(kit) => {
            Some(format!("There is no drum kit called {kit}."))
        }
        _ => None,
    }
}

/// A live pad the page may play (`drumHit`): a General MIDI drum note one
/// of the machine's pads plays, a velocity 0–1 and, if given, an input
/// quantize strength 0–1 (the desktop shell's `translate`).
pub fn admits_drum_hit(pad: u8, velocity: f64, strength: Option<f64>) -> bool {
    crate::drum_machine::voice_for_pad(pad).is_some()
        && velocity.is_finite()
        && (0.0..=1.0).contains(&velocity)
        && strength.is_none_or(|s| s.is_finite() && (0.0..=1.0).contains(&s))
}

/// The input quantize strength a live pad records with: as given when it is
/// a number (kept within 0–1), else full.
pub fn drum_hit_strength(strength: f64) -> f64 {
    if strength.is_finite() {
        strength.clamp(0.0, 1.0)
    } else {
        1.0
    }
}

/// The transport plays a pass that takes recorded pads: recording or
/// overdubbing, past its count-in and not waiting for a first note.
pub fn records_drums(state: &looper::Publication) -> bool {
    state.phase.records()
}

/// Live recording's undo gestures: their own range, apart from the page's.
pub const PAD_GESTURE_BASE: u64 = 1 << 62;

/// The undo gesture a recording pass's live pads share: one undo step a
/// pass (the desktop host's `record_gesture` and `drums_follow`).
#[derive(Clone, Copy, Debug, Default)]
pub struct PadGestures {
    gesture: Option<u64>,
    passes: u64,
}
impl PadGestures {
    /// The gesture this pass's pads record under.
    pub fn gesture(&mut self) -> u64 {
        *self.gesture.get_or_insert(PAD_GESTURE_BASE | self.passes)
    }
    /// The looper published (`recording`: it records or overdubs): a pass
    /// that ended ends its pads' gesture.
    pub fn follow(&mut self, recording: bool) {
        if !recording && self.gesture.take().is_some() {
            self.passes = self.passes.wrapping_add(1);
        }
    }
}

// ===== The Mixer (docs/web/WEB-MIXER.md).

/// The page's `mixer` message (`strip`, `key`, `value`: one of a strip's
/// controls) as the host's mixer takes it, with the reason the page is told
/// otherwise: a strip past the master or a value that is not a number, a
/// key that is not a strip's.
pub fn mixer_message(
    strip: usize,
    key: &str,
    value: f64,
) -> Result<(usize, crate::mixer::Key, f64), &'static str> {
    use crate::mixer::Key;
    if !(strip <= TRACK_COUNT && value.is_finite()) {
        return Err("Invalid desktop command");
    }
    let key = match key {
        "level" => Key::Level,
        "pan" => Key::Pan,
        "low" => Key::Low,
        "mid" => Key::Mid,
        "high" => Key::High,
        "reverb" => Key::Reverb,
        "lowCut" => Key::LowCut,
        _ => return Err("Unknown mixer key"),
    };
    Ok((strip, key, value))
}
/// The page's `spectrum` message: the strip the Mixer's display analyses (a
/// track, or the master at `TRACK_COUNT`), none for any other.
pub fn spectrum_message(strip: Option<usize>) -> Option<usize> {
    strip.filter(|&s| s <= TRACK_COUNT)
}

/// The looper's track places as a host last followed them
/// ([`looper::Publication::track_ids`]), and the settings of places whose
/// track left (an undo may bring it back), newest last: what lets each
/// track's own settings outside the song (its mixer strip; on the desktop,
/// its audio input too) go where its track goes.
#[derive(Clone, Debug, Default)]
pub struct TrackPlaces<T> {
    pub places: Vec<u64>,
    pub stashed: Vec<(u64, T)>,
}
/// What [`TrackPlaces::follow`] found.
#[derive(Clone, Debug, PartialEq)]
pub enum PlaceMoves<T> {
    /// Nothing to do: the same places, or the first ones seen.
    Kept,
    /// The places changed: `next` is each place's settings now (a moved
    /// track's own, a returning track's from aside, a new track's
    /// default); the host applies them, then calls [`TrackPlaces::settle`]
    /// with the same ids.
    Changed { next: Vec<T> },
}
/// How many settings of tracks that left are kept.
pub const STASHED_PLACES: usize = 64;
impl<T: Copy + Default> TrackPlaces<T> {
    /// Follow the looper's track places `ids` (a track removed from the
    /// middle: the later ones move up; its undo moves them back), with each
    /// place's settings now (`old`, by place): a track that left keeps its
    /// own aside, every place's settings go where its track went, a place
    /// left empty takes a new track's (the default).
    pub fn follow(&mut self, ids: &[u64], old: impl Fn(usize) -> T) -> PlaceMoves<T> {
        if ids.is_empty() || self.places == ids {
            return PlaceMoves::Kept;
        }
        if self.places.len() != ids.len() {
            self.places = ids.to_vec();
            return PlaceMoves::Kept;
        }
        let old_ids = self.places.clone();
        let old: Vec<T> = (0..old_ids.len()).map(old).collect();
        for (t, id) in old_ids.iter().enumerate() {
            if !ids.contains(id) {
                self.stashed.retain(|(i, _)| i != id);
                self.stashed.push((*id, old[t]));
            }
        }
        let over = self.stashed.len().saturating_sub(STASHED_PLACES);
        self.stashed.drain(..over);
        let next = ids
            .iter()
            .map(|id| {
                old_ids
                    .iter()
                    .position(|o| o == id)
                    .map(|j| old[j])
                    .or_else(|| self.stashed.iter().rev().find(|(i, _)| i == id).map(|(_, v)| *v))
                    .unwrap_or_default()
            })
            .collect();
        PlaceMoves::Changed { next }
    }
    /// The host applied [`PlaceMoves::Changed`]: these are the places now.
    pub fn settle(&mut self, ids: &[u64]) {
        self.stashed.retain(|(i, _)| !ids.contains(i));
        self.places = ids.to_vec();
    }
}

#[cfg(test)]
#[path = "song_control_tests.rs"]
mod tests;
