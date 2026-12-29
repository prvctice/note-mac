//! Custom definitions on a running engine (desktop): the audio thread's side
//! of live swap at note boundaries.
//!
//! A host compiles a definition on an ordinary thread and wraps it in a
//! [`Plan`] (the compiled voice and, for the tine and string families, the
//! noise burst prepared for a bus). Control values (macros, variation
//! values) are not part of a plan: each note carries its own
//! ([`Plans::start`]), so moving a knob never republishes a plan. It moves the boxed plan to
//! the audio thread through its command queue; there [`Plans::install`] binds
//! it to a free custom instrument bus (`note_dsp::instrument::COUNT..BUSES`)
//! and new notes of that slot start from it. A plan always gets a bus of its
//! own, so a replaced definition's sounding notes finish on the old bus (its
//! burst, instrument scope and mixer bus) while new notes start on a bus that
//! is exactly a fresh instrument. Voices copy their profiles at start, so the
//! old compiled plan is handed back for retirement at once; the old bus's
//! burst is handed back once no voice plays there and the bus has been quiet
//! for [`BUS_QUIET_SECONDS`] (the mixer bus's compressor look-ahead and filter
//! history), and the bus is reported [`Outcome::Freed`] so the host stops
//! running its mixer bus. Nothing here allocates, frees, locks or blocks: plans and bursts
//! only move, and every retired value leaves through the host's callback
//! ([`Outcome::Retire`]) for the host to drop on an ordinary thread.
use crate::chain::{ImpulseResolver, NoFiles, PrepareError};
use crate::compile::{CompiledInstrument, ControlValues, Family};
use note_dsp::blocks::PreparedBurst;
use note_dsp::chain::Chain;
use note_dsp::instrument::{BusProfile, COUNT};
pub use note_dsp::instrument::CUSTOM_BUSES;
use note_dsp::{Error as DspError, InstrumentEngine, Route, VoiceId, VoiceParams};

/// Plan slots can be reused while their previous audio is draining on
/// another bus. Do not increase plan residency when adding room for tails.
pub const SLOTS: usize = note_dsp::instrument::CUSTOM_PLAN_SLOTS;
const _: () = assert!(SLOTS <= CUSTOM_BUSES);
/// How long a custom bus stays quiet after its last voice before another
/// plan may take it (the mixer bus's compressor look-ahead and filter
/// history). Not the renderer's `note_audio_render::DRAIN_SECONDS` (the
/// room and filter tail a host drains before closing).
pub const BUS_QUIET_SECONDS: f64 = 0.1;
/// Most [`Outcome`]s one [`Plans::install`] or [`Plans::remove`] reports,
/// plus the one chain a host retires when it configures the bound bus.
pub const INSTALL_OUTCOMES: usize = 5;
/// Most [`Outcome`]s one [`Plans::poll`] reports: a freed bus reports its
/// burst and [`Outcome::Freed`] (and the host retires its chain); a waiting
/// plan that binds, up to three (and the host retires the bus's old chain).
pub const POLL_OUTCOMES: usize = 3 * CUSTOM_BUSES + 4 * SLOTS;
/// The longest chain tail a bus drains before it is freed (an always-on
/// noise floor never ends).
pub const MAX_CHAIN_DRAIN_SECONDS: f64 = 60.0;

/// Why a plan cannot be built for the live host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlanError {
    /// The slot is not below [`SLOTS`].
    Slot(usize),
    /// The family cannot play on a custom bus yet.
    Unsupported(&'static str),
    /// Preparing the burst failed (the rate or the host noise).
    Dsp(DspError),
    /// Preparing the bus chain failed (an impulse file, the rate): its
    /// message.
    Chain(String),
}
impl std::fmt::Display for PlanError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Slot(slot) => write!(f, "plan slot {slot} is not below {SLOTS}"),
            Self::Unsupported(reason) => f.write_str(reason),
            Self::Dsp(error) => write!(f, "cannot prepare the plan: {error}"),
            Self::Chain(error) => write!(f, "cannot prepare the bus chain: {error}"),
        }
    }
}
impl std::error::Error for PlanError {}

