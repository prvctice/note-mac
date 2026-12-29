//! Shared effect channels: a rack of effects any track (and the drums) can
//! send a part of its sound to. Each is a strip of its own (a rack, then a
//! low cut, pan and level) with no instrument. It hears what every strip
//! sends it after that strip's fader, rack and pad, and comes back into the
//! mix before the master strip. A shared channel sends nowhere but to the
//! master, so nothing can feed back into itself.
//!
//! A song has as many as it wants: the control thread prepares a channel
//! ([`SharedChannel::new`]) and the storage the mixer keeps them in, the
//! audio thread only moves them, and what it no longer needs goes back.
//!
//! Aligned, a shared rack's latency is made up for: the rest of the mix
//! waits for the slowest shared rack, and each channel for the others.
use super::*;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::Arc;

/// The strips that can send to a shared channel: every track, then the
/// drums ([`DRUM_SEND`]).
pub const SHARED_SENDS: usize = ROOM_SENDS;
/// How long a removed channel fades out.
const LEAVE_SECONDS: f64 = 0.05;
/// How long a mute or solo takes to open or close a path.
const GATE_SECONDS: f64 = 0.008;
/// Effects a channel's meters read (`note_instrument::rack::MAX_UNITS`).
pub const SHARED_UNITS: usize = 8;

