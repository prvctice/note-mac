//! Custom instrument definitions on the shared renderer (desktop live swap).
//! The control side compiles a definition into a `note_instrument::Plan` on an
//! ordinary thread and publishes the boxed plan through the ordered command
//! queue; the callback binds it to a custom bus (`note_instrument::live`),
//! configures that mixer bus and acknowledges. A custom bus whose plan was
//! replaced or removed stops running in the mixer once the plan layer frees
//! it (its notes ended and its tail is silent). Replaced plans and drained
//! bursts come back through a bounded return queue that the control side
//! empties and drops ([`Port::collect_retired_plans`]). The callback only
//! moves boxes: nothing is allocated, freed, locked or awaited there.
use super::*;
use note_instrument::live::{Outcome, Retired, INSTALL_OUTCOMES, POLL_OUTCOMES};
use note_instrument::Plan;

/// The frame a voice starting at `time` sounds from (the engine's
/// scheduled-source rounding).
pub(super) fn onset_frame(time: f64, rate: f64) -> u64 {
    ((time * rate * 1024.0).round() / 1024.0).ceil() as u64
}

/// A track's sound slot as the host publishes it
/// ([`CommandPort::set_track_sound`]).
#[derive(Debug)]
pub struct TrackSound {
    /// The slot's processing ahead of the chain: the track's instrument's
    /// bus head when its voices play here, else unity
    /// (`mixer::input_profile`).
    pub profile: note_dsp::instrument::BusProfile,
    /// The track's built-in voices play through the slot instead of their
    /// instrument's shared bus (a MIDI track with a sound).
    pub voices: bool,
    /// With `voices`: the slot's bus starts running with the first voice
    /// that plays through it, not now. A track that plays its instrument
    /// through its own copy of the instrument's bus (another track holds
    /// the shared one) adds nothing to the mix until it plays: an empty
    /// track's chain never runs, so its noise floor never sounds. The
    /// host settles such a chain before publishing it.
    pub wake_on_voice: bool,
    /// The chain's layout (the host's generation of its parameter list):
    /// `MixerControl::TrackParams` batches for another layout are `Stale`.
    pub layout: u64,
    pub chain: Option<Box<note_dsp::chain::Chain>>,
}

/// Capacity of the retired-plan return queue.
pub(super) const PLAN_RETURNS: usize = 4 * POLL_OUTCOMES;

/// What a plan publication or removal did, as the callback acknowledges it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlanStatus {
    /// New notes of the slot start from this generation, on `bus`.
    Bound { bus: usize },
    /// Every custom bus is still sounding or draining; the plan binds as soon
    /// as one is free (a later `Bound`). Notes for it are refused until then.
    Pending,
    /// The slot has no plan; its sounding notes finish.
    Removed,
    /// Not installed (wrong rate or slot, or a burst the engine cannot play).
    Refused(note_dsp::Error),
}

