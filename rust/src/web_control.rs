//! The song's control side for a host without a native side (the browser):
//! the shared looper ([`looper::Looper`]) and click controller
//! ([`click_controller::Controller`]) run here, on the page's thread, as the
//! desktop host's control thread runs them (`rust/native-audio`,
//! `control/loop_host.rs` and `control/click_host.rs`). Every page message
//! becomes a looper or click command through [`song_control`]; the effects
//! that make sound (a click, a cancelled click) come back as [`Op`]s, one
//! batch per call, for the host to hand to its renderer (the browser's web
//! session in an AudioWorklet), which plays them through the renderer's own
//! click lane as the desktop does. The page's three lanes (`loop`,
//! `transport`, `click`) are shaped here in the desktop's wire shapes
//! (`note-desktop-protocol` `LoopData`, `TransportState`, `ClickState`).
//!
//! The clock is the engine's: the host passes the renderer's time (seconds)
//! with every call. Timers (the looper's tick, the metronome's) are the
//! desktop's queue ([`crate::timers::Timers`]) on that clock; the host calls
//! [`WebControl::pump`] often (the desktop pumps every block; the page every
//! few milliseconds). docs/web/WEB-TIMELINE.md.
use crate::click_controller::{self as click, ClickState};
use crate::config::TRACK_COUNT;
use crate::looper::{self, Advance, Command, Effect, Reply, Response};
use crate::timers::Timers;
use crate::drum_machine::{self, DrumEdit, HitSound, Quantize};
use crate::mixer::{self, MixerState, Shape, Strip};
use crate::{metronome, settings, song_control, transport};
use serde::Serialize;
use serde_json::{json, Value};

mod recall;
mod settings_undo;
mod song_file;

/// Which clicks a cancel reaches: the looper's (count-in and loop clicks)
/// or the free metronome's. The desktop's `click_host::Scope`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Scope {
    Loop,
    Metronome,
}
/// What the renderer is asked to do, in order; one call's are one batch.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Op {
    /// Monitor level shared by the metronome, loop clicks and count-in.
    ClickVolume { percent: u8 },
    /// A click at renderer time `at` (seconds), sent ahead of it.
    Click { at: f64, accent: bool, scope: Scope },
    /// The clicks not yet cancelled, of `scope` (all: none) and at or after
    /// `from` (all: none), stop: the desktop's `cancel_clicks`.
    CancelClicks {
        scope: Option<Scope>,
        from: Option<f64>,
    },
    /// A song's note on `track` at renderer time `when` (none: now), its
    /// velocity as the song holds it: the looper's `NoteOn`, for the
    /// renderer's side to schedule as the desktop host's `loop_effect` does.
    NoteOn {
        midi: f64,
        velocity: f64,
        when: Option<f64>,
        track: usize,
    },
    /// A song's key-up on `track` at `when` (none: now): the looper's
    /// `NoteOff`.
    NoteOff {
        midi: f64,
        when: Option<f64>,
        track: usize,
    },
    /// The song's notes and drum hits not yet started are withdrawn (built
    /// voices stop), what is due by `now` having happened first: the
    /// looper's `Cancel` (the desktop host's `cancel_source(now, "loop")`,
    /// then its drum pattern's).
    CancelNotes { now: f64 },
    /// Song tracks moved while notes sound: each `[from, to]` track's held
    /// notes are `to`'s from now on (their key-ups name it), all at once,
    /// sounding on: the looper's `MoveTracks` (the desktop host's
    /// `NoteBus::move_tracks`).
    MoveTracks { moves: Vec<(usize, usize)> },
    /// The timeline editor's audition: `midi` at `velocity` sounds on
    /// `track`'s instrument, owned as the track's playback (the desktop
    /// host's `audition_on`).
    AuditionOn { track: usize, midi: f64, velocity: f64 },
    /// The auditioned note ends (`audition_off`).
    AuditionOff { track: usize, midi: f64 },
    /// Recall's keys cannot lift the player's or a track's voices.
    RecallNote { on: bool, midi: u8, velocity: f32 },
    /// A drum pattern's hit at renderer time `when`: the looper's `Hit`,
    /// for the renderer's side to build ahead and queue as the desktop
    /// host's `loop_hit` does (withdrawn by a `CancelNotes`).
    Hit {
        voice: usize,
        pad: u8,
        velocity: f64,
        when: f64,
        step: u8,
        sound: HitSound,
    },
    /// A live pad, sounding now (the desktop host's `drum_hit` after the
    /// looper's part): `step` the step it recorded, if it did.
    PadHit {
        voice: usize,
        pad: u8,
        velocity: f64,
        step: Option<u8>,
        sound: HitSound,
    },
    /// The song's drums changed: its kit's id (none: the song has no
    /// drums) and the drums' strip (level dB, pan). The renderer's side
    /// installs the kit and sets the strip as the desktop host's
    /// `sync_drum_kit` and `sync_drum_fader` do.
    Drums {
        kit: Option<String>,
        level: f64,
        pan: f64,
        /// What the drums send into the song's room, 0…1.
        reverb: f64,
        /// Their low cut's corner in Hz (0: off).
        #[serde(rename = "lowCut")]
        low_cut: f64,
    },
    /// Silent strips (one bit per track, then drums). Let the renderer glide
    /// their gain, keeping the notes underneath in time with the song.
    /// Drum edits and track removals apply at the next service, as they
    /// do in the desktop host's pump. Other gate changes apply immediately.
    MuteGates { mask: u32, deferred: bool },
    /// One control of one Mixer strip (`key`: its place in
    /// [`mixer::KEYS`]: level, pan, low, mid, high) at its value now (dB,
    /// pan −1…1): the renderer's side sends it as the desktop host's
    /// `set_mixer` does (`note_audio_render::strip_control`).
    Strip { strip: usize, key: u8, value: f64 },
    /// Every strip at once (the tracks', then the master's), as the
    /// desktop host sends them when tracks moved (`follow_track_moves`).
    Strips { strips: Vec<Strip> },
    /// The strip the Mixer's display analyses (none: none), as the desktop
    /// host's `set_spectrum`.
    Spectrum { strip: Option<usize> },
    /// Undo or Redo brought back instrument `id`'s own Release, Tone and
    /// Reverb: for the page, which keeps them (attack and release in
    /// seconds, brightness of 8500 Hz).
    Voice {
        id: String,
        attack: f64,
        release: f64,
        brightness: f64,
        reverb: f64,
    },
    /// The control changed the song's sound itself (an Undo or Redo, an
    /// instrument that opens as itself): for the page, whose pad, knobs and
    /// square show it. An empty song has no document to read it from.
    SongSound {
        sound: Option<Box<crate::loop_format::SongSound>>,
    },
}
#[derive(Clone, Copy, Debug)]
enum Timer {
    LoopTick,
    MetroTick,
}
/// The instrument a track added to the song starts on (the desktop host's
/// `NEW_TRACK_INSTRUMENT`, the stock suite being installed).
pub const NEW_TRACK_INSTRUMENT: &str = "note-overtone";
/// The desktop host's tempo before any is set.
pub const START_TEMPO: f64 = 100.0;

/// The view the lanes are made from (the desktop's `LoopSnapshot`).
#[derive(Default)]
struct View {
    publication: Option<looper::Publication>,
    revision: u64,
    notes: Vec<looper::DrawnNote>,
    pass: Vec<looper::DrawnNote>,
    regions: Vec<looper::Region>,
    regions_revision: Option<u64>,
    /// Counts every time `regions` is replaced ([`Self::lanes_since`]'s
    /// key: while a pass records they are rebuilt on every refresh).
    regions_stamp: u64,
    takes: Vec<Vec<looper::TakeGroup>>,
    instruments: Vec<Option<String>>,
    document: Option<looper::Document>,
    position: f64,
    /// [`looper::Looper::motion`] for `position`.
    at: f64,
    rate: f64,
    can_undo: bool,
    can_redo: bool,
    quantize: [f64; TRACK_COUNT],
    strength: [f64; TRACK_COUNT],
}

pub struct WebControl {
    looper: looper::Looper,
    controller: click::Controller,
    metro: metronome::Metronome,
    metro_timer: Option<u32>,
    timers: Timers<Timer>,
    /// The renderer's time now (seconds), and the last time a call gave
    /// (the desktop's `wall`, which its timers run on).
    now: f64,
    wall: f64,
    tempo: f64,
    enabled: bool,
    count_in: u8,
    click_volume: u8,
    state: ClickState,
    beat: Option<f64>,
    answered: u32,
    dirty: bool,
    view: View,
    /// The player's instrument (the selection): the armed track plays it.
    selection: String,
    ops: Vec<Op>,
    /// When the input being handled now was heard (renderer seconds), while
    /// [`Self::struck`] runs it: the desktop host's `strike`.
    strike: Option<f64>,
    /// The note the timeline's editor auditions (track, key): the desktop
    /// host's `Audition`.
    audition: Option<(usize, f64)>,
    recall: recall::Recall,
    /// The drum kits the renderer has (the page tells: the engine lists
    /// them), the song's drums as last sent (kit, level, pan), the undo
    /// gesture a pass's live pads share.
    kits: Vec<String>,
    drums: Option<Option<(String, f64, f64, f64, f64)>>,
    pads: song_control::PadGestures,
    /// The Mixer's strips (the tracks' and the master's), as the desktop
    /// host keeps them; and the track places they follow
    /// (`song_control::TrackPlaces`). Portable songs carry these settings.
    mixer: MixerState,
    mute_mask: u32,
    /// File properties outside the undoable arrangement, including the mix
    /// controls represented only on desktop.
    song_properties: serde_json::Map<String, Value>,
    places: song_control::TrackPlaces<Strip>,
    /// The lanes' parts as last serialised, each with its revision
    /// ([`Self::lanes_since`]).
    lanes: LaneCache,
}
type Result<T> = std::result::Result<T, String>;