/// One shared channel's place in the mix, by its key.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SharedStrip {
    pub key: u32,
    /// Its level as a linear gain, its pan and its low cut (Hz, 0: off).
    pub gain: f64,
    pub pan: f64,
    pub cut: f64,
    /// It is heard (not muted, nor silent beside a soloed strip).
    pub open: bool,
    /// What each strip sends it (0 to 1), and whether that send is open
    /// (what a solo closes and opens again).
    pub sends: [f64; SHARED_SENDS],
    pub heard: [bool; SHARED_SENDS],
}
impl SharedStrip {
    /// A channel at rest: unity, centre, open, and nothing sent to it.
    pub fn new(key: u32) -> Self {
        Self {
            key,
            gain: 1.0,
            pan: 0.0,
            cut: 0.0,
            open: true,
            sends: [0.0; SHARED_SENDS],
            heard: [true; SHARED_SENDS],
        }
    }
    fn valid(&self) -> bool {
        self.gain.is_finite()
            && self.gain >= 0.0
            && (self.gain as f32).is_finite()
            && self.pan.is_finite()
            && self.pan.abs() <= 1.0
            && Parameters::valid_cut(self.cut)
            && self.sends.iter().copied().all(unit)
    }
}
/// Every shared channel's settings at once, prepared by the control thread.
#[derive(Clone, Debug, PartialEq)]
pub struct SharedSettings {
    pub strips: Vec<SharedStrip>,
    /// Whether each strip's own sound is heard. Closed for the ones that
    /// only play on to feed a soloed shared channel.
    pub dry: [bool; SHARED_SENDS],
}
impl Default for SharedSettings {
    fn default() -> Self {
        Self {
            strips: Vec::new(),
            dry: [true; SHARED_SENDS],
        }
    }
}
/// A channel's meters, written by the audio thread and read by any other.
#[derive(Debug)]
pub struct SharedReadings {
    wanted: AtomicU32,
    peak: AtomicU64,
    rms: AtomicU64,
    reductions: [AtomicU32; SHARED_UNITS],
}
impl Default for SharedReadings {
    fn default() -> Self {
        let silent = crate::meter::Reading::default();
        Self {
            wanted: AtomicU32::new(0),
            peak: AtomicU64::new(silent.peak.to_bits()),
            rms: AtomicU64::new(silent.rms.to_bits()),
            reductions: Default::default(),
        }
    }
}
impl SharedReadings {
    /// The channel's level after its fader.
    pub fn level(&self) -> crate::meter::Reading {
        crate::meter::Reading {
            peak: f64::from_bits(self.peak.load(Ordering::Relaxed)),
            rms: f64::from_bits(self.rms.load(Ordering::Relaxed)),
        }
    }
    /// How much each of its effects turns the sound down now (dB).
    pub fn reductions_db(&self) -> [f32; SHARED_UNITS] {
        std::array::from_fn(|i| f32::from_bits(self.reductions[i].load(Ordering::Relaxed)))
    }
}
/// A shared channel, prepared on an ordinary thread.
pub struct SharedChannel {
    key: u32,
    /// Which one it is on this mixer, whatever its key: a channel brought
    /// back while it still fades out is another.
    serial: u32,
    rack: Rack,
    /// Its low cut, pan, level and meter, as the drums' strip has.
    fader: BusFader,
    sends: [Target; SHARED_SENDS],
    heard: [VolumeRamp; SHARED_SENDS],
    gate: VolumeRamp,
    /// The sends' amounts this frame, and what has come in: from buses
    /// that take the song's room, and past it.
    amounts: [f32; SHARED_SENDS],
    plain: Stereo,
    own: Stereo,
    /// Holds what the plain buses send back by the song environment's
    /// latency (they reach it that much ahead of the others).
    early: Pad,
    /// Holds the channel back to the slowest shared rack.
    pad: Pad,
    /// Removed: frames left of its fade, then of what its pad still holds.
    leaving: Option<(u32, u32)>,
    settled: SharedStrip,
    /// Its volume lane when the program last changed.
    pub(super) volume_from: f32,
    readings: Arc<SharedReadings>,
}
impl std::fmt::Debug for SharedChannel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SharedChannel").field("key", &self.key).finish_non_exhaustive()
    }
}
impl SharedChannel {
    /// A channel at `strip` for a mixer at `rate`, its rack empty. An
    /// ordinary thread.
    pub fn new(rate: f64, strip: SharedStrip) -> Result<Self, Error> {
        if !strip.valid() || !(rate.is_finite() && rate > 0.0) {
            return Err(Error::InvalidParameter);
        }
        let pad = (MAX_ALIGN_SECONDS * rate) as usize + 1;
        let mut fader = BusFader::new();
        fader.gain = Target::constant(strip.gain);
        fader.pan = Target::constant(strip.pan);
        fader.cut = crate::strip::LowCut::new(strip.cut);
        let ramp = |on: bool| VolumeRamp { to: f32::from(on), ..VolumeRamp::UNITY };
        Ok(Self {
            key: strip.key,
            serial: 0,
            rack: Rack::default(),
            fader,
            sends: strip.sends.map(Target::constant),
            heard: strip.heard.map(ramp),
            gate: ramp(strip.open),
            amounts: [0.0; SHARED_SENDS],
            plain: [0.0; 2],
            own: [0.0; 2],
            early: Pad::new(pad),
            pad: Pad::new(pad),
            leaving: None,
            settled: strip,
            volume_from: 1.0,
            readings: Arc::default(),
        })
    }
    pub fn key(&self) -> u32 {
        self.key
    }
    /// Its meters, for the thread that shows them.
    pub fn readings(&self) -> Arc<SharedReadings> {
        self.readings.clone()
    }
    pub(super) fn path(&self) -> Path {
        Path::Shared(self.serial)
    }
    pub(super) fn rack(&mut self) -> &mut Rack {
        &mut self.rack
    }
    pub(super) fn rack_ref(&self) -> &Rack {
        &self.rack
    }
    pub(super) fn fader(&mut self) -> &mut BusFader {
        &mut self.fader
    }
    pub(super) fn send_mut(&mut self, slot: usize) -> Option<&mut Target> {
        self.sends.get_mut(slot)
    }
    fn latency(&self) -> usize {
        self.rack.chain.as_ref().map_or(0, |c| c.latency())
    }
}
/// Where the mixer keeps its shared channels: made on an ordinary thread,
/// swapped in by [`Mixer::add_shared`]. Boxed, so a channel never moves on
/// the audio thread's stack.
#[allow(clippy::vec_box)]
pub type SharedRoom = Vec<Box<SharedChannel>>;
/// The mixer's shared channels and the pad that holds the rest of the mix
/// back to them.
pub(super) struct SharedBoard {
    pub(super) channels: SharedRoom,
    pub(super) pad: Pad,
    /// The last channel's serial.
    taken: u32,
    dry: [VolumeRamp; SHARED_SENDS],
}
impl SharedBoard {
    pub(super) fn new(pad: Pad) -> Self {
        Self {
            channels: Vec::new(),
            pad,
            taken: 0,
            dry: [VolumeRamp::UNITY; SHARED_SENDS],
        }
    }
    /// There is shared work this frame.
    #[inline]
    pub(super) fn running(&self) -> bool {
        !self.channels.is_empty() || self.pad.longest() > 0
    }
    /// Every send's amount at `frame`.
    #[inline]
    pub(super) fn begin(&mut self, frame: u64, rate: f64) {
        for c in &mut self.channels {
            for (slot, amount) in c.amounts.iter_mut().enumerate() {
                *amount = c.sends[slot].value(frame, rate) * c.heard[slot].gain(frame);
            }
        }
    }
    /// Take what a bus sends of `x` (`own`: it comes past the song's room).
    #[inline]
    pub(super) fn take(&mut self, from: &SendFrom, x: Stereo, own: bool) {
        for c in &mut self.channels {
            let amount = from.weigh(&c.amounts);
            if amount != 0.0 {
                add_send(if own { &mut c.own } else { &mut c.plain }, x, amount);
            }
        }
    }
    /// How much of a bus's own sound is heard at `frame`.
    #[inline]
    pub(super) fn dry(&self, from: &SendFrom, frame: u64) -> f32 {
        if self.dry.iter().all(|d| d.to == 1.0 && frame >= d.end) {
            return 1.0;
        }
        let mut gains = [1.0; SHARED_SENDS];
        for (gain, ramp) in gains.iter_mut().zip(&self.dry) {
            *gain = ramp.gain(frame);
        }
        from.weigh_all(&gains, 1.0)
    }
}
/// Whose sound a bus carries this frame, for its sends.
pub(super) enum SendFrom {
    /// Nobody who can send (a preview, the backing).
    None,
    One(usize),
    /// Several strips on one bus: each by its share of the level.
    Several([f32; DESTINATIONS]),
}
impl SendFrom {
    #[inline]
    fn weigh(&self, amounts: &[f32; SHARED_SENDS]) -> f32 {
        self.weigh_all(amounts, 0.0)
    }
    /// `amounts` as this bus takes them, `other` for what belongs to none.
    #[inline]
    fn weigh_all(&self, amounts: &[f32; SHARED_SENDS], other: f32) -> f32 {
        match self {
            Self::None => other,
            Self::One(slot) => amounts[*slot],
            Self::Several(weights) => weights
                .iter()
                .enumerate()
                .map(|(i, w)| w * if i < DRUM_SEND { amounts[i] } else { other })
                .sum(),
        }
    }
}
impl Bus {
    /// Whose sound this bus carries ([`SendFrom`]). Several strips on one
    /// bus are told apart by their levels, as their room amounts are.
    pub(super) fn send_from(&mut self, tracks: usize, drums: bool) -> SendFrom {
        if drums {
            return SendFrom::One(DRUM_SEND);
        }
        match self.routes[..self.route_count] {
            [] => SendFrom::None,
            [one] if one < tracks => SendFrom::One(one),
            [_] => SendFrom::None,
            _ => {
                let total: f32 = self.routes[..self.route_count]
                    .iter()
                    .map(|&d| self.room_level[d])
                    .sum();
                if total > 0.0 {
                    let mut weights = [0.0; DESTINATIONS];
                    for &d in &self.routes[..self.route_count] {
                        weights[if d < tracks { d } else { DESTINATIONS - 1 }] +=
                            self.room_level[d] / total;
                    }
                    self.weights = weights;
                }
                SendFrom::Several(self.weights)
            }
        }
    }
}