impl CommandPort {
    /// Publish a compiled plan (built on this ordinary thread) for the audio
    /// thread, in command order: notes queued after it start from it once it
    /// is bound (`Ack::Plan`). A full queue hands the plan back.
    pub fn install_plan(&mut self, plan: Box<Plan>) -> Result<(), Box<Plan>> {
        match self.queue.push(Packet::Plan(plan)) {
            Ok(()) => Ok(()),
            Err(rtrb::PushError::Full(Packet::Plan(plan))) => Err(plan),
            Err(_) => unreachable!("plan packet identity"),
        }
    }
    /// Remove a slot's plan, in command order.
    pub fn remove_plan(&mut self, slot: usize) -> Result<(), usize> {
        self.queue.push(Packet::RemovePlan(slot)).map_err(|_| slot)
    }
    /// Publish a song environment (prepared at the renderer's rate on this
    /// ordinary thread) that replaces the room for every bus without its
    /// own environment; `None` restores the room. Acknowledged as
    /// `Ack::Mixer { control: MixerControl::Environment, .. }`; the old one
    /// comes back through `Port::collect_retired_plans`. A full queue hands
    /// it back.
    /// Set (or with `None` clear) audio track `track`'s attitude chain,
    /// prepared at the renderer's rate on this ordinary thread: its sound
    /// slot with the unity input processing and no voices
    /// ([`Self::set_track_sound`]).
    pub fn set_input_chain(
        &mut self,
        track: usize,
        layout: u64,
        chain: Option<Box<note_dsp::chain::Chain>>,
    ) -> Result<(), Option<Box<note_dsp::chain::Chain>>> {
        self.set_track_sound(
            track,
            TrackSound {
                profile: super::mixer::input_profile(),
                voices: false,
                wake_on_voice: false,
                layout,
                chain,
            },
        )
    }
    /// Give track `track` its sound slot (its input bus), in command order:
    /// the slot's processing (an instrument's calibrated bus head for a MIDI
    /// track, unity for an audio track), its chain (prepared at the
    /// renderer's rate on this ordinary thread) and whether the track's
    /// built-in voices play through it. Live: sounding notes and tails are
    /// never cut. The old processing crossfades into the new and its chain
    /// rings out its tail (`note_dsp::mixer::Mixer::set_sound`); notes
    /// sounding at the change finish on the route they started on, new
    /// notes take the new one. Acknowledged as `Ack::Mixer { control:
    /// MixerControl::InputChain .. }`; the old chain comes back through
    /// `Port::collect_retired_plans` once it has rung out. A full queue
    /// hands the chain back.
    pub fn set_track_sound(
        &mut self,
        track: usize,
        sound: TrackSound,
    ) -> Result<(), Option<Box<note_dsp::chain::Chain>>> {
        match self.queue.push(Packet::TrackSound(track, sound)) {
            Ok(()) => Ok(()),
            Err(rtrb::PushError::Full(Packet::TrackSound(_, sound))) => Err(sound.chain),
            Err(_) => unreachable!("track sound packet identity"),
        }
    }
    /// Publish the song environment as `layout` (the host's generation of
    /// its parameter list; `MixerControl::EnvironmentParams` batches for
    /// another are `Stale`). Live: the old one crossfades out and rings
    /// out its tail before it comes back for retirement.
    pub fn set_environment(
        &mut self,
        layout: u64,
        chain: Option<Box<note_dsp::chain::Chain>>,
    ) -> Result<(), Option<Box<note_dsp::chain::Chain>>> {
        match self.queue.push(Packet::Environment(layout, chain)) {
            Ok(()) => Ok(()),
            Err(rtrb::PushError::Full(Packet::Environment(_, chain))) => Err(chain),
            Err(_) => unreachable!("environment packet identity"),
        }
    }
}
impl Port {
    /// Drop every plan and burst the callback has retired, on this ordinary
    /// thread; returns how many. A host calls it regularly: the callback
    /// defers plan packets and bus draining while the queue is full.
    pub fn collect_retired_plans(&mut self) -> usize {
        let mut count = 0;
        while let Ok(retired) = self.plan_returns.pop() {
            drop(retired);
            count += 1;
        }
        count
    }
}
impl Renderer {
    /// Room for one install's or removal's returns.
    pub(super) fn plan_packet_room(&self) -> bool {
        self.plan_returns.slots() >= INSTALL_OUTCOMES
    }
    pub(super) fn install_plan(&mut self, plan: Box<Plan>) {
        let mut outcomes = Outcomes::default();
        self.plans
            .install(&mut self.engine, plan, &mut |o| outcomes.push(o));
        self.apply_plan_outcomes(&mut outcomes);
    }
    pub(super) fn remove_plan(&mut self, slot: usize) {
        let mut outcomes = Outcomes::default();
        self.plans.remove(slot, &mut |o| outcomes.push(o));
        if outcomes.len == 0 {
            self.acknowledge(Ack::Plan {
                slot,
                generation: 0,
                status: PlanStatus::Removed,
                frame: self.engine.frame(),
            });
        }
        self.apply_plan_outcomes(&mut outcomes);
    }
    /// Once per block: free drained custom buses and bind waiting plans,
    /// when the return queue has room for everything that could retire.
    pub(super) fn poll_plans(&mut self) {
        if self.plan_returns.slots() < POLL_OUTCOMES {
            return;
        }
        let mut outcomes = Outcomes::default();
        self.plans.poll(&mut self.engine, &mut |o| outcomes.push(o));
        self.apply_plan_outcomes(&mut outcomes);
    }
    fn apply_plan_outcomes(&mut self, outcomes: &mut Outcomes) {
        for index in 0..outcomes.len {
            let Some(outcome) = outcomes.items[index].take() else {
                continue;
            };
            let frame = self.engine.frame();
            let (slot, generation, status) = match outcome {
                Outcome::Retire(retired) => {
                    // Room was checked before the call.
                    self.hand_back(retired);
                    continue;
                }
                Outcome::Bound {
                    slot,
                    generation,
                    bus,
                    profile,
                    chain,
                } => {
                    // The bound plan is its slot's live instrument: its
                    // chain runs ahead of its first note, as a selected
                    // built-in's does (`MixerControl::Warm`). The bus's
                    // previous chain goes back for retirement.
                    match self.mixer.configure_bus(bus, profile, chain) {
                        Ok(old) => self.retire_chain(old),
                        Err((_, refused)) => {
                            self.retire_chain(refused);
                            self.shared.fail(Fault::Rejected);
                        }
                    }
                    self.mixer.warm(bus);
                    (slot, generation, PlanStatus::Bound { bus })
                }
                Outcome::Freed { bus } => {
                    // Nothing plays on the bus and its tail is silent:
                    // stop running its compressor, lowpass, chain and
                    // strips, and retire its chain.
                    if self.mixer.deactivate(bus).is_err() {
                        self.shared.fail(Fault::Rejected);
                    }
                    let chain = self.mixer.take_chain(bus);
                    self.retire_chain(chain);
                    continue;
                }
                Outcome::Pending { slot, generation } => (slot, generation, PlanStatus::Pending),
                Outcome::Removed { slot, generation } => (slot, generation, PlanStatus::Removed),
                Outcome::Refused {
                    slot,
                    generation,
                    error,
                } => (slot, generation, PlanStatus::Refused(error)),
            };
            self.acknowledge(Ack::Plan {
                slot,
                generation,
                status,
                frame,
            });
        }
    }
    /// Once per block: each bound plan's bus whose chain has a `drawbars`
    /// block hands its levels (live, from the pad) to the engine, whose
    /// tonewheel voices on that bus glide to them. Allocation-free.
    pub(super) fn sync_drawbars(&mut self) {
        for slot in 0..note_instrument::live::SLOTS {
            let Some((_, bus)) = self.plans.current(slot) else {
                continue;
            };
            if let Some(levels) = self.mixer.chain(bus).and_then(|c| c.drawbar_levels()) {
                if self.engine.set_bus_drawbars(bus, levels).is_err() {
                    self.shared.fail(Fault::Rejected);
                }
            }
            // A per-bar vibraphone motor turns the voices' tubes.
            let shaft = self.mixer.chain(bus).and_then(|c| c.bar_motor());
            if self.engine.set_bus_motor(bus, shaft).is_err() {
                self.shared.fail(Fault::Rejected);
            }
        }
        for track in 0..(TRACKS as usize).min(note_dsp::instrument::INPUT_BUSES) {
            let shaft = self
                .voice_routes
                .get(track)
                .copied()
                .unwrap_or(false)
                .then(|| {
                    self.mixer
                        .chain(note_dsp::instrument::input_bus(track))
                        .and_then(|c| c.bar_motor())
                })
                .flatten();
            if self
                .engine
                .set_bus_motor(note_dsp::instrument::input_bus(track), shaft)
                .is_err()
            {
                self.shared.fail(Fault::Rejected);
            }
        }
        // A track whose voices play through its own chain plays that
        // chain's drawbars (its own pad), not the shared bus's.
        for track in 0..TRACKS as usize {
            let levels = self
                .voice_routes
                .get(track)
                .copied()
                .unwrap_or(false)
                .then(|| {
                    self.mixer
                        .chain(note_dsp::instrument::input_bus(track))
                        .and_then(|c| c.drawbar_levels())
                })
                .flatten();
            if levels.is_none() && !self.engine.track_drawbars_set(track) {
                continue;
            }
            match self.engine.set_track_drawbars(track, levels) {
                // No Organ bank yet: no tonewheel voice to play them.
                Ok(()) | Err(note_dsp::Error::NotPrepared) => {}
                Err(_) => self.shared.fail(Fault::Rejected),
            }
        }
    }
    /// Hand a chain the mixer no longer runs back for dropping (room was
    /// reserved before the call that produced it).
    pub(super) fn retire_chain(&mut self, chain: Option<Box<note_dsp::chain::Chain>>) {
        if let Some(chain) = chain {
            self.hand_back(Retired::Chain(chain));
        }
    }
    /// Return a value to the control thread. A full queue (room is
    /// reserved before every call, so a host that stopped collecting) is a
    /// fault, and the value is leaked rather than freed here.
    pub(super) fn hand_back(&mut self, retired: Retired) {
        if let Err(rtrb::PushError::Full(retired)) = self.plan_returns.push(retired) {
            std::mem::forget(retired);
            self.shared.fail(Fault::Returns);
        }
    }
    /// Once per block: hand the chains that rang out after a live swap
    /// back, keeping room for the next plan or sound packet.
    pub(super) fn collect_drained(&mut self) {
        // Room stays for a poll's and a packet's returns.
        while self.plan_returns.slots() > POLL_OUTCOMES + INSTALL_OUTCOMES {
            let Some(chain) = self.mixer.take_drained() else {
                break;
            };
            self.hand_back(Retired::Chain(chain));
        }
        while self.plan_returns.slots() > POLL_OUTCOMES + INSTALL_OUTCOMES {
            let Some(channel) = self.mixer.take_shared() else {
                break;
            };
            self.hand_back(Retired::SharedChannel(channel));
        }
        self.shared
            .sound_drains
            .store(self.mixer.draining() as u32, Ordering::Relaxed);
        self.shared
            .key_cut
            .store(self.mixer.key_cycles(), Ordering::Relaxed);
    }
    /// The bus of `slot`'s current plan when it is `generation`.
    pub(super) fn plan_bus(&self, slot: usize, generation: u64) -> Option<usize> {
        self.plans
            .current(slot)
            .filter(|(plan, _)| plan.generation() == generation)
            .map(|(_, bus)| bus)
    }
    /// Give track `track` its sound slot (a `Packet::TrackSound`): the
    /// chain runs on the track's input bus after the slot's processing, so
    /// the track's sidechain key sum is post-chain like any bus's; a chain
    /// with an environment block is the track's environment override, and
    /// otherwise the track sends to the song environment. With `voices` the
    /// track's built-in voices play here from the next frame (a MIDI track's
    /// attitude); without, they return to their instrument's bus.
    pub(super) fn install_track_sound(&mut self, track: usize, sound: TrackSound) -> bool {
        let TrackSound {
            profile,
            voices,
            wake_on_voice,
            layout,
            chain,
        } = sound;
        if track >= TRACKS as usize {
            self.retire_chain(chain);
            return false;
        }
        let bus = note_dsp::instrument::input_bus(track);
        // Never a fresh bus: the slot keeps its compressor, lowpass and
        // strips, and the old chain rings out behind the new one.
        match self.mixer.set_sound(bus, profile, chain) {
            Ok(cut) => {
                self.retire_chain(cut);
                self.track_layouts[track] = layout;
                // A slot that waits for its first voice is cold until then;
                // one already running (an earlier sound) keeps running.
                let wait = voices && wake_on_voice && !self.mixer.bus_active(bus);
                self.cold_slots[track] = wait;
                if voices && !wait && self.mixer.activate(track, bus).is_err() {
                    self.voice_routes[track] = false;
                    return false;
                }
                // New notes take the slot (or leave it); sounding ones
                // finish where they started (`Renderer::voice_bus`).
                self.voice_routes[track] = voices;
                true
            }
            Err((_, refused)) => {
                self.retire_chain(refused);
                false
            }
        }
    }
    /// A note-on for `notes` keys of `destination`'s sound slot when its
    /// voices play there.
    pub(super) fn sound_note_on(&mut self, destination: usize, params: &GlassParams) {
        if self.voice_routes.get(destination).copied().unwrap_or(false) {
            self.mixer.note_on(
                note_dsp::instrument::input_bus(destination),
                onset_frame(params.start_time, self.engine.sample_rate()),
                params.velocity as f32,
            );
        }
    }
    /// Replace the song environment (a `Packet::Environment`).
    pub(super) fn install_environment(
        &mut self,
        layout: u64,
        chain: Option<Box<note_dsp::chain::Chain>>,
    ) -> bool {
        match self.mixer.set_environment(chain) {
            Ok(cut) => {
                self.retire_chain(cut);
                self.environment_layout = layout;
                true
            }
            Err((_, refused)) => {
                self.retire_chain(refused);
                false
            }
        }
    }
    /// Start a custom note from its slot's current plan, with the note's
    /// control values, at `destination` on the plan's bus.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn start_custom(
        &mut self,
        id: VoiceId,
        slot: usize,
        generation: u64,
        params: GlassParams,
        controls: &note_instrument::ControlValues,
        adjust: &note_instrument::PadAdjust,
        pending: bool,
        destination: usize,
    ) -> Result<(), note_dsp::Error> {
        if destination > TRACKS as usize {
            return Err(note_dsp::Error::InvalidParameter);
        }
        self.plans.start_adjusted(
            &mut self.engine,
            id,
            slot,
            generation,
            params,
            controls,
            adjust,
            pending,
            destination,
        )?;
        let bus = self.plans.current(slot).map(|(_, bus)| bus).unwrap();
        self.mixer.activate(destination, bus)?;
        self.sound_note_on(destination, &params);
        // `notes` keys pulse at the note's onset frame.
        self.mixer.note_on(
            bus,
            onset_frame(params.start_time, self.engine.sample_rate()),
            params.velocity as f32,
        );
        Ok(())
    }
}

