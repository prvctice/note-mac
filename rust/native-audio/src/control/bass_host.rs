//! The bass that follows the chords, on the desktop engine
//! (`note_core::chords::bass` decides every note).
//!
//! It is heard, seen and recorded apart from the player's hands. Its voices
//! never enter the note bus, so the bus's limits, its stealing and the
//! player's release tails are exactly what they are without it, and it plays
//! through its own mixer channel and its own copy of its instrument, so no
//! chain is shared with a track the player plays. Once the song has a track
//! set to its instrument (the one a recording makes), it plays there: what
//! is heard live is what the take plays back.
//!
//! Notes planned ahead are built ahead to start exactly when they are due, as
//! a song's are. One note sounds at a time: a new one ends the one before at
//! its own start.
use super::instrument_host::Choice;
use super::*;
use note_core::chords::{
    bass::{Meter, Mode, Out, Sound, NEAR},
    Clock,
};

const TRACKS: usize = crate::render::TRACKS as usize;
/// Its transport owner: withdrawing it withdraws the bass alone.
const OWNER: bus::Owner = bus::Owner::Bass;
/// Its lights' ids, apart from the bus's and the drums'.
const LIGHT_BASE: u32 = 0x4000_0000;
/// Its notes letting go at once; past them the oldest stops with the shared
/// short fade.
const TAILS: usize = 4;
/// Voices left free for the player's hands: with fewer it waits its turn.
const ROOM: usize = 16;
/// How long a refused install waits before it is tried again.
const RETRY_SECONDS: f64 = 1.0;

/// A note of the bass, from its start (on the audio clock) to its end.
struct Sounding {
    voice: Option<u32>,
    midi: u8,
    light: u32,
}
/// The recorded bass's notes, and what they were read from.
#[derive(Default)]
struct Recorded {
    from: Option<(u64, Sound, [bool; TRACKS])>,
    notes: Vec<(f64, f64)>,
}
#[derive(Default)]
pub(super) struct BassHost {
    sounding: Option<Sounding>,
    /// The voice its last note struck, and when.
    struck: Option<(u32, f64)>,
    /// Voices let go and still fading, oldest first: its own, never counted
    /// among the player's tails.
    tails: VecDeque<u32>,
    lights: u32,
    recorded: Recorded,
    /// When a failed install is tried again, and why it failed.
    retry: Option<(f64, String)>,
    /// Notes with no voice free (diagnostics).
    refused: u64,
}
impl BassHost {
    /// Whether `voice` is one of its notes letting go.
    pub fn lets_go(&self, voice: u32) -> bool {
        self.tails.contains(&voice)
    }
}

/// The id of the bass's own copy of `sound`'s definition.
fn copy_id(sound: Sound) -> &'static str {
    match sound {
        Sound::Bass => "note-chord-bass",
        Sound::PocketBass => "note-chord-pocket-bass",
    }
}
/// That copy: the stock definition under its own id.
fn copy_json(sound: Sound) -> std::result::Result<String, String> {
    let source = note_instrument::suite(sound.instrument()).ok_or("No such bass.")?;
    let mut json: Value = serde_json::from_str(source).map_err(|e| e.to_string())?;
    json["id"] = copy_id(sound).into();
    Ok(json.to_string())
}

