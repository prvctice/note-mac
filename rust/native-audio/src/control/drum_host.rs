//! The drum machine's native host. The shared looper owns the drum
//! machine, its clock and its hits (`Effect::Hit`, `drum_machine.rs`); this
//! host makes them sound and seen:
//!
//! - **Hits become voices** with owner [`bus::Owner::Drums`]. A hit due
//!   later is built ahead and starts at its own sample (as a loop note is,
//!   `loop_host`); a `Cancel(now)` withdraws the hits not yet started and
//!   lets sounding ones ring. Drum voices never enter the note bus's pitch
//!   groups: a kick is not a held C2, and a hat must not end a track's F#2.
//! - **Live pads** (`Message::DrumHit`) sound at once and, while the
//!   transport records, record through the looper's `RecordHit` at the
//!   moment they were played (the session stamps it, [`Host::struck`]).
//! - **Seen**: every hit publishes [`VisualEventKind::Hit`] (the pads,
//!   the steps and the scene's hit pulse) and a short light with owner
//!   `drums` (the scenes' `lightOn`/`lightOff`), at the moment it sounds.
//! - **Sound**: [`Host::start_drum_voice`] is the one seam where a hit
//!   becomes a renderer voice: the song's kit (a stock `percussion`
//!   definition, `rust/instrument/kits`), installed as a custom definition
//!   when the song has drums and replaced when the kit changes (the old
//!   one's hits ring out on its plan). The hit's sound (the voice's knobs
//!   and the step's locks) reaches the pad as a [`PadAdjust`]. Monophony
//!   per pad and choke groups are the percussion engine's own: a new hit
//!   fades the earlier one of its pad or group at its own sample (4 ms).
//!   A live session ([`Host::ready_drum_pads`]) installs the default kit
//!   before the song has drums, so the very first pad, and the first one
//!   recorded, sounds; Clear goes back to it. A failed install is retried
//!   on every pump. A hit before the kit is bound is seen but silent.
//! - **Mixing**: drum voices go to the mixer's non-track destination (the
//!   one the backing uses): through the kit's own bus (its drum bus), past
//!   the track strips, then the drums' strip (the song's
//!   `drum_machine::DrumStrip`: a fader and pan on the kit's bus after its
//!   drum bus, with its own meter, `MixerControl::BusFader`), to the room
//!   and master. Mute and solo are the looper's (hits not given). The track
//!   strips, their meters and a song without drums are untouched: at unity
//!   and centre the fader is never sent, and passes samples bit for bit.
use super::*;
use note_core::drum_machine::{self, DrumEdit, HitSound, Quantize};
use note_core::looper::{Command, Response};
use note_core::song_control;
use note_sound_core::drums::{self as shared, DrumVoices, Fader, Held, KitHost};
pub use note_sound_core::drums::{kit_for, kits, LIGHT_SECONDS};

/// The most voices drum hits hold at once (built ahead or sounding): half
/// the pool, so dense ratchets never starve the tracks' notes
/// ([`DrumVoices`], the shared cap, decides by onset).
pub(super) const MAX_DRUM_VOICES: usize = shared::voice_cap(VOICES);
/// Drum lights' ids: their own range, apart from the note bus's lights.
const LIGHT_BASE: u32 = 0x8000_0000;
/// The transport-queue owners: the pattern's hits (withdrawn by the
/// looper's `Cancel`), live pads (due at once) and the lights' ends (never
/// withdrawn, so no light is stranded).
pub(super) const PATTERN: &str = note_core::transport::DRUM_PATTERN;
pub(super) const PADS: &str = "pads";
pub(super) const LIGHTS: &str = "drum-lights";

/// One hit on its way to its moment.
#[derive(Clone, Copy, Debug)]
pub(super) struct Strike {
    /// The General MIDI drum note.
    pub pad: u8,
    /// The drum machine's voice (0–11, pad order).
    pub voice: u8,
    pub velocity: f64,
    /// The lane step it came from (none for a live pad).
    pub step: Option<u8>,
    /// The renderer voice built for it (none when the pool was full or the
    /// hit erased).
    pub built: Option<u32>,
}

/// The drum host's own state (one owner each).
pub(super) struct DrumHost {
    /// Lights handed out (low bits of their ids).
    lights: u32,
    /// The undo gesture live pads record under in this pass.
    gestures: song_control::PadGestures,
    /// Hits refused for want of a free voice (diagnostics).
    pub refused: u64,
    /// The kit installed for the song (its custom definition id).
    pub kit: Option<String>,
    /// Live pads can play (a device session): a kit is installed even
    /// before the song has drums.
    pads: bool,
    /// The last install that failed (its kit and error), retried on every
    /// pump and reported once.
    failed: Option<(&'static str, String)>,
    /// The input quantize the panel's pads last recorded with: MIDI pads
    /// record with it too.
    input: Option<(Quantize, f64)>,
    /// The hits the cap counts ([`MAX_DRUM_VOICES`]), each with the voice
    /// it holds, oldest first.
    held: DrumVoices,
    /// The drums' strip as last sent to the renderer (kit plan, gain, pan).
    fader: Option<Fader>,
    /// User samples and kits (`drum_samples.rs`).
    pub(super) samples: super::drum_samples::DrumSamples,
}
impl Default for DrumHost {
    fn default() -> Self {
        Self {
            lights: 0,
            gestures: Default::default(),
            refused: 0,
            kit: None,
            pads: false,
            failed: None,
            input: None,
            held: DrumVoices::new(MAX_DRUM_VOICES),
            fader: None,
            samples: Default::default(),
        }
    }
}
impl DrumHost {
    /// The voices drum hits hold now.
    #[cfg(test)]
    pub(super) fn voices(&self) -> usize {
        self.held.voices()
    }
}
/// A hit's sound as offsets to its pad (the shared rule).
pub(super) fn adjust(sound: &HitSound) -> note_instrument::PadAdjust {
    shared::adjust(sound)
}
/// The host's instrument set and port, as the shared kit install uses them.
struct Kits<'a>(&'a mut Host);
impl KitHost for Kits<'_> {
    fn has(&self, id: &str) -> bool {
        self.0.custom.set.has(id)
    }
    fn put(&mut self, id: &str, json: &str) -> std::result::Result<(), String> {
        self.0.put_instrument(id, json).map(|_| ())
    }
    fn remove(&mut self, id: &str) -> std::result::Result<(), String> {
        self.0.remove_instrument(id)
    }
    fn failed(&mut self, kit: &str, error: &str) {
        self.0
            .event(json!({"kind":"drum-kit","kit":kit,"error":error}));
    }
}