/// One call's outcomes, held on the stack so the callback can act on them
/// after `Plans` returns (bounded by `POLL_OUTCOMES`).
struct Outcomes {
    items: [Option<Outcome>; POLL_OUTCOMES],
    len: usize,
}
impl Default for Outcomes {
    fn default() -> Self {
        Self {
            items: std::array::from_fn(|_| None),
            len: 0,
        }
    }
}
impl Outcomes {
    fn push(&mut self, outcome: Outcome) {
        if let Some(item) = self.items.get_mut(self.len) {
            *item = Some(outcome);
            self.len += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use note_dsp::instrument::COUNT;
    use note_instrument::InstrumentSet;

    /// Glass as custom definition `pad`, named `name`.
    fn definition(name: &str) -> String {
        let glass = note_instrument::bundled("glass").unwrap();
        let renamed = glass
            .replacen("\"id\": \"glass\"", "\"id\": \"pad\"", 1)
            .replacen("\"name\": \"Glass\"", &format!("\"name\": \"{name}\""), 1);
        assert_ne!(renamed, glass);
        renamed
    }
    fn bound(port: &mut Port) -> Option<usize> {
        let mut bus = None;
        while let Ok(ack) = port.acknowledgments.pop() {
            if let Ack::Plan {
                status: PlanStatus::Bound { bus: b },
                ..
            } = ack
            {
                bus = Some(b);
            }
        }
        bus
    }
    #[test]
    fn a_replaced_plans_bus_stops_running_once_it_drains() {
        let (mut renderer, mut port) = Renderer::new(48000, |n| Ok(vec![0.5; n])).unwrap();
        let mut set = InstrumentSet::new();
        let mut output = [0.0f32; BLOCK * 2];
        set.put("pad", &definition("one")).unwrap();
        port.commands
            .install_plan(set.plan("pad", 48000.0, &[]).unwrap())
            .unwrap();
        renderer.output(&mut output, 2, false);
        let first = bound(&mut port).unwrap();
        assert!(first >= COUNT && renderer.mixer.bus_active(first));
        // A note on the first plan, released at once.
        let generation = set.custom("pad").unwrap().generation();
        let token = VoiceToken {
            slot: 1,
            generation: 1,
        };
        port.commands
            .push(Message {
                token,
                control: Control::StartCustom {
                    slot: 0,
                    generation,
                    params: GlassParams {
                        start_time: 0.01,
                        ..GlassParams::default()
                    },
                    controls: set.custom("pad").unwrap().compiled().default_controls(),
                    adjust: note_instrument::PadAdjust::NONE,
                    pending: false,
                    destination: 0,
                },
            })
            .unwrap();
        for _ in 0..8 {
            renderer.output(&mut output, 2, false);
        }
        assert_eq!(port.shared.fault.load(Ordering::Acquire), 0);
        // Replace it: the new plan binds another bus; the old one drains.
        set.put("pad", &definition("two")).unwrap();
        port.commands
            .install_plan(set.plan("pad", 48000.0, &[]).unwrap())
            .unwrap();
        renderer.output(&mut output, 2, false);
        let second = bound(&mut port).unwrap();
        assert_ne!(first, second);
        assert!(renderer.mixer.bus_active(first), "still sounding");
        // The note ends (its cleanup), then the bus stays quiet for the
        // drain time.
        port.commands
            .push(Message {
                token,
                control: Control::Render(RenderCommand::Disconnect),
            })
            .unwrap();
        renderer.output(&mut output, 2, false);
        assert!(renderer.mixer.bus_active(first), "draining");
        for _ in 0..(48000 / BLOCK) {
            renderer.output(&mut output, 2, false);
            while port.capture.pop().is_ok() {}
            while port.acknowledgments.pop().is_ok() {}
            port.collect_retired_plans();
            if !renderer.mixer.bus_active(first) {
                break;
            }
        }
        assert!(!renderer.mixer.bus_active(first), "the freed bus stopped");
        assert!(renderer.mixer.bus_active(second), "the bound bus runs");
        assert_eq!(port.shared.fault.load(Ordering::Acquire), 0);
        // A plan that binds the freed bus later runs it again.
        assert_eq!(
            renderer.plans.free_buses(),
            note_dsp::instrument::CUSTOM_BUSES - 1
        );
    }
    #[test]
    fn browsing_a_hall_without_playing_leaves_no_reverb_to_drain() {
        let (mut renderer, mut port) = Renderer::new(48000, |n| Ok(vec![0.5; n])).unwrap();
        let mut set = InstrumentSet::new();
        let mut output = [0.0f32; BLOCK * 2];
        let hall = note_instrument::apply_character(
            &definition("hall"),
            note_instrument::chain::character("big-hall").unwrap(),
            note_instrument::ApplyMode::Replace,
        )
        .unwrap();
        set.put("pad", &hall).unwrap();
        port.commands.install_plan(set.plan("pad", 48000.0, &[]).unwrap()).unwrap();
        renderer.output(&mut output, 2, false);
        let first = bound(&mut port).unwrap();
        port.commands.remove_plan(0).unwrap();
        renderer.output(&mut output, 2, false);
        assert!(renderer.mixer.bus_active(first), "retain the filter quiet interval");
        for _ in 0..40 {
            renderer.output(&mut output, 2, false);
        }
        assert!(!renderer.mixer.bus_active(first), "no voice ever entered the hall");
    }

    #[test]
    fn a_replaced_chain_rings_out_its_tail_before_its_bus_is_freed() {
        let (mut renderer, mut port) = Renderer::new(48000, |n| Ok(vec![0.5; n])).unwrap();
        let mut set = InstrumentSet::new();
        let mut output = [0.0f32; BLOCK * 2];
        // A long hall, then the same instrument dry.
        let hall = note_instrument::apply_character(
            &definition("hall"),
            note_instrument::chain::character("big-hall").unwrap(),
            note_instrument::ApplyMode::Replace,
        )
        .unwrap();
        set.put("pad", &hall).unwrap();
        port.commands
            .install_plan(set.plan("pad", 48000.0, &[]).unwrap())
            .unwrap();
        renderer.output(&mut output, 2, false);
        let first = bound(&mut port).unwrap();
        assert!(
            renderer.mixer.chain(first).is_some(),
            "the plan's chain runs on its bus"
        );
        let generation = set.custom("pad").unwrap().generation();
        let token = VoiceToken {
            slot: 1,
            generation: 1,
        };
        port.commands
            .push(Message {
                token,
                control: Control::StartCustom {
                    slot: 0,
                    generation,
                    params: GlassParams {
                        start_time: 0.01,
                        ..GlassParams::default()
                    },
                    controls: set.custom("pad").unwrap().compiled().default_controls(),
                    adjust: note_instrument::PadAdjust::NONE,
                    pending: false,
                    destination: 0,
                },
            })
            .unwrap();
        for _ in 0..40 {
            renderer.output(&mut output, 2, false);
        }
        set.put("pad", &definition("dry")).unwrap();
        port.commands
            .install_plan(set.plan("pad", 48000.0, &[]).unwrap())
            .unwrap();
        port.commands
            .push(Message {
                token,
                control: Control::Render(RenderCommand::Disconnect),
            })
            .unwrap();
        renderer.output(&mut output, 2, false);
        let second = bound(&mut port).unwrap();
        assert_ne!(first, second);
        assert!(
            renderer.mixer.chain(second).is_none(),
            "the dry plan has no chain"
        );
        // The old bus keeps ringing well past the 0.1 s quiet time, then is
        // freed once its tail (twice the hall's RT60) has passed, and its
        // chain comes back for retirement.
        let mut freed_at = None;
        let mut retired = 0;
        for block in 0..(12 * 48000 / BLOCK) {
            renderer.output(&mut output, 2, false);
            while port.capture.pop().is_ok() {}
            while port.acknowledgments.pop().is_ok() {}
            retired += port.collect_retired_plans();
            if freed_at.is_none() && !renderer.mixer.bus_active(first) {
                freed_at = Some(block as f64 * BLOCK as f64 / 48000.0);
            }
        }
        let freed_at = freed_at.expect("the old bus is freed");
        assert!(
            freed_at > 4.0,
            "the hall's tail rang out first: freed after {freed_at} s"
        );
        assert!(renderer.mixer.chain(first).is_none() && retired >= 2);
        assert_eq!(port.shared.fault.load(Ordering::Acquire), 0);
    }
    #[test]
    fn a_lengthened_tail_drains_for_its_live_length() {
        let (mut renderer, mut port) = Renderer::new(48000, |n| Ok(vec![0.5; n])).unwrap();
        let mut set = InstrumentSet::new();
        let mut output = [0.0f32; BLOCK * 2];
        let hall = note_instrument::apply_character(
            &definition("hall"),
            note_instrument::chain::character("big-hall").unwrap(),
            note_instrument::ApplyMode::Replace,
        )
        .unwrap();
        set.put("pad", &hall).unwrap();
        port.commands
            .install_plan(set.plan("pad", 48000.0, &[]).unwrap())
            .unwrap();
        renderer.output(&mut output, 2, false);
        let first = bound(&mut port).unwrap();
        let generation = set.custom("pad").unwrap().generation();
        // The hall's decay turned up to 8 s on the running chain (a knob).
        let compiled = set
            .custom("pad")
            .unwrap()
            .compiled()
            .chain()
            .unwrap()
            .clone();
        let mut controls = note_instrument::chain::ChainControls::new(&compiled, 48000.0);
        let decay = controls
            .describe(&compiled)
            .into_iter()
            .find(|p| p.id.ends_with(".decay"))
            .unwrap()
            .id;
        controls.set_parameter(&compiled, &decay, 8.0).unwrap();
        controls.take_updates(|set| {
            port.commands
                .mixer(MixerControl::Chain {
                    slot: 0,
                    generation,
                    set,
                })
                .unwrap();
        });
        let token = VoiceToken {
            slot: 1,
            generation: 1,
        };
        port.commands
            .push(Message {
                token,
                control: Control::StartCustom {
                    slot: 0,
                    generation,
                    params: GlassParams {
                        start_time: 0.01,
                        ..GlassParams::default()
                    },
                    controls: set.custom("pad").unwrap().compiled().default_controls(),
                    adjust: note_instrument::PadAdjust::NONE,
                    pending: false,
                    destination: 0,
                },
            })
            .unwrap();
        for _ in 0..40 {
            renderer.output(&mut output, 2, false);
        }
        set.put("pad", &definition("dry")).unwrap();
        port.commands
            .install_plan(set.plan("pad", 48000.0, &[]).unwrap())
            .unwrap();
        port.commands
            .push(Message {
                token,
                control: Control::Render(RenderCommand::Disconnect),
            })
            .unwrap();
        let mut freed_at = None;
        for block in 0..(24 * 48000 / BLOCK) {
            renderer.output(&mut output, 2, false);
            while port.capture.pop().is_ok() {}
            while port.acknowledgments.pop().is_ok() {}
            port.collect_retired_plans();
            if !renderer.mixer.bus_active(first) {
                freed_at = Some(block as f64 * BLOCK as f64 / 48000.0);
                break;
            }
        }
        // Twice the 8 s RT60, not the 3.8 s the plan was prepared with.
        let freed_at = freed_at.expect("the old bus is freed");
        assert!(freed_at > 16.0, "freed after {freed_at} s");
        assert_eq!(port.shared.fault.load(Ordering::Acquire), 0);
    }
}