impl WebControl {
    /// The control side at renderer time `now`, the player's instrument
    /// `selection`: the app's looper without audio tracks
    /// ([`song_control::looper_config`]), emptied as the desktop host starts
    /// it, at the desktop's starting tempo, the click off.
    pub fn new(now: f64, selection: &str) -> Result<Self> {
        let mut control = Self {
            looper: looper::Looper::new(song_control::looper_config(false)).with_live_mixer(),
            controller: click::Controller::new(),
            metro: metronome::Metronome::default(),
            metro_timer: None,
            timers: Timers::default(),
            now,
            wall: now,
            tempo: START_TEMPO,
            enabled: false,
            count_in: 0,
            click_volume: crate::music_settings::DEFAULT_METRONOME_VOLUME,
            state: ClickState::Off,
            beat: None,
            answered: 0,
            dirty: true,
            view: View::default(),
            selection: selection.to_owned(),
            ops: Vec::new(),
            strike: None,
            audition: None,
            recall: Default::default(),
            kits: Vec::new(),
            drums: None,
            pads: Default::default(),
            mixer: MixerState::new(Shape::new(TRACK_COUNT as u32)),
            mute_mask: 0,
            song_properties: Default::default(),
            places: Default::default(),
            lanes: LaneCache::default(),
        };
        control.loop_command(Command::NewSong)?;
        control.take_ops();
        Ok(control)
    }
    /// The renderer's time moved to `now` (seconds).
    pub fn at(&mut self, now: f64) {
        if now.is_finite() && now >= self.now {
            self.now = now;
            self.wall = now;
        }
    }
    /// The ops made since the last call, in order (one batch).
    pub fn take_ops(&mut self) -> Vec<Op> {
        std::mem::take(&mut self.ops)
    }
    pub fn selection(&self) -> &str {
        &self.selection
    }
    pub fn tempo(&self) -> f64 {
        self.tempo
    }
    /// The armed track (0 before the looper has published).
    pub fn armed(&self) -> usize {
        self.view.publication.as_ref().map_or(0, |p| p.armed)
    }
    /// Each track's own instrument as the song names it (`None`: it plays
    /// the selection).
    pub fn track_instruments(&self) -> &[Option<String>] {
        &self.view.instruments
    }

    // ===== The page's messages.

    /// A page message (`desktop_command`'s `message`) this side answers:
    /// `loop`, `renameTrack`, `tempo`, `countIn`, `clickVolume`, `click`, `instrument`,
    /// `trackInstrument`. `Ok(None)`: not one of them. Refused as the
    /// desktop refuses it (the same reasons). A message may carry `heard`
    /// (renderer seconds: when the player was hearing the music as they
    /// pressed it, [`heard_from_output`]): it is handled struck there, as
    /// the desktop session handles every transport command
    /// ([`Self::struck`]).
    pub fn message(&mut self, message: &Value) -> Result<Option<Value>> {
        let heard = message
            .get("heard")
            .and_then(Value::as_f64)
            .filter(|h| h.is_finite());
        self.struck(heard, |c| c.handle(message))
    }
    fn handle(&mut self, message: &Value) -> Result<Option<Value>> {
        let text = |key: &str| message.get(key).and_then(Value::as_str);
        let number = |key: &str| message.get(key).and_then(Value::as_f64);
        let small = |key: &str| {
            message
                .get(key)
                .and_then(Value::as_u64)
                .and_then(|v| u8::try_from(v).ok())
        };
        // A drag still on a control: its moves are one undo step.
        let gesture = message.get("gesture").and_then(Value::as_u64);
        match text("type") {
            Some("recall") => {
                let action = serde_json::from_value(message["action"].clone())
                    .map_err(|_| "Invalid Recall command.")?;
                self.recall(action, text("instrument")).map(Some)
            }
            Some("loop") => {
                let ticket = message
                    .get("ticket")
                    .and_then(Value::as_u64)
                    .and_then(|t| u32::try_from(t).ok());
                let result = song_control::loop_command(
                    text("action").unwrap_or_default(),
                    small("track"),
                    number("value"),
                    gesture,
                )
                .map_err(str::to_owned)
                .and_then(|command| self.hand_loop(command));
                // Run or refused, the request is answered (the desktop
                // session's `LoopRequest`).
                if let Some(ticket) = ticket {
                    self.answered = self.answered.max(ticket);
                }
                result.map(|_| Some(Value::Null))
            }
            Some("renameTrack") => {
                let track = small("track").ok_or("Invalid desktop command")?;
                let name = text("name").map(str::to_owned);
                let command =
                    song_control::rename_track(track, name).ok_or("Invalid desktop command")?;
                self.loop_command(command).map(|_| Some(Value::Null))
            }
            Some("tempo") => {
                let bpm = number("bpm").filter(|b| song_control::admits_tempo(*b));
                self.hand_tempo(bpm.ok_or("Invalid desktop command")?, gesture)
                    .map(|_| Some(Value::Null))
            }
            Some("countIn") => {
                let bars = small("bars").filter(|b| song_control::admits_count_in(*b));
                self.set_count_in(bars.ok_or("Invalid desktop command")?)
                    .map(|_| Some(Value::Null))
            }
            Some("clickVolume") => {
                let percent = small("percent")
                    .filter(|v| *v <= 100)
                    .ok_or("Invalid desktop command")?;
                if self.click_volume != percent {
                    self.click_volume = percent;
                    self.ops.push(Op::ClickVolume { percent });
                }
                Ok(Some(Value::Null))
            }
            Some("click") => {
                let enabled = message.get("enabled").and_then(Value::as_bool);
                let command = song_control::click_command(text("action"), enabled)?;
                self.hand_click(command).map(|_| Some(Value::Null))
            }
            // The player's choice, or (`restored`) the one the page opens with.
            Some("instrument") => {
                let id = text("id").ok_or("Invalid desktop command")?;
                if message["restored"] == Value::Bool(true) {
                    self.select(id)?;
                } else {
                    self.hand_instrument(None, id)?;
                }
                Ok(Some(Value::Null))
            }
            // An instrument's own Release, Tone and Reverb, which the page
            // keeps: the change is a step (its undo is an [`Op::Voice`]).
            Some("voice") => {
                let id = text("id").ok_or("Invalid desktop command")?;
                let sound = |key: &str| {
                    let number = |k: &str| message[key][k].as_f64().filter(|v| v.is_finite());
                    Some(crate::music_settings::Sound {
                        attack: number("attack")?,
                        release: number("release")?,
                        brightness: number("brightness")?,
                        volume: 0.0,
                        reverb: number("reverb")?,
                    })
                };
                match (sound("before"), sound("after")) {
                    (Some(before), Some(after)) => self
                        .hand_voice(id, before, after, gesture)
                        .map(|_| Some(Value::Null)),
                    _ => Err("Invalid desktop command".into()),
                }
            }
            // A timeline edit (`desktop_command` `edit`): the wire shape
            // checked by the shared validation, then admitted and run as the
            // desktop host's `apply_note_action`; answered with its receipt.
            Some("edit") => {
                let revision = message
                    .get("revision")
                    .and_then(Value::as_u64)
                    .ok_or("Invalid desktop command")?;
                let action: crate::timeline_notes::wire::TimelineAction = message
                    .get("action")
                    .cloned()
                    .and_then(|a| serde_json::from_value(a).ok())
                    .ok_or("Invalid desktop command")?;
                let action = crate::timeline_notes::wire::note_action(action)?;
                self.edit(revision, action).map(Some)
            }
            Some("auditionOn") => {
                let track = small("track");
                let midi = small("midi");
                let velocity = number("velocity");
                match (track, midi, velocity) {
                    (Some(t), Some(m), Some(v)) if song_control::admits_audition(t, m, v) => self
                        .audition_on(usize::from(t), f64::from(m), v)
                        .map(|_| Some(Value::Null)),
                    _ => Err("Invalid desktop command".into()),
                }
            }
            Some("auditionOff") => {
                self.audition_off();
                Ok(Some(Value::Null))
            }
            // The drum machine: an edit (answered as the desktop's
            // `DrumReceipt`), Fill, a live pad.
            Some("drum") => {
                let edit: DrumEdit = message
                    .get("edit")
                    .cloned()
                    .and_then(|e| serde_json::from_value(e).ok())
                    .ok_or("Invalid desktop command")?;
                self.hand_drum(edit, gesture).map(Some)
            }
            Some("drumFill") => {
                let on = message
                    .get("on")
                    .and_then(Value::as_bool)
                    .ok_or("Invalid desktop command")?;
                self.loop_command(Command::DrumFill(on))
                    .map(|_| Some(Value::Null))
            }
            Some("drumHit") => {
                let pad = small("pad");
                let velocity = number("velocity");
                let strength = number("strength");
                let quantize = match message.get("quantize") {
                    None | Some(Value::Null) => Some(Quantize::default()),
                    Some(q) => serde_json::from_value(q.clone()).ok(),
                };
                let erase = message.get("erase").and_then(Value::as_bool).unwrap_or(false);
                match (pad, velocity, quantize) {
                    (Some(pad), Some(velocity), Some(quantize))
                        if song_control::admits_drum_hit(pad, velocity, strength) =>
                    {
                        self.drum_hit(pad, velocity, quantize, strength.unwrap_or(1.0), erase)
                            .map(|_| Some(Value::Null))
                    }
                    _ => Err("Invalid desktop command".into()),
                }
            }
            // The kits the renderer plays (the host, from the engine).
            Some("drumKits") => {
                self.kits = message
                    .get("ids")
                    .and_then(Value::as_array)
                    .map(|ids| ids.iter().filter_map(Value::as_str).map(str::to_owned).collect())
                    .unwrap_or_default();
                Ok(Some(Value::Null))
            }
            // The Mixer: a strip's control (admitted as the desktop shell
            // admits it, changed as the desktop host changes it), the strip
            // the display analyses. Metering is always on here.
            Some("mixer") => {
                let strip = message
                    .get("strip")
                    .and_then(Value::as_u64)
                    .and_then(|s| usize::try_from(s).ok())
                    .ok_or("Invalid desktop command")?;
                let key = text("key").ok_or("Invalid desktop command")?;
                let value = number("value").ok_or("Invalid desktop command")?;
                let (strip, key, value) = song_control::mixer_message(strip, key, value)?;
                self.hand_mixer(strip, key, value, gesture)
                    .map(|_| Some(Value::Null))
            }
            Some("spectrum") => {
                let strip = match message.get("strip") {
                    None | Some(Value::Null) => None,
                    Some(s) => Some(
                        s.as_u64()
                            .and_then(|s| usize::try_from(s).ok())
                            .ok_or("Invalid desktop command")?,
                    ),
                };
                self.ops.push(Op::Spectrum {
                    strip: song_control::spectrum_message(strip),
                });
                Ok(Some(Value::Null))
            }
            Some("metering") => {
                message
                    .get("enabled")
                    .and_then(Value::as_bool)
                    .ok_or("Invalid desktop command")?;
                Ok(Some(Value::Null))
            }
            Some("trackInstrument") => {
                let track = small("track")
                    .filter(|t| usize::from(*t) < TRACK_COUNT)
                    .ok_or("Invalid desktop command")?;
                let id = text("id").ok_or("Invalid desktop command")?;
                self.hand_instrument(Some(usize::from(track)), id)
                    .map(|_| Some(Value::Null))
            }
            _ => Ok(None),
        }
    }
    /// The player chose `id` (the Sound panel): it is the selection, every
    /// other track without an instrument of its own keeps the one it was
    /// playing, and it is the armed track's own instrument when the song
    /// names another (the shared selection's `select_steps`: `keep`, then
    /// `SetTrack` on the armed track).
    pub fn select(&mut self, id: &str) -> Result<()> {
        if self.selection != id {
            self.stop_recall();
            // Every other track without an instrument of its own keeps the
            // one it was playing (the shared selection's `keep`).
            let outgoing = std::mem::replace(&mut self.selection, id.to_owned());
            let armed = self.armed();
            let mut kept = false;
            for track in 0..TRACK_COUNT {
                if track != armed
                    && self
                        .view
                        .instruments
                        .get(track)
                        .is_some_and(Option::is_none)
                {
                    self.run_loop(Command::SetInstrument(
                        track as f64,
                        Some(looper::InstrumentId::from(outgoing.as_str())),
                    ))?;
                    kept = true;
                }
            }
            if kept {
                self.refresh_loop()?;
            }
        }
        let armed = self.armed();
        if self
            .view
            .instruments
            .get(armed)
            .cloned()
            .flatten()
            .as_deref()
            != Some(id)
        {
            self.loop_command(Command::SetInstrument(
                armed as f64,
                Some(looper::InstrumentId::from(id)),
            ))?;
        }
        Ok(())
    }
    /// Track `track`'s instrument (its header's menu): on the armed track it
    /// is the player's choice ([`Self::select`]); on another, the song's
    /// (the shared selection's `set_track`).
    pub fn set_track(&mut self, track: usize, id: &str) -> Result<()> {
        if track == self.armed() {
            return self.select(id);
        }
        self.loop_command(Command::SetInstrument(
            track as f64,
            Some(looper::InstrumentId::from(id)),
        ))
        .map(|_| ())
    }
    /// The armed track plays its own instrument (the shared selection's
    /// `FollowNow` after a publication): it is chosen, as the player's
    /// choice is ([`Self::select`]).
    fn follow(&mut self) -> Result<()> {
        let armed = self.armed();
        if let Some(Some(id)) = self.view.instruments.get(armed).cloned() {
            if !id.is_empty() && id != self.selection {
                self.select(&id)?;
            }
        }
        Ok(())
    }

