//! Custom instrument definitions in the native host (desktop only). The
//! [`Instruments`] set validates and compiles a definition on this control
//! thread; its plan goes to the callback through the ordered command queue
//! (`CommandPort::install_plan`), which binds it to a custom bus and
//! acknowledges (`Ack::Plan`). New notes use a definition once its current
//! generation is bound; sounding notes finish on the plan they started with.
//! Retired plans come back and are dropped here (`collect`). The set is
//! owned above the device session: a host opened with it republishes every
//! definition at its own rate, so definitions survive a session reopen. The
//! website and the browser host never install custom definitions.
use super::*;
use crate::render::PlanStatus;
use note_instrument::{live::SLOTS, Family, InstrumentSet};
use std::sync::{Arc, Mutex, MutexGuard};

/// The custom instrument definitions, owned above any one device session
/// (an ordinary-thread handle; clones share one set). A host opened with it
/// ([`Host::interactive_with_instruments`]) republishes every definition and
/// changes it only through [`Host::put_instrument`] and
/// [`Host::remove_instrument`], so the set and that host's renderer agree.
/// Readers (an MCP `get_instrument`) use [`Instruments::read`] from any
/// ordinary thread. Never locked on the audio thread.
#[derive(Clone, Debug, Default)]
pub struct Instruments(Arc<Mutex<InstrumentSet>>);
impl Instruments {
    pub fn new() -> Self {
        Self::default()
    }
    /// Read the set (built-ins and custom definitions).
    pub fn read<R>(&self, read: impl FnOnce(&InstrumentSet) -> R) -> R {
        read(&self.lock())
    }
    /// A copy of the set that shares nothing with this one: another
    /// session (an offline bounce) plays it without touching this set.
    pub fn detached(&self) -> Self {
        self.detached_with(|_| true)
    }
    /// [`Self::detached`] holding only the custom definitions `keep` names
    /// (each keeps its slot and generation).
    pub fn detached_with(&self, keep: impl Fn(&str) -> bool) -> Self {
        let mut set = self.lock().clone();
        let gone: Vec<String> = set
            .entries()
            .filter_map(|entry| match entry {
                // A parked definition holds no slot: another session loads
                // it from its folder or its definition when it plays it.
                note_instrument::set::Entry::Custom(custom)
                    if !keep(custom.id()) || !custom.loaded() =>
                {
                    Some(custom.id().to_owned())
                }
                _ => None,
            })
            .collect();
        for id in gone {
            let _ = set.remove(&id);
        }
        Self(Arc::new(Mutex::new(set)))
    }
    /// Whether custom definition `id` is installed.
    pub fn has(&self, id: &str) -> bool {
        self.read(|set| set.custom(id).is_some())
    }
    /// The set itself, for tools and measurements outside the host (an
    /// example adding parked definitions). The host's own changes go
    /// through its methods.
    pub fn lock_for_tools(&self) -> MutexGuard<'_, InstrumentSet> {
        self.lock()
    }
    pub(super) fn lock(&self) -> MutexGuard<'_, InstrumentSet> {
        // The set is plain data: a panic elsewhere cannot leave it torn.
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// Whether custom definition `id` in `set` plays the bank's sample set (see
/// [`Host::custom_plays_bank`]).
pub(super) fn plays_bank(set: &InstrumentSet, id: &str) -> bool {
    (note_instrument::signature(id).is_some() || note_instrument::suite(id).is_some())
        && set.custom(id).is_some_and(|c| {
            c.compiled().family() == Family::Sampled && c.compiled().sample_zones().is_none()
        })
}

/// A refused version: id, generation, error, and the generation that
/// restored the previous version (`None`: the id was removed).
pub(super) type Refusal = (String, u64, note_dsp::Error, Option<u64>);
/// One plan slot as the host knows it: everything
/// about a slot in one place. Its facts have their own lifetimes, so they stay separate fields of
/// the one record: the renderer's latest answer, the earlier version still
/// playing while a newer one waits, that plan's chain, and the last refusal.
#[derive(Default)]
pub(super) struct Slot {
    /// The renderer's latest acknowledgment: generation and status.
    pub answer: Option<(u64, PlanStatus)>,
    /// The version the renderer starts notes from as far as its
    /// acknowledgments tell: the last one it bound while it was the set's
    /// current one, until a later version binds or the slot is removed.
    /// While a newer version waits for a bus (or was refused), notes keep
    /// starting from it; a refused replacement goes back to its source.
    pub bound: Option<BoundVersion>,
    /// The bound plan's own chain at its player controls
    /// (`super::player_controls`).
    pub chain: Option<super::player_controls::PlanChain>,
    /// The latest definition the renderer refused here: id, generation,
    /// error, and the generation that restored the previous version
    /// (`None`: there was none, so the id was removed).
    pub refused: Option<Refusal>,
}
pub(super) struct CustomHost {
    pub set: Instruments,
    /// On the heap (21 KiB): the host travels by value as it is built and
    /// handed on, and each move would otherwise cost this much stack.
    pub slots: Box<[Slot; SLOTS]>,
}
impl Default for CustomHost {
    fn default() -> Self {
        let slots: Box<[Slot]> = (0..SLOTS).map(|_| Slot::default()).collect();
        Self {
            set: Instruments::default(),
            slots: match slots.try_into() {
                Ok(slots) => slots,
                Err(_) => unreachable!("SLOTS slots"),
            },
        }
    }
}

