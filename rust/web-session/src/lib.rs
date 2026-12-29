//! One playing session of the desktop engine, with no desktop: the
//! renderer the desktop builds (`Renderer::desktop_at_frame`: aligned
//! mixer, output stage, true-peak limiter, 96 voices, the stock Piano's
//! bundled tables) playing the stock instruments (`note_instrument::SUITE`)
//! as the desktop plays them. Each is compiled and given a slot in an
//! `InstrumentSet` inside this instance, its plan installed, and notes
//! started on it through the shared voice session and controllers
//! (`note_audio_control`). What a note sounds like (its pad and knobs, the
//! plan chain's glides, the Sound square's fields, mono voices, the
//! instrument's starting sound) comes from the shared sound core
//! (`note_sound_core`), the same code the desktop host calls.
//!
//! Driven by a small message interface: choose a
//! track's instrument, note on and key up at a frame, the sustain pedal,
//! the pad and knobs, the Sound square, the volume; pulled in blocks
//! ([`WebSession::pull`]) with ordinary work in between
//! ([`WebSession::service`]). Platform-free: no threads, clocks, files or
//! operating system; host noise comes from a seed.
//!
//! Notes route by track index (`destination = track`). Drum hits (the
//! song's patterns and live pads) play the song's stock kit past the track
//! strips, as the desktop host's `drum_host.rs` plays them, through the
//! shared rules (`note_sound_core::drums`); docs/web/WEB-DRUMS.md.
use note_audio_control::{
    session::{Effects, Session},
    Command, Voice,
};
use note_audio_render::{
    Ack, Applied, ClickAck, Control, Message, MixerControl, PlanStatus, Port, Renderer, TrackSound,
    CLICK_VOICES, VOICES,
};
use note_core::loop_format::{FieldSound, TrackControls, TrackSound as FieldChoices};
use note_core::music_settings::Sound;
use note_core::{note_bus as bus, transport};
use note_dsp::{click::ClickParams, click_route as route, live_timing::LeasePool};
use note_dsp::{live_timing::VoiceToken, voice_control::TimerId};
use note_instrument::chain::{CompiledChain, Field, NoFiles};
use note_instrument::{CompiledInstrument, ControlValues, InstrumentSet, MAX_MACROS};
use note_sound_core::{
    controls_on_track, moved_controls, note_params, player_controls, starting_sound, track_chain,
    Characters, FieldChain, KeyUp, MonoVoice, MonoVoices, PlanChain, TrackChainParts,
    TrackInstrument,
};
use note_core::drum_machine::DrumStrip;
use note_sound_core::drums::{self as drum_rules, DrumVoices, Fader, Held, KitHost};
use std::collections::BTreeMap;
use std::sync::atomic::Ordering;

pub use note_audio_render::{BLOCK, TRACKS};
pub use note_instrument::SUITE;

// The entire catalog stays bound, including during a drum kit change.
// Reserve the replacement before retiring the previous kit and its tails.
const _: () = assert!(note_instrument::live::SLOTS >= SUITE.len() + 2);
/// The stock drum kits (id, name), and a hit's sound: for the boundary.
pub use note_core::drum_machine::HitSound;
pub use note_sound_core::drums::kits as drum_kits;

/// The state poll's fixed fields ([`WebSession::refresh_state`]): 0 frame,
/// 1 active voices, 2 fault, 3 refused notes, 4 sounding logical voices,
/// 5 instruments bound; from [`STATE_METERS`] each mixer strip (every
/// track, then the master) holds its peak then its rms in dBFS; from
/// [`STATE_DRUMS`] the drums' strip's peak and rms; from
/// [`STATE_SPECTRUM`] the strip the Mixer's display analyses (−1: none) and
/// its [`SPECTRUM_BANDS`] bands in dBFS (−∞: silence,
/// `note_audio_render::spectrum_band`). The renderer's meters, as the
/// desktop's meters lane carries them.
pub const STATE_METERS: usize = 6;
pub const STATE_DRUMS: usize = STATE_METERS + 2 * (TRACKS as usize + 1);
pub const STATE_SPECTRUM: usize = STATE_DRUMS + 2;
pub const SPECTRUM_BANDS: usize = note_dsp::spectrum::BANDS;
/// 1 while the kit the song's drums want could not install (the drums are silent;
/// [`WebSession::drum_kit_failure`] says why), else 0.
pub const STATE_DRUM_KIT_FAILED: usize = STATE_SPECTRUM + 1 + SPECTRUM_BANDS;
pub const STATE_FIELDS: usize = STATE_DRUM_KIT_FAILED + 1;
/// How long a kit that failed to install waits before it is tried again
/// (not every quantum), in seconds.
pub const KIT_RETRY_SECONDS: u64 = 2;
/// How far ahead of its onset a note is sent, the lab's queueing.
pub const LOOKAHEAD_SECONDS: f64 = 0.04;
/// How far after "now" a note played now sounds: the desktop's live lead
/// (`note_core::transport::TIMING[2]`, the host's `BuildVoice`), the
/// session's default, so the parity renders start a key where the desktop
/// starts it. A page's processor sets [`WEB_LIVE_LEAD_SECONDS`].
pub const LIVE_LEAD_SECONDS: f64 = note_core::transport::TIMING[2];
/// The lead a page's processor sets ([`WebSession::set_live_lead`]): the
/// session applies a key on the renderer's own thread at a quantum
/// boundary, so the desktop control thread's 12 ms buys nothing there;
/// `TIMING[3]` (2 ms), the least lead `note_on` keeps.
pub const WEB_LIVE_LEAD_SECONDS: f64 = note_core::transport::TIMING[3];
/// Voices the note bus holds at once (the player's keys and the song's
/// notes together), with the desktop host's mixed-playback policy. The desktop
/// holds `control::HELD_VOICES`; the website stays at 32 because it renders 64
/// voices on one core, where a big chord is already late
/// (docs/engine/PERFORMANCE.md).
pub const LIVE_KEYS: usize = 32;
/// The player controls in the order the message interface numbers them:
/// the pad's x and y, the three knobs, then Glide.
pub const CONTROLS: [&str; 6] = note_instrument::CONTROL_NAMES;
/// The shipped characters the Sound square starts from for an instrument
/// without an attitude or environment of its own (the desktop square's).
const DEFAULT_ATTITUDE: &str = "worn-cassette";
const PLAIN_ROOM: &str = "small-wood-room";

/// Deterministic host noise from `seed` (splitmix64, the native host's
/// seeded entropy): the renderer's preparation and each plan's bursts.
/// A page passes a random seed; tests a fixed one.
pub struct Entropy(u64);
impl Entropy {
    pub fn new(seed: u64) -> Self {
        Self(seed)
    }
    pub fn uniforms(&mut self, count: usize) -> Vec<f64> {
        (0..count)
            .map(|_| {
                self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
                let mut z = self.0;
                z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
                z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
                ((z ^ (z >> 31)) >> 11) as f64 * (1.0 / 9007199254740992.0)
            })
            .collect()
    }
}

struct Sounding {
    track: usize,
    /// The key that started it (a key-up without a key lifts this one).
    key: f64,
    /// A song's note (the looper's, an audition), not the player's key:
    /// what overload relief may shorten first.
    song: bool,
    timers: Vec<(f64, TimerId)>,
}
/// Cleanup timers one voice holds at once before its list grows (a
/// controller keeps one; a release replacing it, two for a moment).
const VOICE_TIMERS: usize = 4;
/// The logical voices sounding, by id (in id order, as the map they
/// replaced): in storage made ahead, each voice's timer list taken from the
/// lists ended voices left, so starting and ending a voice allocates
/// nothing.
struct Sounds {
    voices: Vec<(u32, Sounding)>,
    spare: Vec<Vec<(f64, TimerId)>>,
}
impl Sounds {
    fn new(voices: usize) -> Self {
        Self {
            voices: Vec::with_capacity(voices),
            spare: (0..voices)
                .map(|_| Vec::with_capacity(VOICE_TIMERS))
                .collect(),
        }
    }
    fn find(&self, id: u32) -> Result<usize, usize> {
        self.voices.binary_search_by_key(&id, |(i, _)| *i)
    }
    fn get(&self, id: &u32) -> Option<&Sounding> {
        self.find(*id).ok().map(|n| &self.voices[n].1)
    }
    fn get_mut(&mut self, id: &u32) -> Option<&mut Sounding> {
        self.find(*id).ok().map(|n| &mut self.voices[n].1)
    }
    /// Voice `id` sounds, with no timers (a voice already there is replaced).
    fn insert(&mut self, id: u32, track: usize, key: f64, song: bool) {
        match self.find(id) {
            Ok(n) => {
                let v = &mut self.voices[n].1;
                (v.track, v.key, v.song) = (track, key, song);
                v.timers.clear();
            }
            Err(n) => {
                let timers = self.spare.pop().unwrap_or_default();
                let voice = Sounding {
                    track,
                    key,
                    song,
                    timers,
                };
                self.voices.insert(n, (id, voice));
            }
        }
    }
    fn remove(&mut self, id: &u32) {
        if let Ok(n) = self.find(*id) {
            let (_, mut v) = self.voices.remove(n);
            v.timers.clear();
            self.spare.push(v.timers);
        }
    }
    fn len(&self) -> usize {
        self.voices.len()
    }
    fn is_empty(&self) -> bool {
        self.voices.is_empty()
    }
}
/// A stock instrument installed in this instance.
struct Installed {
    id: &'static str,
    compiled: CompiledInstrument,
    /// The definition's JSON (its own attitude and environment sections).
    source: String,
    slot: usize,
    generation: u64,
    /// The renderer's answer: bound to this bus, or refused.
    status: Option<PlanStatus>,
    /// Its sound (attack, release, Tone, room send): its starting sound
    /// until it is first chosen, then what it was left at.
    sound: Sound,
    /// Chosen on some track before (the desktop host's stash holds its
    /// sound from then on).
    chosen: bool,
    /// Its plan's own chain at the player controls.
    chain: Option<PlanChain>,
    /// The page shows its Sound square: it declares no player controls (the
    /// Phase 77; `src/ui/sound-controls.ts` shows the square only where
    /// there is no pad). Only its first move is prepared ahead.
    square: bool,
}
/// A song's note waiting in the transport queue for its moment (the
/// desktop host's `Pending::On` / `Pending::Off`): a note-on with the
/// voice built ahead for it (if one was), a key-up.
#[derive(Clone, Copy)]
enum Pending {
    On {
        midi: f64,
        velocity: f64,
        voice: Option<u32>,
        owner: bus::Owner,
    },
    Off {
        midi: f64,
        at: Option<f64>,
        owner: bus::Owner,
    },
    /// A drum hit (the desktop host's `Pending::Hit`): seen at its moment
    /// (the voice built for it, if any, already sounds from there), under
    /// transport owner `owner` (the pattern's, withdrawn by a cancel; or a
    /// live pad's).
    Hit {
        built: Option<u32>,
        pad: u8,
        voice: u8,
        velocity: f64,
        step: Option<u8>,
        owner: &'static str,
    },
}
/// The drum hits seen and not yet taken ([`WebSession::hits`]) at most;
/// past it the oldest are lost (counted).
pub const HITS: usize = 64;
/// The most voices drum hits hold at once: half the pool (the desktop
/// host's `MAX_DRUM_VOICES`).
pub const MAX_DRUM_VOICES: usize = drum_rules::voice_cap(VOICES);
/// The transport-queue owners of drum hits (the desktop host's): the
/// pattern's (withdrawn by the looper's `Cancel`) and live pads'.
const DRUM_PATTERN: &str = transport::DRUM_PATTERN;
const DRUM_PADS: &str = "pads";
/// A stock kit installed in this instance.
struct Kit {
    id: &'static str,
    compiled: CompiledInstrument,
    slot: usize,
    generation: u64,
    status: Option<PlanStatus>,
}
/// The drum machine's side of the session (the desktop host's `DrumHost`,
/// without its lights, files and samples: the page shows the hits).
struct Drums {
    /// The kits installed (the song's, and one being replaced).
    kits: Vec<Kit>,
    /// The kit installed for the song, and the last install that failed.
    kit: Option<String>,
    failed: Option<(&'static str, String)>,
    /// What the page is told while the wanted kit cannot install (B8).
    notice: Option<String>,
    /// The frame before which a failed install is not tried again.
    retry_at: u64,
    /// Tests: every kit install is refused.
    #[cfg(test)]
    refuse: bool,
    /// Live pads play here: a kit is installed before the song has drums.
    pads: bool,
    /// The song's drums: its kit's id (none: no drums) and strip.
    song: Option<String>,
    strip: Option<DrumStrip>,
    /// The drums' room amount the renderer has.
    room: f64,
    held: DrumVoices,
    fader: Option<Fader>,
    /// Hits refused for want of a free voice.
    refused: u64,
    /// Hits seen: `[pad, voice, velocity, step (NaN: none)]`.
    hits: [[f64; 4]; HITS],
    seen: usize,
    hits_lost: u32,
    /// Hits seen since the session began.
    hits_total: u64,
}
/// The session's set and port as the shared kit install uses them (the
/// desktop host's `put_instrument` / `remove_instrument`).
struct KitPort<'a> {
    set: &'a mut InstrumentSet,
    port: &'a mut Port,
    entropy: &'a mut Entropy,
    rate: u32,
    kits: &'a mut Vec<Kit>,
    notice: &'a mut Option<String>,
    #[cfg(test)]
    refuse: bool,
}
impl KitHost for KitPort<'_> {
    fn has(&self, id: &str) -> bool {
        self.set.custom(id).is_some()
    }
    fn put(&mut self, id: &str, json: &str) -> Result<(), String> {
        #[cfg(test)]
        if self.refuse {
            return Err("refused for the test".into());
        }
        let staged = self.set.stage(id, json).map_err(|e| e.to_string())?;
        let rate = f64::from(self.rate);
        let noise = self
            .entropy
            .uniforms(staged.custom().compiled().noise_frames(rate));
        let plan = staged.plan(rate, &noise).map_err(|e| e.to_string())?;
        self.port.collect_retired_plans();
        self.port
            .commands
            .install_plan(plan)
            .map_err(|_| "Control queue full; the definition was not published.".to_owned())?;
        let compiled = staged.custom().compiled().clone();
        let put = self.set.commit(staged).map_err(|e| e.to_string())?;
        let Some(slot) = put.slot else {
            // Parked (no slot): out of the set again, so the next has()
            // does not read it as installed (B8).
            let _ = self.set.remove(id);
            return Err("a kit was parked".into());
        };
        let id = note_instrument::KITS
            .iter()
            .find(|(k, _)| *k == id)
            .map(|(k, _)| *k)
            .ok_or("not a stock kit")?;
        self.kits.retain(|k| k.id != id);
        self.kits.push(Kit {
            id,
            compiled,
            slot,
            generation: put.generation,
            status: None,
        });
        Ok(())
    }
    fn remove(&mut self, id: &str) -> Result<(), String> {
        let (slot, _) = self.set.removal(id).map_err(|e| e.to_string())?;
        if let Some(slot) = slot {
            self.port
                .commands
                .remove_plan(slot)
                .map_err(|_| "Control queue full; the removal was not published.".to_owned())?;
        }
        self.set.remove(id).map_err(|e| e.to_string())?;
        self.kits.retain(|k| k.id != id);
        Ok(())
    }
    fn failed(&mut self, kit: &str, error: &str) {
        *self.notice = Some(format!("The {kit} kit could not load: {error}"));
    }
}
#[derive(Default)]
struct Track {
    /// Index into the installed suite.
    instrument: Option<usize>,
    sustain: bool,
    /// Notes (voice, key) whose key came up while the pedal was down.
    held: Vec<(u32, f64)>,
    /// Keys played live ([`WebSession::play`]) and not yet let go (a key
    /// under the pedal included), oldest first, with their voices: the
    /// desktop note bus's lights for the player.
    keys: Vec<(f64, u32)>,
    /// Its player controls, for the instrument they were set on.
    controls: Option<TrackControls>,
    /// The Sound square's choices (attitude, environment) and their chain
    /// on the track's sound slot.
    choices: FieldChoices,
    fields: Option<FieldChain>,
}
impl Track {
    fn choice(&self, field: Field) -> Option<&FieldSound> {
        match field {
            Field::Attitude => self.choices.attitude.as_ref(),
            Field::Environment => self.choices.environment.as_ref(),
        }
    }
}
/// A field's choice in a track's choices.
trait ChoiceOf {
    fn choice_mut(&mut self, field: Field) -> &mut Option<FieldSound>;
}
impl ChoiceOf for FieldChoices {
    fn choice_mut(&mut self, field: Field) -> &mut Option<FieldSound> {
        match field {
            Field::Attitude => &mut self.attitude,
            Field::Environment => &mut self.environment,
        }
    }
}