    // ===== The timeline's editing (the desktop host's `apply_note_action` and
    // `audition_host.rs`).

    /// A timeline edit made against song revision `revision`: admitted by
    /// the shared rules (`song_control::admit_note_action`: the pass, the
    /// revision, the kind of edit), run as the looper commands
    /// `song_control::note_plan` gives, answered as the desktop's
    /// `EditReceipt` (`revision`, `accepted`, `refusal`, `selection`,
    /// `region`, `clipboard`).
    pub fn edit(&mut self, revision: u64, action: crate::timeline_notes::NoteAction) -> Result<Value> {
        let mode = self
            .view
            .publication
            .as_ref()
            .map(|p| p.state)
            .ok_or("No looper.")?;
        let current = self.view.revision;
        if let Some(why) = song_control::admit_note_action(mode, current, revision, &action) {
            return Ok(receipt(current, false, Some(why), None, None, None));
        }
        let outcome = match song_control::note_plan(&action) {
            song_control::NotePlan::One(command) => {
                let response = self.run_loop(command)?;
                song_control::note_outcome(&action, response)
            }
            song_control::NotePlan::Place(commands) => {
                self.run_loop(Command::BatchBegin)?;
                let placed = (|| -> Result<Vec<f64>> {
                    let mut ids = Vec::new();
                    for command in commands {
                        let adds = matches!(command, Command::AddNote(..));
                        let response = self.run_loop(command)?;
                        if adds {
                            let Response::OptionalNumber(Some(id)) = response else {
                                return Err("Looper did not accept the pasted note.".into());
                            };
                            ids.push(id);
                        }
                    }
                    Ok(ids)
                })();
                let end = self.run_loop(Command::BatchEnd);
                let refresh = self.refresh_loop();
                let ids = placed?;
                end?;
                refresh?;
                song_control::placed(ids)
            }
        };
        let refusal = (!outcome.accepted).then_some(song_control::EditRefusal::Engine);
        self.refresh_loop()?;
        // What the desktop host's pump does after (the drums, the selection
        // follows the published song, the click its state).
        self.follow_drums();
        self.follow()?;
        self.refresh_click()?;
        let clipboard = outcome
            .clipboard
            .map(serde_json::to_value)
            .transpose()
            .map_err(|e| e.to_string())?;
        Ok(receipt(
            self.view.revision,
            outcome.accepted,
            refusal,
            outcome.selection,
            outcome.region,
            clipboard,
        ))
    }
    /// Sound `midi` at `velocity` on `track`'s instrument for the editor,
    /// ending the note auditioned before; quietly nothing while a pass runs
    /// (the desktop host's `audition_on`).
    pub fn audition_on(&mut self, track: usize, midi: f64, velocity: f64) -> Result<()> {
        self.audition_off();
        if self.in_pass() {
            return Ok(());
        }
        self.audition = Some((track, midi));
        self.ops.push(Op::AuditionOn {
            track,
            midi,
            velocity: crate::pitch::note_velocity(7, velocity),
        });
        Ok(())
    }
    /// End the auditioned note, if any (idempotent).
    pub fn audition_off(&mut self) {
        if let Some((track, midi)) = self.audition.take() {
            self.ops.push(Op::AuditionOff { track, midi });
        }
    }

    // ===== The drum machine (the desktop host's `drum_host.rs`).

    /// A drum edit (`drum`): refused as the desktop refuses it, else run;
    /// the looper's answer (the pattern slot written, or −1; none: nothing
    /// changed) and the loop revision that shows it.
    pub fn drum_edit(&mut self, edit: DrumEdit, gesture: Option<u64>) -> Result<Value> {
        song_control::admits_drum_edit(&edit)?;
        let kits = &self.kits;
        if let Some(why) = song_control::drum_kit_refusal(&edit, |k| kits.iter().any(|x| x == k)) {
            return Err(why);
        }
        let value = match self.loop_command(Command::Drum { edit, gesture })? {
            Response::OptionalNumber(value) => value,
            _ => return Err("The looper did not answer the drum edit.".into()),
        };
        Ok(json!({"drum": value, "revision": self.view.revision}))
    }
    /// A pad played live (`drumHit`): it sounds now and, while the
    /// transport records, records where it was heard (the message is
    /// handled struck); `erase` removes the step there instead and sounds
    /// nothing. The desktop host's `drum_hit`.
    pub fn drum_hit(
        &mut self,
        pad: u8,
        velocity: f64,
        quantize: Quantize,
        strength: f64,
        erase: bool,
    ) -> Result<()> {
        let Some(voice) = drum_machine::voice_for_pad(pad) else {
            return Err("That is not a drum pad.".into());
        };
        if !velocity.is_finite() || !(0.0..=1.0).contains(&velocity) {
            return Err("Invalid drum pad velocity.".into());
        }
        // Recorded first, so the hit names the step it wrote.
        let records = self
            .view
            .publication
            .as_ref()
            .is_some_and(song_control::records_drums);
        let step = if records {
            let gesture = self.pads.gesture();
            match self.loop_command(Command::Drum {
                edit: DrumEdit::RecordHit {
                    pad,
                    velocity,
                    quantize,
                    strength: song_control::drum_hit_strength(strength),
                    erase,
                },
                gesture: Some(gesture),
            })? {
                Response::OptionalNumber(Some(step)) => Some(step as u8),
                _ => None,
            }
        } else {
            None
        };
        if erase {
            return Ok(());
        }
        let machine = self.view.document.as_ref().and_then(|d| d.drums.as_deref());
        let sound = drum_machine::pad_sound(machine, voice);
        self.ops.push(Op::PadHit {
            voice,
            pad,
            velocity,
            step,
            sound,
        });
        Ok(())
    }
    /// The song's drums (kit, strip) to the renderer's side when they
    /// changed: what the desktop host's `sync_drum_kit` and
    /// `sync_drum_fader` follow.
    fn follow_drums(&mut self) {
        let now = self
            .view
            .document
            .as_ref()
            .and_then(|d| d.drums.as_deref())
            .map(|m| (m.kit.clone(), m.strip.level, m.strip.pan, m.strip.reverb, m.strip.low_cut));
        if self.drums.as_ref() == Some(&now) {
            return;
        }
        let (kit, level, pan, reverb, low_cut) = match &now {
            Some((kit, level, pan, reverb, low_cut)) => (Some(kit.clone()), *level, *pan, *reverb, *low_cut),
            None => (None, 0.0, 0.0, 0.0, 0.0),
        };
        self.drums = Some(now);
        self.ops.push(Op::Drums { kit, level, pan, reverb, low_cut });
    }
    // ===== The Mixer (the desktop host's `mixer_host.rs`).