impl Mixer {
    fn shared_index(&self, key: u32) -> Option<usize> {
        self.shared
            .channels
            .iter()
            .position(|c| c.key == key && c.leaving.is_none())
    }
    pub(super) fn shared_channel(&self, key: u32) -> Option<&SharedChannel> {
        self.shared_index(key).map(|i| &*self.shared.channels[i])
    }
    pub(super) fn shared_channel_mut(&mut self, key: u32) -> Option<&mut SharedChannel> {
        self.shared_index(key).map(|i| &mut *self.shared.channels[i])
    }
    /// The slowest shared rack: what the rest of the mix waits for.
    pub(super) fn shared_latency(&self) -> usize {
        if !self.aligned {
            return 0;
        }
        self.shared
            .channels
            .iter()
            .map(|c| c.latency())
            .max()
            .unwrap_or(0)
            .min(self.align_cap)
    }
    /// Hold every shared path back to the slowest one.
    pub(super) fn realign_shared(&mut self) {
        let (slowest, early, span) = (
            self.shared_latency(),
            self.environment_latency(),
            self.crossfade,
        );
        self.shared.pad.retarget(slowest, span);
        for c in &mut self.shared.channels {
            c.early.retarget(early, span);
            c.pad.retarget(slowest.saturating_sub(c.latency()), span);
        }
    }
    /// How many shared channels play (one on its way out included).
    pub fn shared_channels(&self) -> usize {
        self.shared.channels.len()
    }
    /// Room for one more channel, made on an ordinary thread: hand it to
    /// [`Self::add_shared`] with the channel.
    pub fn shared_room(channels: usize) -> SharedRoom {
        Vec::with_capacity(channels)
    }
    /// What a shared channel's control is set to, under a lane.
    pub(super) fn shared_rest(&self, target: LaneTarget) -> Option<f64> {
        match target {
            LaneTarget::Send { slot, key } => self.shared_channel(key)?.settled.sends.get(slot).copied(),
            LaneTarget::SharedPan(key) => Some(self.shared_channel(key)?.settled.pan),
            LaneTarget::SharedLowCut(key) => Some(self.shared_channel(key)?.settled.cut),
            _ => None,
        }
    }
    /// Take a prepared `channel` in. `room` is empty storage with place for
    /// every channel and this one; what comes back is the storage it
    /// replaces, for the host to drop off the audio thread, and the channel
    /// itself if it could not be taken in. Allocation-free.
    pub fn add_shared(
        &mut self,
        mut channel: Box<SharedChannel>,
        mut room: SharedRoom,
    ) -> (SharedRoom, Option<Box<SharedChannel>>) {
        if !room.is_empty()
            || room.capacity() <= self.shared.channels.len()
            || self.shared_index(channel.key).is_some()
        {
            return (room, Some(channel));
        }
        if self.shared.channels.is_empty() && self.shared.pad.longest() == 0 {
            // It has not been listening: it starts from silence, passing.
            self.shared.pad.clear();
            self.shared.pad.jump(0);
        }
        if self.received_music {
            // What is sounding fades into it.
            let end = self.frame + (self.rate * GATE_SECONDS).ceil() as u64;
            for heard in &mut channel.heard {
                *heard = VolumeRamp { from: 0.0, to: heard.to, start: self.frame, end };
            }
        }
        self.shared.taken = self.shared.taken.wrapping_add(1);
        channel.serial = self.shared.taken;
        // By key, so the mix is summed in one order however they came.
        let at = self
            .shared
            .channels
            .iter()
            .position(|c| c.key > channel.key)
            .unwrap_or(self.shared.channels.len());
        room.append(&mut self.shared.channels);
        room.insert(at, channel);
        let old = std::mem::replace(&mut self.shared.channels, room);
        self.realign();
        (old, None)
    }
    /// Let channel `key` go: it fades out and waits in
    /// [`Self::take_shared`]. False when there is none.
    pub fn remove_shared(&mut self, key: u32) -> bool {
        let frames = ((LEAVE_SECONDS * self.rate) as u32).max(1);
        let Some(channel) = self.shared_channel_mut(key) else {
            return false;
        };
        channel.leaving = Some((frames, channel.pad.longest() as u32));
        true
    }
    /// A removed channel that has faded out, for the host to drop off the
    /// audio thread.
    pub fn take_shared(&mut self) -> Option<Box<SharedChannel>> {
        let at = self.shared.channels.iter().position(|c| c.leaving == Some((0, 0)))?;
        let channel = self.shared.channels.remove(at);
        // A rack still ringing out behind it went with it.
        for d in self.drains.iter_mut() {
            if d.phase == Phase::Running && d.path == Path::Shared(channel.serial) {
                d.phase = if d.chain.is_some() { Phase::Done } else { Phase::Free };
            }
        }
        self.refresh_drain_mask();
        self.realign();
        Some(channel)
    }
    /// Take every channel's settings, gliding (at once before any music).
    /// Refused as a whole when one is not valid. Allocation-free.
    pub fn set_shared(&mut self, settings: &SharedSettings, tau: f64) -> Result<(), Error> {
        if !settings.strips.iter().all(SharedStrip::valid) || !tau.is_finite() || tau <= 0.0 {
            return Err(Error::InvalidParameter);
        }
        let (frame, rate, live) = (self.frame, self.rate, self.received_music);
        let end = if live { frame + (rate * GATE_SECONDS).ceil() as u64 } else { frame };
        let turn = |ramp: &mut VolumeRamp, on: bool| {
            let to = f32::from(on);
            if ramp.to != to {
                *ramp = VolumeRamp { from: ramp.gain(frame), to, start: frame, end };
            }
        };
        for next in &settings.strips {
            // A lane moves these; what is asked for is kept under it.
            let key = next.key;
            let pan_held = self.volume_lanes.holds(LaneTarget::SharedPan(key));
            let cut_held = self.volume_lanes.holds(LaneTarget::SharedLowCut(key));
            let sent: [bool; SHARED_SENDS] =
                std::array::from_fn(|slot| self.volume_lanes.holds(LaneTarget::Send { slot, key }));
            let Some(c) = self.shared_channel_mut(key) else {
                continue;
            };
            let was = std::mem::replace(&mut c.settled, *next);
            if live {
                if was.gain != next.gain {
                    c.fader.gain.set_current(next.gain, frame, tau, rate);
                }
                if was.pan != next.pan && !pan_held {
                    c.fader.pan.set_current(next.pan, frame, tau, rate);
                }
                if was.cut != next.cut && !cut_held {
                    c.fader.cut.set(next.cut, frame, tau, rate);
                }
                for (((target, &was), &next), held) in c.sends.iter_mut().zip(&was.sends).zip(&next.sends).zip(sent) {
                    if was != next && !held {
                        target.set_current(next, frame, 0.05, rate);
                    }
                }
            } else {
                c.fader.gain = Target::constant(next.gain);
                c.fader.pan = Target::constant(next.pan);
                c.fader.cut = crate::strip::LowCut::new(next.cut);
                c.sends = next.sends.map(Target::constant);
            }
            turn(&mut c.gate, next.open);
            for (ramp, &on) in c.heard.iter_mut().zip(&next.heard) {
                turn(ramp, on);
            }
        }
        for (ramp, &on) in self.shared.dry.iter_mut().zip(&settings.dry) {
            turn(ramp, on);
        }
        Ok(())
    }
    /// Publish every channel's meters ([`SharedReadings`]). Call at the
    /// meters' own pace: it reads a window of samples a channel.
    pub fn read_shared_meters(&mut self) {
        for c in &mut self.shared.channels {
            if c.readings.wanted.swap(1, Ordering::Relaxed) == 0 {
                c.fader.meter.enable();
            }
            let level = c.fader.meter.read();
            c.readings.peak.store(level.peak.to_bits(), Ordering::Relaxed);
            c.readings.rms.store(level.rms.to_bits(), Ordering::Relaxed);
            let reductions = chain_reductions_db::<SHARED_UNITS>(c.rack.chain.as_deref());
            for (to, db) in c.readings.reductions.iter().zip(reductions) {
                to.store(db.to_bits(), Ordering::Relaxed);
            }
        }
    }
    /// The rest of the mix (`mix`, before the master strip) held back to
    /// the shared channels, and what they give added to it.
    pub(super) fn shared_stage(&mut self, mix: Stereo) -> Stereo {
        let (frame, rate, span) = (self.frame, self.rate, self.crossfade);
        let mut out = if self.aligned {
            if mix != [0.0; 2] {
                self.tail_until = self.tail_until.max(frame.saturating_add(
                    self.shared.pad.longest() as u64 + self.output_tail as u64 + 1,
                ));
            }
            self.shared.pad.process(mix, span)
        } else {
            mix
        };
        // A stem: one channel alone, or none of them.
        let keep = self.mix.shared;
        if keep.is_some() {
            out = [0.0; 2];
        }
        let returns = self.mix.isolate.is_none();
        let mut changed = false;
        for c in self.shared.channels.iter_mut() {
            let mut plain = std::mem::take(&mut c.plain);
            let own = std::mem::take(&mut c.own);
            if self.aligned {
                plain = c.early.process(plain, span);
            }
            let x = [plain[0] + own[0], plain[1] + own[1]];
            let r = run_rack(
                &mut c.rack,
                &mut self.drains,
                self.drain_mask,
                Path::Shared(c.serial),
                x,
                span,
                self.evict,
                self.chain_cap,
                (CHAIN_IDLE_SECONDS * rate) as u64,
            );
            changed |= r.changed;
            if x != [0.0; 2] || r.remaining > 0 {
                let tail = c
                    .rack
                    .chain
                    .as_ref()
                    .map_or(0, |chain| chain.tail_frames().min(self.chain_cap));
                self.tail_until = self.tail_until.max(frame.saturating_add(
                    tail.max(r.remaining)
                        + (c.early.longest() + c.pad.longest() + self.output_tail) as u64
                        + 1,
                ));
            }
            let gate = c.gate.gain(frame);
            let mut y = r.y;
            if gate != 1.0 {
                y = y.map(|s| s * gate);
            }
            if let Some((left, held)) = c.leaving.as_mut() {
                let fade = *left as f32 / ((LEAVE_SECONDS * rate) as u32).max(1) as f32;
                y = y.map(|s| s * fade);
                if *left > 0 {
                    *left -= 1;
                } else {
                    *held = held.saturating_sub(1);
                }
            }
            y = c.fader.process(y, frame, rate);
            y = self.volume_lanes.apply_shared(c.key, c.volume_from, y, frame);
            if self.aligned {
                y = c.pad.process(y, span);
            }
            if returns && keep.is_none_or(|key| key == c.key) {
                out = [out[0] + y[0], out[1] + y[1]];
            }
        }
        if changed {
            self.refresh_drain_mask();
        }
        out
    }
}