/// What one field gives a track's chain on a given instrument: exactly the
/// inputs of `track_chain` that decide its result. An instrument's own
/// section chosen while the track plays another instrument is left out
/// (`Nothing`), as `track_chain` leaves it out.
#[derive(Clone, Debug, PartialEq, Eq)]
enum FieldKey {
    Nothing,
    Own,
    Character(String),
}
/// A compiled track chain (`track_chain`'s result) kept for reuse: compiling
/// is most of what choosing a field costs (1-3 ms natively for the stock
/// instruments' own sections), and its result depends only on the key.
struct CompiledParts {
    index: usize,
    key: [FieldKey; 2],
    with_body: bool,
    parts: Option<(CompiledChain, bool, Option<String>)>,
}
/// Output under this level (the master's peak, dBFS) counts as quiet:
/// ordinary work may run in a block then.
const QUIET_DBFS: f64 = -60.0;
/// Compiled chains kept at most (the stock suite reaches far fewer).
const COMPILED_PARTS: usize = 96;
/// A track's fields built and prepared ahead (while nothing sounds), for a
/// publication that has not happened yet: the Sound square's first move
/// on the track's instrument. Used only when the publication's inputs are
/// exactly these (instrument, choices, body macros), so what it publishes
/// is the same chain, at the same values, as a build at that moment.
struct Prepared {
    track: usize,
    index: usize,
    choices: FieldChoices,
    macros: Option<[f64; MAX_MACROS]>,
    /// Its fields and their prepared chain (none: they could not be built).
    ready: Option<(FieldChain, Box<note_dsp::chain::Chain>)>,
}

/// The host's side of a voice operation (`Session::run`), the lab's.
struct Host<'a> {
    port: &'a mut Port,
    rate: u32,
    sounding: &'a mut Sounds,
    organ_keys: &'a mut note_dsp::organ_keys::Keys<VOICES>,
    next_timer: &'a mut u32,
    releasing: &'a mut std::collections::VecDeque<u32>,
}
impl Effects for Host<'_> {
    fn now(&mut self) -> f64 {
        clock(self.port, self.rate)
    }
    fn cancel_pending_samples(&mut self, _id: u32) -> Result<(), String> {
        // The stock instruments play no recordings.
        Ok(())
    }
    fn release_organ_key(&mut self, token: VoiceToken, at: f64) -> Result<(), String> {
        self.organ_keys
            .release(token, at)
            .map(|_| ())
            .map_err(|e| format!("Organ release: {e:?}"))
    }
    fn stop_organ_key(&mut self, token: VoiceToken, at: f64) -> Result<(), String> {
        self.organ_keys
            .stop(token, at)
            .map(|_| ())
            .map_err(|e| format!("Organ stop: {e:?}"))
    }
    fn rhodes_gain(&mut self, token: VoiceToken) -> Option<f32> {
        self.port.shared.rhodes_output_value(token)
    }
    fn send(&mut self, message: Message) -> Result<(), String> {
        self.port
            .commands
            .push(message)
            .map_err(|_| "render queue full".to_owned())
    }
    fn start_timer(&mut self, id: u32, delay_ms: f64) -> Result<TimerId, String> {
        *self.next_timer += 1;
        let timer = TimerId(*self.next_timer);
        let at = self.now() + delay_ms / 1000.0;
        if let Some(sounding) = self.sounding.get_mut(&id) {
            sounding.timers.push((at, timer));
        }
        Ok(timer)
    }
    fn clear_timer(&mut self, id: u32, timer: TimerId) {
        if let Some(sounding) = self.sounding.get_mut(&id) {
            sounding.timers.retain(|(_, t)| *t != timer);
        }
    }
    fn detach(&mut self, token: VoiceToken) {
        self.organ_keys.remove(token);
    }
    fn ended(&mut self, id: u32) {
        self.sounding.remove(&id);
        self.releasing.retain(|voice| *voice != id);
    }
}
fn clock(port: &Port, rate: u32) -> f64 {
    port.shared.frame.load(Ordering::Acquire) as f64 / f64::from(rate)
}
const FULL: &str = "render queue full";
/// Overload relief's order (the first it stops); the last,
/// [`RELIEF_PLAYER_TAILS`], is the player's own release tails.
pub const RELIEF_SONG_TAILS: u8 = 1;
pub const RELIEF_PLAYER_TAILS: u8 = 4;
/// Release tails sounding at once before the oldest is stopped (with the
/// shared short fade): the desktop host's `MAX_RELEASING`.
pub const MAX_RELEASING: usize = 32;

/// The player's keys the bus pressed or let go and not yet taken
/// ([`WebSession::captures`]) at most; past it the oldest are lost
/// (counted).
pub const CAPTURES: usize = 64;
/// Whose a click is: the song's (the looper's count-in and loop clicks) or
/// the free metronome's, as the desktop host's `click_host::Scope`.
pub const CLICK_LOOP: u8 = 0;
pub const CLICK_METRONOME: u8 = 1;
/// A click sent to the renderer's click lane and not yet retired (the
/// desktop host's `PendingClick`).
#[derive(Clone, Copy)]
struct PendingClick {
    token: note_dsp::live_timing::VoiceToken,
    at: f64,
    scope: u8,
    cancelled: bool,
}
/// The click lane's bookkeeping (the desktop host's `ClickHost` leases,
/// pending clicks and sequence), in fixed storage: nothing here allocates.
struct Clicks {
    leases: LeasePool<CLICK_VOICES>,
    /// By the lease's slot (1-based), as the desktop's map is ordered.
    pending: [Option<PendingClick>; CLICK_VOICES],
    sent: u64,
    /// Clicks that reached the session after their moment (the page's
    /// thread was late): skipped here, never sent late (the renderer would
    /// only skip it too, counting it as a late start).
    late: u32,
    /// Reports the renderer refused or rejected (the desktop host's
    /// failures; the renderer itself faults on them).
    failed: u32,
}