impl Host {
    /// A drum edit (`Message::Drum`): the looper's answer (`None`: nothing
    /// changed; else the pattern slot written or −1) and the loop revision
    /// that shows it. A live pad is [`Self::drum_hit`], never an edit.
    pub fn drum_edit(
        &mut self,
        edit: DrumEdit,
        gesture: Option<u64>,
    ) -> Result<(Option<f64>, u64)> {
        if matches!(edit, DrumEdit::RecordHit { .. }) {
            return Err("A live pad is a drum hit, not an edit.".into());
        }
        if let Some(why) = song_control::drum_kit_refusal(&edit, shared::is_kit) {
            return Err(why);
        }
        let value = match self.loop_command(Command::Drum { edit, gesture })? {
            Response::OptionalNumber(value) => value,
            _ => return Err("The looper did not answer the drum edit.".into()),
        };
        Ok((value, self.loop_revision()))
    }
    /// Hold or let go of Fill (`Message::DrumFill`).
    pub fn drum_fill(&mut self, on: bool) -> Result<()> {
        self.loop_command(Command::DrumFill(on)).map(|_| ())
    }
    /// A pad played live (`Message::DrumHit`, MIDI channel 10): it sounds
    /// now and, while the transport records, records where it was heard.
    /// `erase` removes the step there instead and sounds nothing.
    pub fn drum_hit(
        &mut self,
        pad: u8,
        velocity: f64,
        quantize: Quantize,
        strength: f64,
        erase: bool,
    ) -> Result<()> {
        if self.stopped() {
            return Ok(());
        }
        let Some(voice) = drum_machine::voice_for_pad(pad) else {
            return Err("That is not a drum pad.".into());
        };
        if !velocity.is_finite() || !(0.0..=1.0).contains(&velocity) {
            return Err("Invalid drum pad velocity.".into());
        }
        self.drums.input = Some((quantize, strength));
        // A pad played: pads play here (the kit installs if it has not).
        if !self.drums.pads {
            self.drums.pads = true;
            self.sync_drum_kit()?;
        }
        // Recorded first, so the hit's event names the step it wrote.
        let step = if self.loop_records_drums() {
            let gesture = self.record_gesture();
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
        self.prepare_live_audition(velocity)?;
        let sound = self.pad_sound(voice);
        let at = self.live_start();
        let built = self.start_drum_voice(pad, velocity, &sound, at)?;
        self.schedule_drum(
            Some(self.now()),
            PADS,
            Strike {
                pad,
                voice: voice as u8,
                velocity,
                step,
                built,
            },
        )
    }
    /// A MIDI pad (channel 10, `midi_host`): a live pad with the input
    /// quantize the panel's pads last used (1/16, full strength before).
    pub(super) fn midi_pad(&mut self, pad: u8, velocity: f64) -> Result<()> {
        let (quantize, strength) = self.drums.input.unwrap_or((Quantize::Sixteenth, 1.0));
        self.drum_hit(pad, velocity, quantize, strength, false)
    }
    /// A pattern's hit (`Effect::Hit`), due at audio-clock `when`: built
    /// ahead, it starts at its own sample.
    pub(super) fn loop_hit(
        &mut self,
        voice: usize,
        pad: u8,
        velocity: f64,
        when: f64,
        step: u8,
        sound: &HitSound,
    ) -> Result<()> {
        if self.stopped() {
            return Ok(());
        }
        self.event(json!({"kind":"loop-hit","voice":voice,"pad":pad,"velocity":velocity,"when":when,"audioTime":self.now()}));
        let at = self.prebuilt_start(when);
        let built = self.start_drum_voice(pad, velocity, sound, at)?;
        self.schedule_drum(
            Some(when),
            PATTERN,
            Strike {
                pad,
                voice: voice as u8,
                velocity,
                step: Some(step),
                built,
            },
        )
    }
    /// The one seam where a hit becomes a renderer voice: `pad` at
    /// `velocity` with `sound` (the voice's controls and locks), starting
    /// at audio-clock `at`. `None` when no voice is free (the hit is still
    /// seen). See the module doc for the kit and its stand-in.
    pub(super) fn start_drum_voice(
        &mut self,
        pad: u8,
        velocity: f64,
        sound: &HitSound,
        at: f64,
    ) -> Result<Option<u32>> {
        if sound.level <= 0.0 {
            return Ok(None);
        }
        // A sampled pad plays its resident recording (the kit's sound when
        // its file is missing; nothing while it loads).
        let sample = match self.drum_hit_sample(sound.sample) {
            super::drum_samples::HitSample::Kit => None,
            super::drum_samples::HitSample::Sample(token) => Some(token),
            super::drum_samples::HitSample::Loading => return Ok(None),
        };
        let Some(kit) = self.drums.kit.clone() else {
            return Ok(None);
        };
        let custom = match self.custom_note(&Choice::Custom(kit)) {
            CustomNote::Playable(custom) | CustomNote::Previous(custom) => custom,
            // Still binding (or gone): seen, not heard.
            _ => return Ok(None),
        };
        self.clean_choked_drums()?;
        if !self.voice_capacity_available() || !self.drums.held.admit(at) {
            self.drums.refused = self.drums.refused.saturating_add(1);
            self.event(json!({"kind":"drum-refused","pad":pad,"audioTime":self.now(),"refused":self.drums.refused}));
            return Ok(None);
        }
        let params = shared::hit_params(pad, velocity, at);
        let controls = custom.compiled.default_controls();
        let pad_adjust = note_instrument::PadAdjust {
            sample,
            ..adjust(sound)
        };
        let reservation = self.voices.reserve().map_err(|e| e.to_string())?;
        let id = reservation.id();
        let token = reservation.token();
        let route = self.voice_destination(bus::Owner::Drums);
        let (logical, construction) = match LogicalVoice::prepare_pad(
            self.rate,
            token,
            &custom.compiled,
            &controls,
            &pad_adjust,
            custom.slot,
            custom.generation,
            params,
            route,
        ) {
            Ok(value) => value,
            Err(error) => {
                self.voices.abort_unsubmitted(reservation);
                return Err(error.to_string());
            }
        };
        if let Err(error) = self.send(construction) {
            self.voices.abort_unsubmitted(reservation);
            return Err(error);
        }
        self.voices
            .commit(reservation, logical)
            .map_err(|e| e.to_string())?;
        self.drums.held.hold(Held {
            voice: Some((id, token)),
            plan: custom.slot,
            pad,
            choke: sound.choke,
            onset: at,
        });
        self.voice_command(id, voice::Command::Initialize)?;
        // One-shot: the key is up at once (a hit ignores it); the voice
        // ends when its layers have died or a later hit chokes it.
        self.voice_command(id, voice::Command::Release { at: Some(at) })?;
        // Not a release tail: the 32-tail cap (which stops the oldest) is
        // for held notes' releases, never a ringing cymbal.
        self.releasing.retain(|v| *v != id);
        Ok(Some(id))
    }
    /// Free the voices of hits a later hit of their kit has choked, once
    /// they are silent (`drums::CHOKED_SILENT`): exactly what the engine would
    /// clean later, now, so the pool's room never depends on when ended
    /// voices are cleaned. Forget voices the engine has cleaned.
    fn clean_choked_drums(&mut self) -> Result<()> {
        let now = self.now();
        let voices = &self.voices;
        self.drums
            .held
            .mark_choked(now, |id, token| voices.get(id).is_some_and(|v| v.token() == token));
        while let Some(choked) = self.drums.held.next_choked() {
            if let Some(id) = choked {
                self.voice_command(id, voice::Command::Clean)?;
            }
        }
        Ok(())
    }
    /// The drums' strip, from the song's drums (unity and centre without),
    /// on the bound kit's bus: sent when it differs from what the renderer
    /// has. Never sent before the song has drums (at unity and centre the
    /// stage passes samples bit for bit anyway; it is there for its meter).
    pub(super) fn sync_drum_fader(&mut self) -> Result<()> {
        if self.stopped() {
            return Ok(());
        }
        let song = self
            .looping
            .as_ref()
            .and_then(|l| l.snapshot.as_ref())
            .and_then(|s| s.document.as_ref().as_ref())
            .and_then(|d| d.drums.as_deref())
            .map(|m| m.strip);
        let plan = self.drums.kit.clone().and_then(|kit| {
            match self.custom_note(&Choice::Custom(kit)) {
                CustomNote::Playable(custom) => Some((custom.slot, custom.generation)),
                _ => None,
            }
        });
        let Some(wanted) = shared::fader_to_send(song, plan, self.drums.fader) else {
            return Ok(());
        };
        // A full command queue (`Publish::Busy`): still wanted, sent on a
        // later pump.
        if self.port.commands.room() == 0 {
            return Ok(());
        }
        self.send_mixer(crate::render::MixerControl::BusFader {
            plan: wanted.plan,
            gain: wanted.gain,
            pan: wanted.pan,
            cut: wanted.cut,
        })?;
        self.drums.fader = Some(wanted);
        Ok(())
    }
    /// The renderer did not have the plan the fader named (it was being
    /// replaced): send it again.
    pub(super) fn drum_fader_stale(&mut self) {
        self.drums.fader = None;
    }
    /// A hit withdrawn before its onset (a Cancel): it holds no voice and
    /// never counted.
    pub(super) fn drum_withdrawn(&mut self, id: u32) {
        self.drums.held.withdrawn(id);
    }
    /// The song's kit plays (or it has no drums): its plan is bound. An
    /// error when the renderer refused it.
    pub fn drum_kit_ready(&self) -> Result<bool> {
        let Some(kit) = self.drums.kit.as_deref() else {
            return Ok(true);
        };
        Ok(match self.plan_outcome(kit) {
            Some(PlanOutcome::Bound { .. }) => true,
            Some(PlanOutcome::Refused(error)) => {
                return Err(format!("The song's drum kit cannot play: {error}"))
            }
            _ => false,
        })
    }
    /// This host plays live pads (a device session): the default kit is
    /// installed now, before the song has drums, so the first pad sounds.
    pub fn ready_drum_pads(&mut self) -> Result<()> {
        self.drums.pads = true;
        self.sync_drum_kit()
    }
    /// The kit the host should have installed: the song's (its drums name
    /// it), else with live pads the default one (what the first pad
    /// recorded makes the song play), else none.
    pub(super) fn wanted_drum_kit(&self) -> Option<&'static str> {
        let song = self
            .looping
            .as_ref()
            .and_then(|l| l.snapshot.as_ref())
            .and_then(|s| s.document.as_ref().as_ref())
            .map(|d| d.drums.as_deref().map(|m| m.kit.as_str()));
        shared::wanted_kit(song, self.drums.pads)
    }
    /// Install the wanted kit ([`Self::wanted_drum_kit`]), replacing
    /// another; the old kit's sounding hits finish on its plan. Nothing
    /// without one. A failed install (a full queue) is retried on the next
    /// call: every pump makes one.
    pub(super) fn sync_drum_kit(&mut self) -> Result<()> {
        if self.stopped() {
            return Ok(());
        }
        let wanted = self.wanted_drum_kit();
        let mut kit = self.drums.kit.take();
        let mut failed = self.drums.failed.take();
        let synced = shared::sync_kit(&mut Kits(self), &mut kit, &mut failed, wanted);
        self.drums.kit = kit;
        self.drums.failed = failed;
        synced
    }
    /// Queue a hit's moment (its event and light) under transport owner
    /// `owner`.
    fn schedule_drum(&mut self, when: Option<f64>, owner: &str, strike: Strike) -> Result<()> {
        self.schedule_owned(when, Pending::Hit(strike), transport::Owner::from(owner))
    }
    /// A hit's moment has come: it is seen (the voice already sounds).
    pub(super) fn drum_due(&mut self, strike: Strike) -> Result<()> {
        if self.stopped() {
            return Ok(());
        }
        let frame = self.port.shared.frame.load(Ordering::Acquire);
        let wall = self.wall;
        self.drums.lights = self.drums.lights.wrapping_add(1) & !LIGHT_BASE;
        let light = LIGHT_BASE | self.drums.lights;
        self.midi_out_hit(light, strike.pad, Some(strike.velocity));
        let midi = f64::from(strike.pad);
        let y = pitch::note_position_y(midi);
        if let Some(visual) = self.visual.as_mut() {
            visual.publish(
                VisualEventKind::Hit {
                    pad: strike.pad,
                    velocity: strike.velocity,
                    voice: strike.voice,
                    step: strike.step,
                },
                frame,
                wall,
            );
            visual.lights.insert(
                light,
                VisualLight {
                    owner: bus::Owner::Drums,
                    positioned: false,
                    midi,
                    velocity: strike.velocity,
                    x: 0.5,
                    y,
                },
            );
            visual.publish(
                VisualEventKind::LightOn {
                    light,
                    midi,
                    owner: bus::Owner::Drums,
                    velocity: strike.velocity,
                    x: 0.5,
                    y,
                    positioned: false,
                },
                frame,
                wall,
            );
        }
        self.schedule_owned(
            Some(self.now() + LIGHT_SECONDS),
            Pending::HitLight {
                light,
                pad: strike.pad,
            },
            transport::Owner::from(LIGHTS),
        )
    }
    /// A hit's light goes out.
    pub(super) fn drum_light_off(&mut self, light: u32, pad: u8) {
        self.midi_out_hit(light, pad, None);
        let frame = self.port.shared.frame.load(Ordering::Acquire);
        let wall = self.wall;
        if let Some(visual) = self.visual.as_mut() {
            if visual.lights.remove(&light).is_some() {
                visual.publish(
                    VisualEventKind::LightOff {
                        light,
                        midi: f64::from(pad),
                    },
                    frame,
                    wall,
                );
            }
        }
    }
    /// The voice's sound as the drum machine has it (a live pad: no locks).
    fn pad_sound(&self, voice: usize) -> HitSound {
        let machine = self
            .looping
            .as_ref()
            .and_then(|l| l.snapshot.as_ref())
            .and_then(|s| s.document.as_ref().as_ref())
            .and_then(|d| d.drums.as_deref());
        drum_machine::pad_sound(machine, voice)
    }
    /// The transport plays a pass that takes recorded pads.
    fn loop_records_drums(&self) -> bool {
        self.looping
            .as_ref()
            .and_then(|l| l.snapshot.as_ref())
            .is_some_and(|s| song_control::records_drums(&s.state))
    }
    /// The undo gesture this pass's live pads share (one undo step a pass).
    fn record_gesture(&mut self) -> u64 {
        self.drums.gestures.gesture()
    }
    /// The looper published: a pass that ended ends its pads' gesture.
    pub(super) fn drums_follow(&mut self, recording: bool) {
        self.drums.gestures.follow(recording);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::{Renderer, BLOCK};
    use std::sync::mpsc::Receiver;

    fn fixture() -> (Renderer, Host, Receiver<VisualEvent>) {
        let (renderer, port) = Renderer::new(48000).unwrap();
        let mut host = Host::interactive(port, 48000, Some(8.0)).unwrap();
        let (sender, receiver) = std::sync::mpsc::sync_channel(8192);
        host.attach_visual_events(sender).unwrap();
        host.set_loop_tempo(120.0).unwrap();
        (renderer, host, receiver)
    }
    fn step(renderer: &mut Renderer, host: &mut Host, seconds: f64) -> f32 {
        let end = host.now() + seconds;
        let mut output = [0.0f32; BLOCK * 2];
        let mut peak = 0.0f32;
        while host.now() < end {
            // Monitored (the test hears nothing: no device).
            renderer.output(&mut output, 2, true);
            peak = output.iter().fold(peak, |p, v| p.max(v.abs()));
            host.pump(host.now()).unwrap();
        }
        peak
    }
    fn hits(events: &Receiver<VisualEvent>) -> Vec<(u8, u8, Option<u8>)> {
        events
            .try_iter()
            .filter_map(|e| match e.kind {
                VisualEventKind::Hit {
                    pad, voice, step, ..
                } => Some((pad, voice, step)),
                _ => None,
            })
            .collect()
    }
    fn kit_starts(host: &Host) -> usize {
        host.commands
            .iter()
            .filter(|row| {
                row["intent"]["kind"] == "start-custom"
                    && row["intent"]["destination"] == crate::render::TRACKS
            })
            .count()
    }
    fn paint(host: &mut Host, voice: u8, steps: Vec<u8>) {
        host.drum_edit(
            DrumEdit::Paint {
                pattern: 0,
                voice,
                steps,
                on: true,
                velocity: None,
            },
            None,
        )
        .unwrap();
    }

    #[test]
    fn a_hit_sound_is_the_pads_offsets_and_unity_at_the_default_voice() {
        let v = drum_machine::Voice::new(4);
        let a = adjust(&HitSound {
            level: v.level,
            pan: v.pan,
            tune: v.tune,
            decay: v.decay,
            tone: v.tone,
            drive: v.drive,
            choke: v.choke,
            sample: None,
        });
        assert!(a.level_db.abs() < 1e-9 && a.decay == 0.0 && a.tone == 0.0 && a.tune == 0.0);
        assert_eq!(a.choke, Some(drum_machine::HAT_CHOKE));
        let b = adjust(&HitSound {
            level: 0.4,
            pan: -0.5,
            tune: 3.0,
            decay: 1.0,
            tone: 0.0,
            drive: 0.3,
            choke: 0,
            sample: None,
        });
        assert!((b.level_db + 6.0206).abs() < 1e-3);
        assert_eq!(
            (b.tune, b.decay, b.tone, b.drive, b.pan, b.choke),
            (3.0, 0.5, -0.5, 0.3, -0.5, Some(0))
        );
        assert_eq!(
            kit_for("basement"),
            note_instrument::DEFAULT_KIT,
            "an unknown kit plays the default"
        );
        assert_eq!(kits().len(), note_instrument::KITS.len());
        assert!(
            std::ptr::eq(kits(), kits()),
            "the kits are read once, not on every state poll"
        );
        assert_eq!(
            kits()[0],
            (
                note_instrument::DEFAULT_KIT.to_owned(),
                "Basement".to_owned()
            )
        );
    }

    #[test]
    fn a_drums_only_song_plays_its_kit_stops_and_is_seen() {
        let (mut renderer, mut host, events) = fixture();
        assert_eq!(host.drums.kit, None, "no kit without drums");
        paint(&mut host, 0, vec![0, 4, 8, 12]);
        paint(&mut host, 4, vec![2, 6, 10, 14]);
        assert_eq!(
            host.drums.kit.as_deref(),
            Some(note_instrument::DEFAULT_KIT)
        );
        step(&mut renderer, &mut host, 0.1);
        assert!(matches!(
            host.custom_status(note_instrument::DEFAULT_KIT),
            Some((crate::render::PlanStatus::Bound { .. }, true))
        ));
        host.loop_command(Command::Play).unwrap();
        let peak = step(&mut renderer, &mut host, 3.9);
        let seen = hits(&events);
        let kicks = seen.iter().filter(|h| h.0 == 36).count();
        let hats = seen.iter().filter(|h| h.0 == 42).count();
        // The one-bar pattern twice at 120 bpm: eight kicks and eight hats.
        assert_eq!((kicks, hats), (8, 8), "{seen:?}");
        assert!(seen.iter().all(|(pad, voice, step)| (*pad == 36
            && *voice == 0
            && step.is_some_and(|s| s % 4 == 0))
            || (*pad == 42 && *voice == 4 && step.is_some_and(|s| s % 4 == 2))));
        assert!(
            kit_starts(&host) >= 16,
            "the kit's voices started past the track strips"
        );
        assert!(peak > 0.05, "the kit sounds: {peak}");
        // Stop: nothing more is hit, and what was built ahead never sounds.
        host.loop_command(Command::Stop(String::new())).unwrap();
        let starts = kit_starts(&host);
        step(&mut renderer, &mut host, 0.6);
        assert!(hits(&events).is_empty(), "no hit after stop");
        assert_eq!(kit_starts(&host), starts);
        // Play again: it loops from the top.
        host.loop_command(Command::Play).unwrap();
        step(&mut renderer, &mut host, 0.3);
        assert!(hits(&events).iter().any(|h| h.0 == 36 && h.2 == Some(0)));
        host.loop_command(Command::Stop(String::new())).unwrap();
        step(&mut renderer, &mut host, 1.0);
    }

    #[test]
    fn play_is_published_and_refused_by_the_one_playable_rule() {
        let (mut renderer, mut host, events) = fixture();
        let playable = |host: &Host| {
            host.snapshot()
                .looper
                .map(|s| s.state.playable)
                .unwrap_or(false)
        };
        assert!(!playable(&host), "an empty song has nothing to play");
        // A step: the drums alone play.
        paint(&mut host, 0, vec![0]);
        step(&mut renderer, &mut host, 0.1);
        assert!(playable(&host));
        // Erased: the song keeps its machine, but Play has nothing to play
        // and is refused.
        host.drum_edit(
            DrumEdit::Paint {
                pattern: 0,
                voice: 0,
                steps: vec![0],
                on: false,
                velocity: None,
            },
            None,
        )
        .unwrap();
        step(&mut renderer, &mut host, 0.1);
        assert!(!playable(&host));
        host.loop_command(Command::Play).unwrap();
        step(&mut renderer, &mut host, 0.3);
        let state = host.snapshot().looper.unwrap().state;
        assert_eq!(state.phase, note_core::looper::Phase::Paused);
        assert!(hits(&events).is_empty());
        // Written again: Play plays it.
        paint(&mut host, 0, vec![0]);
        host.loop_command(Command::Play).unwrap();
        step(&mut renderer, &mut host, 0.3);
        assert!(playable(&host));
        assert_eq!(
            host.snapshot().looper.unwrap().state.phase,
            note_core::looper::Phase::Playing
        );
        assert!(hits(&events).contains(&(36, 0, Some(0))));
        host.loop_command(Command::Stop(String::new())).unwrap();
        step(&mut renderer, &mut host, 0.5);
    }

    #[test]
    fn pads_sound_before_the_song_has_drums_and_the_first_recorded_one_too() {
        let (mut renderer, mut host, events) = fixture();
        // A device session: the default kit installs before any drums.
        host.ready_drum_pads().unwrap();
        step(&mut renderer, &mut host, 0.1);
        assert_eq!(
            host.drums.kit.as_deref(),
            Some(note_instrument::DEFAULT_KIT)
        );
        let before = kit_starts(&host);
        host.drum_hit(38, 0.9, Quantize::Sixteenth, 1.0, false)
            .unwrap();
        step(&mut renderer, &mut host, 0.05);
        assert_eq!(kit_starts(&host), before + 1, "the first pad sounds");
        // A first take of pads alone: the first recorded pad sounds and
        // makes the song's drums.
        host.loop_command(Command::Record).unwrap();
        step(&mut renderer, &mut host, 0.3);
        let before = kit_starts(&host);
        host.drum_hit(36, 0.9, Quantize::Sixteenth, 1.0, false)
            .unwrap();
        step(&mut renderer, &mut host, 0.05);
        assert_eq!(kit_starts(&host), before + 1, "the first recorded pad sounds");
        assert!(hits(&events).iter().any(|h| h.0 == 36));
        host.loop_command(Command::Stop(String::new())).unwrap();
        // Clear: the song has no drums again; the pads keep the default kit.
        host.drum_edit(
            DrumEdit::SetKit {
                kit: "note-kit-tight".into(),
            },
            None,
        )
        .unwrap();
        assert_eq!(host.drums.kit.as_deref(), Some("note-kit-tight"));
        host.loop_command(Command::Clear).unwrap();
        step(&mut renderer, &mut host, 0.1);
        assert_eq!(
            host.drums.kit.as_deref(),
            Some(note_instrument::DEFAULT_KIT),
            "after Clear the pads play what the next recorded pad makes"
        );
    }

    #[test]
    fn a_kit_install_that_fails_is_retried() {
        let (mut renderer, mut host, _events) = fixture();
        // Fill the ordered command queue so the install fails.
        while host
            .port
            .commands
            .mixer(crate::render::MixerControl::Warm(Instrument::Glass))
            .is_ok()
        {}
        host.drum_hit(42, 0.9, Quantize::Sixteenth, 1.0, false)
            .unwrap();
        assert_eq!(host.drums.kit, None, "the queue was full");
        // The queue drains; the next pumps install and bind the kit.
        step(&mut renderer, &mut host, 0.2);
        assert_eq!(
            host.drums.kit.as_deref(),
            Some(note_instrument::DEFAULT_KIT)
        );
        // (The command trace is full from the flood: count drum voices.)
        assert_eq!(host.drums.voices(), 0);
        host.drum_hit(42, 0.9, Quantize::Sixteenth, 1.0, false)
            .unwrap();
        assert_eq!(host.drums.voices(), 1, "it sounds");
        step(&mut renderer, &mut host, 0.05);
    }

    #[test]
    fn a_kit_change_installs_the_new_kit_and_lets_the_old_one_go() {
        let (mut renderer, mut host, _events) = fixture();
        paint(&mut host, 0, vec![0]);
        step(&mut renderer, &mut host, 0.05);
        host.drum_edit(
            DrumEdit::SetKit {
                kit: "note-kit-tight".into(),
            },
            None,
        )
        .unwrap();
        assert_eq!(host.drums.kit.as_deref(), Some("note-kit-tight"));
        assert!(host.instruments().has("note-kit-tight"));
        assert!(!host.instruments().has(note_instrument::DEFAULT_KIT));
        assert!(host
            .drum_edit(DrumEdit::SetKit { kit: "nope".into() }, None)
            .is_err());
        // Undo goes back to the first kit.
        host.loop_command(Command::Undo).unwrap();
        assert_eq!(
            host.drums.kit.as_deref(),
            Some(note_instrument::DEFAULT_KIT)
        );
        step(&mut renderer, &mut host, 0.1);
    }

    /// With every plan slot taken (the kit and custom instruments), a song
    /// on another kit still gets its drums: the old kit gives its place.
    #[test]
    fn a_kit_change_with_every_slot_taken_still_installs_the_new_kit() {
        let (mut renderer, mut host, _events) = fixture();
        paint(&mut host, 0, vec![0]);
        step(&mut renderer, &mut host, 0.05);
        assert_eq!(host.drums.kit.as_deref(), Some(note_instrument::DEFAULT_KIT));
        let mut definition: serde_json::Value =
            serde_json::from_str(note_instrument::bundled("rhodes").unwrap()).unwrap();
        let mut n = 0;
        loop {
            let id = format!("own-{n}");
            definition["id"] = id.clone().into();
            if host.put_instrument(&id, &definition.to_string()).is_err() {
                break;
            }
            n += 1;
            assert!(n <= note_instrument::live::SLOTS, "the set fills");
        }
        step(&mut renderer, &mut host, 0.1);
        host.drum_edit(DrumEdit::SetKit { kit: "note-kit-tight".into() }, None)
            .unwrap();
        for i in 0..40 {
            step(&mut renderer, &mut host, 0.25);
            if matches!(host.plan_outcome("note-kit-tight"), Some(PlanOutcome::Bound { .. })) {
                // Unused instruments park (residency.rs), so a bus is free:
                // the new kit binds at once, never behind the old kit's tail.
                assert!(i < 2, "bound within half a second, not {} s", (i + 1) as f64 * 0.25);
                break;
            }
        }
        assert_eq!(host.drums.kit.as_deref(), Some("note-kit-tight"));
        assert!(host.instruments().has("note-kit-tight"));
        assert!(!host.instruments().has(note_instrument::DEFAULT_KIT));
        assert_eq!(host.drums.failed, None);
        assert!(matches!(host.plan_outcome("note-kit-tight"), Some(PlanOutcome::Bound { .. })), "{:?}", host.plan_outcome("note-kit-tight"));
        // And back (undo): the first kit again, in the same place.
        host.loop_command(Command::Undo).unwrap();
        // Bound at once (a spare bus), not after the old kit's tail.
        for i in 0..32 {
            step(&mut renderer, &mut host, 0.25);
            if matches!(host.plan_outcome(note_instrument::DEFAULT_KIT), Some(PlanOutcome::Bound { .. })) {
                assert!(i < 2, "bound within half a second");
                break;
            }
        }
        assert!(host.instruments().read(|s| s.loaded_count()) <= crate::control::residency::LOADED_TARGET);
        assert_eq!(host.drums.kit.as_deref(), Some(note_instrument::DEFAULT_KIT));
        assert!(matches!(host.plan_outcome(note_instrument::DEFAULT_KIT), Some(PlanOutcome::Bound { .. })), "{:?}", host.plan_outcome(note_instrument::DEFAULT_KIT));
        host.drum_hit(42, 0.9, Quantize::Sixteenth, 1.0, false).unwrap();
        assert!(host.drums.voices() >= 1, "it sounds");
        step(&mut renderer, &mut host, 0.05);
    }

    #[test]
    fn a_live_pad_sounds_at_once_and_records_only_while_recording() {
        let (mut renderer, mut host, events) = fixture();
        paint(&mut host, 0, vec![0]);
        step(&mut renderer, &mut host, 0.1);
        let before = kit_starts(&host);
        host.drum_hit(38, 0.9, Quantize::Sixteenth, 1.0, false)
            .unwrap();
        // At once: the start is sent and the hit seen in this same turn.
        assert_eq!(hits(&events), vec![(38, 2, None)]);
        step(&mut renderer, &mut host, 0.05);
        assert_eq!(kit_starts(&host), before + 1, "it sounds");
        let lanes = |host: &Host| {
            host.loop_report();
            host.snapshot()
                .looper
                .and_then(|s| s.document.as_ref().clone())
                .and_then(|d| d.drums)
                .map(|m| m.pattern(0).lanes[2].steps.len())
                .unwrap_or(0)
        };
        assert_eq!(lanes(&host), 0, "stopped: not recorded");
        assert!(
            host.drum_hit(60, 0.9, Quantize::Off, 1.0, false).is_err(),
            "not a pad"
        );
        // Record (the drums loop under it), hit the snare: it is written.
        host.loop_command(Command::Play).unwrap();
        step(&mut renderer, &mut host, 0.2);
        host.loop_command(Command::Record).unwrap();
        step(&mut renderer, &mut host, 2.2);
        assert!(host.loop_records_drums(), "recording over the drums");
        host.drum_hit(38, 0.9, Quantize::Sixteenth, 1.0, false)
            .unwrap();
        // Again on the same step: it sounds, and writes nothing new.
        host.drum_hit(38, 0.9, Quantize::Sixteenth, 1.0, false)
            .unwrap();
        assert_eq!(lanes(&host), 1, "recorded");
        let live: Vec<_> = hits(&events).into_iter().filter(|h| h.0 == 38).collect();
        assert!(
            matches!(live[..], [(38, 2, Some(_)), (38, 2, None)]),
            "a recorded pad names its step: {live:?}"
        );
        host.loop_command(Command::Stop(String::new())).unwrap();
        // The pass's pads are one undo step.
        host.loop_command(Command::Undo).unwrap();
        assert_eq!(lanes(&host), 0);
        step(&mut renderer, &mut host, 0.5);
    }

    #[test]
    fn a_take_over_drums_counts_in_records_and_the_drums_play_under_it() {
        let (mut renderer, mut host, events) = fixture();
        paint(&mut host, 0, vec![0, 4, 8, 12]);
        step(&mut renderer, &mut host, 0.1);
        host.set_count_in(1).unwrap();
        host.loop_command(Command::Record).unwrap();
        // The count-in bar (2 s at 120): the click counts, the drums wait.
        step(&mut renderer, &mut host, 1.9);
        assert!(hits(&events).is_empty(), "no drums during the count-in");
        step(&mut renderer, &mut host, 0.2);
        assert_eq!(
            hits(&events),
            vec![(36, 0, Some(0))],
            "the drums start with the take"
        );
        // A note played over them records into a take.
        host.player_on(60, 0.8).unwrap();
        step(&mut renderer, &mut host, 0.5);
        host.player_off(60).unwrap();
        step(&mut renderer, &mut host, 1.4);
        assert_eq!(hits(&events).iter().filter(|h| h.0 == 36).count(), 3);
        host.loop_command(Command::Stop(String::new())).unwrap();
        let document = host
            .snapshot()
            .looper
            .and_then(|s| s.document.as_ref().clone())
            .unwrap();
        assert_eq!(document.layers.len(), 1, "the take is in the song");
        assert!(document.drums.is_some());
        // Played back, the drums and the take play together.
        hits(&events);
        host.loop_command(Command::Play).unwrap();
        step(&mut renderer, &mut host, 0.3);
        assert!(hits(&events).contains(&(36, 0, Some(0))));
        host.loop_command(Command::Stop(String::new())).unwrap();
        step(&mut renderer, &mut host, 0.5);
    }

    #[test]
    fn dense_ratchets_never_hold_more_than_half_the_voice_pool() {
        let (mut renderer, mut host, _events) = fixture();
        host.set_loop_tempo(220.0).unwrap();
        // Every voice on every step, eight ratchets each: 96 hits a
        // sixteenth, far past what the pool holds.
        for voice in 0..12u8 {
            paint(&mut host, voice, (0..16).collect());
            host.drum_edit(
                DrumEdit::SetSteps {
                    pattern: 0,
                    voice,
                    steps: (0..16).collect(),
                    change: note_core::drum_machine::StepChange {
                        ratchet: Some(8.0),
                        ..Default::default()
                    },
                },
                None,
            )
            .unwrap();
        }
        step(&mut renderer, &mut host, 0.1);
        host.loop_command(Command::Play).unwrap();
        let mut most = 0;
        let end = host.now() + 1.0;
        let mut output = [0.0f32; BLOCK * 2];
        while host.now() < end {
            renderer.output(&mut output, 2, true);
            host.pump(host.now()).unwrap();
            most = most.max(host.drums.voices());
            assert!(host.drums.voices() <= MAX_DRUM_VOICES);
        }
        assert!(most > 20, "dense: {most}");
        assert!(host.drums.refused > 0, "the excess is refused, not stolen");
        // A track's note still finds a voice.
        assert!(host.voice_capacity_available());
        host.player_on(72, 0.8).unwrap();
        assert!(host.bus.voice_at(72.0, bus::Owner::Player).is_some());
        host.player_off(72).unwrap();
        host.loop_command(Command::Stop(String::new())).unwrap();
        step(&mut renderer, &mut host, 0.5);
        println!(
            "dense ratchets: at most {most} drum voices, {} refused",
            host.drums.refused
        );
    }

    #[test]
    fn the_drum_voice_cap_decides_by_onset_whatever_the_pump_cadence() {
        // The same dense pattern, pumped every block or every fourth: the
        // engine cleans ended voices at different moments, but which hits
        // are refused depends only on the hits' onsets and pads.
        let run = |every: usize| {
            let (mut renderer, mut host, events) = fixture();
            host.set_loop_tempo(220.0).unwrap();
            for voice in 0..12u8 {
                paint(&mut host, voice, (0..16).collect());
                host.drum_edit(
                    DrumEdit::SetSteps {
                        pattern: 0,
                        voice,
                        steps: (0..16).step_by(2).collect(),
                        change: note_core::drum_machine::StepChange {
                            ratchet: Some(4.0),
                            ..Default::default()
                        },
                    },
                    None,
                )
                .unwrap();
            }
            step(&mut renderer, &mut host, 0.1);
            hits(&events);
            host.loop_command(Command::Play).unwrap();
            let end = host.now() + 1.5;
            let mut output = [0.0f32; BLOCK * 2];
            let mut blocks = 0;
            while host.now() < end {
                renderer.output(&mut output, 2, true);
                blocks += 1;
                if blocks % every == 0 {
                    host.pump(host.now()).unwrap();
                }
            }
            host.loop_command(Command::Stop(String::new())).unwrap();
            (host.drums.refused, hits(&events).len())
        };
        let (fine, coarse) = (run(1), run(4));
        assert!(fine.0 > 0, "dense enough to refuse: {fine:?}");
        assert_eq!(fine, coarse);
    }

    #[test]
    fn the_drums_strip_levels_and_meters_the_kit_and_waits_for_drums() {
        let (mut renderer, mut host, _events) = fixture();
        host.ready_drum_pads().unwrap();
        step(&mut renderer, &mut host, 0.1);
        let faders = |host: &Host| {
            host.commands
                .iter()
                .filter(|row| row["intent"]["operation"] == "bus-fader")
                .count()
        };
        assert_eq!(faders(&host), 0, "no drums: the fader is never sent");
        paint(&mut host, 0, vec![0, 4, 8, 12]);
        step(&mut renderer, &mut host, 0.1);
        assert_eq!(faders(&host), 1, "the song has drums: their strip (unity)");
        host.set_metering(true);
        host.loop_command(Command::Play).unwrap();
        let loud = step(&mut renderer, &mut host, 1.9);
        let reading = host.snapshot().mixer_meters.expect("metering").drums;
        assert!(reading.peak.is_finite(), "the drums' meter reads: {reading:?}");
        host.loop_command(Command::Stop(String::new())).unwrap();
        step(&mut renderer, &mut host, 1.0);
        host.drum_edit(
            DrumEdit::SetStrip {
                change: note_core::drum_machine::StripChange {
                    level: Some(-12.0),
                    ..Default::default()
                },
            },
            None,
        )
        .unwrap();
        step(&mut renderer, &mut host, 0.1);
        assert_eq!(faders(&host), 2);
        host.loop_command(Command::Play).unwrap();
        let quiet = step(&mut renderer, &mut host, 1.9);
        assert!(
            quiet < loud * 0.4 && quiet > loud * 0.1,
            "−12 dB on the drums' strip: {loud} → {quiet}"
        );
        host.loop_command(Command::Stop(String::new())).unwrap();
        step(&mut renderer, &mut host, 0.5);
    }

    #[test]
    fn midi_channel_ten_plays_the_pads_by_general_midi_note() {
        let (mut renderer, mut host, events) = fixture();
        paint(&mut host, 0, vec![0]);
        step(&mut renderer, &mut host, 0.1);
        let mut midi = super::super::MidiPlayer::default();
        // Kick and closed hat on channel 10, their offs, a note no pad
        // plays, and a keyboard note on channel 1.
        midi.packet(
            &mut host,
            &[
                0x99, 36, 127, 0x99, 42, 64, 0x89, 36, 0, 0x99, 60, 100, 0x90, 64, 90,
            ],
        )
        .unwrap();
        let seen = hits(&events);
        assert_eq!(seen, vec![(36, 0, None), (42, 4, None)]);
        assert!(
            host.bus.voice_at(64.0, bus::Owner::Player).is_some(),
            "channel 1 plays the keyboard"
        );
        assert!(
            host.bus.voice_at(36.0, bus::Owner::Player).is_none(),
            "a pad is not a key"
        );
        // A keyboard set to channel 10 plays notes there, not pads.
        let mut configuration = midi.configuration;
        configuration.channel = Some(super::super::midi_host::DRUM_CHANNEL);
        midi.configure(&mut host, configuration).unwrap();
        midi.packet(&mut host, &[0x99, 38, 100]).unwrap();
        assert!(hits(&events).is_empty());
        midi.release(&mut host).unwrap();
        step(&mut renderer, &mut host, 0.3);
    }
}