impl Host {
    /// The bass's sound, while it is on.
    fn bass_sound(&self) -> Option<Sound> {
        let settings = self.chords.performer.settings();
        (settings.bass != Mode::Off).then_some(settings.bass_sound)
    }
    /// The instruments the bass keeps loaded while it is on: its own copy,
    /// and the stock one while the song has room for its track, so a take
    /// that ends in playback has its first note.
    pub(super) fn bass_instruments(&self) -> impl Iterator<Item = &'static str> {
        let sound = self.bass_sound();
        let room = self
            .looping
            .as_ref()
            .and_then(|l| l.publication.as_ref())
            .and_then(|p| p.tracks_in_use)
            .is_some_and(|n| n < TRACKS);
        let stock = sound
            .filter(|_| room)
            .map(Sound::instrument)
            .filter(|id| self.custom.set.has(id));
        sound.map(copy_id).into_iter().chain(stock)
    }
    /// The stock instrument the bass's own copy is of.
    pub(super) fn bass_copies(&self) -> Option<&'static str> {
        self.bass_sound().map(Sound::instrument)
    }
    /// The bass's own copy of its instrument is in the set (residency loads
    /// and parks it from there, as any other).
    fn sync_bass_instrument(&mut self) {
        let Some(sound) = self.bass_sound() else { return };
        if self.custom.set.has(copy_id(sound))
            || self.bass.retry.as_ref().is_some_and(|(at, _)| self.wall < *at)
        {
            return;
        }
        let put = copy_json(sound).and_then(|json| self.put_instrument(copy_id(sound), &json));
        let before = self.bass.retry.take();
        if let Err(error) = put {
            if before.is_none_or(|(_, last)| last != error) {
                self.event(json!({"kind":"chord-bass","error":error}));
            }
            self.bass.retry = Some((self.wall + RETRY_SECONDS, error));
        }
    }
    /// The song's tracks set to the bass's instrument that can be heard and
    /// are not the one under the player's hands.
    fn bass_tracks(&self, sound: Sound) -> [bool; TRACKS] {
        let mut out = [false; TRACKS];
        let Some(looping) = self.looping.as_ref() else { return out };
        let Some(view) = looping.snapshot.as_ref() else { return out };
        let used = view.state.tracks_in_use.unwrap_or(TRACKS).min(TRACKS);
        let (mutes, _) = looping.core().mixer_mutes();
        for (track, out) in out.iter_mut().enumerate().take(used) {
            *out = track != view.state.armed
                && !mutes[track]
                && view.instrument_ids.get(track).and_then(Option::as_deref) == Some(sound.instrument())
                && view.state.tracks.get(track).is_none_or(|t| !t.kind.is_audio());
        }
        out
    }
    /// The recorded bass's notes: every track of its instrument that can be
    /// heard, but not one being recorded over.
    fn sync_recorded_bass(&mut self, sound: Sound) {
        let mut tracks = self.bass_tracks(sound);
        let armed = self.loop_armed();
        let over = self.loop_in_pass();
        let Some(looping) = self.looping.as_ref() else { return };
        // The armed track's own notes count too, until it records over them.
        if let Some(view) = looping.snapshot.as_ref().filter(|_| !over && armed < TRACKS) {
            tracks[armed] = !looping.core().mixer_mutes().0[armed]
                && view.instrument_ids.get(armed).and_then(Option::as_deref) == Some(sound.instrument());
        }
        let from = Some((self.loop_revision(), sound, tracks));
        if self.bass.recorded.from == from {
            return;
        }
        let mut notes = std::mem::take(&mut self.bass.recorded.notes);
        notes.clear();
        for track in (0..TRACKS).filter(|t| tracks[*t]) {
            notes.extend(looping.core().played_notes(track));
        }
        self.bass.recorded = Recorded { from, notes };
    }
    /// The bass's notes due next, asked for after everything the performer
    /// does and as the host pumps. A note it cannot play is left out
    /// (`build_bass`), so an error here is a fault.
    pub(super) fn bass_tick(&mut self) -> Result<()> {
        if self.stopped() || !self.chords.performer.bass_follows() {
            return Ok(());
        }
        self.sync_bass_instrument();
        let sound = self.chords.performer.settings().bass_sound;
        self.sync_recorded_bass(sound);
        let (bar, unit) = match self.song_meter() {
            Some(meter) => (meter.bar(), meter.felt()),
            None => match self.click_command(note_core::click_controller::Command::Meter)? {
                note_core::click_controller::Outcome::Number(n) if n >= 1.0 => (n.round().min(16.0), 1.0),
                _ => (4.0, 1.0),
            },
        };
        let (now, bpm) = (self.now(), self.click_tempo());
        let (beat, cycle) = self
            .looping
            .as_ref()
            .filter(|l| !l.disposed)
            .map_or((None, None), |l| l.core().bass_clock(now, bpm));
        let clock = Clock {
            now,
            lead: self.live_lead(),
            bpm,
            beat,
            strike: self.strike_at(),
        };
        let recorded = std::mem::take(&mut self.bass.recorded.notes);
        let out = self.chords.performer.bass(&clock, &Meter { bar, unit, cycle, recorded: &recorded });
        self.bass.recorded.notes = recorded;
        for o in out {
            self.run_bass(o)?;
        }
        Ok(())
    }
    fn run_bass(&mut self, out: Out) -> Result<()> {
        let owner = transport::note_owner(OWNER);
        match out {
            Out::On {
                midi,
                velocity,
                at,
                record,
            } => {
                let now = self.now();
                // A note due with the chord starts as the chord's do.
                if at <= now + self.live_lead() + 1e-6 {
                    return self.bass_on(midi, velocity, None, record);
                }
                let voice = if transport::should_prebuild(now, Some(at)) {
                    let start = self.prebuilt_start(at);
                    self.build_bass(midi, velocity, start)?.map(|voice| (voice, start))
                } else {
                    None
                };
                self.schedule_owned(
                    Some(at),
                    Pending::BassOn {
                        midi,
                        velocity,
                        voice,
                        record,
                    },
                    owner,
                )
            }
            Out::Off { at, record } => {
                self.schedule_owned(Some(at), Pending::BassOff { at, record }, owner)
            }
            // The sounding note goes on; what was to come stops unheard.
            Out::Withdraw => self.cancel_source(self.now(), owner),
        }
    }
    /// The bass's note starts (now, or when its planned moment is due): the
    /// one before it ends where it starts.
    pub(super) fn bass_on(
        &mut self,
        midi: u8,
        velocity: f64,
        voice: Option<(u32, f64)>,
        record: f64,
    ) -> Result<()> {
        let voice = match voice {
            Some(voice) => Some(voice),
            None => {
                let start = self.live_start();
                self.build_bass(midi, velocity, start)?.map(|voice| (voice, start))
            }
        };
        let start = voice.map_or(self.now(), |(_, start)| start);
        self.end_bass_note(Some(start))?;
        // A chord a moment late finds the last one's root just struck: that
        // string is stopped with the short fade, not left to ring under the
        // new root.
        let struck = self.bass.struck.take().filter(|(_, last)| start - last < NEAR);
        if let Some((id, _)) = struck {
            if self.voices.get(id).is_some_and(|v| !v.state().ended) {
                self.voice_command(id, voice::Command::Stop)?;
            }
        }
        self.bass.struck = voice;
        self.bass.lights = self.bass.lights.wrapping_add(1) & (LIGHT_BASE - 1);
        let light = LIGHT_BASE | self.bass.lights;
        self.bass.sounding = Some(Sounding {
            voice: voice.map(|(id, _)| id),
            midi,
            light,
        });
        if let Some((id, _)) = voice {
            self.show_bass(midi, velocity, id, light);
        }
        self.record_bass(Some((midi, velocity)), record);
        Ok(())
    }
    /// The bass lets its note go, on the audio clock at `at`.
    pub(super) fn bass_off(&mut self, at: f64, record: f64) -> Result<()> {
        self.end_bass_note(Some(at))?;
        self.record_bass(None, record);
        Ok(())
    }
    fn record_bass(&self, note: Option<(u8, f64)>, record: f64) {
        let sound = self.chords.performer.settings().bass_sound;
        if let Some(looping) = self.looping.as_ref().filter(|l| !l.disposed) {
            looping.core().capture_bass(note, record, looping.tempo, sound.instrument());
        }
    }
    fn end_bass_note(&mut self, at: Option<f64>) -> Result<()> {
        let Some(note) = self.bass.sounding.take() else {
            return Ok(());
        };
        let Some(id) = note.voice else { return Ok(()) };
        if self.voices.get(id).is_some_and(|v| !v.state().ended) {
            let voices = &self.voices;
            self.bass.tails.retain(|id| voices.get(*id).is_some_and(|v| !v.state().ended));
            self.bass.tails.push_back(id);
            // Never before now: a moment gone by ends it now.
            let at = at.filter(|at| *at > self.now());
            self.voice_command(id, voice::Command::Release { at })?;
            while self.bass.tails.len() > TAILS {
                let tail = self.bass.tails.pop_front().unwrap();
                self.voice_command(tail, voice::Command::Stop)?;
            }
        }
        self.hide_bass(&note, id);
        Ok(())
    }
    /// Everything of the bass ends now (the session closes).
    pub(super) fn silence_bass(&mut self) -> Result<()> {
        self.cancel_source(self.now(), transport::note_owner(OWNER))?;
        self.end_bass_note(None)
    }
    /// A voice of the bass starting at `at`: on the song's track of its
    /// instrument, else on its own copy and channel. None while its
    /// instrument is being installed, with too few voices free, or for a note
    /// neither can play: the bass is silent for it and everything plays on.
    fn build_bass(&mut self, midi: u8, velocity: f64, at: f64) -> Result<Option<u32>> {
        let sound = self.chords.performer.settings().bass_sound;
        let tracks = self.bass_tracks(sound);
        // Where a recording would put it (an empty track), else the lowest.
        let empty = |t: &usize| {
            self.looping
                .as_ref()
                .and_then(|l| l.snapshot.as_ref())
                .and_then(|s| s.state.tracks.get(*t))
                .is_some_and(|t| t.notes == 0)
        };
        let set = || (0..TRACKS).filter(|t| tracks[*t]);
        let track = set().find(empty).or_else(|| set().next());
        let on_track = track.map(|t| (sound.instrument(), bus::Owner::Loop(Some(t as u32))));
        let own = Some((copy_id(sound), bus::Owner::Bass));
        for (id, owner) in on_track.into_iter().chain(own) {
            let choice = Choice::Custom(id.to_owned());
            let (CustomNote::Playable(custom) | CustomNote::Previous(custom)) =
                self.custom_note(&choice)
            else {
                continue;
            };
            let params = self.custom_params(&choice, f64::from(midi), velocity, at, owner);
            if self.custom_refusal(&custom, &params, owner).is_some() {
                continue;
            }
            if self.voices.active_leases() + ROOM > VOICES {
                break;
            }
            return self
                .build_custom_voice(custom, f64::from(midi), velocity, at, owner)
                .map(Some);
        }
        self.bass.refused = self.bass.refused.saturating_add(1);
        self.event(json!({"kind":"chord-bass-refused","midi":midi,"audioTime":self.now(),"refused":self.bass.refused}));
        Ok(None)
    }
    /// The scenes and the keys see the bass as they see a song's notes. A
    /// pitch already lit by another note keeps that note's light.
    fn show_bass(&mut self, midi: u8, velocity: f64, voice: u32, light: u32) {
        let frame = self.port.shared.frame.load(Ordering::Acquire);
        let (wall, pitch) = (self.wall, f64::from(midi));
        let lit = self.lights.contains(&pitch.to_bits());
        let Some(visual) = self.visual.as_mut() else { return };
        let owner = bus::Owner::Bass;
        visual.publish(
            VisualEventKind::VoiceOn {
                midi: pitch,
                owner,
                voice,
                velocity,
            },
            frame,
            wall,
        );
        if lit {
            return;
        }
        let (x, y, positioned) = (0.5, pitch::note_position_y(pitch), false);
        visual.lights.insert(
            light,
            VisualLight {
                owner,
                positioned,
                midi: pitch,
                velocity,
                x,
                y,
            },
        );
        visual.publish(
            VisualEventKind::LightOn {
                light,
                midi: pitch,
                owner,
                velocity,
                x,
                y,
                positioned,
            },
            frame,
            wall,
        );
    }
    fn hide_bass(&mut self, note: &Sounding, voice: u32) {
        let frame = self.port.shared.frame.load(Ordering::Acquire);
        let (wall, midi) = (self.wall, f64::from(note.midi));
        let lit = self.lights.contains(&midi.to_bits());
        let Some(visual) = self.visual.as_mut() else { return };
        let owner = bus::Owner::Bass;
        visual.publish(
            VisualEventKind::VoiceOff {
                midi,
                owner,
                voice,
                end: bus::VoiceEnd::Release { at: None },
            },
            frame,
            wall,
        );
        visual.lights.remove(&note.light);
        // Another note may still hold the pitch: its light goes with it.
        if !lit {
            visual.publish(VisualEventKind::LightOff { light: note.light, midi }, frame, wall);
        }
    }
}

#[cfg(test)]
#[path = "bass_host_tests.rs"]
mod tests;