/// The desktop renderer and the stock instruments in one instance.
pub struct WebSession {
    renderer: Renderer,
    port: Port,
    rate: u32,
    entropy: Entropy,
    voices: Session<VOICES>,
    sounding: Sounds,
    organ_keys: note_dsp::organ_keys::Keys<VOICES>,
    next_timer: u32,
    /// The plans' chains are to follow the tracks on the next service.
    chains_due: bool,
    /// Voices in their release tails, oldest first.
    releasing: std::collections::VecDeque<u32>,
    set: InstrumentSet,
    installed: Vec<Installed>,
    tracks: [Track; TRACKS as usize],
    mono: MonoVoices<usize>,
    characters: Characters,
    layouts: u64,
    /// Compiled track chains, by what decides them.
    compiled_parts: Vec<CompiledParts>,
    /// The Sound square's first move, built and prepared ahead.
    prepared: Vec<Prepared>,
    /// A track may need its first move prepared again (its instrument,
    /// controls or fields changed): done in a quiet [`Self::service`].
    square_due: bool,
    /// Tracks (bits) whose fields are rebuilt for their instrument on the
    /// next service.
    fields_due: u32,
    /// Whether fields are compiled and prepared ahead at all (tests turn it
    /// off to show it changes nothing heard).
    ahead: bool,
    /// The app's sound settings (its volume; the rest seeds each
    /// instrument's starting sound).
    sound: Sound,
    /// The app's starting sound settings (the desktop's defaults).
    app_sound: Sound,
    refused: u32,
    /// Overload relief: voices stopped, and the order's place of the last.
    relief: (u64, u8),
    /// The last pull's device output, interleaved stereo.
    pub output: Box<[f32]>,
    /// The last pull's recording tap (before the master), interleaved.
    pub capture: Box<[f32]>,
    pub state: [f64; STATE_FIELDS],
    meters: [note_dsp::meter::Reading; TRACKS as usize + 1],
    /// The renderer's last meter publication (every strip, the drums, the
    /// display's spectrum), as the desktop host keeps it.
    meter_frame: Option<note_audio_render::MeterFrame>,
    /// The Mixer's strips staged for a whole-configuration send
    /// ([`Self::send_strips`]).
    staged: [note_core::mixer::Strip; TRACKS as usize + 1],
    mute_mask: u32,
    sent_mute_mask: u32,
    /// A test script [`Self::step`] plays.
    script: Option<Scheduler>,
    clicks: Clicks,
    /// Who sounds which pitch (the player's keys, the song's notes): the
    /// shared note bus, as the desktop host's (retrigger, the 32-voice cap
    /// across owners, releases).
    bus: bus::NoteBus,
    /// The song's notes and key-ups waiting for their moment, as the
    /// desktop host's transport queue and its pending map.
    queue: transport::TransportQueue,
    /// By event id, in id order (the ids only grow): storage made ahead.
    pending: Vec<(u32, Pending)>,
    next_event: u32,
    /// The note bus's operation, kept: each command runs in its storage.
    bus_op: bus::Operation,
    /// Scratch made ahead: voices whose cleanup timers are due, and a
    /// track's keys or held notes while they are let go.
    due_voices: Vec<u32>,
    spare_keys: Vec<(f64, u32)>,
    spare_held: Vec<(u32, f64)>,
    /// The track the player's keys play (the armed track).
    player: usize,
    /// How far after now a key played now sounds ([`LIVE_LEAD_SECONDS`]
    /// unless the host sets another).
    live_lead: f64,
    /// The player's instrument (the last chosen on the player's track).
    selected: Option<usize>,
    /// When the player heard the input being handled now (renderer
    /// seconds), while the host sets it ([`Self::set_strike`]).
    strike: Option<f64>,
    /// The player's keys the bus pressed (`on` 1) or let go (0): `[on, midi,
    /// velocity, heard (NaN: no stamp)]`, for the song control to record
    /// (the desktop host's `capture_loop` of the bus's `Press` and
    /// `Release`). Fixed storage.
    captures: [[f64; 4]; CAPTURES],
    captured: usize,
    captures_lost: u32,
    /// The drum machine's hits, kit and strip.
    drums: Drums,
}
impl WebSession {
    /// The desktop's renderer joining the host clock at `first_frame`,
    /// with the desktop's default sound settings (volume, room send).
    pub fn new(rate: u32, first_frame: u64, seed: u64) -> Result<Self, String> {
        let mut entropy = Entropy::new(seed);
        let (renderer, mut port) =
            Renderer::desktop_at_frame(rate, first_frame, |count| Ok(entropy.uniforms(count)))?;
        let defaults = note_core::app_settings::InstrumentDefaults::default();
        let sound = Sound {
            attack: defaults.attack_ms / 1000.0,
            release: defaults.release_ms / 1000.0,
            brightness: defaults.brightness / note_instrument::BRIGHTNESS_HZ,
            volume: defaults.volume,
            reverb: defaults.reverb,
        };
        port.commands
            .mixer(MixerControl::Sound {
                volume: sound.volume,
                reverb: sound.reverb,
            })
            .map_err(|_| FULL)?;
        // As the desktop host's first pump does: from here strips are sent
        // into the room one by one.
        port.commands
            .mixer(MixerControl::Room { slot: note_dsp::mixer::DRUM_SEND, plain: 0.0, own: 0.0 })
            .map_err(|_| FULL)?;
        port.shared.meters_requested.store(true, Ordering::Release);
        Ok(Self {
            renderer,
            port,
            rate,
            entropy,
            voices: Session::new().map_err(|e| e.to_string())?,
            sounding: Sounds::new(2 * VOICES),
            organ_keys: Default::default(),
            next_timer: 0,
            chains_due: false,
            releasing: std::collections::VecDeque::with_capacity(MAX_RELEASING + 1),
            set: InstrumentSet::new(),
            installed: Vec::new(),
            tracks: std::array::from_fn(|_| Track {
                held: Vec::with_capacity(2 * LIVE_KEYS),
                keys: Vec::with_capacity(2 * LIVE_KEYS),
                ..Default::default()
            }),
            mono: MonoVoices::with_capacity(VOICES),
            characters: Characters::shipped(),
            layouts: 0,
            compiled_parts: Vec::new(),
            prepared: Vec::new(),
            square_due: false,
            fields_due: 0,
            ahead: true,
            sound,
            app_sound: sound,
            refused: 0,
            relief: (0, 0),
            output: vec![0.0; BLOCK * 2].into_boxed_slice(),
            capture: vec![0.0; BLOCK * 2].into_boxed_slice(),
            state: [0.0; STATE_FIELDS],
            meters: [note_dsp::meter::Reading {
                peak: f64::NEG_INFINITY,
                rms: f64::NEG_INFINITY,
            }; TRACKS as usize + 1],
            meter_frame: None,
            mute_mask: 0,
            sent_mute_mask: 0,
            staged: std::array::from_fn(|i| note_core::mixer::Strip::defaults(i == TRACKS as usize)),
            script: None,
            clicks: Clicks {
                leases: LeasePool::default(),
                pending: [None; CLICK_VOICES],
                sent: 0,
                late: 0,
                failed: 0,
            },
            bus: {
                // One subscriber, as the desktop host's: its events carry the
                // player's presses and releases for recording.
                let mut bus = bus::NoteBus::for_playback(LIVE_KEYS);
                bus.subscribe(1);
                bus
            },
            queue: transport::TransportQueue::with_capacity(transport::QUEUE_CAPACITY),
            pending: Vec::with_capacity(transport::QUEUE_CAPACITY),
            next_event: 0,
            bus_op: bus::NoteBus::new(LIVE_KEYS).operation(),
            due_voices: Vec::with_capacity(2 * VOICES),
            spare_keys: Vec::with_capacity(2 * LIVE_KEYS),
            spare_held: Vec::with_capacity(2 * LIVE_KEYS),
            player: 0,
            live_lead: LIVE_LEAD_SECONDS,
            selected: None,
            strike: None,
            captures: [[0.0; 4]; CAPTURES],
            captured: 0,
            captures_lost: 0,
            drums: Drums {
                kits: Vec::with_capacity(4),
                kit: None,
                failed: None,
                notice: None,
                retry_at: 0,
                #[cfg(test)]
                refuse: false,
                pads: false,
                song: None,
                strip: None,
                room: 0.0,
                held: DrumVoices::new(MAX_DRUM_VOICES),
                fader: None,
                refused: 0,
                hits: [[0.0; 4]; HITS],
                seen: 0,
                hits_lost: 0,
                hits_total: 0,
            },
        })
    }
    /// Compile the stock instruments here (plans hold boxes: they cannot
    /// cross instances), give each a slot in this instance's set and queue
    /// its plan; each binds to a custom bus on the next pull. Track 0 plays
    /// the first. Ordinary (non-audio) work: it allocates and, for the
    /// stock Piano, parses the bundled tables.
    pub fn install_suite(&mut self) -> Result<usize, String> {
        let rate = f64::from(self.rate);
        for (id, json) in note_instrument::SUITE {
            let put = self.set.put(id, json).map_err(|e| format!("{id}: {e}"))?;
            let custom = self.set.custom(id).ok_or("the set lost an instrument")?;
            let noise = self.entropy.uniforms(custom.compiled().noise_frames(rate));
            let plan = custom
                .plan(rate, &noise)
                .map_err(|e| format!("{id}: {e}"))?;
            let compiled = custom.compiled().clone();
            let source = custom.source().to_owned();
            self.port.collect_retired_plans();
            self.port.commands.install_plan(plan).map_err(|_| FULL)?;
            self.installed.push(Installed {
                id,
                sound: starting_sound(self.sound, Some(&compiled)),
                square: player_controls(&compiled).is_empty(),
                compiled,
                source,
                slot: put.slot.ok_or("a stock instrument was parked")?,
                generation: put.generation,
                status: None,
                chosen: false,
                chain: None,
            });
        }
        if self.tracks[0].instrument.is_none() {
            self.select(0, 0)?;
            // A placeholder until the page chooses (`select`).
            self.installed[0].chosen = false;
        }
        self.prepare_fields()?;
        Ok(self.installed.len())
    }
    /// Ordinary work done ahead so the Sound square never builds a chain
    /// from scratch while notes sound: compile every instrument's fields as
    /// the square chooses them (each field in turn, both, and the one a
    /// reset passes through) and as a track keeps them across an instrument
    /// change (its own sections left out), and prepare each track's first
    /// move. [`Self::install_suite`] does it (the page builds the session
    /// before its audio runs); [`Self::service`] prepares a track's first
    /// move again once nothing sounds. Changes nothing that is heard: a
    /// publication uses what was made ahead only when its inputs are the
    /// same.
    pub fn prepare_fields(&mut self) -> Result<(), String> {
        if !self.ahead {
            return Ok(());
        }
        for index in 0..self.installed.len() {
            let mine = [Field::Attitude, Field::Environment].map(|f| self.default_choice(index, f));
            let [a, e] = mine;
            let (a, e) = (a?, e?);
            let none = || None::<FieldSound>;
            // The square's first move (attitude, then both), its reset's
            // middle step (the environment alone), and what the track keeps
            // when it comes from another instrument (its own sections left
            // out: nothing, or the shipped characters).
            let mut sets = vec![
                (Some(a.clone()), none()),
                (Some(a.clone()), Some(e.clone())),
                (none(), Some(e.clone())),
                (none(), none()),
            ];
            for other in 0..self.installed.len() {
                if other == index {
                    continue;
                }
                let [oa, oe] =
                    [Field::Attitude, Field::Environment].map(|f| self.default_choice(other, f));
                let (oa, oe) = (oa?, oe?);
                for set in [
                    (Some(oa.clone()), none()),
                    (Some(oa), Some(oe.clone())),
                    (none(), Some(oe)),
                ] {
                    let choices = FieldChoices {
                        attitude: set.0.clone(),
                        environment: set.1.clone(),
                        ..Default::default()
                    };
                    let key = self.field_keys(index, &choices);
                    if !sets.iter().any(|s| {
                        let c = FieldChoices {
                            attitude: s.0.clone(),
                            environment: s.1.clone(),
                            ..Default::default()
                        };
                        self.field_keys(index, &c) == key
                    }) {
                        sets.push(set);
                    }
                }
            }
            for (attitude, environment) in sets {
                let choices = FieldChoices {
                    attitude,
                    environment,
                    ..Default::default()
                };
                // A set that does not fit is refused (or built without the
                // body) when it is chosen.
                let _ = self.chain_parts(index, &choices, true);
            }
        }
        for track in 0..TRACKS as usize {
            self.prepare_square(track, usize::MAX)?;
        }
        self.square_due = false;
        Ok(())
    }
    /// Build every track chain at the moment it is published, as before
    /// fields were made ahead (for tests: the two must sound the same).
    #[doc(hidden)]
    pub fn build_fields_when_chosen(&mut self) {
        self.ahead = false;
        self.compiled_parts.clear();
        self.prepared.clear();
    }
    /// What the Sound square's first move gives `field` on instrument
    /// `index`: the instrument's own section at its axes, else the shipped
    /// Worn cassette or Small wood room (`src/desktop/square.ts`'s choice).
    fn default_choice(&self, index: usize, field: Field) -> Result<FieldSound, String> {
        let compiled = &self.installed[index].compiled;
        let own = compiled
            .chain()
            .and_then(|c| c.field(field))
            .map(|f| f.axes);
        Ok(match own {
            Some(axes) => FieldSound {
                character: self.installed[index].id.to_owned(),
                axes,
                parameters: BTreeMap::new(),
                own: true,
            },
            None => {
                let id = match field {
                    Field::Attitude => DEFAULT_ATTITUDE,
                    Field::Environment => PLAIN_ROOM,
                };
                FieldSound {
                    character: id.to_owned(),
                    axes: self.characters.get(id, field)?.info.axes,
                    parameters: BTreeMap::new(),
                    own: false,
                }
            }
        })
    }
    /// What decides `track_chain`'s result for `choices` on instrument
    /// `index` (see [`FieldKey`]).
    fn field_keys(&self, index: usize, choices: &FieldChoices) -> [FieldKey; 2] {
        let id = self.installed[index].id;
        [&choices.attitude, &choices.environment].map(|c| match c {
            None => FieldKey::Nothing,
            Some(c) if c.own && c.character == id => FieldKey::Own,
            Some(c) if c.own => FieldKey::Nothing,
            Some(c) => FieldKey::Character(c.character.clone()),
        })
    }
    /// `track_chain` for `choices` on instrument `index`, compiled once.
    fn chain_parts(
        &mut self,
        index: usize,
        choices: &FieldChoices,
        with_body: bool,
    ) -> Result<Option<TrackChainParts>, String> {
        let key = self.field_keys(index, choices);
        let kept = self
            .compiled_parts
            .iter()
            .find(|c| c.index == index && c.with_body == with_body && c.key == key);
        if let Some(c) = kept {
            return Ok(c.parts.as_ref().map(|(chain, own, body)| TrackChainParts {
                chain: chain.clone(),
                own: *own,
                body: body.clone(),
            }));
        }
        let i = &self.installed[index];
        let parts = track_chain(
            choices,
            Some(TrackInstrument {
                id: i.id,
                compiled: &i.compiled,
                source: &i.source,
            }),
            &self.characters,
            with_body,
        )?;
        if !self.ahead {
            return Ok(parts);
        }
        if self.compiled_parts.len() >= COMPILED_PARTS {
            self.compiled_parts.remove(0);
        }
        self.compiled_parts.push(CompiledParts {
            index,
            key,
            with_body,
            parts: parts
                .as_ref()
                .map(|p| (p.chain.clone(), p.own, p.body.clone())),
        });
        Ok(parts)
    }
    /// The publications the Sound square's first move on `track` makes
    /// (each field chosen in turn, as [`Self::square`] does): the choices
    /// after each.
    fn first_move(&self, track: usize, index: usize) -> Result<Vec<FieldChoices>, String> {
        let mut choices = self.tracks[track].choices.clone();
        let mut steps = Vec::new();
        for field in [Field::Attitude, Field::Environment] {
            if choices.choice_mut(field).is_some() {
                continue;
            }
            *choices.choice_mut(field) = Some(self.default_choice(index, field)?);
            steps.push(choices.clone());
        }
        Ok(steps)
    }
    /// Build and prepare `track`'s Sound square first move (ordinary work:
    /// it allocates), for its instrument at its controls, at most `budget`
    /// publications now; what was prepared for anything else goes. Whether
    /// it is all ready.
    fn prepare_square(&mut self, track: usize, mut budget: usize) -> Result<bool, String> {
        let Some(index) = self.tracks[track].instrument.filter(|_| self.ahead) else {
            return Ok(true);
        };
        // An instrument with a pad shows no square: nothing to make ready
        // (what was prepared for the track before goes). A square move on
        // it all the same is built when it is made, as before.
        if !self.installed[index].square {
            self.prepared.retain(|p| p.track != track);
            return Ok(true);
        }
        let steps = self.first_move(track, index)?;
        let macros = self.controls(index, track).macros();
        let current = move |p: &Prepared, choices: &FieldChoices| {
            p.index == index && p.choices == *choices && p.macros.is_none_or(|m| m == macros)
        };
        self.prepared
            .retain(|p| p.track != track || steps.iter().any(|c| current(p, c)));
        for choices in steps {
            if self
                .prepared
                .iter()
                .any(|p| p.track == track && current(p, &choices))
            {
                continue;
            }
            if budget == 0 {
                return Ok(false);
            }
            budget -= 1;
            // One that cannot be built is built (and refused, or made
            // without the body) when chosen.
            let ready = match self.build_fields(track, index, &choices, true, 0) {
                Ok(Some(mut fields)) => {
                    let chain = fields
                        .chain
                        .prepare_values(f64::from(self.rate), fields.controls.values(), &NoFiles)
                        .map_err(|e| format!("Prepare the track's sound: {e:?}"))?;
                    fields.controls.take_updates(|_| {});
                    Some((fields, chain))
                }
                _ => None,
            };
            self.prepared.push(Prepared {
                track,
                index,
                macros: Some(macros),
                choices,
                ready,
            });
        }
        Ok(true)
    }
    /// What was prepared for publishing `choices` on `track` now, when it
    /// is exactly that (else it is built at once).
    fn take_prepared(
        &mut self,
        track: usize,
        index: usize,
        choices: &FieldChoices,
    ) -> Option<(FieldChain, Box<note_dsp::chain::Chain>)> {
        let macros = self.controls(index, track).macros();
        let n = self.prepared.iter().position(|p| {
            p.track == track
                && p.index == index
                && p.choices == *choices
                && p.macros.is_none_or(|m| m == macros)
                && p.ready.is_some()
        })?;
        self.prepared.remove(n).ready
    }
    pub fn instruments(&self) -> usize {
        self.installed.len()
    }
    /// The tracks (bits) holding a Sound square first move prepared ahead
    /// (for tests).
    #[doc(hidden)]
    pub fn prepared_tracks(&self) -> u32 {
        self.prepared.iter().fold(0, |bits, p| bits | 1 << p.track)
    }
    pub fn instrument_id(&self, index: usize) -> Option<&'static str> {
        self.installed.get(index).map(|i| i.id)
    }
    /// Instrument `index`'s bus once bound; `Err(true)` while waiting (for
    /// the renderer's answer, or for a bus to free: `Pending`),
    /// `Err(false)` when refused, removed or unknown.
    pub fn bound(&self, index: usize) -> Result<usize, bool> {
        match self.installed.get(index).map(|i| i.status) {
            Some(Some(PlanStatus::Bound { bus })) => Ok(bus),
            Some(None | Some(PlanStatus::Pending)) => Err(true),
            _ => Err(false),
        }
    }
    /// Track `track` plays instrument `index` from its next note. On the
    /// player's track ([`Self::arm`]) it is the player's choice, as the
    /// desktop host's selection: the track's notes let go, the instrument
    /// plays at its own sound (the sound it was left at, or chosen for the
    /// first time its starting sound from the one playing now) and its
    /// room send goes to the mixer when it changes. On another track it is
    /// the song's routing (the desktop's `instrument_for` a song track):
    /// the instrument plays there at the sound it keeps (never chosen: its
    /// starting sound from the player's now, as the desktop host's
    /// `default_custom_sound`); the room send stays the player's. The
    /// track's pad and knobs, set for another instrument, wait unused; its
    /// Sound square fields stay, rebuilt for the instrument.
    pub fn select(&mut self, track: usize, index: usize) -> Result<(), String> {
        if index >= self.installed.len() {
            return Err(format!("no instrument {index}"));
        }
        let t = self
            .tracks
            .get(track)
            .ok_or_else(|| format!("no track {track}"))?;
        if t.instrument != Some(index) {
            // The desktop's selection releases the player's notes first
            // (its `ReleasePlayer`): every key down and every note the pedal
            // holds lets go, the pedal itself stays down.
            self.release_all(track)?;
            self.tracks[track].instrument = Some(index);
            let t = &mut self.tracks[track];
            if t.fields.is_some() || t.choices.attitude.is_some() || t.choices.environment.is_some()
            {
                // The track keeps its fields, rebuilt for this instrument on
                // the next service, as the desktop host's pump rebuilds a
                // track's sound when its instrument changes.
                self.fields_due |= 1 << track;
            }
            self.square_due = true;
            self.sync_plan_chains()?;
        }
        if track == self.player {
            self.choose(index)?;
        }
        Ok(())
    }
    /// The player's keys play `track` from now (the armed track); what it
    /// plays is the player's choice from the next [`Self::select`] on it.
    /// The keys held on the track before are let go by the host first.
    pub fn arm(&mut self, track: usize) -> Result<(), String> {
        if track >= TRACKS as usize {
            return Err(format!("no track {track}"));
        }
        self.player = track;
        Ok(())
    }
    /// Instrument `index` is the player's choice (the desktop host's
    /// selection of it): chosen for the first time, it starts from the
    /// sound playing now under its own defaults (`starting_sound`: an
    /// instrument without defaults, the Phase 77, keeps the outgoing one's
    /// attack, release and room send); its room send goes to the mixer
    /// when it changes.
    fn choose(&mut self, index: usize) -> Result<(), String> {
        if !self.installed[index].chosen {
            self.installed[index].sound = self.sound_of(index);
            self.installed[index].chosen = true;
        }
        self.selected = Some(index);
        // The room send goes to the mixer only when it changes, as the
        // desktop host's selection writes it (resending the same value
        // restarts the mixer's glide: a rounding-level difference).
        let reverb = self.installed[index].sound.reverb;
        if reverb == self.sound.reverb {
            return Ok(());
        }
        self.sound.reverb = reverb;
        self.send_sound()
    }
    /// The sound a note of instrument `index` plays with (the desktop
    /// host's `sound_for_choice`): the sound it keeps once chosen, else its
    /// starting sound from the player's now (the app's starting sound
    /// before the player has chosen: the suite's placeholder at install is
    /// not a choice).
    fn sound_of(&self, index: usize) -> Sound {
        let i = &self.installed[index];
        if i.chosen {
            return i.sound;
        }
        let current = match self.selected.filter(|&p| self.installed[p].chosen) {
            Some(p) => self.installed[p].sound,
            None => self.app_sound,
        };
        let current = Sound {
            volume: self.sound.volume,
            ..current
        };
        starting_sound(current, Some(&i.compiled))
    }
    /// The Sound panel's attack, release and Tone (seconds, seconds, 0..1
    /// of `BRIGHTNESS_HZ`) for the instrument `track` plays: its next notes
    /// play with them, as the desktop host's `set_sound` gives the selected
    /// instrument its sound (each instrument keeps its own). Out of range
    /// or not a number: refused, as there.
    pub fn set_sound(
        &mut self,
        track: usize,
        attack: f64,
        release: f64,
        brightness: f64,
    ) -> Result<(), String> {
        let index = self.instrument_on(track)?;
        let sound = Sound {
            attack,
            release,
            brightness,
            ..self.sound_of(index)
        };
        if !sound.valid() {
            return Err("Invalid instrument sound settings.".into());
        }
        // The panel sets the player's sound: the instrument keeps it from
        // now on (as the desktop host's stash keeps the selection's sound
        // when another is chosen), even before the page first chose it.
        self.installed[index].sound = sound;
        self.installed[index].chosen = true;
        Ok(())
    }
    /// The attack, release (seconds) and Tone (0..1) a note of instrument
    /// `index` plays with now.
    pub fn instrument_sound(&self, index: usize) -> Option<[f64; 3]> {
        (index < self.installed.len()).then(|| {
            let s = self.sound_of(index);
            [s.attack, s.release, s.brightness]
        })
    }
    /// The app's volume (0..1, the master; never scales voices).
    pub fn set_volume(&mut self, volume: f64) -> Result<(), String> {
        if !volume.is_finite() {
            return Err("the volume is not a number".into());
        }
        self.sound.volume = volume.clamp(0.0, 1.0);
        self.send_sound()
    }
    fn send_sound(&mut self) -> Result<(), String> {
        self.port
            .commands
            .mixer(MixerControl::Sound {
                volume: self.sound.volume,
                reverb: self.sound.reverb,
            })
            .map_err(|_| FULL.to_owned())
    }
    pub fn now(&self) -> f64 {
        clock(&self.port, self.rate)
    }
    /// How far after now a key played now sounds, in seconds: the desktop's
    /// [`LIVE_LEAD_SECONDS`] by default (the parity renders), a page's
    /// processor sets [`WEB_LIVE_LEAD_SECONDS`]. Song notes keep their own
    /// moments.
    pub fn set_live_lead(&mut self, seconds: f64) {
        self.live_lead = seconds.clamp(WEB_LIVE_LEAD_SECONDS, LIVE_LEAD_SECONDS);
    }
    pub fn live_lead(&self) -> f64 {
        self.live_lead
    }
    pub fn frame(&self) -> u64 {
        self.port.shared.frame.load(Ordering::Acquire)
    }
    fn instrument_on(&self, track: usize) -> Result<usize, String> {
        self.tracks
            .get(track)
            .ok_or_else(|| format!("no track {track}"))?
            .instrument
            .ok_or_else(|| "the track has no instrument".to_owned())
    }
    /// The controls a note of instrument `index` on `track` starts with.
    fn controls(&self, index: usize, track: usize) -> ControlValues {
        let i = &self.installed[index];
        controls_on_track(i.id, &i.compiled, self.tracks[track].controls.as_ref())
    }
    /// Start a note on `track`'s instrument sounding from host frame `at`
    /// (sent ahead of it; a frame already past starts now). The logical
    /// voice's id: a mono instrument's note while one of its notes is held
    /// on the track takes that voice over (its id).
    pub fn note_on(
        &mut self,
        track: usize,
        key: f64,
        velocity: f64,
        at: u64,
    ) -> Result<u32, String> {
        let start = (at as f64 / f64::from(self.rate)).max(self.now() + 0.002);
        self.start_note(track, key, velocity, start, false)
    }
    /// A key pressed now (a live key, a MIDI note) on `track` (the armed
    /// track): it sounds the live lead from now ([`Self::set_live_lead`]),
    /// through the note
    /// bus as the desktop host plays a player's note (`player_on`): a key
    /// still sounding from an earlier press (under the pedal) is released
    /// first (retriggered), and past [`LIVE_KEYS`] voices (the song's
    /// included) a backing voice gives way if available, otherwise the
    /// oldest eligible pitch is let go. The logical voice's id, as
    /// [`Self::note_on`]; refused (an error) when the bus would not start
    /// it (no voice free, a key the instrument does not play).
    pub fn play(&mut self, track: usize, key: f64, velocity: f64) -> Result<u32, String> {
        self.instrument_on(track)?;
        self.player = track;
        // The pedal no longer holds a key struck again (the MIDI policy's
        // rule); the bus lets its earlier voice go (its retrigger).
        let t = &mut self.tracks[track];
        if let Some(n) = t.keys.iter().position(|(k, _)| *k == key) {
            t.keys.remove(n);
            t.held.retain(|(_, k)| *k != key);
        }
        self.bus_command(bus::Command::On(bus::Note {
            midi: key,
            velocity,
            owner: bus::Owner::Player,
            x: None,
            y: None,
            voice: None,
        }))?;
        self.follow_keys();
        let id = self
            .bus
            .voice_at(key, bus::Owner::Player)
            .ok_or("the note was refused")?;
        self.tracks[track].keys.push((key, id));
        Ok(id)
    }
    /// The player's keys that the bus let go (past its cap) are no longer
    /// down.
    fn follow_keys(&mut self) {
        let bus = &self.bus;
        let t = &mut self.tracks[self.player];
        t.keys
            .retain(|(k, v)| bus.voice_at(*k, bus::Owner::Player) == Some(*v));
    }
    /// Key `key` on `track` came up now (a live key, a MIDI note-off): its
    /// voice releases at once, through the bus as the desktop host
    /// releases a player's note (`player_off`), or when the track's pedal
    /// lifts; a mono voice plays on while another of its keys is down,
    /// sliding back to it now. A key not down does nothing.
    pub fn release(&mut self, track: usize, key: f64) -> Result<(), String> {
        let t = self
            .tracks
            .get_mut(track)
            .ok_or_else(|| format!("no track {track}"))?;
        let Some(n) = t.keys.iter().position(|(k, _)| *k == key) else {
            return Ok(());
        };
        let voice = t.keys[n].1;
        if t.sustain {
            if !t.held.iter().any(|(_, k)| *k == key) {
                t.held.push((voice, key));
            }
            return Ok(());
        }
        t.keys.remove(n);
        self.player_off(key)
    }
    fn player_off(&mut self, key: f64) -> Result<(), String> {
        self.bus_command(bus::Command::Off {
            midi: key,
            at: None,
            owner: bus::Owner::Player,
        })
    }
    /// Whether a note of `key` on `track` played now would take a held
    /// mono voice over (legato): a takeover is no new voice but a slide the
    /// renderer applies at once, so the scheduler sends it at its frame,
    /// not ahead.
    pub fn takes_over(&mut self, track: usize, key: f64, velocity: f64) -> bool {
        let Ok(index) = self.instrument_on(track) else {
            return false;
        };
        let installed = &self.installed[index];
        let params = note_params(self.sound_of(index), key, velocity, self.now(), 1.0);
        let controls = self.controls(index, track);
        if !installed
            .compiled
            .mono(f64::from(self.rate), &params, &controls)
            .unwrap_or(false)
        {
            return false;
        }
        let voices = &self.voices;
        self.mono
            .held(installed.id, track, |v| {
                voices
                    .get(v)
                    .is_some_and(|v| !v.state().released && !v.state().ended)
            })
            .is_some()
    }
    fn start_note(
        &mut self,
        track: usize,
        key: f64,
        velocity: f64,
        start: f64,
        song: bool,
    ) -> Result<u32, String> {
        let index = self.instrument_on(track)?;
        let installed = &self.installed[index];
        if !matches!(installed.status, Some(PlanStatus::Bound { .. })) {
            return Err(format!("{} is not bound yet", installed.id));
        }
        let params = note_params(self.sound_of(index), key, velocity, start, 1.0);
        let controls = self.controls(index, track);
        let mono = installed
            .compiled
            .mono(f64::from(self.rate), &params, &controls)
            .unwrap_or(false);
        if mono {
            let voices = &self.voices;
            let held = self.mono.held(installed.id, track, |v| {
                voices
                    .get(v)
                    .is_some_and(|v| !v.state().released && !v.state().ended)
            });
            if let Some(held) = held {
                let token = self
                    .voices
                    .get(held)
                    .map(|v| v.token())
                    .ok_or("the held voice has gone")?;
                self.port
                    .commands
                    .legato(token, key, controls)
                    .map_err(|_| FULL)?;
                self.mono.press(held, key);
                return Ok(held);
            }
        }
        let reservation = self
            .voices
            .reserve()
            .map_err(|_| "more notes sound at once than the renderer's voices")?;
        let (id, token) = (reservation.id(), reservation.token());
        let (voice, message) = match Voice::prepare_custom(
            self.rate,
            token,
            &installed.compiled,
            &controls,
            installed.slot,
            installed.generation,
            params,
            track,
        ) {
            Ok(v) => v,
            Err(e) => {
                self.voices.abort_unsubmitted(reservation);
                return Err(e.to_string());
            }
        };
        if self.port.commands.push(message).is_err() {
            self.voices.abort_unsubmitted(reservation);
            return Err(FULL.into());
        }
        self.voices
            .commit(reservation, voice)
            .map_err(|e| e.to_string())?;
        self.sounding.insert(id, track, key, song);
        if mono {
            let instrument = self.installed[index].id;
            self.mono
                .start(MonoVoice::new(id, instrument, track, track, key));
        }
        self.command(id, Command::Initialize)?;
        Ok(id)
    }
    /// Note `id`'s key came up at host frame `at` (the key it started
    /// with): it releases then, or when its track's pedal lifts.
    pub fn note_off(&mut self, id: u32, at: u64) -> Result<(), String> {
        let Some(key) = self.sounding.get(&id).map(|s| s.key) else {
            return Ok(()); // already ended
        };
        self.key_up(id, key, at)
    }
    /// Key `key` of voice `id` came up at host frame `at`. A mono voice
    /// plays on while another of its keys is down (sliding back to it when
    /// `key` was sounding); any other releases then, or when its track's
    /// pedal lifts.
    pub fn key_up(&mut self, id: u32, key: f64, at: u64) -> Result<(), String> {
        let Some(track) = self.sounding.get(&id).map(|s| s.track) else {
            return Ok(()); // already ended
        };
        if self.tracks[track].sustain {
            self.tracks[track].held.push((id, key));
            return Ok(());
        }
        // A key-up already reached releases now (the renderer's clock), as
        // the desktop host releases a key-up it receives.
        let at = at as f64 / f64::from(self.rate);
        let at = (at > self.now()).then_some(at);
        self.lift(id, Some(key), at)
    }
    /// Every key played live on `track` lets go now, the pedal's too (the
    /// page lost focus, a panic, another instrument chosen): as the desktop
    /// host's player release (the bus's `ReleaseAll`, the song's notes
    /// kept).
    pub fn release_all(&mut self, track: usize) -> Result<(), String> {
        let t = self
            .tracks
            .get_mut(track)
            .ok_or_else(|| format!("no track {track}"))?;
        if t.keys.is_empty() {
            return Ok(());
        }
        // The keys go (their storage kept for the next).
        let keys = &mut self.spare_keys;
        keys.clear();
        std::mem::swap(keys, &mut t.keys);
        t.held.retain(|(v, _)| !keys.iter().any(|(_, k)| k == v));
        self.player = track;
        self.bus_command(bus::Command::ReleaseAll {
            keep_playback: true,
        })
    }
    /// The track a bus owner's voices play on: a song track's own, the
    /// player's the armed track.
    fn owner_track(&self, owner: bus::Owner) -> usize {
        match owner {
            bus::Owner::Loop(Some(track)) => track as usize,
            _ => self.player,
        }
    }
    /// Why a note of `owner` would be refused before a voice is reserved
    /// (the desktop host's bus gate: `voice_capacity_available`, then
    /// `custom_note_refusal`: a note its envelope refuses, a key no sample
    /// zone covers). `true`: it may start.
    fn note_ready(&self, note: &bus::Note) -> bool {
        if self.voices.active_leases() >= VOICES {
            return false;
        }
        let track = self.owner_track(note.owner);
        let Some(index) = self.tracks.get(track).and_then(|t| t.instrument) else {
            return false;
        };
        let installed = &self.installed[index];
        let params = note_params(self.sound_of(index), note.midi, note.velocity, self.now(), 1.0);
        let controls = self.controls(index, track);
        let rate = f64::from(self.rate);
        if installed
            .compiled
            .voice_envelope(rate, &params, &controls, false)
            .is_err()
        {
            return false;
        }
        installed.compiled.family() != note_instrument::Family::Sampled
            || installed
                .compiled
                .sampled_profile(rate, &params, &controls)
                .is_ok()
    }
    /// One note-bus operation run to its end, its actions done as the
    /// desktop host's `bus_command` does them (the bus's own steps decide
    /// the retrigger, the cap and which voices a key-up releases).
    fn bus_command(&mut self, command: bus::Command) -> Result<(), String> {
        let unprepared = match &command {
            bus::Command::On(note) if note.voice.is_none() => Some(*note),
            _ => None,
        };
        // The key a key-up lifts (a mono voice needs to know which).
        let lifted = match &command {
            bus::Command::Off { midi, .. } => Some(*midi),
            _ => None,
        };
        // The kept operation's storage (a nested command, which the hosts
        // never make, would start in fresh storage).
        let mut operation = std::mem::take(&mut self.bus_op);
        self.bus.begin_in(&mut operation, command);
        let result = self.run_bus(&mut operation, unprepared, lifted);
        self.bus_op = operation;
        result
    }
    fn run_bus(
        &mut self,
        operation: &mut bus::Operation,
        unprepared: Option<bus::Note>,
        lifted: Option<f64>,
    ) -> Result<(), String> {
        let mut reply = bus::Reply::None;
        while let Some(action) = self.bus.advance(operation, reply) {
            reply = bus::Reply::None;
            match action {
                bus::Action::Ready => {
                    let ready = unprepared.is_none_or(|note| self.note_ready(&note));
                    if !ready {
                        self.refused += 1;
                    }
                    reply = bus::Reply::Ready(ready);
                }
                bus::Action::BuildVoice(note) => {
                    let track = self.owner_track(note.owner);
                    let start = self.now() + self.live_lead;
                    reply = bus::Reply::Voice(self.start_note(
                        track,
                        note.midi,
                        note.velocity,
                        start,
                        note.owner != bus::Owner::Player,
                    )?);
                }
                bus::Action::ReleaseVoice(id) => self.lift(id, lifted, None)?,
                bus::Action::Position(midi) => {
                    reply = bus::Reply::Position {
                        x: 0.5,
                        y: note_core::pitch::note_position_y(midi),
                    }
                }
                bus::Action::BendVoice(id, semitones) => {
                    self.command(id, Command::PitchBend(semitones))?
                }
                // The player's presses and releases, for recording (the
                // desktop host captures them into the looper here).
                bus::Action::Call(_, _, bus::Event::Press(note))
                    if note.owner == bus::Owner::Player =>
                {
                    self.capture(true, note.midi, note.velocity)
                }
                bus::Action::Call(
                    _,
                    _,
                    bus::Event::Release {
                        midi,
                        owner: bus::Owner::Player,
                    },
                ) => self.capture(false, midi, 0.0),
                bus::Action::LightAdded { .. }
                | bus::Action::LightRemoved(_)
                | bus::Action::PositionChanged { .. }
                | bus::Action::VoiceAdded { .. }
                | bus::Action::VoiceRemoved { .. }
                | bus::Action::Call(..) => {}
                _ => return Err("an unexpected note-bus action".into()),
            }
        }
        Ok(())
    }

    /// The player's inputs handled from now were made while hearing
    /// renderer time `heard` (`None`: no stamp; the host clears it after
    /// each input): what the captures carry.
    pub fn set_strike(&mut self, heard: Option<f64>) {
        self.strike = heard.filter(|h| h.is_finite());
    }
    fn capture(&mut self, on: bool, midi: f64, velocity: f64) {
        if self.captured == CAPTURES {
            self.captures.copy_within(1.., 0);
            self.captured -= 1;
            self.captures_lost += 1;
        }
        self.captures[self.captured] = [
            f64::from(u8::from(on)),
            midi,
            velocity,
            self.strike.unwrap_or(f64::NAN),
        ];
        self.captured += 1;
    }
    /// The player's presses and releases not yet taken, oldest first:
    /// `[on (1 or 0), midi, velocity, heard (NaN: none)]`.
    pub fn captures(&self) -> &[[f64; 4]] {
        &self.captures[..self.captured]
    }
    /// The captures were taken.
    pub fn clear_captures(&mut self) {
        self.captured = 0;
    }
    /// Captures lost because more than [`CAPTURES`] waited.
    pub fn captures_lost(&self) -> u32 {
        self.captures_lost
    }
    /// The renderer's monitor latency (frames: from the music's frame to
    /// the output's), for the page's moment of a key.
    pub fn monitor_latency(&self) -> u64 {
        self.port.shared.monitor_latency.load(Ordering::Acquire)
    }

    // ===== A song's notes (the looper's, from the page's song control):
    // the desktop host's `loop_effect` `NoteOn` / `NoteOff` / `Cancel`, its
    // `schedule`, `due` and `cancel_source`.

    /// A song's note on `track` at renderer time `when` (`None`: now), at
    /// the song's `velocity`: a voice built now when the moment is ahead
    /// (it starts at [`transport::prebuilt_start`]) and a voice free, then
    /// queued; at its moment it joins the bus (a note of the same pitch on
    /// the track lets go of its earlier voice), else the bus builds it then.
    /// It plays the track's instrument at the track's controls, through the
    /// track's strip.
    pub fn song_on(
        &mut self,
        track: usize,
        midi: f64,
        velocity: f64,
        when: Option<f64>,
    ) -> Result<(), String> {
        if track >= TRACKS as usize || !midi.is_finite() || !velocity.is_finite() {
            return Err("invalid song note".into());
        }
        // As on desktop, reserve the last quarter of voices for audible
        // parts and live keys when playing muted backing tracks.
        if self.mute_mask & (1 << track) != 0 && self.voices.active_leases() >= VOICES * 3 / 4 {
            return Ok(());
        }
        let owner = bus::Owner::Loop(Some(track as u32));
        let velocity = note_core::pitch::note_velocity(7, velocity);
        let now = self.now();
        let voice = match when {
            Some(at)
                if transport::should_prebuild(now, when)
                    && self.voices.active_leases() < VOICES =>
            {
                let start = transport::prebuilt_start(at, now);
                Some(self.start_note(track, midi, velocity, start, true)?)
            }
            _ => None,
        };
        self.schedule(
            when,
            Pending::On {
                midi,
                velocity,
                voice,
                owner,
            },
        )
    }
    /// A song's key-up on `track` at `when` (`None`: now): queued; at its
    /// moment the track's voice of that pitch releases (then, the
    /// renderer's clock).
    pub fn song_off(&mut self, track: usize, midi: f64, when: Option<f64>) -> Result<(), String> {
        if track >= TRACKS as usize || !midi.is_finite() {
            return Err("invalid song note".into());
        }
        let owner = bus::Owner::Loop(Some(track as u32));
        self.schedule(
            when,
            Pending::Off {
                midi,
                at: when,
                owner,
            },
        )
    }
    /// Song tracks moved while notes sound (the looper's `MoveTracks`):
    /// each `(from, to)` track's held notes answer to `to` from now on, at
    /// once, sounding on where they started (the desktop host's
    /// `NoteBus::move_tracks`): the moved track's key-up finds them, and
    /// nothing is struck again.
    pub fn song_move(&mut self, moves: &[(usize, usize)]) -> Result<(), String> {
        if moves.iter().any(|&(from, to)| from >= TRACKS as usize || to >= TRACKS as usize) {
            return Err("invalid track move".into());
        }
        let mut owners = [(0u32, 0u32); TRACKS as usize];
        for (slot, &(from, to)) in owners.iter_mut().zip(moves) {
            *slot = (from as u32, to as u32);
        }
        self.bus.move_tracks(&owners[..moves.len().min(TRACKS as usize)]);
        Ok(())
    }
    /// The song's notes and drum hits not yet started are withdrawn (a voice
    /// built for one stops with the shared short fade); what is due by
    /// `now` happens first. Sounding notes ring on (their key-ups are the
    /// looper's), and so do sounding hits.
    pub fn song_cancel(&mut self, now: f64) -> Result<(), String> {
        self.due(now)?;
        let token = self
            .queue
            .begin_cancel(transport::note_owner(bus::Owner::Loop(None)));
        while let Some(id) = self.queue.next_cancelled(token) {
            if let Some(Pending::On { voice: Some(id), .. }) = self.take_pending(id) {
                self.command(id, Command::Stop)?;
            }
        }
        // Drum hits not yet started are withdrawn; sounding ones ring (the
        // desktop host's `Cancel`: the notes, then the pattern's hits).
        self.due(now)?;
        let token = self.queue.begin_cancel(transport::Owner::from(DRUM_PATTERN));
        while let Some(id) = self.queue.next_cancelled(token) {
            if let Some(Pending::Hit { built: Some(id), .. }) = self.take_pending(id) {
                self.drums.held.withdrawn(id);
                self.command(id, Command::Stop)?;
            }
        }
        Ok(())
    }
    /// A preview uses the armed instrument, with independent note ownership.
    /// It never produces Player events, so re-listening cannot enter Recall.
    pub fn recall_note(&mut self, on: bool, midi: u32, velocity: f64) -> Result<(), String> {
        if midi > 127 || !(0.0..=1.0).contains(&velocity) {
            return Err("invalid Recall note".into());
        }
        let owner = bus::Owner::Loop(None);
        let midi = f64::from(midi);
        self.bus_command(if on {
            bus::Command::On(bus::Note {
                midi, velocity, owner, x: None, y: None, voice: None,
            })
        } else {
            bus::Command::Off { midi, at: None, owner }
        })
    }
    /// The timeline editor's audition: `midi` at `velocity` (already the
    /// looper's velocity) sounds on `track`'s instrument through the bus,
    /// owned as the track's playback, as the desktop host's `audition_on`
    /// (the song control decides when: never in a pass, one at a time).
    pub fn audition_on(&mut self, track: usize, midi: f64, velocity: f64) -> Result<(), String> {
        if track >= TRACKS as usize || !midi.is_finite() || !velocity.is_finite() {
            return Err("invalid audition".into());
        }
        self.bus_command(bus::Command::On(bus::Note {
            midi,
            velocity,
            owner: bus::Owner::Loop(Some(track as u32)),
            x: None,
            y: None,
            voice: None,
        }))
    }
    /// The auditioned note on `track` ends (`audition_off`).
    pub fn audition_off(&mut self, track: usize, midi: f64) -> Result<(), String> {
        if track >= TRACKS as usize || !midi.is_finite() {
            return Err("invalid audition".into());
        }
        self.bus_command(bus::Command::Off {
            midi,
            at: None,
            owner: bus::Owner::Loop(Some(track as u32)),
        })
    }
    /// Song notes and key-ups queued, not yet due.
    pub fn song_pending(&self) -> usize {
        self.pending.len()
    }
    fn schedule(&mut self, when: Option<f64>, note: Pending) -> Result<(), String> {
        let owner = match &note {
            Pending::On { owner, .. } | Pending::Off { owner, .. } => transport::note_owner(*owner),
            Pending::Hit { owner, .. } => transport::Owner::from(*owner),
        };
        self.next_event = self
            .next_event
            .checked_add(1)
            .ok_or("transport ids exhausted")?;
        match self.pending.binary_search_by_key(&self.next_event, |(i, _)| *i) {
            Ok(n) => self.pending[n].1 = note,
            Err(n) => self.pending.insert(n, (self.next_event, note)),
        }
        self.queue.add(self.next_event, when.unwrap_or(0.0), owner);
        self.due(self.now())
    }
    /// Every queued note whose moment is by `now`, in order, into the bus.
    fn due(&mut self, now: f64) -> Result<(), String> {
        while let Some(id) = self.queue.pop_due(now) {
            match self
                .take_pending(id)
                .ok_or("a queued song note went missing")?
            {
                Pending::On {
                    midi,
                    velocity,
                    voice,
                    owner,
                } => self.bus_command(bus::Command::On(bus::Note {
                    midi,
                    velocity,
                    voice,
                    owner,
                    x: None,
                    y: None,
                }))?,
                Pending::Off { midi, at, owner } => {
                    self.bus_command(bus::Command::Off { midi, at, owner })?
                }
                Pending::Hit {
                    pad,
                    voice,
                    velocity,
                    step,
                    ..
                } => self.hit_seen(pad, voice, velocity, step),
            }
        }
        Ok(())
    }
    /// The queued note `id`, taken out.
    fn take_pending(&mut self, id: u32) -> Option<Pending> {
        let n = self.pending.binary_search_by_key(&id, |(i, _)| *i).ok()?;
        Some(self.pending.remove(n).1)
    }
    /// `at`: when it releases (`None`: now, the renderer's clock).
    fn lift(&mut self, id: u32, key: Option<f64>, at: Option<f64>) -> Result<(), String> {
        match self.mono.key_up(id, key) {
            KeyUp::Release => self.command(id, Command::Release { at }),
            KeyUp::PlayOn => Ok(()),
            KeyUp::Slide {
                midi,
                instrument,
                owner: track,
            } => {
                let index = self.installed.iter().position(|i| i.id == instrument);
                let token = self.voices.get(id).map(|v| v.token());
                if let (Some(index), Some(token)) = (index, token) {
                    let controls = self.controls(index, track);
                    self.port
                        .commands
                        .legato(token, midi, controls)
                        .map_err(|_| FULL)?;
                }
                Ok(())
            }
        }
    }
    /// The sustain pedal on `track`: to the renderer (the resonator pianos'
    /// open strings, sent on a change, as the desktop does) and, lifted,
    /// releasing the notes it held.
    pub fn pedal(&mut self, track: usize, down: bool) -> Result<(), String> {
        let t = self
            .tracks
            .get_mut(track)
            .ok_or_else(|| format!("no track {track}"))?;
        if t.sustain == down {
            return Ok(());
        }
        t.sustain = down;
        // The notes the pedal held (their storage kept for the next).
        let mut held = std::mem::take(&mut self.spare_held);
        held.clear();
        if !down {
            std::mem::swap(&mut held, &mut t.held);
        }
        let sent = self.port.commands.sustain(down).map_err(|_| FULL);
        let result = sent.map_err(String::from).and_then(|_| self.lift_held(track, &held));
        held.clear();
        self.spare_held = held;
        result
    }
    fn lift_held(&mut self, track: usize, held: &[(u32, f64)]) -> Result<(), String> {
        for &(id, key) in held {
            let t = &mut self.tracks[track];
            let down = t.keys.len();
            t.keys.retain(|(k, v)| !(*k == key && *v == id));
            if t.keys.len() < down {
                self.player = track;
                self.player_off(key)?;
            }
        }
        Ok(())
    }
    /// Move `track`'s player controls (`CONTROLS` names, each 0..1) for the
    /// instrument it plays: the next notes play there, held notes follow
    /// the fields their definition marks live, and the instrument's own
    /// chain (and the body leading the track's Sound square chain) glides
    /// there now.
    pub fn set_controls(&mut self, track: usize, values: &[(String, f64)]) -> Result<(), String> {
        let index = self.instrument_on(track)?;
        let i = &self.installed[index];
        let own = moved_controls(
            i.id,
            &i.compiled,
            self.tracks[track].controls.as_ref(),
            values,
        )?;
        self.tracks[track].controls = Some(own);
        // The body's macros moved: the first move is prepared again.
        self.square_due = true;
        self.sync_plan_chains()?;
        self.sync_field_macros(track)?;
        let (slot, controls) = (self.installed[index].slot, self.controls(index, track));
        self.port
            .commands
            .live(slot, track, controls)
            .map_err(|_| FULL.to_owned())
    }
    /// One player control by number ([`CONTROLS`]).
    pub fn set_control(&mut self, track: usize, control: usize, value: f64) -> Result<(), String> {
        let name = CONTROLS
            .get(control)
            .ok_or_else(|| format!("no control {control}"))?;
        self.set_controls(track, &[((*name).to_owned(), value)])
    }
    /// The instrument's declared player controls (names), in `CONTROLS`
    /// order.
    pub fn declared_controls(&self, index: usize) -> Vec<String> {
        self.installed
            .get(index)
            .map(|i| {
                player_controls(&i.compiled)
                    .into_iter()
                    .map(|c| c.name)
                    .collect()
            })
            .unwrap_or_default()
    }
    /// Which of [`CONTROLS`] instrument `index` declares, as bits (bit n:
    /// control n). The Phase 77 declares none: it has no pad or knobs.
    pub fn declared_mask(&self, index: usize) -> u32 {
        let declared = self.declared_controls(index);
        CONTROLS
            .iter()
            .enumerate()
            .filter(|(_, name)| declared.iter().any(|d| d == *name))
            .fold(0, |mask, (n, _)| mask | 1 << n)
    }
    /// Keep every bound plan's own chain at the player controls of the
    /// lowest track that plays it through its bus (a track with Sound
    /// square fields plays through its own slot); no track: the resting
    /// position. The changes go as batches the chain glides by.
    fn sync_plan_chains(&mut self) -> Result<(), String> {
        let rate = f64::from(self.rate);
        for index in 0..self.installed.len() {
            let i = &self.installed[index];
            if i.compiled.chain().is_none()
                || player_controls(&i.compiled).is_empty()
                || !matches!(i.status, Some(PlanStatus::Bound { .. }))
            {
                continue;
            }
            let track = (0..TRACKS as usize).find(|&t| {
                self.tracks[t].instrument == Some(index) && self.tracks[t].fields.is_none()
            });
            let controls = match track {
                Some(t) => self.controls(index, t),
                None => i.compiled.default_controls(),
            };
            let (slot, generation) = (i.slot, i.generation);
            let i = &mut self.installed[index];
            let mut sets = Vec::new();
            PlanChain::sync(
                &mut i.chain,
                &i.compiled,
                generation,
                rate,
                &controls,
                |set| sets.push(set),
            );
            for set in sets {
                self.port
                    .commands
                    .mixer(MixerControl::Chain {
                        slot,
                        generation,
                        set,
                    })
                    .map_err(|_| FULL)?;
            }
        }
        Ok(())
    }
    /// The track's Sound square chain follows its body's macros.
    fn sync_field_macros(&mut self, track: usize) -> Result<(), String> {
        let Some(index) = self.tracks[track].instrument else {
            return Ok(());
        };
        let macros = self.controls(index, track).macros();
        let Some(fields) = self.tracks[track].fields.as_mut() else {
            return Ok(());
        };
        if fields.set_body_macros(macros) {
            self.send_field_updates(track)?;
        }
        Ok(())
    }
    fn send_field_updates(&mut self, track: usize) -> Result<(), String> {
        let Some(fields) = self.tracks[track].fields.as_mut() else {
            return Ok(());
        };
        let layout = fields.layout;
        let mut sets = Vec::new();
        fields.take_updates(|set| sets.push(set));
        for set in sets {
            self.port
                .commands
                .mixer(MixerControl::TrackParams { track, layout, set })
                .map_err(|_| FULL)?;
        }
        Ok(())
    }
    /// The Sound square on `track`: across is its attitude's x (clean to
    /// worn), up its environment's x (close to far); each field's y stays
    /// where it is. The first move gives the track its fields, as the
    /// desktop's square does (`src/desktop/square.ts`): the instrument's own
    /// attitude and environment when it has them (its definition's sections
    /// at its axes), else the shipped Worn cassette and Small wood room;
    /// each field is chosen and published in turn, then each field's axes
    /// move, as the desktop host receives them (`SoundAction::Own` /
    /// `Choose`, then `Axes`). The instrument's own chain follows on the
    /// next [`Self::service`], as the desktop host's pump does.
    pub fn square(&mut self, track: usize, x: f64, y: f64) -> Result<(), String> {
        if !(x.is_finite() && y.is_finite()) {
            return Err("the square's position is not a number".into());
        }
        let index = self.instrument_on(track)?;
        for field in [Field::Attitude, Field::Environment] {
            if self.tracks[track].choice(field).is_some() {
                continue;
            }
            let choice = self.default_choice(index, field)?;
            let mut choices = self.tracks[track].choices.clone();
            *choices.choice_mut(field) = Some(choice);
            self.publish_choices(track, index, choices)?;
        }
        for (field, value) in [(Field::Attitude, x), (Field::Environment, y)] {
            // The choice keeps where the square is even when its chain has
            // no such field (another instrument's own section, left out):
            // as the desktop host keeps it, so the field starts there when
            // its instrument plays again.
            let t = &mut self.tracks[track];
            if let Some(choice) = t.choices.choice_mut(field).as_mut() {
                choice.axes[0] = value.clamp(0.0, 1.0);
                if let Some(fields) = t.fields.as_mut() {
                    fields.set_axes(field, choice.axes[0], choice.axes[1]);
                }
            }
            self.send_field_updates(track)?;
        }
        Ok(())
    }
    /// The track's Sound square goes: the instrument plays as it was made.
    /// As the desktop's square sends it: each field given back in turn
    /// (`SoundAction::Choose` with no character), each a publication.
    pub fn square_reset(&mut self, track: usize) -> Result<(), String> {
        let index = self.instrument_on(track)?;
        for field in [Field::Attitude, Field::Environment] {
            if self.tracks[track].choice(field).is_none() {
                continue;
            }
            let mut choices = self.tracks[track].choices.clone();
            *choices.choice_mut(field) = None;
            self.publish_choices(track, index, choices)?;
        }
        self.square_due = true;
        Ok(())
    }
    /// The track's fields become `choices`: built into one chain and
    /// published on its sound slot (none: back to its instrument's bus).
    fn publish_choices(
        &mut self,
        track: usize,
        index: usize,
        choices: FieldChoices,
    ) -> Result<(), String> {
        // Prepared ahead (the square's first move) when its inputs are
        // these; else built now.
        let fields = match self.take_prepared(track, index, &choices) {
            Some((mut fields, chain)) => {
                self.layouts += 1;
                fields.layout = self.layouts;
                Some((fields, Some(chain)))
            }
            None => {
                let fields = self.build_fields(track, index, &choices, true, self.layouts + 1)?;
                if fields.is_some() {
                    self.layouts += 1;
                }
                fields.map(|f| (f, None))
            }
        };
        self.tracks[track].choices = choices;
        self.install_fields(track, fields)
    }
    /// The track's chosen fields as one chain, led by its instrument's body
    /// (`with_body`) at the track's player controls, named `layout`.
    fn build_fields(
        &mut self,
        track: usize,
        index: usize,
        choices: &FieldChoices,
        with_body: bool,
        layout: u64,
    ) -> Result<Option<FieldChain>, String> {
        let Some(parts) = self.chain_parts(index, choices, with_body)? else {
            return Ok(None);
        };
        let macros = parts
            .body
            .as_ref()
            .map(|_| self.controls(index, track).macros());
        Ok(Some(FieldChain::for_track(
            parts,
            choices,
            macros,
            f64::from(self.rate),
            layout,
        )))
    }
    /// Track `track`'s fields built again for the instrument it plays now
    /// and published (none: back to its instrument's bus).
    fn rebuild_fields(&mut self, track: usize) -> Result<(), String> {
        let Some(index) = self.tracks[track].instrument else {
            return Ok(());
        };
        let choices = self.tracks[track].choices.clone();
        let layout = self.layouts + 1;
        let fields = match self.build_fields(track, index, &choices, true, layout) {
            Ok(fields) => fields,
            Err(_) => self.build_fields(track, index, &choices, false, layout)?,
        };
        if fields.is_some() {
            self.layouts = layout;
        }
        self.install_fields(track, fields.map(|f| (f, None)))
    }
    /// Publish track `track`'s sound slot: its fields' chain at their
    /// values (prepared now, unless it comes prepared) with its
    /// instrument's bus head ahead of it, its voices playing through it;
    /// `None` gives the track back to its instrument's bus.
    fn install_fields(
        &mut self,
        track: usize,
        fields: Option<(FieldChain, Option<Box<note_dsp::chain::Chain>>)>,
    ) -> Result<(), String> {
        let rate = f64::from(self.rate);
        let (mut fields, ready) = match fields {
            Some((f, ready)) => (Some(f), ready),
            None => (None, None),
        };
        let chain = match (fields.as_mut(), ready) {
            (Some(_), Some(chain)) => Some(chain),
            (Some(f), None) => {
                let chain = f
                    .chain
                    .prepare_values(rate, f.controls.values(), &NoFiles)
                    .map_err(|e| format!("Prepare the track's sound: {e:?}"))?;
                // The running chain starts at these values.
                f.controls.take_updates(|_| {});
                Some(chain)
            }
            (None, _) => None,
        };
        let profile = match (&chain, self.tracks[track].instrument) {
            (Some(_), Some(index)) => self.installed[index].compiled.bus_profile(),
            _ => note_audio_render::input_profile(),
        };
        self.port.collect_retired_plans();
        self.port
            .commands
            .set_track_sound(
                track,
                TrackSound {
                    profile,
                    voices: chain.is_some(),
                    wake_on_voice: false,
                    layout: fields.as_ref().map_or(0, |f| f.layout),
                    chain,
                },
            )
            .map_err(|_| FULL)?;
        self.tracks[track].fields = fields;
        self.chains_due = true;
        Ok(())
    }
    /// Run a voice operation. A voice's first release joins the release
    /// tails; past [`MAX_RELEASING`] the oldest tail stops, as the desktop
    /// host keeps long releases from piling up.
    fn command(&mut self, id: u32, command: Command) -> Result<(), String> {
        let first_release = matches!(command, Command::Release { .. })
            && self.voices.get(id).is_some_and(|v| !v.state().released);
        let mut host = Host {
            port: &mut self.port,
            rate: self.rate,
            sounding: &mut self.sounding,
            organ_keys: &mut self.organ_keys,
            next_timer: &mut self.next_timer,
            releasing: &mut self.releasing,
        };
        let ran = self
            .voices
            .run(id, command, &mut host)
            .map_err(|e| format!("voice controller: {e}"))?;
        if !ran {
            return Ok(());
        }
        if first_release && self.voices.get(id).is_some_and(|v| !v.state().ended) {
            self.releasing.push_back(id);
            while self.releasing.len() > MAX_RELEASING {
                if let Some(tail) = self.releasing.pop_front() {
                    self.command(tail, Command::Stop)?;
                }
            }
        }
        Ok(())
    }
    // ===== The drum machine (the desktop host's `drum_host.rs`, through the
    // shared rules: `note_sound_core::drums`).

    /// This session plays live pads (the page's, as the desktop app's
    /// device session): the default kit is installed now, before the song
    /// has drums, so the first pad sounds. Ordinary work: it compiles the
    /// kit.
    pub fn ready_drum_pads(&mut self) -> Result<(), String> {
        self.drums.pads = true;
        self.sync_drum_kit()
    }
    /// The song's drums (the page's song control, after a loop command):
    /// its kit's id (none: the song has no drums; an id this engine has
    /// not got plays the default kit) and the drums' strip (level dB,
    /// pan). The kit it wants installs now, replacing the old (the old
    /// kit's sounding hits finish on its plan): ordinary work, it compiles
    /// the kit (as an instrument change does).
    pub fn set_drums(&mut self, kit: Option<&str>, level: f64, pan: f64, reverb: f64, cut: f64) -> Result<(), String> {
        if !(level.is_finite() && pan.is_finite() && cut.is_finite() && (0.0..=1.0).contains(&reverb)) {
            return Err("invalid drum strip".into());
        }
        // What the drums send into the song's room (sent only when it
        // moves: at 0 the renderer is never told).
        if reverb != self.drums.room {
            self.port
                .commands
                .mixer(MixerControl::Room { slot: note_dsp::mixer::DRUM_SEND, plain: reverb, own: reverb })
                .map_err(|_| FULL.to_owned())?;
            self.drums.room = reverb;
        }
        // The same kit (the drums' strip moved: the Mixer's Drums fader)
        // keeps its id: nothing allocated.
        if self.drums.song.as_deref() != kit {
            self.drums.song = kit.map(str::to_owned);
        }
        self.drums.strip = kit.map(|_| DrumStrip {
            level,
            pan,
            low_cut: cut,
            ..DrumStrip::default()
        });
        self.sync_drum_kit()
    }
    /// The stock kit installed for the song now (its id).
    pub fn drum_kit(&self) -> Option<&str> {
        self.drums.kit.as_deref()
    }
    /// The kit this session should have installed (the shared rule).
    fn wanted_kit(&self) -> Option<&'static str> {
        drum_rules::wanted_kit(Some(self.drums.song.as_deref()), self.drums.pads)
    }
    fn sync_drum_kit(&mut self) -> Result<(), String> {
        let wanted = self.wanted_kit();
        let mut port = KitPort {
            set: &mut self.set,
            port: &mut self.port,
            entropy: &mut self.entropy,
            rate: self.rate,
            kits: &mut self.drums.kits,
            notice: &mut self.drums.notice,
            #[cfg(test)]
            refuse: self.drums.refuse,
        };
        let synced = drum_rules::sync_kit(&mut port, &mut self.drums.kit, &mut self.drums.failed, wanted);
        if self.drums.failed.is_some() {
            // Not again every quantum: in a while (service).
            self.drums.retry_at = self.frame() + KIT_RETRY_SECONDS * u64::from(self.rate);
        } else {
            self.drums.notice = None;
        }
        synced
    }
    /// Why the kit the song's drums want could not install, while it cannot
    /// (the state poll's [`STATE_DRUM_KIT_FAILED`]).
    pub fn drum_kit_failure(&self) -> Option<&str> {
        self.drums.notice.as_deref()
    }
    /// The installed kit's plan (slot, generation) once bound.
    fn drum_plan(&self) -> Option<(usize, u64)> {
        let kit = self.drums.kit.as_deref()?;
        self.drums
            .kits
            .iter()
            .find(|k| k.id == kit && matches!(k.status, Some(PlanStatus::Bound { .. })))
            .map(|k| (k.slot, k.generation))
    }
    fn sync_drum_fader(&mut self) -> Result<(), String> {
        let Some(wanted) =
            drum_rules::fader_to_send(self.drums.strip, self.drum_plan(), self.drums.fader)
        else {
            return Ok(());
        };
        self.port
            .commands
            .mixer(MixerControl::BusFader {
                plan: wanted.plan,
                gain: wanted.gain,
                pan: wanted.pan,
                cut: wanted.cut,
            })
            .map_err(|_| FULL)?;
        self.drums.fader = Some(wanted);
        Ok(())
    }
    /// A drum pattern's hit (the looper's `Hit`, from the page's song
    /// control), due at renderer time `when`: built ahead, it starts at its
    /// own sample; queued to be seen then (the desktop host's `loop_hit`).
    #[allow(clippy::too_many_arguments)]
    pub fn hit(
        &mut self,
        voice: usize,
        pad: u8,
        velocity: f64,
        when: f64,
        step: u8,
        sound: &HitSound,
    ) -> Result<(), String> {
        if !(when.is_finite() && velocity.is_finite()) || voice >= note_core::drum_machine::VOICES {
            return Err("invalid drum hit".into());
        }
        let at = transport::prebuilt_start(when, self.now());
        let built = self.start_drum_voice(pad, velocity, sound, at)?;
        self.schedule(
            Some(when),
            Pending::Hit {
                built,
                pad,
                voice: voice as u8,
                velocity,
                step: Some(step),
                owner: DRUM_PATTERN,
            },
        )
    }
    /// A pad played live (after the page's song control recorded it, if a
    /// pass records: `step`): it sounds at the live lead and is seen now
    /// (the desktop host's `drum_hit`).
    pub fn pad_hit(
        &mut self,
        voice: usize,
        pad: u8,
        velocity: f64,
        step: Option<u8>,
        sound: &HitSound,
    ) -> Result<(), String> {
        if !velocity.is_finite()
            || !(0.0..=1.0).contains(&velocity)
            || voice >= note_core::drum_machine::VOICES
        {
            return Err("invalid drum pad".into());
        }
        if !self.drums.pads {
            self.drums.pads = true;
            self.sync_drum_kit()?;
        }
        let now = self.now();
        let built = self.start_drum_voice(pad, velocity, sound, now + transport::TIMING[2])?;
        self.schedule(
            Some(now),
            Pending::Hit {
                built,
                pad,
                voice: voice as u8,
                velocity,
                step,
                owner: DRUM_PADS,
            },
        )
    }
    /// The one place a hit becomes a renderer voice (the desktop host's
    /// `start_drum_voice`): `pad` at `velocity` with `sound`, starting at
    /// `at`, on the song's kit, past the track strips. `None` when it is
    /// silent, the kit is not bound yet (seen, not heard) or no voice is
    /// free under the cap (counted). The web has no samples of the
    /// person's own: every pad plays the kit's sound.
    fn start_drum_voice(
        &mut self,
        pad: u8,
        velocity: f64,
        sound: &HitSound,
        at: f64,
    ) -> Result<Option<u32>, String> {
        if sound.level <= 0.0 {
            return Ok(None);
        }
        let Some((slot, generation)) = self.drum_plan() else {
            return Ok(None);
        };
        self.clean_choked_drums()?;
        if self.voices.active_leases() >= VOICES || !self.drums.held.admit(at) {
            self.drums.refused = self.drums.refused.saturating_add(1);
            return Ok(None);
        }
        let params = drum_rules::hit_params(pad, velocity, at);
        let pad_adjust = note_instrument::PadAdjust {
            sample: None,
            ..drum_rules::adjust(sound)
        };
        let reservation = self.voices.reserve().map_err(|e| e.to_string())?;
        let (id, token) = (reservation.id(), reservation.token());
        let prepared = {
            let kit = self
                .drums
                .kits
                .iter()
                .find(|k| k.slot == slot && k.generation == generation)
                .ok_or("the kit has gone")?;
            let controls = kit.compiled.default_controls();
            Voice::prepare_pad(
                self.rate,
                token,
                &kit.compiled,
                &controls,
                &pad_adjust,
                slot,
                generation,
                params,
                TRACKS as usize,
            )
        };
        let (voice, message) = match prepared {
            Ok(v) => v,
            Err(e) => {
                self.voices.abort_unsubmitted(reservation);
                return Err(e.to_string());
            }
        };
        if self.port.commands.push(message).is_err() {
            self.voices.abort_unsubmitted(reservation);
            return Err(FULL.into());
        }
        self.voices
            .commit(reservation, voice)
            .map_err(|e| e.to_string())?;
        self.drums.held.hold(Held {
            voice: Some((id, token)),
            plan: slot,
            pad,
            choke: sound.choke,
            onset: at,
        });
        // Not a song note and not the player's: overload relief never
        // stops it (docs/web/WEB-DRUMS.md).
        self.sounding.insert(id, TRACKS as usize, f64::from(pad), false);
        self.command(id, Command::Initialize)?;
        // One-shot: the key is up at once; the voice ends when its layers
        // have died or a later hit chokes it.
        self.command(id, Command::Release { at: Some(at) })?;
        // Not a release tail: the 32-tail cap is for held notes' releases.
        self.releasing.retain(|v| *v != id);
        Ok(Some(id))
    }
    /// The shared cap's choked hits: their voices cleaned once silent,
    /// ended ones forgotten (the desktop host's `clean_choked_drums`).
    fn clean_choked_drums(&mut self) -> Result<(), String> {
        let now = self.now();
        let voices = &self.voices;
        self.drums
            .held
            .mark_choked(now, |id, token| voices.get(id).is_some_and(|v| v.token() == token));
        while let Some(choked) = self.drums.held.next_choked() {
            if let Some(id) = choked {
                self.command(id, Command::Clean)?;
            }
        }
        Ok(())
    }
    fn hit_seen(&mut self, pad: u8, voice: u8, velocity: f64, step: Option<u8>) {
        let d = &mut self.drums;
        if d.seen == HITS {
            d.hits.copy_within(1.., 0);
            d.seen -= 1;
            d.hits_lost += 1;
        }
        d.hits[d.seen] = [
            f64::from(pad),
            f64::from(voice),
            velocity,
            step.map_or(f64::NAN, f64::from),
        ];
        d.seen += 1;
        d.hits_total += 1;
    }
    /// The drum hits seen (their moment came) and not yet taken, oldest
    /// first: `[pad, voice, velocity, step (NaN: none)]`.
    pub fn hits(&self) -> &[[f64; 4]] {
        &self.drums.hits[..self.drums.seen]
    }
    /// The hits were taken.
    pub fn clear_hits(&mut self) {
        self.drums.seen = 0;
    }
    /// Hits refused for want of a free voice under the cap, and the voices
    /// drum hits hold now.
    pub fn drum_voices(&self) -> (u64, usize) {
        (self.drums.refused, self.drums.held.voices())
    }
    /// Drum hits seen since the session began.
    pub fn hits_seen(&self) -> u64 {
        self.drums.hits_total
    }
    /// Set the monitor level for all clicks, including those already queued.
    pub fn set_click_volume(&self, percent: u8) -> Result<(), &'static str> {
        if percent > 100 {
            return Err("invalid click volume");
        }
        self.port.click.set_volume(percent);
        Ok(())
    }
    /// A click at renderer time `at` (seconds), `accent` the bar's first,
    /// `scope` [`CLICK_LOOP`] or [`CLICK_METRONOME`], asked for at renderer
    /// frame `call` (the control side's clock when it decided: the desktop
    /// host's `call_frame`; a later one is taken as now): into the
    /// renderer's click lane, as the desktop host's `click_at` sends it. A
    /// click whose moment has already passed when it arrives (the page's
    /// thread was late) is skipped (counted in [`Self::late_clicks`]), never
    /// sent: the renderer faults on a missed click deadline. Allocates
    /// nothing.
    pub fn click(
        &mut self,
        at: f64,
        accent: bool,
        scope: u8,
        call: u64,
    ) -> Result<(), &'static str> {
        if !at.is_finite() || at < 0.0 || scope > CLICK_METRONOME {
            return Err("invalid click");
        }
        let frame = self.frame();
        let call = call.min(frame);
        let rate = f64::from(self.rate);
        // The click DSP's own deadline (`note_dsp::click`: its start is the
        // later of `at` and the call, on the next whole frame).
        let start = at.max(call as f64 / rate);
        if frame > (start * rate).ceil() as u64 {
            self.clicks.late += 1;
            return Ok(());
        }
        let token = self
            .clicks
            .leases
            .reserve()
            .ok_or("click capacity exceeded")?;
        if let Err(error) = self.click_send(
            token,
            route::Operation::Start(ClickParams { at, accent }),
            call,
        ) {
            self.clicks.leases.retire(token);
            return Err(error);
        }
        self.clicks.pending[(token.slot - 1) as usize] = Some(PendingClick {
            token,
            at,
            scope,
            cancelled: false,
        });
        Ok(())
    }
    /// The clicks not yet cancelled, of `scope` (`None`: every scope) and
    /// at or after `from` (`None`: all), stop: the desktop host's
    /// `cancel_clicks`, in the same order. Allocates nothing.
    pub fn cancel_clicks(
        &mut self,
        scope: Option<u8>,
        from: Option<f64>,
    ) -> Result<(), &'static str> {
        let call = self.frame();
        for n in 0..CLICK_VOICES {
            let Some(p) = self.clicks.pending[n] else {
                continue;
            };
            if p.cancelled || scope.is_some_and(|s| s != p.scope) || from.is_some_and(|t| p.at < t)
            {
                continue;
            }
            self.click_send(p.token, route::Operation::Cancel, call)?;
            if let Some(p) = self.clicks.pending[n].as_mut() {
                p.cancelled = true;
            }
        }
        Ok(())
    }
    fn click_send(
        &mut self,
        token: note_dsp::live_timing::VoiceToken,
        operation: route::Operation,
        call: u64,
    ) -> Result<(), &'static str> {
        let sequence = self
            .clicks
            .sent
            .checked_add(1)
            .ok_or("click sequence exhausted")?;
        self.port
            .click
            .commands
            .push(route::Command {
                sequence,
                token,
                call_frame: call,
                operation,
            })
            .map_err(|_| "click queue full")?;
        self.clicks.sent = sequence;
        Ok(())
    }
    /// The click lane's reports: a retired click frees its lease (the
    /// desktop host's `collect_clicks`). Allocates nothing.
    fn collect_clicks(&mut self) {
        while let Ok(ack) = self.port.click.reports.pop() {
            match ack {
                ClickAck::Report(route::Report::Retired { token, .. }) => {
                    if self.clicks.leases.retire(token) {
                        self.clicks.pending[(token.slot - 1) as usize] = None;
                    }
                }
                ClickAck::Report(route::Report::Rejected { .. }) => self.clicks.failed += 1,
                ClickAck::Refused { command, error }
                    if !(command.operation == route::Operation::Cancel
                        && error == route::IngressError::StaleToken) =>
                {
                    self.clicks.failed += 1;
                }
                _ => {}
            }
        }
    }
    /// Clicks sounding or waiting in the renderer's click lane.
    pub fn clicks_pending(&self) -> usize {
        self.clicks.leases.active()
    }
    /// Clicks skipped because they arrived after their moment.
    pub fn late_clicks(&self) -> u32 {
        self.clicks.late
    }
    /// Release tails sounding now (keys let go and past the pedal, not yet
    /// ended).
    pub fn tails(&self) -> usize {
        self.releasing.len()
    }
    /// Overload relief, the browser's only (docs/web/WEB-SPEED.md, "Overload
    /// relief"): up to `count` voices stop now with the shared short fade,
    /// as past [`MAX_RELEASING`], taken in this order, oldest first
    /// within each (a tail decays as it ages: the oldest is the quietest):
    /// 1. the release tails of song notes on tracks the player is not
    ///    playing ([`RELIEF_SONG_TAILS`]);
    /// 2. the release tails of song notes on the armed track;
    /// 3. song notes still sounding (not yet let go) on tracks the player is
    ///    not playing (a voice built ahead for a note not yet due is not
    ///    sounding: never);
    /// 4. the player's own release tails.
    ///
    /// Never: a key the player holds (or the pedal holds), a song note held
    /// on the armed track. The desktop never calls it; nothing a parity test
    /// plays calls it ([`Self::relief_shed`] stays 0). How many stopped.
    pub fn shed_tails(&mut self, count: usize) -> Result<usize, String> {
        let mut shed = 0;
        while shed < count {
            let Some((id, level)) = self.relief_next() else {
                break;
            };
            if let Some(n) = self.releasing.iter().position(|v| *v == id) {
                self.releasing.remove(n);
            }
            self.command(id, Command::Stop)?;
            self.relief = (self.relief.0 + 1, level);
            shed += 1;
        }
        Ok(shed)
    }
    /// The next voice overload relief stops, and its place in the order
    /// ([`RELIEF_SONG_TAILS`] ..= [`RELIEF_PLAYER_TAILS`]); none when only
    /// what relief never touches sounds.
    fn relief_next(&self) -> Option<(u32, u8)> {
        let armed = self.player;
        let song = |id: u32| self.sounding.get(&id).filter(|v| v.song);
        let tail = |other: bool| {
            self.releasing
                .iter()
                .copied()
                .find(|id| song(*id).is_some_and(|v| (v.track != armed) == other))
        };
        if let Some(id) = tail(true) {
            return Some((id, RELIEF_SONG_TAILS));
        }
        if let Some(id) = tail(false) {
            return Some((id, RELIEF_SONG_TAILS + 1));
        }
        let waiting = |id: u32| {
            self.pending
                .iter()
                .any(|(_, p)| matches!(p, Pending::On { voice: Some(v), .. } if *v == id))
        };
        let held = self.sounding.voices.iter().find(|(id, v)| {
            v.song
                && v.track != armed
                && !self.releasing.contains(id)
                && self.voices.get(*id).is_some_and(|s| !s.state().released && !s.state().ended)
                && !waiting(*id)
        });
        if let Some((id, _)) = held {
            return Some((*id, RELIEF_SONG_TAILS + 2));
        }
        self.releasing
            .iter()
            .copied()
            .find(|id| song(*id).is_none())
            .map(|id| (id, RELIEF_PLAYER_TAILS))
    }
    /// Voices overload relief has stopped, and the place in its order of
    /// the last (0: none yet): what the page shows or logs.
    pub fn relief_shed(&self) -> (u64, u8) {
        self.relief
    }
    /// Render `frames` (1..=BLOCK) frames of the desktop's device output
    /// into [`Self::output`] and the recording tap into
    /// [`Self::capture`]. 0 on success, else a code: 1 bad frame count,
    /// 2 the renderer faulted (16 + its fault code), 3 no capture.
    pub fn pull(&mut self, frames: usize) -> u32 {
        if frames == 0 || frames > BLOCK {
            return 1;
        }
        self.renderer
            .output(&mut self.output[..frames * 2], 2, true);
        let fault = self.port.shared.fault.load(Ordering::Acquire);
        if fault != 0 {
            return 16 + fault;
        }
        let Ok(pcm) = self.port.capture.pop() else {
            return 3;
        };
        for i in 0..pcm.len.min(frames) {
            self.capture[2 * i] = pcm.left[i];
            self.capture[2 * i + 1] = pcm.right[i];
        }
        if let Some(m) = pcm.meters {
            self.meters = m.strips;
            self.meter_frame = Some(m);
        }
        0
    }
    // ===== The Mixer (the page's song control decides; docs/web/WEB-MIXER.md).

    /// Effective mute/solo gates, one bit per track then drums. The
    /// master's gain and the user's faders are independent of these gates.
    pub fn set_mute_gates(&mut self, mask: u32, deferred: bool) -> Result<(), &'static str> {
        if mask >> (TRACKS + 1) != 0 {
            return Err("invalid mute gates");
        }
        self.mute_mask = mask;
        if !deferred {
            self.sync_mute_gates();
        }
        Ok(())
    }
    fn sync_mute_gates(&mut self) {
        if self.mute_mask == self.sent_mute_mask {
            return;
        }
        let gains = std::array::from_fn(|i| if self.mute_mask & (1 << i) == 0 { 1.0 } else { 0.0 });
        // On a full command queue, service retries only the latest mix.
        if self.port.commands.mixer(MixerControl::VolumeLanes(gains)).is_ok() {
            self.sent_mute_mask = self.mute_mask;
        }
    }
    /// One strip control, as the desktop host's `set_mixer` sends it: strip
    /// `strip`'s `key` (its place in `note_core::mixer::KEYS`: level, pan,
    /// low, mid, high) at `value` (dB, pan −1…1), a change the song
    /// control's mixer kept (`note_core::mixer::strip_change`). The
    /// renderer glides there (it refuses a strip it has not got). Allocates
    /// nothing.
    pub fn set_strip(&mut self, strip: usize, key: usize, value: f64) -> Result<(), String> {
        // The room amount and the low cut follow the strip's own keys.
        let key = match key {
            k if k == note_core::mixer::KEYS.len() => note_core::mixer::Key::Reverb,
            k if k == note_core::mixer::KEYS.len() + 1 => note_core::mixer::Key::LowCut,
            k => *note_core::mixer::KEYS.get(k).ok_or("no such mixer key")?,
        };
        self.port
            .commands
            .mixer(note_audio_render::strip_control(strip, key, value))
            .map_err(|_| FULL.to_owned())
    }
    /// Stage strip `strip`'s values (level dB, pan (none: the master's),
    /// low, mid, high dB) for [`Self::send_strips`].
    /// `room` is the track's amount of the song's room and whether it was
    /// set by hand (none: it sends nothing of its own).
    pub fn stage_strip(&mut self, strip: usize, level: f64, pan: Option<f64>, eq: [f64; 3], room: (Option<f64>, bool), cut: f64) -> Result<(), String> {
        let slot = self.staged.get_mut(strip).ok_or("no such strip")?;
        *slot = note_core::mixer::Strip {
            level,
            pan,
            low: eq[0],
            mid: eq[1],
            high: eq[2],
            reverb: room.0,
            reverb_added: room.1,
            low_cut: cut,
        };
        Ok(())
    }
    /// Every strip at once, as staged (the desktop host sends them so when
    /// tracks moved): the renderer glides there. Allocates nothing.
    pub fn send_strips(&mut self) -> Result<(), String> {
        let staged = &self.staged;
        let values = std::array::from_fn(|i| note_audio_render::strip_values(&staged[i]));
        self.port
            .commands
            .mixer(MixerControl::Strips { values, initial: false })
            .map_err(|_| FULL.to_owned())?;
        for slot in 0..TRACKS as usize {
            let (plain, own) = self.staged[slot]
                .room_send()
                .unwrap_or((self.sound.reverb, 0.0));
            self.port
                .commands
                .mixer(MixerControl::Room { slot, plain, own })
                .map_err(|_| FULL.to_owned())?;
        }
        Ok(())
    }
    /// The strip the Mixer's display analyses (a track, the master at
    /// `TRACKS`; none: none), as the desktop host's `set_spectrum`.
    pub fn set_spectrum(&mut self, strip: Option<usize>) {
        self.port.shared.spectrum_strip.store(
            note_audio_render::spectrum_request(strip),
            Ordering::Release,
        );
    }
    /// The renderer's last meter publication.
    pub fn meter_frame(&self) -> Option<note_audio_render::MeterFrame> {
        self.meter_frame
    }
    /// Ordinary work after a pull: plan answers, ended and retired voices,
    /// refused notes and cleanup timers (the lab's per-block work).
    pub fn service(&mut self) -> Result<(), String> {
        self.port.collect_retired_plans();
        self.collect_clicks();
        while let Ok(ack) = self.port.acknowledgments.pop() {
            match ack {
                Ack::Plan {
                    slot,
                    generation,
                    status,
                    ..
                } => {
                    if let Some(i) = self
                        .installed
                        .iter_mut()
                        .find(|i| i.slot == slot && i.generation == generation)
                    {
                        i.status = Some(status);
                        self.chains_due = true;
                    } else if let Some(k) = self
                        .drums
                        .kits
                        .iter_mut()
                        .find(|k| k.slot == slot && k.generation == generation)
                    {
                        k.status = Some(status);
                    }
                }
                // The renderer did not have the plan the drums' strip named
                // (it was being replaced): sent again.
                Ack::Mixer {
                    control: MixerControl::BusFader { .. },
                    status: Applied::Stale,
                    ..
                } => self.drums.fader = None,
                Ack::SourceEnded { token, .. } => {
                    if let Some(id) = self.voices.id_for(token) {
                        self.command(id, Command::Clean)?;
                    }
                }
                Ack::Retired(token) => {
                    if self.voices.retire(token) {
                        self.organ_keys.remove(token);
                    }
                }
                Ack::Command {
                    status: Applied::Rejected | Applied::Stale,
                    message,
                    ..
                } if matches!(message.control, Control::StartCustom { .. }) => self.refused += 1,
                _ => {}
            }
        }
        // The wanted drum kit, until it installs (a failed install
        // retries), and the drums' strip on its bus once it is bound (the
        // desktop host's pump).
        let wanted = self.wanted_kit();
        let waiting = matches!(&self.drums.failed, Some((id, _)) if Some(*id) == wanted)
            && self.frame() < self.drums.retry_at;
        if self.drums.kit.as_deref() != wanted && !waiting {
            self.sync_drum_kit()?;
        }
        self.sync_mute_gates();
        self.sync_drum_fader()?;
        // The song's notes due by now join the bus (the desktop host's
        // pump runs its `due` after collecting the renderer's answers).
        self.due(self.now())?;
        // A track whose instrument changed keeps its fields, rebuilt for
        // it (its body leads the chain; another instrument's own section
        // is left out); a body that does not fit with them: they play on
        // without it. As the desktop host's pump does.
        let due = std::mem::take(&mut self.fields_due);
        for track in 0..TRACKS as usize {
            if due & (1 << track) == 0 {
                continue;
            }
            self.rebuild_fields(track)?;
        }
        // Every bound plan's chain follows the player controls of the track
        // playing it (a plan that just bound, a track that took or gave
        // back its Sound square) here, after the block, as the desktop
        // host's pump does; the pump runs it every block, where it changes
        // nothing unless one of those happened, so it runs here only then
        // (it allocates).
        if std::mem::take(&mut self.chains_due) {
            self.sync_plan_chains()?;
        }
        let now = self.now();
        let mut due = std::mem::take(&mut self.due_voices);
        due.clear();
        due.extend(
            self.sounding
                .voices
                .iter()
                .filter(|(_, v)| v.timers.iter().any(|(at, _)| *at <= now))
                .map(|(id, _)| *id),
        );
        let mut cleaned = Ok(());
        for &id in &due {
            if let Some(v) = self.sounding.get_mut(&id) {
                v.timers.retain(|(at, _)| *at > now);
            }
            cleaned = self.command(id, Command::Clean);
            if cleaned.is_err() {
                break;
            }
        }
        self.due_voices = due;
        cleaned?;
        // Once nothing sounds, the Sound square's first move is made ready
        // again for what the tracks play now. One publication per service, and only while it is quiet (no
        // voice sounding and the output under -60 dBFS), so the work (about
        // a millisecond in a browser) never lands on audible music.
        if self.sounding.is_empty()
            // (a peak that is not a number, -inf at rest, counts as quiet)
            && self.meters[TRACKS as usize].peak.partial_cmp(&QUIET_DBFS)
                != Some(std::cmp::Ordering::Greater)
        {
            self.prepare_step()?;
        }
        Ok(())
    }
    /// One step of making the Sound square's first move ready (one
    /// publication built and prepared), when one is due: whether it did
    /// any work. [`Self::service`] takes a step when it is quiet; a host
    /// that knows its block has room to spare (the browser's processor,
    /// timing itself) may take one sooner. Changes nothing heard.
    pub fn prepare_step(&mut self) -> Result<bool, String> {
        if !self.square_due {
            return Ok(false);
        }
        let mut done = true;
        for track in 0..TRACKS as usize {
            if !self.prepare_square(track, 1)? {
                done = false;
                break;
            }
        }
        self.square_due = !done;
        Ok(true)
    }
    /// Play `events` (host frames) on `track` from the next [`Self::step`].
    pub fn set_script(&mut self, track: usize, events: Vec<Event>) {
        self.script = Some(Scheduler::new(self.rate, track, events));
    }
    /// One block of a scripted render: apply the script's due events, pull
    /// `frames` frames, service. 0 on success, else [`Self::pull`]'s code
    /// or 4 when an event or the service failed.
    pub fn step(&mut self, frames: usize) -> u32 {
        if let Some(mut script) = self.script.take() {
            let applied = script.apply(self, self.frame());
            self.script = Some(script);
            if applied.is_err() {
                return 4;
            }
        }
        let code = self.pull(frames);
        if code != 0 {
            return code;
        }
        if self.service().is_err() {
            return 4;
        }
        0
    }
    pub fn refresh_state(&mut self) {
        let s = &self.port.shared;
        self.state[..STATE_METERS].copy_from_slice(&[
            s.frame.load(Ordering::Acquire) as f64,
            s.active.load(Ordering::Acquire) as f64,
            s.fault.load(Ordering::Acquire) as f64,
            f64::from(self.refused),
            self.sounding.len() as f64,
            self.installed
                .iter()
                .filter(|i| matches!(i.status, Some(PlanStatus::Bound { .. })))
                .count() as f64,
        ]);
        for (strip, meter) in self.meters.iter().enumerate() {
            self.state[STATE_METERS + 2 * strip] = meter.peak;
            self.state[STATE_METERS + 2 * strip + 1] = meter.rms;
        }
        let drums = self.meter_frame.map(|m| m.drums);
        self.state[STATE_DRUMS] = drums.map_or(f64::NEG_INFINITY, |d| d.peak);
        self.state[STATE_DRUMS + 1] = drums.map_or(f64::NEG_INFINITY, |d| d.rms);
        let spectrum = self.meter_frame.and_then(|m| m.spectrum);
        self.state[STATE_SPECTRUM] = spectrum.map_or(-1.0, |sp| f64::from(sp.strip));
        for band in 0..SPECTRUM_BANDS {
            self.state[STATE_SPECTRUM + 1 + band] = spectrum
                .and_then(|sp| note_audio_render::spectrum_band(sp.bands[band]))
                .unwrap_or(f64::NEG_INFINITY);
        }
        self.state[STATE_DRUM_KIT_FAILED] = if self.drums.notice.is_some() { 1.0 } else { 0.0 };
    }
}