/// A custom definition's version the renderer has bound.
#[derive(Clone, Debug)]
pub(super) struct BoundVersion {
    pub id: String,
    pub generation: u64,
    pub source: String,
    pub compiled: note_instrument::CompiledInstrument,
}
/// A custom definition whose current version is bound: its notes start.
#[derive(Clone, Debug)]
pub(super) struct PlayableCustom {
    pub id: String,
    pub slot: usize,
    pub generation: u64,
    pub compiled: note_instrument::CompiledInstrument,
}
/// Whether a choice's notes can start ([`Host::custom_note`]).
pub(super) enum CustomNote {
    /// A built-in.
    NotCustom,
    /// No definition has the id (it plays the fallback).
    Missing,
    /// A new version is published, not bound yet, and no earlier version
    /// can stand in (the renderer has not answered yet, or none was bound).
    Waiting,
    /// The current version is bound: notes start from it.
    Playable(Box<PlayableCustom>),
    /// A new version waits for a free bus (or was refused, and the earlier
    /// one is being restored): the renderer still starts this slot's notes
    /// from the earlier bound version, so player and loop notes use it.
    Previous(Box<PlayableCustom>),
}

/// What the renderer has made of a custom definition's current version
/// ([`Host::plan_outcome`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlanOutcome {
    /// New notes start from it, on this custom bus.
    Bound { bus: usize },
    /// Published, not bound yet: in the queue, or waiting for a free bus.
    Waiting,
    /// The renderer refused it. If an earlier version of the id was bound,
    /// it is installed again and plays (see [`Host::refusal`]); otherwise
    /// the host removed the definition from the set (and the slot's earlier
    /// plan from the renderer), so nothing is left half-installed. Put it
    /// again once the cause is fixed.
    Refused(note_dsp::Error),
}
impl Host {
    /// Publish every definition of the set to this session's renderer, at
    /// this session's rate (its generations unchanged). Called when a host
    /// opens with an existing set.
    pub(super) fn republish_instruments(&mut self) -> Result<()> {
        let set = self.custom.set.clone();
        let mut set = set.lock();
        let rate = f64::from(self.rate);
        // A definition that plays its folder's files (zones, impulse paths)
        // needs its recordings in this renderer: the library loads it into
        // this host again (`Host::put_library`), so it leaves the set here.
        let folder_bound: Vec<String> = set
            .entries()
            .filter_map(|entry| match entry {
                note_instrument::set::Entry::Custom(custom)
                    if custom.loaded()
                        && (custom.compiled().sample_zones().is_some()
                            || custom
                                .plan(rate, &vec![0.5; custom.compiled().noise_frames(rate)])
                                .is_err_and(|e| {
                                    matches!(
                                        e,
                                        note_instrument::SetError::Plan(
                                            note_instrument::live::PlanError::Chain(_)
                                        )
                                    )
                                })) =>
                {
                    Some(custom.id().to_owned())
                }
                _ => None,
            })
            .collect();
        for id in folder_bound {
            let _ = set.remove(&id);
            self.event(json!({"kind":"library-republish","id":id,"left":"the library installs it again with its recordings"}));
        }
        // Parked definitions stay parked: they load when used (residency.rs).
        for custom in set.entries().filter_map(|entry| match entry {
            note_instrument::set::Entry::Custom(custom) if custom.loaded() => Some(custom),
            _ => None,
        }) {
            let noise = crate::render::host_entropy(custom.compiled().noise_frames(rate))?;
            let plan = custom
                .plan(rate, &noise)
                .map_err(|e| format!("Instrument '{}': {e}", custom.id()))?;
            self.port.commands.install_plan(plan).map_err(|_| {
                format!(
                    "Control queue full; instrument '{}' was not republished.",
                    custom.id()
                )
            })?;
            self.command(json!({"intent":{"kind":"install-plan","id":custom.id(),"slot":custom.slot(),"generation":custom.generation(),"republished":true},"status":"Sent"}));
        }
        Ok(())
    }
    /// Install or replace custom definition `id` from its JSON and publish
    /// its plan. Refused (with the set's message) for built-in ids, bad or
    /// mismatched ids, invalid definitions, tonewheel definitions and a full
    /// set, and when the plan cannot be prepared or published; nothing
    /// changes then: the set records the definition only once its plan is
    /// in the renderer's queue. Notes use it once the renderer binds it
    /// ([`Self::custom_status`], [`Self::wait_bound`]).
    pub fn put_instrument(&mut self, id: &str, json: &str) -> Result<Value> {
        let set = self.custom.set.clone();
        let mut set = set.lock();
        let staged = set.stage(id, json).map_err(|e| e.to_string())?;
        let rate = f64::from(self.rate);
        let noise = crate::render::host_entropy(staged.custom().compiled().noise_frames(rate))?;
        let plan = staged.plan(rate, &noise).map_err(|e| e.to_string())?;
        self.port.collect_retired_plans();
        self.port
            .commands
            .install_plan(plan)
            .map_err(|_| "Control queue full; the definition was not published.".to_owned())?;
        let put = set.commit(staged).map_err(|e| e.to_string())?;
        drop(set);
        if let Some(slot) = put.slot {
            self.custom.slots[slot].refused = None;
        }
        self.command(json!({"intent":{"kind":"install-plan","id":id,"slot":put.slot,"generation":put.generation},"status":"Sent"}));
        Ok(
            json!({"id":id,"slot":put.slot,"generation":put.generation,"replaced":put.replaced,"cost":put.cost}),
        )
    }
    /// Remove custom definition `id`; its sounding notes finish. The set
    /// forgets it only once the removal is in the renderer's queue.
    pub fn remove_instrument(&mut self, id: &str) -> Result<()> {
        let set = self.custom.set.clone();
        let mut set = set.lock();
        let (slot, generation) = set.removal(id).map_err(|e| e.to_string())?;
        if let Some(slot) = slot {
            self.port
                .commands
                .remove_plan(slot)
                .map_err(|_| "Control queue full; the removal was not published.".to_owned())?;
        }
        set.remove(id).map_err(|e| e.to_string())?;
        drop(set);
        self.command(json!({"intent":{"kind":"remove-plan","id":id,"slot":slot,"generation":generation},"status":"Sent"}));
        Ok(())
    }
    /// The renderer's latest acknowledgment for custom definition `id`'s
    /// slot, and whether it is for the definition's current generation.
    pub fn custom_status(&self, id: &str) -> Option<(PlanStatus, bool)> {
        let (slot, generation) = self
            .custom
            .set
            .read(|set| set.custom(id).and_then(|c| Some((c.slot()?, c.generation()))))?;
        self.custom.slots[slot]
            .answer
            .map(|(g, status)| (status, g == generation))
    }
    /// The installed set (built-ins and custom definitions), shared with
    /// whoever owns it above this session.
    pub fn instruments(&self) -> &Instruments {
        &self.custom.set
    }
    /// Play one note of custom definition `id` to hear it (audition):
    /// `seconds` held, then released, on the player's destination with the
    /// current sound settings under the definition's sound defaults
    /// (`note_instrument::voice_params`) and its default macros. The
    /// monitor gate (mute) applies as to every note. Refused until the
    /// definition's current generation is bound; a sampled definition
    /// plays once its library recordings are installed with it
    /// ([`Host::put_library`]).
    pub fn audition(&mut self, id: &str, midi: f64, velocity: f64, seconds: f64) -> Result<u32> {
        if self.stopped() {
            return Err("The native music session is closed.".into());
        }
        if !midi.is_finite() || !velocity.is_finite() || !seconds.is_finite() || seconds < 0.0 {
            return Err("Audition needs a finite note, velocity and length.".into());
        }
        // An audition keeps its instrument loaded a while (residency.rs).
        if self.custom.set.read(|set| set.custom(id).is_some_and(|c| !c.loaded())) {
            self.pin_instrument(id)?;
        } else {
            self.residency_pin(id);
        }
        let choice = Choice::Custom(id.to_owned());
        let custom = match self.custom_note(&choice) {
            CustomNote::Playable(custom) => custom,
            CustomNote::Missing => {
                return Err(format!("No custom instrument has the id '{id}'."));
            }
            // An audition is of the definition just put: never the old one.
            CustomNote::Waiting | CustomNote::Previous(_) => {
                return Err(format!(
                    "Instrument '{id}' is not playing yet; its latest version is still being \
                     installed."
                ))
            }
            CustomNote::NotCustom => unreachable!("a custom choice"),
        };
        if custom.compiled.family() == Family::Sampled && !self.is_library(id) {
            return Err(
                "This sampled definition has no recordings installed; put it in the library \
                 folder (or use render_phrase)."
                    .into(),
            );
        }
        if !self.voice_capacity_available() {
            return Err("No voice is free for the audition.".into());
        }
        let at = self.live_start();
        let sound = self.sound;
        let params = note_instrument::voice_params(
            &custom.compiled,
            GlassParams {
                midi,
                velocity,
                start_time: at,
                release: sound.release,
                brightness: sound.brightness,
                volume: 1.0,
                attack: sound.attack,
            },
            note_instrument::SoundOverrides::default(),
        );
        if let Some(reason) = self.custom_refusal(&custom, &params, bus::Owner::Player) {
            return Err(format!(
                "Instrument '{id}' cannot play this note: {reason}."
            ));
        }
        let voice_id = self.start_custom_voice(&custom, params, bus::Owner::Player)?;
        self.voice_command(
            voice_id,
            voice::Command::Release {
                at: Some(at + seconds),
            },
        )?;
        Ok(voice_id)
    }
    /// Whether `choice` is a custom definition and whether its notes can
    /// start now.
    pub(super) fn custom_note(&self, choice: &Choice) -> CustomNote {
        let Choice::Custom(id) = choice else {
            return CustomNote::NotCustom;
        };
        let Some((slot, generation, compiled)) = self.custom.set.read(|set| {
            set.custom(id)
                .map(|c| (c.slot(), c.generation(), c.compiled().clone()))
        }) else {
            return CustomNote::Missing;
        };
        // Parked: it loads once something uses it (residency.rs); its notes
        // wait for that, never another instrument's sound.
        let Some(slot) = slot else {
            return CustomNote::Waiting;
        };
        match self.custom.slots[slot].answer {
            Some((g, PlanStatus::Bound { .. })) if g == generation => {
                CustomNote::Playable(Box::new(PlayableCustom {
                    id: id.clone(),
                    slot,
                    generation,
                    compiled,
                }))
            }
            // The renderer answered for a newer version and kept the earlier
            // one bound (no bus was free, or it refused the newer one).
            Some((_, PlanStatus::Pending | PlanStatus::Refused(_))) => {
                match &self.custom.slots[slot].bound {
                    Some(bound) if bound.id == *id && bound.generation < generation => {
                        CustomNote::Previous(Box::new(PlayableCustom {
                            id: id.clone(),
                            slot,
                            generation: bound.generation,
                            compiled: bound.compiled.clone(),
                        }))
                    }
                    _ => CustomNote::Waiting,
                }
            }
            _ => CustomNote::Waiting,
        }
    }
    /// The voice parameters a note of a custom choice plays with: the
    /// sound the app keeps for it (seeded from the definition's defaults).
    pub(super) fn custom_params(
        &self,
        choice: &Choice,
        midi: f64,
        velocity: f64,
        at: f64,
        owner: bus::Owner,
    ) -> GlassParams {
        // The bass's own copy of an instrument plays with that one's settings.
        let sound = match self.bass_copies().filter(|_| owner == bus::Owner::Bass) {
            Some(stock) => self.sound_for_choice(&Choice::Custom(stock.to_owned())),
            None => self.sound_for_choice(choice),
        };
        let volume = if owner == bus::Owner::Demo {
            self.accompaniment_volume
        } else {
            1.0
        };
        note_sound_core::note_params(sound.into(), midi, velocity, at, volume)
    }
    /// Why a note of a playable custom definition cannot start (a key no
    /// zone covers, a note its expressions refuse), checked before any
    /// voice is reserved.
    pub(super) fn custom_refusal(
        &self,
        custom: &PlayableCustom,
        params: &GlassParams,
        owner: bus::Owner,
    ) -> Option<String> {
        let controls = self.custom_controls(&custom.id, &custom.compiled, owner);
        let rate = f64::from(self.rate);
        if let Err(error) = custom
            .compiled
            .voice_envelope(rate, params, &controls, false)
        {
            return Some(error.to_string());
        }
        if custom.compiled.family() == Family::Sampled {
            let plan = match custom.compiled.sampled_profile(rate, params, &controls) {
                Ok(profile) => profile.plan,
                Err(_) => return Some("no sample zone covers this key".into()),
            };
            // A bundled instrument over the bank's set loads its
            // recordings as the Piano does; nothing else may use the set.
            if !self.custom_plays_bank(&custom.id)
                && self
                    .library_bindings(&custom.id, custom.generation, &plan)
                    .is_none()
            {
                return Some("its recordings are not installed".into());
            }
        }
        None
    }
    /// [`Self::custom_refusal`] for a bus note: `None` for built-ins and for
    /// custom definitions that are not installed (they play the fallback).
    pub(super) fn custom_note_refusal(&mut self, note: &bus::Note) -> Result<Option<String>> {
        let choice = self.instrument_for(note.owner)?;
        Ok(match self.custom_note(&choice) {
            CustomNote::NotCustom | CustomNote::Missing => None,
            CustomNote::Waiting => Some("its new version is still being installed".into()),
            CustomNote::Playable(custom) | CustomNote::Previous(custom) => {
                let params =
                    self.custom_params(&choice, note.midi, note.velocity, self.now(), note.owner);
                self.custom_refusal(&custom, &params, note.owner)
            }
        })
    }
    /// Start one bus note of a playable custom definition.
    pub(super) fn build_custom_voice(
        &mut self,
        custom: Box<PlayableCustom>,
        midi: f64,
        velocity: f64,
        at: f64,
        owner: bus::Owner,
    ) -> Result<u32> {
        let choice = Choice::Custom(custom.id.clone());
        let params = self.custom_params(&choice, midi, velocity, at, owner);
        // Mono (legato): a note played while one of this instrument's is
        // held on the same destination takes that voice over: it slides to
        // the new key, its envelopes running on, and releases with the
        // last key it plays. A note after a full release starts fresh. The
        // mode is the new note's (its controls now), so moving Glide never
        // cuts a note that is sounding; it applies from the next note.
        let controls = self.custom_controls(&custom.id, &custom.compiled, owner);
        let destination = self.voice_destination(owner);
        let mono = custom
            .compiled
            .mono(f64::from(self.rate), &params, &controls)
            .unwrap_or(false);
        if mono {
            let voices = &self.voices;
            let held = self.mono_voices.held(&custom.id, destination, |id| {
                voices
                    .get(id)
                    .is_some_and(|v| !v.state().released && !v.state().ended)
            });
            if let Some(held) = held {
                let token = self
                    .voices
                    .get(held)
                    .map(|v| v.token())
                    .ok_or("The held voice has gone.")?;
                self.port
                    .commands
                    .legato(token, midi, controls)
                    .map_err(|_| "Control queue full; the note was not played.".to_owned())?;
                self.mono_voices.press(held, midi);
                return Ok(held);
            }
        }
        let id = self.start_custom_voice(&custom, params, owner)?;
        if mono {
            self.mono_voices.start(note_sound_core::MonoVoice::new(
                id,
                custom.id.clone(),
                destination,
                owner,
                midi,
            ));
        }
        Ok(id)
    }
    /// A key of mono voice `id` came up (`lifted`, `None` for a release
    /// that is not a key's). Whether the voice plays on: true when another
    /// of its keys is still down (and, if the lifted key was sounding, the
    /// voice slides back to the most recent one still down); false when it
    /// should release (its last key, any other release, or not mono).
    pub(super) fn mono_key_up(&mut self, id: u32, lifted: Option<f64>) -> Result<bool> {
        let (midi, instrument, owner) = match self.mono_voices.key_up(id, lifted) {
            note_sound_core::KeyUp::Release => return Ok(false),
            note_sound_core::KeyUp::PlayOn => return Ok(true),
            note_sound_core::KeyUp::Slide {
                midi,
                instrument,
                owner,
            } => (midi, instrument, owner),
        };
        let compiled = self
            .custom
            .set
            .read(|set| set.custom(&instrument).map(|c| c.compiled().clone()));
        let token = self.voices.get(id).map(|v| v.token());
        if let (Some(compiled), Some(token)) = (compiled, token) {
            let controls = self.custom_controls(&instrument, &compiled, owner);
            self.port
                .commands
                .legato(token, midi, controls)
                .map_err(|_| "Control queue full; the held key was not resumed.".to_owned())?;
        }
        Ok(true)
    }
    /// Reserve, construct and initialize a custom voice; a sampled voice's
    /// recordings attach in the same command order.
    fn start_custom_voice(
        &mut self,
        custom: &PlayableCustom,
        params: GlassParams,
        owner: bus::Owner,
    ) -> Result<u32> {
        let controls = self.custom_controls(&custom.id, &custom.compiled, owner);
        // File zones attach their library recordings now; a definition over
        // the bank's set loads them through the piano host after the start.
        let bank_plan = if self.custom_plays_bank(&custom.id) {
            Some(
                custom
                    .compiled
                    .sampled_profile(f64::from(self.rate), &params, &controls)
                    .map_err(|e| e.to_string())?
                    .plan,
            )
        } else {
            None
        };
        let bindings = if custom.compiled.family() == Family::Sampled && bank_plan.is_none() {
            let plan = custom
                .compiled
                .sampled_profile(f64::from(self.rate), &params, &controls)
                .map_err(|e| e.to_string())?
                .plan;
            Some(
                self.library_bindings(&custom.id, custom.generation, &plan)
                    .ok_or("The instrument's recordings are not installed.")?,
            )
        } else {
            None
        };
        let reservation = self.voices.reserve().map_err(|e| e.to_string())?;
        let voice_id = reservation.id();
        let token = reservation.token();
        let route = self.voice_destination(owner);
        let (logical, construction) = match LogicalVoice::prepare_custom(
            self.rate,
            token,
            &custom.compiled,
            &controls,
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
        let mask = logical.prepared_mask();
        self.voices
            .commit(reservation, logical)
            .map_err(|e| e.to_string())?;
        self.voice_command(voice_id, voice::Command::Initialize)?;
        if let Some(bindings) = bindings {
            let semitones = self
                .voices
                .get(voice_id)
                .and_then(|v| v.state().pitch_bend)
                .unwrap_or(0.0);
            self.send(Message {
                token,
                control: Control::AttachPiano {
                    bindings,
                    semitones,
                },
            })?;
            self.voices
                .attach_prepared_sources(voice_id, mask)
                .map_err(|e| e.to_string())?;
        }
        if let Some(plan) = bank_plan {
            self.request_piano_plan(voice_id, plan, mask)?;
        }
        Ok(voice_id)
    }
    /// Legacy definitions may use an explicitly supplied external bank.
    /// Library instruments use their own file zones.
    pub(super) fn custom_plays_bank(&self, id: &str) -> bool {
        self.custom.set.read(|set| plays_bank(set, id))
    }
    /// The renderer acknowledged a plan publication, removal or binding.
    pub(super) fn plan_acknowledged(
        &mut self,
        slot: usize,
        generation: u64,
        status: PlanStatus,
        frame: u64,
    ) {
        if let Some(entry) = self.custom.slots.get_mut(slot).map(|s| &mut s.answer) {
            if status != PlanStatus::Removed || entry.is_some_and(|(g, _)| g == generation) {
                *entry = Some((generation, status));
            }
        }
        self.command(json!({"intent":{"kind":"plan","slot":slot,"generation":generation},"appliedFrame":frame,"status":format!("{status:?}")}));
        // The renderer no longer starts notes from an earlier bound version
        // once the slot is removed or a later version binds.
        if let Some(bound) = self.custom.slots.get_mut(slot).map(|s| &mut s.bound) {
            let gone = match status {
                PlanStatus::Removed => bound.as_ref().is_some_and(|b| b.generation == generation),
                PlanStatus::Bound { .. } => {
                    bound.as_ref().is_some_and(|b| b.generation < generation)
                }
                _ => false,
            };
            if gone {
                *bound = None;
            }
        }
        // Library versions keep their recordings' lifetimes (and restore
        // themselves when refused).
        if self.library_plan_acknowledged(slot, generation, &status) {
            return;
        }
        let current = self.custom.set.read(|set| {
            set.entries().find_map(|entry| match entry {
                note_instrument::set::Entry::Custom(c)
                    if c.slot() == Some(slot) && c.generation() == generation =>
                {
                    Some((
                        c.id().to_owned(),
                        c.source().to_owned(),
                        c.compiled().clone(),
                    ))
                }
                _ => None,
            })
        });
        let Some((id, source, compiled)) = current else {
            return;
        };
        match status {
            PlanStatus::Bound { .. } => {
                self.custom.slots[slot].bound = Some(BoundVersion {
                    id,
                    generation,
                    source,
                    compiled,
                });
            }
            PlanStatus::Refused(error) => {
                // A refused current version must not stay current: the set
                // would name a definition that never plays. Go back to the
                // last version the renderer bound for this id (it keeps
                // playing), else remove it from the set and the renderer.
                // A refused restoration is removed, never restored again.
                let restoring = self.custom.slots[slot]
                    .refused
                    .as_ref()
                    .is_some_and(|(_, _, _, restored)| *restored == Some(generation));
                let previous = self.custom.slots[slot]
                    .bound
                    .as_ref()
                    .filter(|b| b.id == id && b.generation < generation && !restoring)
                    .map(|b| b.source.clone());
                let restored = previous.and_then(|source| {
                    self.put_instrument(&id, &source)
                        .ok()
                        .and_then(|put| put["generation"].as_u64())
                });
                let removed = restored.is_none() && self.remove_instrument(&id).is_ok();
                self.event(json!({"kind":"plan-refused","id":id,"slot":slot,"generation":generation,"error":error.to_string(),"restored":restored,"removed":removed}));
                if restored.is_some() || removed {
                    self.custom.slots[slot].refused = Some((id, generation, error, restored));
                }
            }
            _ => {}
        }
    }
    /// The latest refusal of custom definition `id`: the refused
    /// generation, the renderer's error, and the generation that restored
    /// the previous version (`None`: the id was removed).
    pub fn refusal(&self, id: &str) -> Option<(u64, note_dsp::Error, Option<u64>)> {
        self.custom
            .slots
            .iter()
            .filter_map(|slot| slot.refused.as_ref())
            .find(|(refused, ..)| refused == id)
            .map(|(_, generation, error, restored)| (*generation, *error, *restored))
    }
    /// What the renderer has made of custom definition `id`'s current
    /// version, from the acknowledgments collected so far (non-blocking).
    /// `None` for an id with no definition and no refusal.
    pub fn plan_outcome(&self, id: &str) -> Option<PlanOutcome> {
        if let Some((status, current)) = self.custom_status(id) {
            return Some(match status {
                PlanStatus::Bound { bus } if current => PlanOutcome::Bound { bus },
                PlanStatus::Refused(error) if current => PlanOutcome::Refused(error),
                _ => PlanOutcome::Waiting,
            });
        }
        if self.instruments().read(|set| set.custom(id).is_some()) {
            return Some(PlanOutcome::Waiting);
        }
        self.refusal(id)
            .map(|(_, error, _)| PlanOutcome::Refused(error))
    }
    /// After [`Self::put_instrument`]: collect the renderer's
    /// acknowledgments until custom definition `id`'s current version is
    /// bound (its bus) or refused, for at most `timeout`. The renderer runs
    /// on the device's own thread; this control thread does nothing else
    /// meanwhile, so keep `timeout` short (tens of milliseconds bind a plan
    /// unless every custom bus is still sounding). Errors say why: refused
    /// (the previous version restored, or the definition removed when there
    /// was none), still waiting at the timeout, unknown
    /// id, or a renderer fault.
    pub fn wait_bound(&mut self, id: &str, timeout: std::time::Duration) -> Result<usize> {
        let deadline = std::time::Instant::now() + timeout;
        let asked = self
            .instruments()
            .read(|set| set.custom(id).map(|c| c.generation()));
        loop {
            self.collect()?;
            let fault = self.port.shared.fault.load(Ordering::Acquire);
            if fault != 0 {
                return Err(format!("The renderer faulted (code {fault})."));
            }
            // The version asked about was refused and the previous one
            // restored: the put failed, though the id still plays.
            if let Some((generation, error, Some(_))) = self.refusal(id) {
                if asked.is_some_and(|asked| asked <= generation) {
                    return Err(format!(
                        "The renderer refused instrument '{id}' ({error}); its previous version \
                         still plays."
                    ));
                }
            }
            match self.plan_outcome(id) {
                Some(PlanOutcome::Bound { bus }) => return Ok(bus),
                Some(PlanOutcome::Refused(error)) => {
                    return Err(format!(
                        "The renderer refused instrument '{id}' ({error}); it was removed."
                    ))
                }
                None => return Err(format!("No custom instrument has the id '{id}'.")),
                Some(PlanOutcome::Waiting) => {}
            }
            if std::time::Instant::now() >= deadline {
                return Err(format!(
                    "Instrument '{id}' is not bound yet (every custom bus is still sounding, or \
                     the audio device is not running); its notes start once it is."
                ));
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::{Renderer, BLOCK};
    use serde_json::Value as Json;
    fn definition(base: &str, id: &str, edit: impl FnOnce(&mut Json)) -> String {
        let mut value: Json =
            serde_json::from_str(note_instrument::bundled(base).unwrap()).unwrap();
        value["id"] = id.into();
        edit(&mut value);
        value.to_string()
    }
    fn step(r: &mut Renderer, h: &mut Host, blocks: usize) -> f32 {
        let mut peak = 0.0f32;
        for _ in 0..blocks {
            r.output(&mut [0.0; BLOCK * 2], 2, false);
            while let Ok(pcm) = h.port.capture.pop() {
                peak = pcm.left[..pcm.len].iter().fold(peak, |p, v| p.max(v.abs()));
            }
            h.pump(h.now()).unwrap();
        }
        peak
    }
    #[test]
    fn custom_definitions_install_audition_swap_and_remove_through_the_native_host() {
        let (mut r, p) = Renderer::new(48000).unwrap();
        let mut h = Host::interactive(p, 48000, None).unwrap();
        // Refusals change nothing.
        let glass = definition("glass", "glass", |_| {});
        assert!(h
            .put_instrument("glass", &glass)
            .unwrap_err()
            .contains("built-in"));
        let organ = definition("organ", "my-organ", |_| {});
        assert!(h
            .put_instrument("my-organ", &organ)
            .unwrap_err()
            .contains("tonewheel"));
        assert!(h.audition("nobody", 60.0, 0.8, 0.2).is_err());

        let first = h
            .put_instrument("my-ep", &definition("rhodes", "my-ep", |_| {}))
            .unwrap();
        assert_eq!(first["replaced"], false);
        step(&mut r, &mut h, 2);
        let (status, current) = h.custom_status("my-ep").unwrap();
        assert!(current && matches!(status, PlanStatus::Bound { .. }));
        let PlanStatus::Bound { bus: first_bus } = status else {
            unreachable!()
        };
        let id = h.audition("my-ep", 60.0, 0.9, 0.4).unwrap();
        assert!(step(&mut r, &mut h, 40) > 1e-3, "the audition sounds");
        // Replace while the first note rings: the new version binds on
        // another bus and the next note uses it.
        let second = h
            .put_instrument(
                "my-ep",
                &definition("rhodes", "my-ep", |d| {
                    d["voice"]["sources"][3]["burst"]["seconds"] = 0.04.into();
                }),
            )
            .unwrap();
        assert_eq!(second["replaced"], true);
        assert_eq!(second["slot"], first["slot"]);
        // Until the renderer binds it, auditions of the new version wait.
        assert!(h.audition("my-ep", 64.0, 0.9, 0.2).is_err());
        step(&mut r, &mut h, 2);
        let (status, current) = h.custom_status("my-ep").unwrap();
        let PlanStatus::Bound { bus: second_bus } = status else {
            panic!("{status:?}")
        };
        assert!(current && second_bus != first_bus);
        h.audition("my-ep", 64.0, 0.9, 0.2).unwrap();
        assert!(step(&mut r, &mut h, 200) > 1e-3);
        assert!(h.voices.get(id).is_none_or(|v| v.state().released));
        h.remove_instrument("my-ep").unwrap();
        step(&mut r, &mut h, 2);
        assert!(h.custom_status("my-ep").is_none());
        assert!(h.remove_instrument("my-ep").is_err());
        assert_eq!(h.port.shared.fault.load(Ordering::Acquire), 0);
        let starts = h
            .commands
            .iter()
            .filter(|row| row["intent"]["kind"] == "start-custom")
            .collect::<Vec<_>>();
        assert_eq!(starts.len(), 2);
        assert!(starts.iter().all(|row| row["status"] == "Ok"));
    }
    #[test]
    fn a_new_version_waiting_for_a_bus_leaves_the_bound_version_playing() {
        let (mut r, p) = Renderer::new(48000).unwrap();
        let mut h = Host::interactive(p, 48000, None).unwrap();
        let version = |k: usize| {
            definition("rhodes", "my-ep", |d| {
                d["voice"]["sources"][3]["burst"]["seconds"] = (0.02 + 0.001 * k as f64).into();
            })
        };
        h.put_instrument("my-ep", &version(0)).unwrap();
        step(&mut r, &mut h, 2);
        h.select_instrument(Choice::Custom("my-ep".into())).unwrap();
        // Hold a note on each version as the next replaces it, until every
        // custom bus is still sounding and a new version has to wait.
        let mut k = 0;
        let waiting = loop {
            h.player_on_normalized(48 + k as u8, 0.8).unwrap();
            k += 1;
            assert!(
                k <= note_dsp::instrument::CUSTOM_BUSES + 1,
                "a version should wait"
            );
            let put = h.put_instrument("my-ep", &version(k)).unwrap();
            step(&mut r, &mut h, 2);
            if matches!(h.custom_status("my-ep"), Some((PlanStatus::Pending, true))) {
                break put["generation"].as_u64().unwrap();
            }
        };
        assert_eq!(h.plan_outcome("my-ep"), Some(PlanOutcome::Waiting));
        let held = h.snapshot().held;
        let refused = h.refused_voice_starts;
        // A key played now sounds, from the version still bound.
        h.player_on_normalized(84, 0.8).unwrap();
        assert_eq!(h.refused_voice_starts, refused, "the note is not refused");
        assert_eq!(h.snapshot().held, held + 1);
        step(&mut r, &mut h, 2);
        let start = h
            .commands
            .iter()
            .rev()
            .find(|row| row["intent"]["kind"] == "start-custom")
            .unwrap();
        assert_eq!(start["status"], "Ok", "the renderer started it: {start}");
        assert!(start["intent"]["generation"].as_u64().unwrap() < waiting);
        // An audition is of the version just put: it still waits.
        assert!(h.audition("my-ep", 72.0, 0.8, 0.1).is_err());
        h.release_player().unwrap();
        assert_eq!(h.port.shared.fault.load(Ordering::Acquire), 0);
    }
    #[test]
    fn a_publication_that_fails_leaves_the_set_exactly_as_it_was() {
        let (mut r, p) = Renderer::new(48000).unwrap();
        let mut h = Host::interactive(p, 48000, None).unwrap();
        let first = definition("rhodes", "my-ep", |_| {});
        h.put_instrument("my-ep", &first).unwrap();
        step(&mut r, &mut h, 2);
        let snapshot = |h: &Host| {
            h.instruments().read(|set| {
                set.entries()
                    .map(|e| (e.id().to_owned(), e.source().to_owned()))
                    .collect::<Vec<_>>()
            })
        };
        let before = snapshot(&h);
        let generation = h
            .instruments()
            .read(|set| set.custom("my-ep").unwrap().generation());
        // Fill the ordered command queue so the next publication fails.
        while h
            .port
            .commands
            .mixer(crate::render::MixerControl::Warm(Instrument::Glass))
            .is_ok()
        {}
        let second = definition("rhodes", "my-ep", |d| {
            d["voice"]["sources"][3]["burst"]["seconds"] = 0.04.into();
        });
        assert!(h
            .put_instrument("my-ep", &second)
            .unwrap_err()
            .contains("queue full"));
        assert!(h
            .put_instrument("other", &definition("glass", "other", |_| {}))
            .unwrap_err()
            .contains("queue full"));
        assert!(h
            .remove_instrument("my-ep")
            .unwrap_err()
            .contains("queue full"));
        assert_eq!(snapshot(&h), before);
        h.instruments().read(|set| {
            assert_eq!(set.get("my-ep").unwrap().source(), first);
            assert_eq!(set.custom("my-ep").unwrap().generation(), generation);
            assert!(set.custom("other").is_none());
        });
        let (status, current) = h.custom_status("my-ep").unwrap();
        assert!(current && matches!(status, PlanStatus::Bound { .. }));
        // Nothing is stuck: once the queue drains, the same calls land.
        step(&mut r, &mut h, 2);
        let put = h.put_instrument("my-ep", &second).unwrap();
        assert_eq!(put["generation"], generation + 1);
        step(&mut r, &mut h, 2);
        let (status, current) = h.custom_status("my-ep").unwrap();
        assert!(current && matches!(status, PlanStatus::Bound { .. }));
        h.remove_instrument("my-ep").unwrap();
        assert!(h.instruments().read(|set| set.custom("my-ep").is_none()));
        assert_eq!(h.port.shared.fault.load(Ordering::Acquire), 0);
    }
    #[test]
    fn definitions_survive_a_session_reopen_at_another_rate() {
        let instruments = Instruments::new();
        let (mut r, p) = Renderer::new(48000).unwrap();
        let mut h =
            Host::interactive_with_instruments(p, 48000, None, instruments.clone()).unwrap();
        h.put_instrument("my-ep", &definition("rhodes", "my-ep", |_| {}))
            .unwrap();
        h.put_instrument("pad", &definition("glass", "pad", |_| {}))
            .unwrap();
        step(&mut r, &mut h, 2);
        let before = instruments.read(|set| {
            set.entries()
                .filter(|e| !e.builtin())
                .map(|e| (e.id().to_owned(), e.source().to_owned()))
                .collect::<Vec<_>>()
        });
        let generations =
            |set: &InstrumentSet| ["my-ep", "pad"].map(|id| set.custom(id).unwrap().generation());
        let first = instruments.read(generations);
        drop((r, h));
        // A new session at another rate gets the same definitions.
        let (mut r, p) = Renderer::new(44100).unwrap();
        let mut h =
            Host::interactive_with_instruments(p, 44100, None, instruments.clone()).unwrap();
        step(&mut r, &mut h, 2);
        for id in ["my-ep", "pad"] {
            let (status, current) = h.custom_status(id).unwrap();
            assert!(
                current && matches!(status, PlanStatus::Bound { .. }),
                "{id}: {status:?}"
            );
        }
        assert_eq!(instruments.read(generations), first);
        assert_eq!(
            instruments.read(|set| {
                set.entries()
                    .filter(|e| !e.builtin())
                    .map(|e| (e.id().to_owned(), e.source().to_owned()))
                    .collect::<Vec<_>>()
            }),
            before
        );
        h.audition("my-ep", 60.0, 0.9, 0.3).unwrap();
        assert!(step(&mut r, &mut h, 40) > 1e-3, "it plays at 44.1 kHz");
        // A change in this session reaches the set too.
        h.remove_instrument("pad").unwrap();
        assert!(instruments.read(|set| set.custom("pad").is_none()));
        assert_eq!(h.port.shared.fault.load(Ordering::Acquire), 0);
    }
    #[test]
    fn the_outcome_of_a_put_is_known_and_a_refusal_leaves_nothing_half_installed() {
        use std::time::Duration;
        let (mut r, p) = Renderer::new(48000).unwrap();
        let mut h = Host::interactive(p, 48000, None).unwrap();
        assert!(h.wait_bound("nobody", Duration::ZERO).is_err());
        h.put_instrument("pad", &definition("glass", "pad", |_| {}))
            .unwrap();
        assert_eq!(h.plan_outcome("pad"), Some(PlanOutcome::Waiting));
        assert!(h
            .wait_bound("pad", Duration::ZERO)
            .unwrap_err()
            .contains("not bound yet"));
        step(&mut r, &mut h, 1);
        let bus = h.wait_bound("pad", Duration::ZERO).unwrap();
        assert_eq!(h.plan_outcome("pad"), Some(PlanOutcome::Bound { bus }));
        // A replacement the renderer refuses (published at another rate,
        // as a broken host would): the host goes back to the version the
        // renderer bound, which keeps playing, and reports the refusal.
        let first = h
            .instruments()
            .read(|set| set.get("pad").unwrap().source().to_owned());
        let replacement = definition("glass", "pad", |d| d["name"] = "Pad two".into());
        let refused_generation = {
            let set = h.custom.set.clone();
            let mut set = set.lock();
            let staged = set.stage("pad", &replacement).unwrap();
            h.port
                .commands
                .install_plan(staged.plan(44100.0, &[]).unwrap())
                .unwrap();
            set.commit(staged).unwrap().generation
        };
        // The renderer answers; whoever put the replacement hears that it
        // was refused and that the previous version still plays.
        for _ in 0..2 {
            r.output(&mut [0.0; BLOCK * 2], 2, false);
            while h.port.capture.pop().is_ok() {}
        }
        let asked = h.wait_bound("pad", Duration::ZERO).unwrap_err();
        assert!(
            asked.contains("refused") && asked.contains("previous version still plays"),
            "{asked}"
        );
        step(&mut r, &mut h, 2);
        let (generation, _, restored) = h.refusal("pad").unwrap();
        assert_eq!(generation, refused_generation);
        let restored = restored.expect("the previous version is restored");
        assert!(restored > refused_generation);
        h.instruments().read(|set| {
            let pad = set.custom("pad").unwrap();
            assert_eq!(pad.source(), first, "the previous good version is current");
            assert_eq!(pad.generation(), restored);
        });
        step(&mut r, &mut h, 2);
        h.wait_bound("pad", Duration::ZERO).unwrap();
        h.audition("pad", 60.0, 0.8, 0.1).unwrap();
        assert!(
            step(&mut r, &mut h, 20) > 1e-3,
            "the previous version plays"
        );
        // A first version the renderer refuses has nothing to go back to: it
        // is removed, and nothing is left half-installed.
        {
            let set = h.custom.set.clone();
            let mut set = set.lock();
            let staged = set
                .stage("lone", &definition("glass", "lone", |_| {}))
                .unwrap();
            h.port
                .commands
                .install_plan(staged.plan(44100.0, &[]).unwrap())
                .unwrap();
            set.commit(staged).unwrap();
        }
        step(&mut r, &mut h, 2);
        let refused = h.wait_bound("lone", Duration::ZERO).unwrap_err();
        assert!(refused.contains("refused"), "{refused}");
        assert!(matches!(
            h.plan_outcome("lone"),
            Some(PlanOutcome::Refused(_))
        ));
        assert_eq!(h.refusal("lone").unwrap().2, None);
        assert!(h.instruments().read(|set| set.custom("lone").is_none()));
        assert!(h.audition("lone", 60.0, 0.8, 0.1).is_err());
        step(&mut r, &mut h, 2);
        assert!(h
            .commands
            .iter()
            .any(|row| row["intent"]["kind"] == "remove-plan"));
        // Not stuck: the same id installs again and binds.
        h.put_instrument("lone", &definition("glass", "lone", |_| {}))
            .unwrap();
        step(&mut r, &mut h, 1);
        h.wait_bound("lone", Duration::ZERO).unwrap();
        h.audition("lone", 60.0, 0.8, 0.1).unwrap();
        assert_eq!(h.port.shared.fault.load(Ordering::Acquire), 0);
    }
}