    /// Strip `strip`'s `key` set to `amount` (the shared rule,
    /// `mixer::strip_change`): the renderer's side is told, then it is kept.
    pub fn set_mixer(&mut self, strip: usize, key: mixer::Key, amount: f64) -> Result<()> {
        let change = mixer::strip_change(&self.mixer, strip, key, amount).map_err(|r| match r {
            mixer::StripRefusal::Invalid => "Invalid native mixer control.".to_owned(),
            mixer::StripRefusal::Mixer(e) => format!("Mixer: {e:?}"),
        })?;
        if let Some(change) = change {
            // The room amount goes after the strip's own controls.
            let index = mixer::KEYS.iter().position(|k| *k == change.key).unwrap_or(match change.key {
                mixer::Key::LowCut => mixer::KEYS.len() + 1,
                _ => mixer::KEYS.len(),
            }) as u8;
            self.ops.push(Op::Strip {
                strip: change.strip,
                key: index,
                value: change.value,
            });
            self.mixer.keep(&change).map_err(|e| format!("Mixer: {e:?}"))?;
        }
        Ok(())
    }
    /// Track `track`'s room amount put as it was, the renderer's side told.
    fn set_room(&mut self, track: usize, reverb: Option<f64>, added: bool) {
        if self.mixer.set_room(track, reverb, added) {
            self.ops.push(Op::Strips {
                strips: self.mixer.strips().to_vec(),
            });
        }
    }
    /// The Mixer's strips (as the desktop's preferences carry them: a
    /// channel's level, pan, low, mid and high).
    pub fn mixer_lane(&self) -> Value {
        // Every instrument here brings its own room: a track sends into the
        // song's only what was set on it by hand.
        let mut view = self.mixer.clone();
        for track in 0..TRACK_COUNT {
            if !view.strips()[track].reverb_added {
                view.set_room(track, Some(0.0), false);
            }
        }
        view.merge_json(json!({}))
    }
    pub fn mixer(&self) -> &MixerState {
        &self.mixer
    }
    /// The looper's track places moved: each strip goes where its track
    /// went (`song_control::TrackPlaces`), as the desktop host's
    /// `follow_track_moves` (here without audio inputs).
    fn follow_track_moves(&mut self) {
        let Some(ids) = self
            .view
            .publication
            .as_ref()
            .map(|p| p.track_ids.clone())
            .filter(|ids| !ids.is_empty())
        else {
            return;
        };
        let strips = self.mixer.strips().to_vec();
        let song_control::PlaceMoves::Changed { next } = self
            .places
            .follow(&ids, |t| strips.get(t).copied().unwrap_or(Strip::defaults(false)))
        else {
            return;
        };
        let mut moved = self.mixer.clone();
        for (t, strip) in next.iter().enumerate() {
            moved.set_strip(t, *strip);
        }
        if moved != self.mixer {
            self.ops.push(Op::Strips {
                strips: moved.strips().to_vec(),
            });
            self.mixer = moved;
        }
        self.places.settle(&ids);
    }

    /// The song's drum machine (`drums`: the desktop's `DrumState`), with
    /// the loop revision it belongs to; `null` before the looper has
    /// published.
    pub fn drums_lane(&self) -> Value {
        if self.view.publication.is_none() {
            return Value::Null;
        }
        let machine = self.view.document.as_ref().and_then(|d| d.drums.as_deref());
        json!({
            "revision": self.view.revision,
            "machine": machine,
            "kitChanged": machine.is_some_and(|m| m.kit_changed()),
        })
    }

    // ===== The looper (the desktop's `loop_command`, `run_loop`, `loop_effect`).

    pub fn loop_command(&mut self, command: Command) -> Result<Response> {
        let defer_gates = matches!(
            command,
            Command::Drum { .. } | Command::RemoveTrack | Command::RemoveTrackAt(_)
        );
        let adds = matches!(command, Command::AddTrack);
        let replaces = matches!(command, Command::Load(..) | Command::Clear | Command::NewSong);
        let was_in_pass = self.in_pass();
        let armed = self.armed();
        if replaces || matches!(command, Command::Record | Command::Stop(_)) {
            self.stop_recall();
        }
        let response = self.run_loop(command)?;
        if replaces && !matches!(response, Response::Bool(false)) {
            self.interrupt_recall(true);
        } else if !was_in_pass && self.in_pass() {
            self.interrupt_recall(false);
        } else if self.armed() != armed {
            self.stop_recall();
        }
        // A track added to the song starts on Studio Piano, inside the
        // add's undo step.
        if adds && matches!(response, Response::Bool(true)) {
            let added = self
                .view
                .publication
                .as_ref()
                .and_then(|p| p.tracks_in_use)
                .and_then(|n| n.checked_sub(1));
            if let Some(track) = added {
                self.run_loop(Command::SetInstrument(
                    track as f64,
                    Some(looper::InstrumentId::from(NEW_TRACK_INSTRUMENT)),
                ))?;
            }
        }
        // Tracks that moved (a track removed from the middle, or its undo)
        // take their strips with them (the desktop host's
        // `follow_track_moves`).
        self.follow_track_moves();
        self.refresh_loop()?;
        self.follow_mutes(defer_gates);
        // A song with drums plays its kit (the desktop host's
        // `sync_drum_kit` at the end of every loop command).
        self.follow_drums();
        self.follow()?;
        self.refresh_click()?;
        if self.looper.settings_waiting() {
            self.apply_settings()?;
        }
        Ok(response)
    }
    /// Handle an input the player made while hearing renderer time
    /// `heard` (`None`: no stamp): the notes it starts and ends, and a
    /// looper command handled inside (a new record target, the end of a
    /// take, a locate), record at that moment, as the desktop host's
    /// `struck`.
    pub fn struck<T>(&mut self, heard: Option<f64>, f: impl FnOnce(&mut Self) -> T) -> T {
        let outer = std::mem::replace(&mut self.strike, heard);
        let result = f(self);
        self.strike = outer;
        result
    }
    /// Where the input being handled was heard, unless too old to be a
    /// played note's (the desktop host's `strike_at`).
    fn strike_at(&self) -> Option<f64> {
        self.strike
            .and_then(|at| song_control::strike_moment(at, self.now))
    }
    /// A recording pass is under way (count-in, waiting, recording or
    /// overdubbing): the looper's published phase.
    pub fn in_pass(&self) -> bool {
        self.view
            .publication
            .as_ref()
            .is_some_and(|p| p.phase.in_pass())
    }
    /// The player's key `midi` went down (`on`, at `velocity`) or up, heard
    /// at `heard`: recorded during a pass, as the desktop host's
    /// `capture_loop` records the bus's `Press` and `Release` of the
    /// player's notes. The web session reports them (it runs the bus and
    /// the pedal's hold), each with the moment of the input that caused it.
    pub fn capture(&mut self, on: bool, midi: f64, velocity: f64, heard: Option<f64>) -> Result<()> {
        self.struck(heard, |c| {
            let at = c.strike_at();
            if !c.in_pass() {
                if (0.0..=127.0).contains(&midi) && midi.fract() == 0.0 {
                    let time = at.unwrap_or(c.now);
                    let beat = if on { c.looper.playing_beat_at(time, c.tempo) } else { None };
                    c.recall.memory.event(on, midi as u8, velocity, time, beat);
                }
                return Ok(());
            }
            c.loop_command(Command::Capture {
                on,
                midi,
                velocity,
                at,
            })
            .map(|_| ())
        })
    }
    fn run_loop(&mut self, command: Command) -> Result<Response> {
        // A command handled struck happened when the player heard it.
        let moment = self.strike_at();
        let mut operation = self.looper.begin_at(command, moment);
        let mut reply = None;
        let mut errors: Vec<String> = Vec::new();
        loop {
            match operation.advance(reply.take()) {
                Advance::Effect(effect) => {
                    reply = Some(match self.loop_effect(effect) {
                        Ok(value) => Ok(value),
                        Err(error) => {
                            errors.push(error);
                            Err(looper::HostError::Thrown(errors.len() as u32))
                        }
                    });
                }
                Advance::Complete(value) => return Ok(value),
                Advance::Failed(looper::HostError::Thrown(index)) => {
                    return Err(errors
                        .get(index.saturating_sub(1) as usize)
                        .cloned()
                        .unwrap_or("Unknown looper host failure.".into()))
                }
                Advance::Failed(error) => return Err(format!("Looper: {error:?}")),
                Advance::Waiting => return Err("The looper awaited an unavailable reply.".into()),
            }
        }
    }
    fn loop_effect(&mut self, effect: Effect) -> Result<Reply> {
        match effect {
            Effect::Clock => return Ok(Reply::Number(self.now)),
            Effect::Tempo => return Ok(Reply::Number(self.tempo)),
            Effect::Meter | Effect::CountIn => {
                let command = if matches!(effect, Effect::Meter) {
                    click::Command::Meter
                } else {
                    click::Command::CountIn
                };
                if let click::Outcome::Number(value) = self.click_command(command)? {
                    return Ok(Reply::Number(value));
                }
                return Err("Invalid click timing reply.".into());
            }
            Effect::SetTimer(ms) => {
                return Ok(Reply::Timer(Some(
                    self.timer(ms / 1000.0, Timer::LoopTick)?,
                )))
            }
            Effect::ClearTimer(id) => {
                self.timers.cancel(id);
            }
            // A song's notes: scheduled by the renderer's side (the web
            // session), as the desktop host's `loop_effect` schedules them.
            Effect::NoteOn {
                midi,
                velocity,
                when,
                track,
            } => self.ops.push(Op::NoteOn {
                midi,
                velocity,
                when,
                track,
            }),
            Effect::NoteOff { midi, when, track } => {
                self.ops.push(Op::NoteOff { midi, when, track })
            }
            // The renderer's side re-addresses the held notes (as the
            // desktop host does): nothing is struck again.
            Effect::MoveTracks { moves } => {
                self.ops.push(Op::MoveTracks { moves });
                return Ok(Reply::Number(1.0));
            }
            // As the desktop host: the song's notes, then its clicks.
            Effect::Cancel(now) => {
                self.ops.push(Op::CancelNotes { now });
                self.cancel_clicks(Some(Scope::Loop), Some(now));
            }
            Effect::Click {
                when,
                accent,
                beat,
                count,
            } => {
                self.click_command(click::Command::LoopClick {
                    when,
                    accent,
                    beat,
                    count,
                })?;
            }
            Effect::Publish(value) => {
                // A pass that ended ends its live pads' undo gesture.
                self.pads.follow(matches!(
                    value.state,
                    looper::Mode::Recording | looper::Mode::Overdubbing
                ));
                self.view.publication = Some(value)
            }
            Effect::Changed => self.dirty = true,
            Effect::AudioRecord { .. } => return Err("Audio input is not available here.".into()),
            // A pattern's hit: the renderer's side sounds it (the desktop
            // host's `loop_hit`).
            Effect::Hit {
                voice,
                pad,
                velocity,
                when,
                step,
                sound,
                ..
            } => self.ops.push(Op::Hit {
                voice,
                pad,
                velocity,
                when,
                step,
                sound,
            }),
            Effect::AudioStop { .. } | Effect::Clip { .. } => {}
        }
        Ok(Reply::Unit)
    }
    /// The desktop's `refresh_loop`: the view the lanes are made from.
    fn refresh_loop(&mut self) -> Result<()> {
        if self.view.publication.is_none() {
            return Ok(());
        }
        let mut instruments = Vec::with_capacity(TRACK_COUNT);
        for track in 0..TRACK_COUNT {
            let Response::Instrument(id) =
                self.run_loop(Command::Query(looper::Query::Instrument(track as f64)))?
            else {
                return Err("The looper did not return its instrument assignment.".into());
            };
            instruments.push(
                id.map(|id| {
                    String::from_utf16(&id.0).map_err(|_| "Invalid instrument identifier.")
                })
                .transpose()?,
            );
        }
        self.view.instruments = instruments;
        if self.dirty {
            let Response::Document(document) = self.run_loop(Command::Snapshot)? else {
                return Err("The looper did not return its document.".into());
            };
            let Response::Notes(view) = self.run_loop(Command::Notes {
                all: true,
                pass: false,
            })?
            else {
                return Err("The looper did not return its note view.".into());
            };
            let mut takes = Vec::with_capacity(TRACK_COUNT);
            for track in 0..TRACK_COUNT {
                let Response::Takes(groups) = self.run_loop(Command::Takes(track as f64))? else {
                    return Err("The looper did not return its takes.".into());
                };
                takes.push(groups);
            }
            self.view.notes = view.notes;
            self.view.takes = takes;
            self.view.revision += 1;
            self.view.document = document;
            self.dirty = false;
        }
        let in_pass = self
            .view
            .publication
            .as_ref()
            .is_some_and(|p| p.phase.in_pass());
        if in_pass {
            // A pass that begins ends the editor's audition (the desktop
            // host's `refresh_loop`).
            self.audition_off();
            let Response::Pass(pass) = self.run_loop(Command::Pass)? else {
                return Err("The looper did not return its recording pass.".into());
            };
            self.view.pass = pass;
        } else {
            self.view.pass.clear();
        }
        let Response::Regions(regions) = self.run_loop(Command::Regions)? else {
            return Err("The looper did not return its regions.".into());
        };
        if !regions.cached || self.view.regions_revision != Some(regions.revision) {
            self.view.regions = regions.regions;
            self.view.regions_revision = Some(regions.revision);
            self.view.regions_stamp += 1;
        }
        let Response::Number(position) = self.run_loop(Command::Query(looper::Query::Position))?
        else {
            return Err("The looper did not return its position.".into());
        };
        let Response::Bool(can_undo) = self.run_loop(Command::Query(looper::Query::CanUndo))?
        else {
            return Err("The looper did not return undo state.".into());
        };
        let Response::Bool(can_redo) = self.run_loop(Command::Query(looper::Query::CanRedo))?
        else {
            return Err("The looper did not return redo state.".into());
        };
        for track in 0..TRACK_COUNT {
            let Response::Number(value) =
                self.run_loop(Command::Query(looper::Query::Quantized(track as f64)))?
            else {
                return Err("The looper did not return its quantize grid.".into());
            };
            self.view.quantize[track] = value;
            let Response::Number(value) = self.run_loop(Command::Query(
                looper::Query::QuantizeStrength(track as f64),
            ))?
            else {
                return Err("The looper did not return its quantize strength.".into());
            };
            self.view.strength[track] = value;
        }
        self.view.position = position;
        (self.view.at, self.view.rate) = self.looper.motion(self.tempo);
        self.view.can_undo = can_undo;
        self.view.can_redo = can_redo;
        Ok(())
    }
    /// The desktop's sync_volume_lanes. Always use the looper's effective
    /// gates, including solos, changes of track order and song loads.
    fn follow_mutes(&mut self, deferred: bool) {
        let (muted, drums) = self.looper.mixer_mutes();
        let mut mask = u32::from(drums) << TRACK_COUNT;
        for (i, off) in muted.into_iter().enumerate() {
            mask |= u32::from(off) << i;
        }
        if mask != self.mute_mask {
            self.ops.push(Op::MuteGates { mask, deferred });
            self.mute_mask = mask;
        }
    }
    /// The desktop's `set_loop_tempo`: the interval at the old tempo is
    /// accounted for first.
    pub fn set_tempo(&mut self, bpm: f64) -> Result<()> {
        if !bpm.is_finite() || !(transport::TEMPO_MIN..=transport::TEMPO_MAX).contains(&bpm) {
            return Err("Invalid loop tempo.".into());
        }
        // As on desktop, a paused transport has no elapsed beats to account for.
        // A synthetic tick here would advance the resume point past the downbeat.
        if self
            .view
            .publication
            .as_ref()
            .is_some_and(|p| p.phase == looper::Phase::Playing || p.phase.in_pass())
        {
            self.loop_command(Command::Tick)?;
        }
        self.tempo = bpm;
        self.refresh_loop()
    }
    /// The player changes the tempo (the desktop's `change_loop_tempo`; no
    /// audio takes here, so nothing to say about them).
    pub fn change_tempo(&mut self, bpm: f64) -> Result<()> {
        self.set_tempo(bpm)
    }
    pub fn set_count_in(&mut self, bars: u8) -> Result<()> {
        if !settings::valid_count_in(f64::from(bars)) {
            return Err("Count-in must be 0, 1 or 2 bars.".into());
        }
        self.count_in = bars;
        Ok(())
    }
    /// Legacy fixture loader. The file picker uses [`Self::open_song`].
    pub fn load(&mut self, document: looper::Document) -> Result<bool> {
        Ok(matches!(
            self.loop_command(Command::Load(document, String::new()))?,
            Response::Bool(true)
        ))
    }