/// A script event ([`run_script`]): at host frames, applied a block at a
/// time as the processor applies them.
#[derive(Clone, Debug)]
pub enum Event {
    On {
        at: u64,
        note: usize,
        key: f64,
        velocity: f64,
    },
    Off {
        at: u64,
        note: usize,
    },
    Pedal {
        at: u64,
        down: bool,
    },
    /// A player control ([`CONTROLS`] index) moves.
    Control {
        at: u64,
        control: usize,
        value: f64,
    },
    /// The Sound square moves.
    Square {
        at: u64,
        x: f64,
        y: f64,
    },
    Volume {
        at: u64,
        value: f64,
    },
}
impl Event {
    /// The event `origin` frames later.
    pub fn shifted(&self, origin: u64) -> Self {
        let mut e = self.clone();
        match &mut e {
            Self::On { at, .. }
            | Self::Off { at, .. }
            | Self::Pedal { at, .. }
            | Self::Control { at, .. }
            | Self::Square { at, .. }
            | Self::Volume { at, .. } => *at += origin,
        }
        e
    }
    pub fn at(&self) -> u64 {
        match self {
            Self::On { at, .. }
            | Self::Off { at, .. }
            | Self::Pedal { at, .. }
            | Self::Control { at, .. }
            | Self::Square { at, .. }
            | Self::Volume { at, .. } => *at,
        }
    }
}
/// The tests' scheduler ([`WebSession::step`], natively and in the
/// processor alike): before each block starting at frame `f`, apply every
/// event not yet applied (in order) that is due: a note-on whose frame is
/// before `f + BLOCK + lookahead` (sent ahead, sounding at its frame); a
/// note that takes a held mono voice over (a legato slide, applied at
/// once) only once its frame is reached; a
/// key-up whose frame is at or before `f` (it reaches the session as a
/// live key-up reaches the desktop host, at the first block at or after
/// it, and releases then), and the pedal likewise; the controls, square
/// and volume within the block. Then pull a block and service. Events are sorted by frame.
pub struct Scheduler {
    events: Vec<Event>,
    next: usize,
    ids: BTreeMap<usize, (u32, f64)>,
    lookahead: u64,
    track: usize,
}
impl Scheduler {
    pub fn new(rate: u32, track: usize, mut events: Vec<Event>) -> Self {
        events.sort_by_key(Event::at);
        Self {
            events,
            next: 0,
            ids: BTreeMap::new(),
            lookahead: (LOOKAHEAD_SECONDS * f64::from(rate)).round() as u64,
            track,
        }
    }
    /// Apply what is due before the block at `frame`.
    pub fn apply(&mut self, engine: &mut WebSession, frame: u64) -> Result<(), String> {
        while let Some(event) = self.events.get(self.next) {
            let horizon = match event {
                Event::On { .. } => frame + BLOCK as u64 + self.lookahead,
                // A key comes up at the first block at or after its frame,
                // as a live key-up reaches the desktop host: a mono voice
                // slides back then, never ahead of the key.
                Event::Off { .. } | Event::Pedal { .. } => frame + 1,
                _ => frame + BLOCK as u64,
            };
            if event.at() >= horizon {
                break;
            }
            // A note that takes a held mono voice over slides at once: it
            // waits for its frame, as a live key reaches the desktop host
            // (later events wait behind it, so the order holds).
            if let Event::On {
                at, key, velocity, ..
            } = *event
            {
                if at > frame && engine.takes_over(self.track, key, velocity) {
                    break;
                }
            }
            match *event {
                Event::On {
                    at,
                    note,
                    key,
                    velocity,
                } => {
                    let id = engine.note_on(self.track, key, velocity, at)?;
                    self.ids.insert(note, (id, key));
                }
                Event::Off { at, note } => {
                    if let Some((id, key)) = self.ids.get(&note) {
                        engine.key_up(*id, *key, at)?;
                    }
                }
                Event::Pedal { down, .. } => engine.pedal(self.track, down)?,
                Event::Control { control, value, .. } => {
                    engine.set_control(self.track, control, value)?
                }
                Event::Square { x, y, .. } => engine.square(self.track, x, y)?,
                Event::Volume { value, .. } => engine.set_volume(value)?,
            }
            self.next += 1;
        }
        Ok(())
    }
}
/// Bind the suite and select `instrument` on track 0, as the tests and the
/// processor do: install, then pull blocks until the plan answers. The
/// frame the music may start at.
pub fn prepare(engine: &mut WebSession, instrument: usize) -> Result<u64, String> {
    engine.install_suite()?;
    engine.select(0, instrument)?;
    wait_bound(engine, instrument)?;
    Ok(engine.frame())
}
/// How long [`wait_bound`] pulls blocks for a plan still waiting (for its
/// answer, or for a bus to free), in seconds of audio.
pub const BIND_WAIT_SECONDS: f64 = 10.0;
/// Pull blocks until instrument `instrument`'s plan is bound: an error when
/// it is refused, or still waiting after [`BIND_WAIT_SECONDS`] (a plan
/// pending for a bus that never frees).
pub fn wait_bound(engine: &mut WebSession, instrument: usize) -> Result<usize, String> {
    let limit = engine.frame() + (f64::from(engine.rate) * BIND_WAIT_SECONDS) as u64;
    loop {
        match engine.bound(instrument) {
            Ok(bus) => return Ok(bus),
            Err(false) => return Err("the instrument was refused".into()),
            Err(true) if engine.frame() >= limit => {
                return Err("the instrument is still waiting for a free bus".into())
            }
            Err(true) => {
                if engine.step(BLOCK) != 0 {
                    return Err("the renderer faulted while binding".into());
                }
            }
        }
    }
}
/// [`prepare`], then play `events` (frames from the start) for `frames`
/// frames on track 0 in `block`-frame steps: the device output,
/// interleaved stereo.
pub fn run_script(
    rate: u32,
    seed: u64,
    instrument: usize,
    events: &[Event],
    frames: u64,
    block: usize,
) -> Result<Vec<f32>, String> {
    let mut engine = WebSession::new(rate, 0, seed)?;
    let origin = prepare(&mut engine, instrument)?;
    engine.set_script(0, events.iter().map(|e| e.shifted(origin)).collect());
    let mut out = Vec::with_capacity(frames as usize * 2);
    while (out.len() as u64) < frames * 2 {
        let code = engine.step(block);
        if code != 0 {
            return Err(format!("step failed ({code})"));
        }
        out.extend_from_slice(&engine.output[..block * 2]);
    }
    out.truncate(frames as usize * 2);
    Ok(out)
}