/// Why a tonewheel definition with bus cabinet blocks cannot play on a
/// custom bus. Tonewheel definitions without them play like any other
/// family: the plan's bus holds its own click burst, the engine decides
/// single-trigger percussion from the keys held on the bus, and the
/// `rotary` chain block is the cabinet (in the attitude, per bus).
pub const TONEWHEEL_UNSUPPORTED: &str = "a custom tonewheel (Organ-family) definition cannot \
     use the bus blocks scanner_chorus and rotary_cabinet: those cabinets are prepared once per \
     engine for the built-in Organ. Put a rotary block in the attitude instead";

/// One compiled definition ready for the audio thread: what a slot's new
/// notes start from (with the control values each note carries).
#[derive(Debug)]
pub struct Plan {
    slot: usize,
    generation: u64,
    rate: f64,
    compiled: CompiledInstrument,
    burst: Option<PreparedBurst>,
    chain: Option<Box<Chain>>,
    chain_tail: u64,
}
impl Plan {
    /// Build a plan on an ordinary thread (it allocates): `compiled` at
    /// `rate`; `uniforms` are
    /// the host noise for a `random: "host"` burst
    /// (`compiled.noise_frames(rate)` of them). Tonewheel definitions with
    /// bus cabinets are refused ([`TONEWHEEL_UNSUPPORTED`]).
    pub fn new(
        slot: usize,
        generation: u64,
        compiled: CompiledInstrument,
        rate: f64,
        uniforms: &[f64],
    ) -> Result<Self, PlanError> {
        Self::with_chain(slot, generation, compiled, rate, uniforms, None, &NoFiles)
    }
    /// [`Self::new`], with the bus chain's parameters at `chain_values`
    /// (the host's `ChainControls::values`; `None` is the defaults) and
    /// impulse files loaded through `resolver`. The chain is prepared here,
    /// so every buffer it needs is allocated off the audio thread.
    pub fn with_chain(
        slot: usize,
        generation: u64,
        compiled: CompiledInstrument,
        rate: f64,
        uniforms: &[f64],
        chain_values: Option<&[f64]>,
        resolver: &dyn ImpulseResolver,
    ) -> Result<Self, PlanError> {
        if slot >= SLOTS {
            return Err(PlanError::Slot(slot));
        }
        if compiled.family() == Family::Tonewheel && compiled.cabinet_profile().is_some() {
            return Err(PlanError::Unsupported(TONEWHEEL_UNSUPPORTED));
        }
        let burst = compiled
            .prepared_burst(rate, uniforms)
            .map_err(PlanError::Dsp)?;
        let chain = match compiled.chain() {
            Some(chain) => Some(
                match chain_values {
                    Some(values) => chain.prepare_values(rate, values, resolver),
                    None => chain.prepare(rate, &chain.default_inputs(), resolver),
                }
                .map_err(|e: PrepareError| PlanError::Chain(e.to_string()))?,
            ),
            None => None,
        };
        let chain_tail = chain.as_ref().map_or(0, |c| {
            c.tail_frames().min((MAX_CHAIN_DRAIN_SECONDS * rate) as u64)
        });
        Ok(Self {
            slot,
            generation,
            rate,
            compiled,
            burst,
            chain,
            chain_tail,
        })
    }
    pub fn slot(&self) -> usize {
        self.slot
    }
    pub fn generation(&self) -> u64 {
        self.generation
    }
    pub fn rate(&self) -> f64 {
        self.rate
    }
    pub fn compiled(&self) -> &CompiledInstrument {
        &self.compiled
    }
    /// The post-voice processing of the plan's mixer bus.
    pub fn bus_profile(&self) -> BusProfile {
        self.compiled.bus_profile()
    }
}