    /// The song as the looper holds it now (`None`: nothing to hold), as
    /// the desktop host's snapshot reads it.
    pub fn song_document(&mut self) -> Result<Option<looper::Document>> {
        let Response::Document(document) = self.run_loop(Command::Snapshot)? else {
            return Err("The looper did not return its document.".into());
        };
        Ok(document)
    }

    /// Export MIDI…: the song as a Standard MIDI File, by the rules the
    /// desktop's export follows (`session::song_midi`), named from `name`
    /// as the desktop names its file (`session::song_midi::file_stem`).
    /// `instruments` and `kits` give the stock instruments' and kits' names
    /// by id (the page has them from the engine). Refused while recording
    /// and with nothing to play, in the desktop's words. The file's name
    /// (`<stem>.mid`) and its bytes.
    pub fn export_midi(
        &mut self,
        name: &str,
        instruments: &std::collections::BTreeMap<String, String>,
        kits: &std::collections::BTreeMap<String, String>,
    ) -> Result<(String, Vec<u8>)> {
        use crate::session::song_midi::{self, TrackMidi};
        if self.in_pass() {
            return Err("Stop recording before exporting.".into());
        }
        let document = self
            .song_document()?
            .filter(|d| d.length > 0.0 && d.playable())
            .ok_or("Record something before exporting.")?;
        self.refresh_loop()?;
        let publication = self
            .view
            .publication
            .as_ref()
            .ok_or("Record something before exporting.")?;
        let tracks: Vec<TrackMidi> = self
            .view
            .instruments
            .iter()
            .map(|id| TrackMidi {
                program: song_midi::track_program(id.as_deref()),
                name: id.as_ref().and_then(|id| instruments.get(id).cloned()),
            })
            .collect();
        let kit_name = |kit: &str| kits.get(kit).cloned().unwrap_or_else(|| "Drums".to_owned());
        let stem = song_midi::file_stem(name);
        let bytes = song_midi::song_midi(
            publication,
            Some(&document),
            self.tempo,
            &tracks,
            &kit_name,
            &stem,
        )?;
        Ok((format!("{stem}.mid"), bytes))
    }

    // ===== Timers (the desktop's `pump`).

    fn timer(&mut self, interval: f64, kind: Timer) -> Result<u32> {
        self.timers
            .interval(self.wall, interval, kind)
            .map_err(|e| e.to_string())
    }
    /// Ordinary work at renderer time `now`: the timers due (the looper's
    /// tick, the metronome's), then the click's state.
    pub fn pump(&mut self, now: f64) -> Result<()> {
        self.at(now);
        while let Some((_, kind)) = self.timers.pop_due(self.wall).map_err(|e| e.to_string())? {
            match kind {
                Timer::LoopTick => {
                    self.loop_command(Command::Tick)?;
                }
                Timer::MetroTick => self.metro_tick()?,
            }
        }
        self.pump_recall();
        self.refresh_click()
    }

    // ===== The click (the desktop's `click_host.rs`).