#[cfg(test)]
mod bound_tests {
    use super::*;

    /// web-scenes.md B4: a plan waiting for a free bus is "still waiting"
    /// (-1 to the page's processor), not "refused" (-2), so the processor
    /// holds a key for it instead of refusing it.
    #[test]
    fn a_plan_waiting_for_a_bus_is_still_waiting_not_refused() {
        let mut engine = WebSession::new(48_000, 0, 7).unwrap();
        prepare(&mut engine, 0).unwrap();
        assert!(engine.bound(0).is_ok());
        engine.installed[0].status = Some(PlanStatus::Pending);
        assert_eq!(engine.bound(0), Err(true), "pending reads as waiting");
        engine.installed[0].status = Some(PlanStatus::Removed);
        assert_eq!(engine.bound(0), Err(false), "removed reads as refused");
        assert_eq!(engine.bound(999), Err(false), "unknown reads as refused");
    }

    /// A plan that stays pending (no bus ever frees) ends the wait with an
    /// error instead of pulling blocks for ever.
    #[test]
    fn waiting_for_a_bound_plan_ends() {
        let mut engine = WebSession::new(48_000, 0, 7).unwrap();
        prepare(&mut engine, 0).unwrap();
        engine.installed[0].status = Some(PlanStatus::Pending);
        let from = engine.frame();
        let waited = wait_bound(&mut engine, 0);
        assert!(waited.is_err(), "{waited:?}");
        let seconds = (engine.frame() - from) as f64 / 48_000.0;
        assert!((seconds - BIND_WAIT_SECONDS).abs() < 0.1, "{seconds} s");
    }
}