/// A value the audio thread hands back for the host to drop on an ordinary
/// thread.
#[derive(Debug)]
pub enum Retired {
    /// A replaced, removed or refused plan.
    Plan(Box<Plan>),
    /// A drained bus's burst.
    Burst(PreparedBurst),
    /// A bus chain or song environment the mixer no longer runs.
    Chain(Box<Chain>),
    /// Superseded song automation goes back to the control thread.
    Volume(Box<note_dsp::mixer::VolumeProgram>),
    /// A shared channel that was removed (or refused), the storage a new one
    /// replaced, and settings once they are taken.
    SharedChannel(Box<note_dsp::mixer::SharedChannel>),
    SharedRoom(note_dsp::mixer::SharedRoom),
    SharedSettings(Box<note_dsp::mixer::SharedSettings>),
}

/// What an install, removal or poll did. The host acknowledges the events
/// to its control side, configures its mixer bus on [`Outcome::Bound`] and
/// sends every [`Outcome::Retire`] off the audio thread.
#[derive(Debug)]
pub enum Outcome {
    /// New notes of `slot` start from this plan, on `bus`. The host gives
    /// its mixer bus `profile` and `chain` (`Mixer::configure_bus`) before
    /// the bus's first note, and retires the bus's previous chain.
    Bound {
        slot: usize,
        generation: u64,
        bus: usize,
        profile: BusProfile,
        chain: Option<Box<Chain>>,
    },
    /// Every custom bus is busy or draining: the plan binds in a later
    /// [`Plans::poll`]; until then the slot's earlier plan keeps starting
    /// its notes.
    Pending { slot: usize, generation: u64 },
    /// The slot has no plan any more (its sounding notes finish).
    Removed { slot: usize, generation: u64 },
    /// The plan was not installed: an invalid slot (`InvalidParameter`),
    /// prepared at another rate (`InvalidSampleRate`), or its burst needs a
    /// family bank the engine does not have (`NotPrepared`).
    Refused {
        slot: usize,
        generation: u64,
        error: DspError,
    },
    /// Custom bus `bus` has no plan and no sound any more (its last notes
    /// ended and it stayed quiet for [`BUS_QUIET_SECONDS`]): the host stops
    /// running its mixer bus (`Mixer::deactivate`) until a plan binds it
    /// again.
    Freed { bus: usize },
    /// Drop this off the audio thread.
    Retire(Retired),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Bus {
    /// No plan, no voice, no bound burst.
    Free,
    /// A slot's current plan starts notes here.
    Bound,
    /// A replaced or removed plan's notes may still sound here.
    Draining,
}

#[derive(Debug)]
struct Current {
    plan: Box<Plan>,
    bus: usize,
}

/// The custom plans an engine plays (audio-thread state, fixed capacity).
#[derive(Debug)]
pub struct Plans {
    drain: u64,
    tail_cap: u64,
    /// Each custom bus's chain tail, waited for before it is freed.
    tails: [u64; CUSTOM_BUSES],
    /// An instrument can be selected and then parked without a single strike.
    /// Its empty reverb must not block a later selection for a full decay.
    played: [bool; CUSTOM_BUSES],
    /// First quiet frame seen after the last note, even while still bound.
    /// A parked plan need only drain the unexpired part of its chain tail.
    quiet_since: [Option<u64>; CUSTOM_BUSES],
    current: [Option<Current>; SLOTS],
    pending: [Option<Box<Plan>>; SLOTS],
    buses: [Bus; CUSTOM_BUSES],
}
impl Plans {
    /// Empty slots and free custom buses for an engine at `rate`. Ordinary
    /// thread (host preparation).
    pub fn new(rate: f64) -> Self {
        Self {
            drain: (rate * BUS_QUIET_SECONDS).ceil() as u64,
            tail_cap: (MAX_CHAIN_DRAIN_SECONDS * rate) as u64,
            tails: [0; CUSTOM_BUSES],
            played: [false; CUSTOM_BUSES],
            quiet_since: [None; CUSTOM_BUSES],
            current: std::array::from_fn(|_| None),
            pending: std::array::from_fn(|_| None),
            buses: [Bus::Free; CUSTOM_BUSES],
        }
    }
    /// The slot's current plan and its bus.
    pub fn current(&self, slot: usize) -> Option<(&Plan, usize)> {
        self.current
            .get(slot)?
            .as_ref()
            .map(|current| (&*current.plan, current.bus))
    }
    /// The generation of the plan waiting for a bus, if any.
    pub fn pending(&self, slot: usize) -> Option<u64> {
        self.pending.get(slot)?.as_ref().map(|plan| plan.generation)
    }
    /// Custom bus `bus`'s chain tail is `frames` now (the host's mixer
    /// chain after a parameter change: a longer decay drains longer).
    /// Capped at [`MAX_CHAIN_DRAIN_SECONDS`]; other buses are ignored.
    pub fn set_tail(&mut self, bus: usize, frames: u64) {
        if let Some(tail) = bus.checked_sub(COUNT).and_then(|i| self.tails.get_mut(i)) {
            *tail = frames.min(self.tail_cap);
        }
    }
    /// Custom buses neither bound nor draining.
    pub fn free_buses(&self) -> usize {
        self.buses.iter().filter(|b| **b == Bus::Free).count()
    }
    /// Install a plan for its slot (audio thread, allocation-free). It binds
    /// to a free custom bus now, or waits ([`Outcome::Pending`]) for one;
    /// a plan already waiting for the slot is retired. At most
    /// [`INSTALL_OUTCOMES`] outcomes.
    pub fn install<const N: usize>(
        &mut self,
        engine: &mut InstrumentEngine<N>,
        plan: Box<Plan>,
        out: &mut impl FnMut(Outcome),
    ) {
        let (slot, generation) = (plan.slot, plan.generation);
        let refused = if slot >= SLOTS {
            Some(DspError::InvalidParameter)
        } else if plan.rate != engine.sample_rate() {
            Some(DspError::InvalidSampleRate)
        } else {
            None
        };
        if let Some(error) = refused {
            out(Outcome::Refused {
                slot,
                generation,
                error,
            });
            out(Outcome::Retire(Retired::Plan(plan)));
            return;
        }
        if let Some(waiting) = self.pending[slot].take() {
            out(Outcome::Retire(Retired::Plan(waiting)));
        }
        if let Some(plan) = self.bind(engine, plan, out) {
            self.pending[slot] = Some(plan);
            out(Outcome::Pending { slot, generation });
        }
    }
    /// Remove a slot's plan (and any plan waiting for it): its sounding
    /// notes finish on their bus, new notes are refused. Every removed plan,
    /// bound or waiting, is acknowledged [`Outcome::Removed`]. At most
    /// [`INSTALL_OUTCOMES`] outcomes.
    pub fn remove(&mut self, slot: usize, out: &mut impl FnMut(Outcome)) {
        if slot >= SLOTS {
            return;
        }
        if let Some(waiting) = self.pending[slot].take() {
            out(Outcome::Removed {
                slot,
                generation: waiting.generation,
            });
            out(Outcome::Retire(Retired::Plan(waiting)));
        }
        if let Some(current) = self.current[slot].take() {
            self.buses[current.bus - COUNT] = Bus::Draining;
            out(Outcome::Removed {
                slot,
                generation: current.plan.generation,
            });
            out(Outcome::Retire(Retired::Plan(current.plan)));
        }
    }
    /// Once per render block (audio thread, allocation-free): free the
    /// custom buses whose notes have all ended (their bursts are retired,
    /// [`Outcome::Freed`]) and bind waiting plans. At most
    /// [`POLL_OUTCOMES`] outcomes.
    pub fn poll<const N: usize>(
        &mut self,
        engine: &mut InstrumentEngine<N>,
        out: &mut impl FnMut(Outcome),
    ) {
        let active = engine.active_buses();
        for index in 0..CUSTOM_BUSES {
            let bus = COUNT + index;
            let state = self.buses[index];
            if state == Bus::Free || (state == Bus::Bound && !self.played[index]) {
                continue;
            }
            if active[bus] {
                self.quiet_since[index] = None;
                continue;
            }
            let since = *self.quiet_since[index].get_or_insert(engine.frame());
            if state == Bus::Bound {
                continue;
            }
            // Always keep the quiet interval for filters and lookahead.
            // Keep the complete chain tail on every bus that started a voice.
            let tail = if self.played[index] { self.tails[index] } else { 0 };
            if engine.frame().saturating_sub(since) < self.drain.max(tail) {
                continue;
            }
            match engine.rebind_bus(bus, None) {
                Ok(burst) => {
                    if let Some(burst) = burst {
                        out(Outcome::Retire(Retired::Burst(burst)));
                    }
                    self.buses[index] = Bus::Free;
                    out(Outcome::Freed { bus });
                }
                Err(_) => self.quiet_since[index] = None,
            }
        }
        for slot in 0..SLOTS {
            if self.free_buses() == 0 {
                break;
            }
            if let Some(plan) = self.pending[slot].take() {
                self.pending[slot] = self.bind(engine, plan, out);
            }
        }
    }
    /// Bind `plan` to a free bus, or hand it back when none is free.
    fn bind<const N: usize>(
        &mut self,
        engine: &mut InstrumentEngine<N>,
        mut plan: Box<Plan>,
        out: &mut impl FnMut(Outcome),
    ) -> Option<Box<Plan>> {
        let Some(index) = self.buses.iter().position(|b| *b == Bus::Free) else {
            return Some(plan);
        };
        let bus = COUNT + index;
        let (slot, generation) = (plan.slot, plan.generation);
        match engine.rebind_bus(bus, plan.burst.take()) {
            Ok(previous) => {
                if let Some(previous) = previous {
                    out(Outcome::Retire(Retired::Burst(previous)));
                }
            }
            Err((error, burst)) => {
                plan.burst = burst;
                out(Outcome::Refused {
                    slot,
                    generation,
                    error,
                });
                out(Outcome::Retire(Retired::Plan(plan)));
                return None;
            }
        }
        self.buses[index] = Bus::Bound;
        self.tails[index] = plan.chain_tail;
        self.played[index] = false;
        self.quiet_since[index] = None;
        if let Some(old) = self.current[slot].take() {
            self.buses[old.bus - COUNT] = Bus::Draining;
            out(Outcome::Retire(Retired::Plan(old.plan)));
        }
        out(Outcome::Bound {
            slot,
            generation,
            bus,
            profile: plan.bus_profile(),
            chain: plan.chain.take(),
        });
        self.current[slot] = Some(Current { plan, bus });
        None
    }
    /// Start a note of `slot` from its current plan (audio thread,
    /// allocation-free), playing with the note's `controls` (macros and
    /// variation values), at `destination` on the plan's bus. `generation`
    /// must be the current plan's: a host computed the note's logical
    /// envelope from that plan, so a note for a replaced or still pending
    /// plan is refused (`NotPrepared`). `pending` admits a sampled voice
    /// before its recordings are attached.
    #[allow(clippy::too_many_arguments)]
    pub fn start<const N: usize>(
        &mut self,
        engine: &mut InstrumentEngine<N>,
        id: VoiceId,
        slot: usize,
        generation: u64,
        params: VoiceParams,
        controls: &ControlValues,
        pending: bool,
        destination: usize,
    ) -> Result<(), DspError> {
        self.start_adjusted(
            engine,
            id,
            slot,
            generation,
            params,
            controls,
            &crate::compile::PadAdjust::NONE,
            pending,
            destination,
        )
    }
    /// A held note of slot `slot`'s plan `generation` (voice `id`,
    /// started with `params`) follows new `controls`: the fields its
    /// definition marks `live` are re-evaluated in the note's own context
    /// and sent to the voice, which glides to them. A plan without live
    /// fields, or a note of a replaced plan, does nothing. Allocation-free.
    pub fn live<const N: usize>(
        &self,
        engine: &mut InstrumentEngine<N>,
        id: VoiceId,
        slot: usize,
        generation: u64,
        params: &VoiceParams,
        controls: &ControlValues,
    ) -> Result<(), DspError> {
        let Some(current) = self
            .current
            .get(slot)
            .and_then(Option::as_ref)
            .filter(|c| c.plan.generation == generation)
        else {
            return Ok(());
        };
        let rate = engine.sample_rate();
        match current.plan.compiled.live_values(rate, params, controls)? {
            Some(values) => engine.command(note_dsp::Command::Live { id, values }),
            None => Ok(()),
        }
    }
    /// Legato: held voice `id` (slot `slot`'s plan `generation`) takes over
    /// the note `params` (its new key) at `controls`: its oscillators slide
    /// there and its filter and level follow the new key. Allocation-free.
    #[allow(clippy::too_many_arguments)]
    pub fn legato<const N: usize>(
        &self,
        engine: &mut InstrumentEngine<N>,
        id: VoiceId,
        slot: usize,
        generation: u64,
        params: &VoiceParams,
        controls: &ControlValues,
    ) -> Result<(), DspError> {
        let tone = match self
            .current
            .get(slot)
            .and_then(Option::as_ref)
            .filter(|c| c.plan.generation == generation)
        {
            Some(current) => {
                let rate = engine.sample_rate();
                current.plan.compiled.legato_tone(rate, params, controls)?
            }
            None => None,
        };
        engine.command(note_dsp::Command::Legato {
            id,
            midi: params.midi,
            tone,
        })?;
        self.live(engine, id, slot, generation, params, controls)
    }
    /// [`Self::start`] with a drum hit's offsets to its pad (the percussion
    /// family; other families ignore them).
    #[allow(clippy::too_many_arguments)]
    pub fn start_adjusted<const N: usize>(
        &mut self,
        engine: &mut InstrumentEngine<N>,
        id: VoiceId,
        slot: usize,
        generation: u64,
        params: VoiceParams,
        controls: &ControlValues,
        adjust: &crate::compile::PadAdjust,
        pending: bool,
        destination: usize,
    ) -> Result<(), DspError> {
        let current = self
            .current
            .get(slot)
            .and_then(Option::as_ref)
            .filter(|c| c.plan.generation == generation)
            .ok_or(DspError::NotPrepared)?;
        self.played[current.bus - COUNT] = true;
        self.quiet_since[current.bus - COUNT] = None;
        let route = Route {
            destination,
            bus: current.bus,
        };
        let plan = &current.plan;
        if plan.compiled.family() == Family::Tonewheel {
            // Single-trigger percussion: the first key held on this bus and
            // destination strikes the envelope; a key held with it joins it
            // (the engine knows which keys are down there and when their
            // envelope was struck).
            let trigger = engine.organ_held_trigger(route.bus, destination, params.start_time);
            let key = crate::compile::KeyContext {
                first_key: trigger.is_none(),
                destination: None,
                trigger,
            };
            return plan
                .compiled
                .start_keyed(engine, id, params, controls, key, route);
        }
        if plan.compiled.family() == Family::Percussion {
            // A drum hit, with the drum machine's offsets to its pad.
            return plan
                .compiled
                .start_pad(engine, id, params, controls, adjust, route);
        }
        if pending {
            plan.compiled
                .start_pending(engine, id, params, controls, route)
        } else {
            plan.compiled.start(engine, id, params, controls, route)
        }
    }
}