    pub fn click_command(&mut self, command: click::Command) -> Result<click::Outcome> {
        let controller = self.controller.clone();
        let outcome = controller
            .run(command, self)
            .map_err(|e| format!("Click: {e:?}"))?;
        self.refresh_click()?;
        Ok(outcome)
    }
    fn refresh_click(&mut self) -> Result<()> {
        let controller = self.controller.clone();
        if let click::Outcome::State(state) = controller
            .run(click::Command::State, self)
            .map_err(|e| format!("Click state: {e:?}"))?
        {
            self.state = state;
        }
        self.beat = match controller
            .run(click::Command::Beat, self)
            .map_err(|e| format!("Click beat: {e:?}"))?
        {
            click::Outcome::Number(beat) => Some(beat),
            _ => None,
        };
        Ok(())
    }
    fn click_at(&mut self, at: f64, accent: bool, scope: Scope) {
        self.ops.push(Op::Click { at, accent, scope });
    }
    fn cancel_clicks(&mut self, scope: Option<Scope>, from: Option<f64>) {
        self.ops.push(Op::CancelClicks { scope, from });
    }
    fn metro_ran(&mut self, timer: Option<u32>) {
        match timer {
            Some(_) => self.metro.set_running(true),
            None => self.metro.stop(),
        }
        self.metro_timer = timer;
    }
    fn metro_stop(&mut self) {
        if let Some(id) = self.metro_timer {
            self.timers.cancel(id);
        }
        self.metro_ran(None);
        self.cancel_clicks(Some(Scope::Metronome), Some(self.now));
    }
    /// Nothing sets a transport grid on the web, so the metronome never
    /// follows one: free, at the song's tempo, four beats to the bar.
    fn metro_start(&mut self, free: bool) -> Result<()> {
        if !self.metro.can_start(false, free) {
            return Ok(());
        }
        self.metro.select_mode(false);
        let unit = self.looper.meter().map_or(1.0, |m| m.click());
        self.metro.position_start_by(self.now, None, unit);
        let interval = transport::TIMING[1] / 1000.0;
        let timer = self.timer(interval, Timer::MetroTick)?;
        if let Some(previous) = self.metro_timer {
            self.timers.cancel(previous);
        }
        self.metro_ran(Some(timer));
        self.metro_tick()
    }
    fn metro_tick(&mut self) -> Result<()> {
        let until = metronome::horizon(self.now, transport::TIMING[6]);
        while self.metro.running() && self.metro.due(until) {
            let cursor = self.metro.cursor();
            let running = self.loop_beat()?.is_some();
            if !running {
                self.click_at(
                    cursor.next,
                    self.looper.meter().map_or_else(|| metronome::accent(cursor.beat, 4.0, false), |m| m.accented(cursor.beat)),
                    Scope::Metronome,
                );
            }
            let unit = self.looper.meter().map_or(1.0, |m| m.click());
            self.metro.advance_by(cursor.next, self.tempo, unit);
        }
        Ok(())
    }
    fn loop_beat(&mut self) -> Result<Option<f64>> {
        Ok(match self.run_loop(Command::Query(looper::Query::Beat))? {
            Response::OptionalNumber(beat) => beat,
            _ => return Err("Unexpected loop beat reply.".into()),
        })
    }

    // ===== The lanes, in the desktop's wire shapes.

    /// `loop` (`LoopData`), `null` before the looper has published.
    pub fn loop_lane(&self) -> Result<Value> {
        if self.view.publication.is_none() {
            return Ok(Value::Null);
        }
        let document = self
            .view
            .document
            .as_ref()
            .map(song_control::public_document)
            .transpose()?;
        Ok(json!({
            "revision": self.view.revision,
            "notes": self.view.notes,
            "regions": self.view.regions,
            "takes": self.view.takes,
            "instruments": self.view.instruments,
            "quantize": self.view.quantize,
            "quantizeStrength": self.view.strength,
            "document": document,
        }))
    }
    /// `transport` (`TransportState`), `null` before the looper has published.
    pub fn transport_lane(&self) -> Value {
        let Some(state) = &self.view.publication else {
            return Value::Null;
        };
        json!({
            "state": state,
            "position": self.view.position,
            "at": self.view.at,
            "rate": self.view.rate,
            "tempo": self.tempo,
            "pass": self.view.pass,
            "canUndo": self.view.can_undo,
            "canRedo": self.view.can_redo,
            "answered": self.answered,
        })
    }
    /// `click` (`ClickState`).
    pub fn click_lane(&self) -> Value {
        json!({
            "enabled": self.enabled,
            "state": match self.state {
                ClickState::Off => "off",
                ClickState::Armed => "armed",
                ClickState::Sounding => "sounding",
            },
            "beat": self.beat,
            "countIn": self.count_in,
            "volume": self.click_volume,
        })
    }

    /// When the next timer is due (renderer seconds; `None`: none is
    /// running, so nothing needs a pump until the next message).
    pub fn next_due(&self) -> Option<f64> {
        match (self.timers.next_deadline(), self.next_recall()) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    }

    /// The lanes' parts that changed since the revisions the page's host
    /// holds (`since`), as one JSON object: `revisions` (every part's now)
    /// and each part whose revision differs from the one held, already
    /// serialised. A part is serialised again only when what it is made
    /// from changed: the song (notes, takes, the document) when the song's
    /// revision moves; the loop's small part (regions, instruments,
    /// quantize) when one of them moves; the recording pass's drafted notes
    /// when they change, apart from its open notes (the keys held now,
    /// which grow with the playhead and travel with the transport), and
    /// then only the notes drafted since, to a host that holds the ones
    /// before (`{from, notes}`); the drums with the song. The small parts
    /// (transport, click, mixer) are serialised and compared. The host
    /// composes the desktop's lanes from them ([`LanesSince`] is the rule;
    /// `src/web/state-lane.js` the page's copy): exactly what
    /// [`Self::loop_lane`],
    /// [`Self::transport_lane`], [`Self::click_lane`], [`Self::drums_lane`]
    /// and [`Self::mixer_lane`] give.
    pub fn lanes_since(&mut self, since: &LaneRevisions) -> String {
        let published = self.view.publication.is_some();
        let cache = &mut self.lanes;
        // The song: notes, takes and the document, with the loop revision.
        if published && cache.song_key != Some(self.view.revision) {
            cache.song_key = Some(self.view.revision);
            let document = self
                .view
                .document
                .as_ref()
                .map(song_control::public_document)
                .transpose();
            cache.song_ok = document.is_ok();
            let json = match document {
                Ok(document) => serde_json::to_string(&SongPart {
                    notes: &self.view.notes,
                    takes: &self.view.takes,
                    document,
                })
                .unwrap_or_else(|_| "null".into()),
                Err(_) => "null".into(),
            };
            cache.song.replace(json);
        }
        let key = LoopKey {
            published,
            song_ok: cache.song_ok,
            revision: self.view.revision,
            regions: self.view.regions_stamp,
            instruments: self.view.instruments.clone(),
            quantize: self.view.quantize,
            strength: self.view.strength,
        };
        if cache.loop_key.as_ref() != Some(&key) {
            let json = if published && cache.song_ok {
                serde_json::to_string(&LoopPart {
                    revision: self.view.revision,
                    regions: &self.view.regions,
                    instruments: &self.view.instruments,
                    quantize: &self.view.quantize,
                    quantize_strength: &self.view.strength,
                })
                .unwrap_or_else(|_| "null".into())
            } else {
                "null".into()
            };
            cache.loop_key = Some(key);
            cache.r#loop.set(json);
        }
        // The pass: its drafted notes first, then the keys held (open).
        let drafted = self
            .view
            .pass
            .iter()
            .take_while(|n| n.draft == Some(true))
            .count();
        let (draft, open) = self.view.pass.split_at(drafted);
        if cache.draft.revision == 0 || cache.drafted.as_slice() != draft {
            // Notes drafted after the ones held: only they are sent to a
            // host that holds the rest (`from`: where they go).
            let held = cache.drafted.len();
            let appended = cache.draft.revision != 0
                && draft.len() > held
                && draft[..held] == cache.drafted[..];
            let from = if appended { held } else { 0 };
            cache.draft_before = cache.draft.revision;
            cache.draft_from = from;
            cache.drafted = draft.to_vec();
            cache.draft.replace(draft_json(from, &draft[from..]));
        }
        let transport = match &self.view.publication {
            None => "null".into(),
            Some(state) => serde_json::to_string(&TransportPart {
                state,
                position: self.view.position,
                at: self.view.at,
                rate: self.view.rate,
                tempo: self.tempo,
                open,
                can_undo: self.view.can_undo,
                can_redo: self.view.can_redo,
                answered: self.answered,
            })
            .unwrap_or_else(|_| "null".into()),
        };
        cache.transport.set(transport);
        let click = self.click_lane().to_string();
        let mixer = self.mixer_lane().to_string();
        let drums_key = Some((published, self.view.revision));
        let drums = (self.lanes.drums_key != drums_key).then(|| {
            if published {
                self.drums_lane().to_string()
            } else {
                "null".into()
            }
        });
        let cache = &mut self.lanes;
        cache.click.set(click);
        cache.mixer.set(mixer);
        if let Some(drums) = drums {
            cache.drums_key = drums_key;
            cache.drums.set(drums);
        }
        cache.answer(since)
    }
}