#[cfg(test)]
mod kit_tests {
    use super::*;

    /// web-scenes.md B8: a kit that cannot install is told to the page
    /// (once, in the state poll), tried again every two seconds rather than
    /// every quantum, and an install that works later clears it.
    #[test]
    fn a_kit_that_cannot_install_is_told_and_retried_in_a_while() {
        let mut engine = WebSession::new(48_000, 0, 7).unwrap();
        prepare(&mut engine, 0).unwrap();
        engine.drums.refuse = true;
        engine.set_drums(Some("note-kit-dust"), 0.0, 0.0, 0.0, 0.0).unwrap();
        assert!(engine.drum_kit_failure().unwrap().contains("note-kit-dust"));
        engine.refresh_state();
        assert_eq!(engine.state[STATE_DRUM_KIT_FAILED], 1.0);
        // Within the two seconds nothing is tried again; after them it is.
        let first = engine.drums.retry_at;
        for _ in 0..(48_000 / BLOCK) {
            assert_eq!(engine.step(BLOCK), 0);
        }
        assert_eq!(engine.drums.retry_at, first, "no install tried within the wait");
        for _ in 0..(48_000 * 11 / 10 / BLOCK) {
            assert_eq!(engine.step(BLOCK), 0);
        }
        assert!(engine.drums.retry_at > first, "tried again after it");
        // It works now: at the next try the kit installs and the notice goes.
        engine.drums.refuse = false;
        for _ in 0..(2 * 48_000 * 11 / 10 / BLOCK) {
            assert_eq!(engine.step(BLOCK), 0);
        }
        assert_eq!(engine.drum_kit(), Some("note-kit-dust"));
        assert_eq!(engine.drum_kit_failure(), None);
        engine.refresh_state();
        assert_eq!(engine.state[STATE_DRUM_KIT_FAILED], 0.0);
    }
}