/// The revisions of the lanes' parts a host holds (0: none yet): what
/// [`WebControl::lanes_since`] answers against.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Deserialize, Serialize)]
pub struct LaneRevisions {
    #[serde(default)]
    pub song: u64,
    #[serde(default)]
    pub r#loop: u64,
    #[serde(default)]
    pub draft: u64,
    #[serde(default)]
    pub transport: u64,
    #[serde(default)]
    pub click: u64,
    #[serde(default)]
    pub drums: u64,
    #[serde(default)]
    pub mixer: u64,
}
/// One serialised part and its revision (moves when its JSON does).
#[derive(Default)]
struct Part {
    revision: u64,
    json: String,
}
impl Part {
    /// Kept if it is what was there; a new revision otherwise.
    fn set(&mut self, json: String) {
        if self.revision == 0 || json != self.json {
            self.replace(json);
        }
    }
    /// A new revision, whatever it was.
    fn replace(&mut self, json: String) {
        self.revision += 1;
        self.json = json;
    }
}
#[derive(Clone, Debug, PartialEq)]
struct LoopKey {
    published: bool,
    song_ok: bool,
    revision: u64,
    regions: u64,
    instruments: Vec<Option<String>>,
    quantize: [f64; TRACK_COUNT],
    strength: [f64; TRACK_COUNT],
}
#[derive(Default)]
struct LaneCache {
    song: Part,
    song_key: Option<u64>,
    song_ok: bool,
    r#loop: Part,
    loop_key: Option<LoopKey>,
    /// The pass's drafted notes: `{from, notes}`, the notes from `from` on
    /// (the ones drafted since revision `draft_before` when `from` > 0).
    draft: Part,
    drafted: Vec<looper::DrawnNote>,
    draft_before: u64,
    draft_from: usize,
    transport: Part,
    click: Part,
    drums: Part,
    drums_key: Option<(bool, u64)>,
    mixer: Part,
}
impl LaneCache {
    fn parts(&self) -> [(&'static str, &Part); 7] {
        [
            ("song", &self.song),
            ("loop", &self.r#loop),
            ("draft", &self.draft),
            ("transport", &self.transport),
            ("click", &self.click),
            ("drums", &self.drums),
            ("mixer", &self.mixer),
        ]
    }
    fn answer(&self, since: &LaneRevisions) -> String {
        let held = [
            since.song,
            since.r#loop,
            since.draft,
            since.transport,
            since.click,
            since.drums,
            since.mixer,
        ];
        let parts = self.parts();
        let mut out = String::from("{\"revisions\":{");
        for (i, (name, part)) in parts.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            out.push_str(&format!("\"{name}\":{}", part.revision));
        }
        out.push('}');
        for ((name, part), held) in parts.iter().zip(held) {
            if part.revision != 0 && part.revision != held {
                out.push_str(&format!(",\"{name}\":"));
                // A host without the notes drafted before gets them all.
                if *name == "draft" && self.draft_from > 0 && held != self.draft_before {
                    out.push_str(&draft_json(0, &self.drafted));
                } else {
                    out.push_str(&part.json);
                }
            }
        }
        out.push('}');
        out
    }
}
fn draft_json(from: usize, notes: &[looper::DrawnNote]) -> String {
    format!(
        "{{\"from\":{from},\"notes\":{}}}",
        serde_json::to_string(notes).unwrap_or_else(|_| "[]".into())
    )
}
#[derive(Serialize)]
struct SongPart<'a> {
    notes: &'a [looper::DrawnNote],
    takes: &'a [Vec<looper::TakeGroup>],
    document: Option<crate::loop_format::LoopData>,
}
#[derive(Serialize)]
struct LoopPart<'a> {
    revision: u64,
    regions: &'a [looper::Region],
    instruments: &'a [Option<String>],
    quantize: &'a [f64; TRACK_COUNT],
    #[serde(rename = "quantizeStrength")]
    quantize_strength: &'a [f64; TRACK_COUNT],
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct TransportPart<'a> {
    state: &'a looper::Publication,
    position: f64,
    at: f64,
    rate: f64,
    tempo: f64,
    open: &'a [looper::DrawnNote],
    can_undo: bool,
    can_redo: bool,
    answered: u32,
}
/// The lanes a host composes from [`WebControl::lanes_since`]'s parts (the
/// rule `src/web/state-lane.js` follows; the tests check it against the
/// whole lanes).
#[derive(Default)]
pub struct LanesSince {
    pub held: LaneRevisions,
    song: Value,
    r#loop: Value,
    draft: Value,
    transport: Value,
    pub click: Value,
    pub drums: Value,
    pub mixer: Value,
}
impl LanesSince {
    /// Take one answer; the lanes that changed, by name.
    pub fn take(&mut self, answer: &str) -> Vec<&'static str> {
        let answer: Value = serde_json::from_str(answer).expect("lanes_since answers JSON");
        let revisions: LaneRevisions =
            serde_json::from_value(answer["revisions"].clone()).expect("revisions");
        let mut changed = Vec::new();
        let has = |k: &str| answer.get(k).is_some();
        if has("song") || has("loop") {
            changed.push("loop");
        }
        if has("transport") || has("draft") {
            changed.push("transport");
        }
        if let Some(d) = answer.get("draft") {
            let from = d["from"].as_u64().expect("from") as usize;
            let mut notes = self.draft.as_array().cloned().unwrap_or_default();
            assert!(from <= notes.len(), "drafted notes from {from} past the {} held", notes.len());
            notes.truncate(from);
            notes.extend(d["notes"].as_array().cloned().expect("notes"));
            self.draft = Value::Array(notes);
        }
        for (name, slot) in [
            ("song", &mut self.song),
            ("loop", &mut self.r#loop),
            ("transport", &mut self.transport),
            ("click", &mut self.click),
            ("drums", &mut self.drums),
            ("mixer", &mut self.mixer),
        ] {
            if let Some(v) = answer.get(name) {
                *slot = v.clone();
                if matches!(name, "click" | "drums" | "mixer") {
                    changed.push(name);
                }
            }
        }
        self.held = revisions;
        changed
    }
    /// `loop` as [`WebControl::loop_lane`] gives it.
    pub fn compose_loop(&self) -> Value {
        if self.r#loop.is_null() || self.song.is_null() {
            return Value::Null;
        }
        json!({
            "revision": self.r#loop["revision"],
            "notes": self.song["notes"],
            "regions": self.r#loop["regions"],
            "takes": self.song["takes"],
            "instruments": self.r#loop["instruments"],
            "quantize": self.r#loop["quantize"],
            "quantizeStrength": self.r#loop["quantizeStrength"],
            "document": self.song["document"],
        })
    }
    /// `transport` as [`WebControl::transport_lane`] gives it.
    pub fn compose_transport(&self) -> Value {
        if self.transport.is_null() {
            return Value::Null;
        }
        let t = &self.transport;
        let mut pass = self.draft.as_array().cloned().unwrap_or_default();
        pass.extend(t["open"].as_array().cloned().unwrap_or_default());
        json!({
            "state": t["state"],
            "position": t["position"],
            "at": t["at"],
            "rate": t["rate"],
            "tempo": t["tempo"],
            "pass": pass,
            "canUndo": t["canUndo"],
            "canRedo": t["canRedo"],
            "answered": t["answered"],
        })
    }
}

/// The desktop's `EditReceipt` as the page reads it (absent fields left
/// out).
fn receipt(
    revision: u64,
    accepted: bool,
    refusal: Option<song_control::EditRefusal>,
    selection: Option<Vec<f64>>,
    region: Option<Option<usize>>,
    clipboard: Option<Value>,
) -> Value {
    let mut r = json!({"revision": revision, "accepted": accepted});
    if let Some(why) = refusal {
        r["refusal"] = json!(match why {
            song_control::EditRefusal::Revision => "revision",
            song_control::EditRefusal::Pass => "pass",
            song_control::EditRefusal::Engine => "engine",
        });
    }
    if let Some(selection) = selection {
        r["selection"] = json!(selection);
    }
    if let Some(region) = region {
        r["region"] = json!(region);
    }
    if let Some(clipboard) = clipboard {
        r["clipboard"] = clipboard;
    }
    r
}

/// When a player who made an input at `event_ms` was hearing the music,
/// on the renderer's clock (seconds), from the AudioContext's output
/// timestamp (`getOutputTimestamp()`: the context's time `context_seconds`
/// reaches the speaker at the page's `performance_ms`) and the renderer's
/// monitor latency (`latency` frames, the web session's
/// `monitor_latency`): the shared `song_control::heard_at`, the page's
/// clock (`performance.now()`, milliseconds) standing for both the device's
/// and the host's monotonic clock, as one clock it is. `None` when the
/// numbers are not a clock (the context not started: a zero timestamp).
pub fn heard_from_output(
    rate: u32,
    context_seconds: f64,
    performance_ms: f64,
    event_ms: f64,
    latency: f64,
) -> Option<f64> {
    let ok = |v: f64| v.is_finite() && v >= 0.0;
    if !(ok(context_seconds) && ok(event_ms) && ok(latency) && performance_ms.is_finite())
        || performance_ms <= 0.0
    {
        return None;
    }
    let ns = |ms: f64| (ms * 1e6).round() as u64;
    let playback = ns(performance_ms);
    let clock = song_control::OutputClock {
        frame: (context_seconds * f64::from(rate)).round() as u64,
        playback_ns: playback,
        callback_ns: playback,
        mono_ns: playback,
        rate,
    };
    song_control::heard_at(clock, ns(event_ms), latency.round() as u64)
}

impl click::Host for WebControl {
    type Error = String;
    fn apply(&mut self, effect: click::Effect) -> Result<click::Reply> {
        use click::{Effect as E, Field as F, Reply as R};
        Ok(match effect {
            E::Get(object) => R::Reference(click::HostRef(match object {
                click::Object::Settings => 1,
                click::Object::Context => 2,
                click::Object::Looper => 3,
                // No transport grid on the web.
                click::Object::TransportGrid => 0,
            })),
            E::Read { field, .. } => match field {
                F::Enabled => R::Boolean(self.enabled),
                F::Bpm => R::Number(self.tempo),
                F::CountIn => R::Number(f64::from(self.count_in)),
                F::CurrentTime => R::Number(self.now),
                F::LoopBeat => self.loop_beat()?.map_or(R::Null, R::Number),
                F::GridMeter => return Err("No transport grid on the web.".into()),
                F::TickAccent => return Err("No DOM tick reference.".into()),
            },
            E::SetEnabled { on, .. } => {
                self.enabled = on;
                R::None
            }
            E::SetBpm { bpm, .. } => {
                self.change_tempo(bpm)?;
                R::None
            }
            E::EnsureAudio | E::Save | E::PublishEnabled(_) | E::LoopBeat { .. } => R::None,
            E::MetroStart { free } => {
                self.metro_start(free)?;
                R::None
            }
            E::MetroStop => {
                self.metro_stop();
                R::None
            }
            E::MetroQuiet => {
                self.metro_stop();
                self.cancel_clicks(None, None);
                R::None
            }
            E::MetroRead(field) => match field {
                click::MetroField::Running => R::Boolean(self.metro.running()),
                click::MetroField::Free => R::Boolean(self.metro.free()),
                click::MetroField::Beat => R::Number(self.metro.cursor().beat),
                click::MetroField::Next => R::Number(self.metro.cursor().next),
            },
            E::MetroAt { when, accent } => {
                self.click_at(when, accent, Scope::Loop);
                R::None
            }
            E::Find(_) => R::Reference(click::HostRef(0)),
            E::Capture(method) => {
                R::Reference(click::HostRef(if method == click::Method::ClampTempo {
                    5
                } else {
                    6
                }))
            }
            E::Invoke {
                call,
                args: click::Invocation::Number(value),
            } if call.0 == 5 => R::Number(transport::clamp_tempo(value)),
            E::Invoke { call, .. } if call.0 == 6 => R::None,
            E::Now => R::Number(self.wall * 1000.0),
            E::Timing(index) => R::Number(match index {
                0 => transport::TIMING[0],
                1 => transport::TIMING[2],
                _ => transport::TIMING[1],
            }),
            E::CaptureLoopCancel => R::Reference(click::HostRef(7)),
            _ => return Err(format!("Unexpected click DOM effect: {effect:?}")),
        })
    }
}

// ===== The WebAssembly boundary (the page's `src/web/control.js`).
//
// One input and one output buffer per control; every call answers JSON:
//   kind 1, a page message (input: its JSON) -> {handled, result, error, ops, selection, armed, instruments, tempo}
//   kind 2, pump                              -> the same, result null
//   kind 3, the lanes                         -> {loop, transport, click, drums, mixer}
//   kind 4, load a song document (input: {document}; tests) -> the same as kind 1, result true/false
//   kind 5, a captured key (input: {on, midi, velocity, heard}) -> the same as kind 1, result null
//   kind 6, Export MIDI (input: {name, instruments, kits}) -> the same as kind 1, result {file, bytes}
//   kind 7, the lanes' parts changed since (input: [`LaneRevisions`]) -> [`WebControl::lanes_since`]
//   kind 8, open a portable song document; 9, snapshot it (`{savedAt}`);
//   kind 10, update the current song sound fields and knob settings (`{sound, gesture}`).
// Every answer but kinds 3 and 7 carries `next`: when the next timer is due
// (renderer seconds; null: none runs), so the host pumps then, not before.
// `now` (seconds) is the renderer's time at the call. Status 0, else 1 (no
// such control) or 2 (the input is not JSON).
struct Boundary {
    control: WebControl,
    input: Vec<u8>,
    output: Vec<u8>,
}
thread_local! {
    static CONTROLS: std::cell::RefCell<std::collections::BTreeMap<u32, Boundary>> =
        const { std::cell::RefCell::new(std::collections::BTreeMap::new()) };
    static NEXT: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}
pub const ABI_VERSION: u32 = 5;
#[no_mangle]
pub extern "C" fn note_web_control_version() -> u32 {
    ABI_VERSION
}
/// A control at renderer time `now` whose player plays the instrument named
/// by the input (`selection`, UTF-8, `length` bytes, written first through
/// [`note_web_control_input`] of handle 0). 0: refused.
#[no_mangle]
pub extern "C" fn note_web_control_new(now: f64, length: u32) -> u32 {
    let selection = PENDING.with(|p| {
        let p = p.borrow();
        String::from_utf8(p[..(length as usize).min(p.len())].to_vec()).ok()
    });
    let Some(selection) = selection else {
        return 0;
    };
    let Ok(control) = WebControl::new(now, &selection) else {
        return 0;
    };
    let id = NEXT.with(|n| {
        let id = n.get().wrapping_add(1).max(1);
        n.set(id);
        id
    });
    CONTROLS.with(|c| {
        c.borrow_mut().insert(
            id,
            Boundary {
                control,
                input: Vec::new(),
                output: Vec::new(),
            },
        )
    });
    id
}
thread_local! {
    static PENDING: std::cell::RefCell<Vec<u8>> = const { std::cell::RefCell::new(Vec::new()) };
}
/// Room for `length` input bytes for control `handle` (0: the next
/// [`note_web_control_new`]'s): where to write them.
#[no_mangle]
pub extern "C" fn note_web_control_input(handle: u32, length: u32) -> *mut u8 {
    if handle == 0 {
        return PENDING.with(|p| {
            let mut p = p.borrow_mut();
            p.resize(length as usize, 0);
            p.as_mut_ptr()
        });
    }
    CONTROLS.with(|c| {
        c.borrow_mut()
            .get_mut(&handle)
            .map(|b| {
                b.input.resize(length as usize, 0);
                b.input.as_mut_ptr()
            })
            .unwrap_or(std::ptr::null_mut())
    })
}
/// One call on control `handle` at renderer time `now`, its input the
/// `length` bytes written through [`note_web_control_input`]: 1 a page
/// message, 2 a pump, 3 the lanes, 4 a song document, 5 a key captured, 6
/// Export MIDI (`{name, instruments: {id: name}, kits: {id: name}}`: the
/// result `{file, bytes}`, [`WebControl::export_midi`]), 7 the lanes'
/// parts changed since the revisions given ([`WebControl::lanes_since`]),
/// 8 open a song, 9 save a song, 10 set song sound. The answer (JSON)
/// is read through [`note_web_control_output_ptr`]. 0, or 1 no such
/// control, 2 an input that is not JSON.
#[no_mangle]
pub extern "C" fn note_web_control_call(handle: u32, kind: u32, now: f64, length: u32) -> u32 {
    CONTROLS.with(|c| {
        let mut c = c.borrow_mut();
        let Some(b) = c.get_mut(&handle) else {
            return 1;
        };
        let input = &b.input[..(length as usize).min(b.input.len())];
        let parsed = if matches!(kind, 1 | 4..=10) {
            match serde_json::from_slice::<Value>(input) {
                Ok(v) => Some(v),
                Err(_) => return 2,
            }
        } else {
            None
        };
        let control = &mut b.control;
        control.at(now);
        // The lanes that changed since the host's revisions: already JSON.
        if kind == 7 {
            let since = parsed
                .and_then(|p| serde_json::from_value::<LaneRevisions>(p).ok())
                .unwrap_or_default();
            b.output = control.lanes_since(&since).into_bytes();
            return 0;
        }
        let answer = match kind {
            3 => json!({
                "loop": control.loop_lane().unwrap_or(Value::Null),
                "transport": control.transport_lane(),
                "click": control.click_lane(),
                "drums": control.drums_lane(),
                "mixer": control.mixer_lane(),
            }),
            _ => {
                let mut handled = true;
                let result = match (kind, parsed) {
                    (1, Some(message)) => control.message(&message).map(|v| {
                        handled = v.is_some();
                        v.unwrap_or(Value::Null)
                    }),
                    (2, _) => control.pump(now).map(|_| Value::Null),
                    (5, Some(input)) => {
                        let number = |k: &str| input.get(k).and_then(Value::as_f64);
                        match (input.get("on").and_then(Value::as_bool), number("midi")) {
                            (Some(on), Some(midi)) => control
                                .capture(
                                    on,
                                    midi,
                                    number("velocity").unwrap_or(0.0),
                                    number("heard").filter(|h| h.is_finite()),
                                )
                                .map(|_| Value::Null),
                            _ => Err("Invalid capture.".into()),
                        }
                    }
                    (6, Some(input)) => {
                        let names = |k: &str| -> std::collections::BTreeMap<String, String> {
                            input
                                .get(k)
                                .and_then(Value::as_object)
                                .map(|m| {
                                    m.iter()
                                        .filter_map(|(id, n)| Some((id.clone(), n.as_str()?.to_owned())))
                                        .collect()
                                })
                                .unwrap_or_default()
                        };
                        let name = input.get("name").and_then(Value::as_str).unwrap_or("");
                        control
                            .export_midi(name, &names("instruments"), &names("kits"))
                            .map(|(file, bytes)| json!({"file": file, "bytes": bytes}))
                    }
                    (4, Some(input)) => {
                        let document = input
                            .get("document")
                            .and_then(|d| crate::loop_format::sanitize(d, TRACK_COUNT));
                        match document {
                            Some(d) => control.load(d.into()).map(Value::Bool),
                            None => Ok(Value::Bool(false)),
                        }
                    }
                    (8, Some(document)) => control.open_song(document).map(|()| Value::Bool(true)),
                    (9, Some(input)) => control.save_song(input["savedAt"].as_u64()),
                    (10, Some(mut input)) => control
                        .hand_song_sound(input["sound"].take(), input["gesture"].as_u64())
                        .map(|()| Value::Bool(true)),
                    _ => Err("Unknown call.".into()),
                };
                let (result, error) = match result {
                    Ok(v) => (v, Value::Null),
                    Err(e) => (Value::Null, Value::String(e)),
                };
                json!({
                    "handled": handled,
                    "result": result,
                    "error": error,
                    "ops": control.take_ops(),
                    "selection": control.selection(),
                    "armed": control.armed(),
                    "instruments": control.track_instruments(),
                    "tempo": control.tempo(),
                    "next": control.next_due(),
                })
            }
        };
        b.output = serde_json::to_vec(&answer).unwrap_or_default();
        0
    })
}
/// [`heard_from_output`] for the page (no control needed): NaN for none.
#[no_mangle]
pub extern "C" fn note_web_control_heard(
    rate: u32,
    context_seconds: f64,
    performance_ms: f64,
    event_ms: f64,
    latency: f64,
) -> f64 {
    heard_from_output(rate, context_seconds, performance_ms, event_ms, latency).unwrap_or(f64::NAN)
}
#[no_mangle]
pub extern "C" fn note_web_control_output_ptr(handle: u32) -> *const u8 {
    CONTROLS.with(|c| {
        c.borrow()
            .get(&handle)
            .map(|b| b.output.as_ptr())
            .unwrap_or(std::ptr::null())
    })
}
#[no_mangle]
pub extern "C" fn note_web_control_output_len(handle: u32) -> u32 {
    CONTROLS.with(|c| c.borrow().get(&handle).map_or(0, |b| b.output.len() as u32))
}
#[no_mangle]
pub extern "C" fn note_web_control_free(handle: u32) {
    CONTROLS.with(|c| {
        c.borrow_mut().remove(&handle);
    });
}

#[cfg(test)]
#[path = "web_control_tests.rs"]
mod tests;
