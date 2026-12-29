//! Shared post-voice graph. Tracks retain separate per-instrument strips;
//! instrument compressors are shared, backing bypasses tracks, and room/master
//! processing feeds a recording tap before click and monitor gain. All storage
//! and room preparation precede rendering. Mixer naming/dB policy stays in Core.
pub mod block;
mod lanes;
mod shared;
pub use lanes::{Lane, LaneScale, LaneTarget, LANE_STEP, LOW_CUT_OFF};
pub use shared::{
    SharedChannel, SharedRoom, SharedReadings, SharedSettings, SharedStrip, SHARED_SENDS, SHARED_UNITS,
};
use shared::{SendFrom, SharedBoard};
use crate::{
    biquad::{Biquad, Coefficients, Kind},
    chain::{
        key_order, limiter::Limiter, Chain, ChainError, Keys, ParamSet, Swap, MAX_KEY_TRACKS,
    },
    compressor::Compressor,
    convolver::Convolver,
    instrument::{input_bus, BusProfile, BUSES, COUNT, INPUT_BUSES},
    strip::{Band, Field, Parameters, Specification, Strip},
    waveshaper::{Curve, Kernel2x, Shaper4x},
    Error, Target,
};
pub type Stereo = [f32; 2];
/// Graph options a host chooses at construction. The website's graph (and
/// the parity gates that hold it to the frozen Web Audio graph) uses the
/// default; the desktop host turns alignment on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Options {
    /// Line every path up at the monitor. Each bus is held back by a delay
    /// line to the slowest path (at least the instrument look-ahead, more
    /// when a chain's latency exceeds it), the click lane is held back by
    /// that plus the output guard, and a bus whose compressor cannot
    /// compress (ratio 1, the audio-input buses) runs without look-ahead, so
    /// its attitude chain's latency fits inside the shared budget. Off, the
    /// graph is the website's, sample for sample.
    pub aligned: bool,
    /// The desktop's output stage: after the master strip, the make-up
    /// gain ([`OUTPUT_MAKEUP_DB`]) and the look-ahead true-peak limiter
    /// ([`OUTPUT_CEILING_DB`]) in place of the soft-clip output guard. Off,
    /// the website's stage (the guard) and levels, sample for sample.
    pub limiter: bool,
}
/// What of the mix a render keeps, chosen at construction: all of it
/// ([`Mix::FULL`], the default), or one strip's share of it (a stem). What
/// it leaves out still runs (every bus, chain, rack and pad), so what it
/// keeps sounds, and lines up, exactly as it does in the whole mix.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mix {
    /// One strip alone: a track (its index), or, at [`Mixer::tracks`], the
    /// non-track destination (the drums; the backing too). A bus that
    /// carries the strip hears only the strip's input; every other bus runs
    /// as it does in the mix (a sidechain key still hears it) but does not
    /// reach the output, and nor does the external music.
    pub isolate: Option<usize>,
    /// The master stage after the master strip: the master rack and the
    /// output limiter (or the website's guard). Off, the rack's blocks are
    /// switched off and the output stage is a pure delay of its latency,
    /// so the output stays sample-aligned with the mastered mix. The
    /// master strip and the make-up gain, plain gains, stay: a set of
    /// stems adds up to the mix as it enters the limiter.
    pub master: bool,
    /// The space: the song room (or song environment) and every bus
    /// chain's own environment (its rooms, plates and delays: the blocks in
    /// its environment field). Off, the room stage passes its input at
    /// unity and those blocks are switched off as their chains arrive, at
    /// once; they keep their latency, so nothing moves in time. Attitude
    /// blocks and racks stay.
    pub space: bool,
    /// One shared channel alone ([`SharedStrip::key`]): what it gives back
    /// for everything sent to it, as in the whole mix, and nothing else.
    /// With [`Self::isolate`] no shared channel reaches the output.
    pub shared: Option<u32>,
}
impl Mix {
    /// The whole mix: every strip, its space and the master stage.
    pub const FULL: Self = Self {
        isolate: None,
        master: true,
        space: true,
        shared: None,
    };
}
impl Default for Mix {
    fn default() -> Self {
        Self::FULL
    }
}
/// Switch off `chain`'s blocks in `field` (every block: `None`) at once,
/// before it runs; they keep their latency (what a [`Mix`] leaves out).
fn switch_off(chain: &mut Chain, field: Option<crate::chain::Field>) {
    for block in 0..chain.blocks() {
        if field.is_none() || chain.field(block) == field {
            let _ = chain.set_enabled_now(block, false);
        }
    }
}
/// The desktop's make-up gain after the master strip, into the output
/// limiter (gain staging). With only a soft clipper (knee at -3.1 dBFS) the whole mix would have to be cut 4.5
/// dB to stay under it (a song on the stock Piano at rest: -18.1 LUFS, true peak -6.7 dBTP). With a true-peak
/// limiter at the end, the mix plays 5.5 dB louder: +1 dB is the most that leaves the limiter idle on
/// that song at rest (now -12.6 LUFS, -1.2 dBTP), and the worst
/// single-instrument cases (Piano open, hardest Hammer, full Pedal; forte
/// chords) take 0.8 to 1.6 dB of limiting. One number for the whole mix,
/// after every instrument, chain, room and the master strip, so no sound
/// and no balance changes (`docs/gain-staging.md`, `native-audio`
/// `bounce::level_tests`).
pub const OUTPUT_MAKEUP_DB: f32 = 1.0;
/// The output limiter's ceiling (true peak at the recording tap).
pub const OUTPUT_CEILING_DB: f64 = -1.0;
/// The output limiter's release time constant.
pub const OUTPUT_RELEASE_SECONDS: f64 = 0.2;
/// The click bus's gain into the monitor (the website's `metroGain` too):
/// the click lane (`note_dsp::click`) at this, then the volume.
pub const CLICK_BUS_GAIN: f32 = 0.5;
/// The monitor guard's ceiling, just under the device's full scale, and its
/// release time constant ([`MonitorGuard`]).
pub const MONITOR_CEILING: f32 = 0.99;
pub const MONITOR_RELEASE_SECONDS: f64 = 0.08;
/// The monitor's sum: the music (the `pre_master` tap), the click bus and
/// the input monitor, at the volume. The music is limited to -1 dBTP. With
/// the metronome at 100% and default monitor volume a click peaks at -6 dBFS
/// (-3 for an accent), so a click on a loud chord can exceed full scale.
/// Then, and only then, the guard
/// lowers the music (and the input monitor) for that moment, at once, and
/// lets it back over [`MONITOR_RELEASE_SECONDS`]: the click itself is never
/// touched, so it is never squashed or pumped away, and the click never
/// drives the sum into the device's hard clip. Below the ceiling, and with
/// no click, the sum is exactly the plain sum.
/// The monitor only: no take, bounce or export hears the click or this.
#[derive(Clone, Copy, Debug)]
pub struct MonitorGuard {
    // In f64: the release's steps near 1 are below an f32's resolution.
    duck: f64,
    release: f64,
}
impl MonitorGuard {
    pub fn new(rate: f64) -> Self {
        Self {
            duck: 1.0,
            release: 1.0 - (-1.0 / (MONITOR_RELEASE_SECONDS * rate)).exp(),
        }
    }
    /// The music's gain now (1 while the guard is idle).
    pub fn gain(&self) -> f32 {
        self.duck as f32
    }
    /// One frame: `music` (the `pre_master` tap), `input` (the input
    /// monitor), `click` (the click lane, before [`CLICK_BUS_GAIN`]) and
    /// `gain` (the volume; 0 muted).
    pub fn process(&mut self, music: Stereo, input: Stereo, click: Stereo, gain: f32) -> Stereo {
        let mut sum = [
            music[0] + click[0] * CLICK_BUS_GAIN,
            music[1] + click[1] * CLICK_BUS_GAIN,
        ];
        // Preserve the existing signed-zero/rounding path for the native host.
        if input != [0.0; 2] {
            sum[0] += input[0];
            sum[1] += input[1];
        }
        let plain = sum.map(|sample| sample * gain);
        // Only a click is guarded: without one the sum stays as it was (the
        // music is already limited; the website's floating monitor keeps an
        // over-unity input monitor whole).
        let clicking = click != [0.0; 2];
        if self.duck == 1.0 && (!clicking || plain.iter().all(|x| x.abs() <= MONITOR_CEILING)) {
            return plain;
        }
        let m = [(music[0] + input[0]) * gain, (music[1] + input[1]) * gain];
        let c = [
            click[0] * CLICK_BUS_GAIN * gain,
            click[1] * CLICK_BUS_GAIN * gain,
        ];
        let released = self.duck + (1.0 - self.duck) * self.release;
        let mut duck = if released > 0.999 { 1.0 } else { released };
        if clicking {
            for (&m, &c) in m.iter().zip(&c) {
                let (m, c) = (f64::from(m), f64::from(c));
                let y = m * duck + c;
                if y.abs() > f64::from(MONITOR_CEILING) && m != 0.0 {
                    let target = f64::from(MONITOR_CEILING).copysign(y);
                    duck = duck.min(((target - c) / m).clamp(0.0, 1.0));
                }
            }
        }
        self.duck = duck;
        let d = duck as f32;
        [m[0] * d + c[0], m[1] * d + c[1]]
    }
}
/// The output limiter's look-ahead: its gain ramps are this long. With the
/// detector's own 15 frames it delays the output 63 frames at 48 kHz
/// (1.31 ms), less than the soft-clip guard it replaces (192 frames).
pub const OUTPUT_LOOKAHEAD_SECONDS: f64 = 0.001;
/// Frames the output stage `options` choose delays the music at `rate`:
/// the limiter's look-ahead, or the guard's resampling.
pub fn output_latency_frames(rate: f64, options: Options) -> usize {
    if options.limiter {
        crate::chain::limiter::latency_frames(f64::from(rate as f32), OUTPUT_LOOKAHEAD_SECONDS)
    } else {
        Shaper4x::latency_frames()
    }
}
/// The longest a path is held back in aligned mode (beyond it a path stays
/// late: its chain is longer than any the desktop ships).
pub const MAX_ALIGN_SECONDS: f64 = 0.05;
/// A delay line that holds a path back to the slowest one (aligned mode).
/// Its delay changes by crossfading from the old tap to the new one over
/// the swap crossfade, so a re-pad never cuts; a change asked for during a
/// glide waits for it to finish. Fixed storage, prepared with the mixer.
struct Pad {
    line: Box<[Stereo]>,
    write: usize,
    delay: usize,
    /// The tap being left during a glide.
    from: usize,
    /// Glide frames left (0: none).
    left: u32,
    /// The delay asked for during a glide.
    next: Option<usize>,
    /// Cleared: the next delay is taken at once (nothing to glide from).
    fresh: bool,
}
impl Pad {
    /// No storage (unaligned mode never runs a pad).
    fn none() -> Self {
        Self::new(0)
    }
    fn new(frames: usize) -> Self {
        Self {
            line: vec![[0.0; 2]; frames].into_boxed_slice(),
            write: 0,
            delay: 0,
            from: 0,
            left: 0,
            next: None,
            fresh: true,
        }
    }
    /// The longest it holds a sample back now.
    fn longest(&self) -> usize {
        if self.left > 0 {
            self.delay.max(self.from).max(self.next.unwrap_or(0))
        } else {
            self.delay
        }
    }
    /// Glide to `delay` (at once when fresh).
    fn retarget(&mut self, delay: usize, span: u32) {
        let delay = delay.min(self.line.len().saturating_sub(1));
        if self.fresh {
            self.jump(delay);
        } else if self.left > 0 {
            self.next = (delay != self.delay).then_some(delay);
        } else if delay != self.delay {
            self.from = self.delay;
            self.delay = delay;
            self.left = span;
        }
    }
    /// Take `delay` at once (the path is silent).
    fn jump(&mut self, delay: usize) {
        self.delay = delay.min(self.line.len().saturating_sub(1));
        self.left = 0;
        self.next = None;
        self.fresh = false;
    }
    /// Silence the line; the next delay is taken at once.
    fn clear(&mut self) {
        self.line.fill([0.0; 2]);
        self.left = 0;
        self.next = None;
        self.fresh = true;
    }
    #[inline]
    fn tap(&self, delay: usize) -> Stereo {
        // retarget and jump keep delay < line.len(), so one wrap suffices.
        let index = if self.write >= delay {
            self.write - delay
        } else {
            self.line.len() - (delay - self.write)
        };
        self.line[index]
    }
    #[inline]
    fn process(&mut self, x: Stereo, span: u32) -> Stereo {
        self.line[self.write] = x;
        let y = if self.left > 0 {
            let old = self.left as f32 / span as f32;
            let a = self.tap(self.from);
            let b = self.tap(self.delay);
            self.left -= 1;
            if self.left == 0 {
                if let Some(next) = self.next.take() {
                    self.retarget(next, span);
                }
            }
            [
                a[0] * old + b[0] * (1.0 - old),
                a[1] * old + b[1] * (1.0 - old),
            ]
        } else {
            self.tap(self.delay)
        };
        self.write += 1;
        if self.write == self.line.len() {
            self.write = 0;
        }
        y
    }
}
#[derive(Clone, Copy, Debug)]
pub struct Monitor {
    pub volume: f64,
    pub muted: bool,
}
/// Initial controls and absolute sample clock supplied by either platform.
/// The room has independent relative history; all live control times are global.
#[derive(Clone, Copy, Debug)]
pub struct Configuration<'a> {
    pub rate: f64,
    pub frame: u64,
    pub bands: [Band; 3],
    pub tracks: &'a [Parameters],
    pub master: Parameters,
    pub reverb: f64,
    pub monitor: Monitor,
}
#[derive(Clone, Copy, Debug)]
pub struct Taps {
    pub pre_master: Stereo,
    pub monitor: Stereo,
    pub master_strip: Stereo,
}
struct Track {
    values: Parameters,
    instances: [Option<Strip>; BUSES],
    input: [Stereo; BUSES],
    sample: Stereo,
}
struct Bus {
    profile: BusProfile,
    compressor: Compressor,
    lowpass: Option<[Biquad; 2]>,
    active: bool,
    routes: Box<[usize]>,
    route_count: usize,
    backing: Stereo,
    /// The bus's effect chain (attitude, then environment), after its
    /// preset processing.
    chain: Option<Box<Chain>>,
    /// The chain has its own environment: the bus skips the shared song
    /// environment (room).
    own_environment: bool,
    onsets: Onsets,
    /// Frames the chain's input has been silent (see [`CHAIN_IDLE_SECONDS`]).
    idle: u64,
    /// Aligned mode: the compressor cannot compress (ratio 1), so the bus
    /// plays its input without the look-ahead (the compressor still runs,
    /// so a live swap can move between the two).
    bypass: bool,
    /// On a bus several strips play through: how loud each was of late,
    /// and the room amount that came of it.
    room_level: [f32; DESTINATIONS],
    room_last: RoomAmount,
    /// Each strip's share of the bus when it was last heard, for its sends
    /// to shared channels.
    weights: [f32; DESTINATIONS],
    /// Frames left of a turn from the other way out (`own_environment`),
    /// when an old and a new chain leave the strip's rack as one.
    turn: u32,
}
/// Most note-ons a bus holds before their frame arrives.
const ONSETS: usize = 32;
/// Pending note-on frames of a bus, for `notes` keys.
#[derive(Clone, Copy)]
struct Onsets {
    items: [(u64, f32); ONSETS],
    count: usize,
    next: u64,
}
impl Onsets {
    const EMPTY: Self = Self {
        items: [(0, 0.0); ONSETS],
        count: 0,
        next: u64::MAX,
    };
    fn push(&mut self, frame: u64, velocity: f32) {
        if self.count == ONSETS {
            // Full: the pulse joins the pending one nearest in time (the
            // louder velocity wins), so no pulse is lost.
            let (i, _) = self.items[..self.count]
                .iter()
                .enumerate()
                .min_by_key(|(_, (f, _))| f.abs_diff(frame))
                .unwrap();
            let (f, v) = self.items[i];
            self.items[i] = (f.min(frame), v.max(velocity));
        } else {
            self.items[self.count] = (frame, velocity);
            self.count += 1;
        }
        self.next = self.next.min(frame);
    }
    /// The largest velocity due at `frame` (removing them), else 0.
    #[inline]
    fn take(&mut self, frame: u64) -> f32 {
        if self.next > frame {
            return 0.0;
        }
        let mut velocity = 0.0f32;
        let mut i = 0;
        self.next = u64::MAX;
        while i < self.count {
            let (f, v) = self.items[i];
            if f <= frame {
                velocity = velocity.max(v);
                self.count -= 1;
                self.items[i] = self.items[self.count];
            } else {
                self.next = self.next.min(f);
                i += 1;
            }
        }
        velocity
    }
}
/// The transport's beat grid, for `beat` keys: beats fall at
/// `origin + k * period` frames (the click may be muted; the grid is
/// still the tempo).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BeatGrid {
    /// A frame (on the mixer's clock) where a beat falls.
    pub origin: f64,
    /// Frames per beat (`rate * 60 / bpm`).
    pub period: f64,
}
impl BeatGrid {
    /// The grid for `bpm` at `rate` with a beat at frame `origin`.
    pub fn new(rate: f64, bpm: f64, origin: f64) -> Option<Self> {
        let period = rate * 60.0 / bpm;
        (bpm.is_finite() && origin.is_finite() && (20.0..=400.0).contains(&bpm))
            .then_some(Self { origin, period })
    }
}
impl Bus {
    fn new(rate: f64, profile: BusProfile, tracks: usize) -> Result<Self, Error> {
        Self::with_routes(rate, profile, vec![0; tracks + 1].into_boxed_slice())
            .map_err(|(error, _)| error)
    }
    /// A bus over existing route storage (handed back on error, so a
    /// refused reconfiguration frees nothing).
    fn with_routes(
        rate: f64,
        profile: BusProfile,
        routes: Box<[usize]>,
    ) -> Result<Self, (Error, Box<[usize]>)> {
        let lowpass = match profile
            .lowpass
            .map(|hz| {
                Coefficients::new(Kind::Lowpass, rate, hz, 1.0, 0.0).map(|c| [Biquad::new(c); 2])
            })
            .transpose()
        {
            Ok(lowpass) => lowpass,
            Err(error) => return Err((error, routes)),
        };
        let compressor = match Compressor::new(rate, profile.compressor) {
            Ok(compressor) => compressor,
            Err(error) => return Err((error, routes)),
        };
        Ok(Self {
            profile,
            compressor,
            lowpass,
            active: false,
            routes,
            route_count: 0,
            backing: [0.0; 2],
            chain: None,
            own_environment: false,
            onsets: Onsets::EMPTY,
            idle: FRESH,
            bypass: false,
            room_level: [0.0; DESTINATIONS],
            room_last: RoomAmount::default(),
            weights: [0.0; DESTINATIONS],
            turn: 0,
        })
    }
    /// Check `profile` at `rate`: its lowpass, if any.
    /// The room amounts of what plays through this bus: its one strip's
    /// (the drums', on their bus). Where several strips share a bus (an old
    /// built-in instrument on two tracks, a preview beside a track), each
    /// keeps its own as far as a bus that sums them first allows: exactly
    /// while they agree or one plays alone, else by their levels.
    fn room_amounts(
        &mut self,
        amounts: &[RoomAmount; ROOM_SENDS + 1],
        tracks: usize,
        drums: bool,
    ) -> RoomAmount {
        if drums {
            return amounts[DRUM_SEND];
        }
        let routes = &self.routes[..self.route_count];
        let of = |destination: usize| {
            amounts[if destination < tracks { destination } else { OTHER_SEND }]
        };
        let Some(&first) = routes.first() else {
            return self.room_last;
        };
        let first = of(first);
        if routes
            .iter()
            .all(|&d| of(d).plain == first.plain && of(d).own == first.own)
        {
            self.room_last = first;
            return first;
        }
        let total: f32 = routes.iter().map(|&d| self.room_level[d]).sum();
        if total > 0.0 {
            let mut mixed = RoomAmount::default();
            for &d in routes {
                let share = self.room_level[d] / total;
                mixed.plain += of(d).plain * share;
                mixed.own += of(d).own * share;
            }
            self.room_last = mixed;
        }
        self.room_last
    }
    fn lowpass_for(rate: f64, profile: BusProfile) -> Result<Option<Coefficients>, Error> {
        if !profile.compressor.valid() {
            return Err(Error::InvalidParameter);
        }
        profile
            .lowpass
            .map(|hz| Coefficients::new(Kind::Lowpass, rate, hz, 1.0, 0.0))
            .transpose()
    }
    /// Start over with `profile` in place, as [`Self::with_routes`] would
    /// (the routes, activity and chain stay). Nothing of the bus's size is
    /// built on the caller's stack.
    fn restart(&mut self, profile: BusProfile, lowpass: Option<Coefficients>) {
        self.compressor
            .configure(profile.compressor)
            .expect("checked profile");
        self.lowpass = lowpass.map(|c| [Biquad::new(c); 2]);
        self.profile = profile;
        self.backing = [0.0; 2];
        self.onsets = Onsets::EMPTY;
        self.idle = FRESH;
        self.turn = 0;
    }
    /// Take `profile` while sounding: the compressor keeps its look-ahead
    /// and envelopes (new settings from its next control quantum), the
    /// lowpass its history. A bus that has not been running starts warm.
    fn retune(&mut self, profile: BusProfile, lowpass: Option<Coefficients>) {
        if !self.active {
            self.restart(profile, lowpass);
            self.compressor.warm();
            return;
        }
        if profile.compressor != self.profile.compressor {
            self.compressor
                .set_parameters(profile.compressor)
                .expect("checked profile");
        }
        if profile.lowpass != self.profile.lowpass {
            match (self.lowpass.as_mut(), lowpass) {
                (Some(filters), Some(c)) => filters.iter_mut().for_each(|f| f.retune(c)),
                (_, lowpass) => self.lowpass = lowpass.map(|c| [Biquad::new(c); 2]),
            }
        }
        self.profile = profile;
    }
    /// The input after the input gain and lowpass, before the compressor.
    fn shaped(&mut self, input: Stereo) -> Stereo {
        let mut input = input.map(|x| x * self.profile.input_gain as f32);
        if let Some(filters) = &mut self.lowpass {
            for (sample, filter) in input.iter_mut().zip(filters) {
                *sample = filter.process(*sample);
            }
        }
        input
    }
    fn process(&mut self, input: Stereo) -> Stereo {
        let input = self.shaped(input);
        self.compressor
            .process(input)
            .map(|x| x * self.profile.output_gain as f32)
    }
    /// Aligned mode: the compressed output and the one without look-ahead
    /// (the compressor's input), both after the output gain.
    fn process_both(&mut self, input: Stereo) -> (Stereo, Stereo) {
        let input = self.shaped(input);
        let gain = self.profile.output_gain as f32;
        let compressed = self.compressor.process(input).map(|x| x * gain);
        (compressed, input.map(|x| x * gain))
    }
    fn render_head(&mut self, sum: Stereo, aligned: bool) -> (Stereo, Stereo) {
        if aligned {
            let (compressed, direct) = self.process_both(sum);
            if self.bypass {
                (direct, compressed)
            } else {
                (compressed, direct)
            }
        } else {
            let x = self.process(sum);
            (x, x)
        }
    }
    /// Whether `profile` runs without look-ahead in aligned mode.
    fn bypasses(profile: BusProfile) -> bool {
        profile.compressor.ratio == 1.0
    }
    /// Frames the bus's own processing delays it in aligned mode.
    fn latency(&self, bypass: bool) -> usize {
        if bypass {
            0
        } else {
            self.compressor.latency_frames()
        }
    }
}
/// How long a live swap crossfades the outgoing processing into the
/// incoming one.
const CROSSFADE_SECONDS: f64 = 0.02;
/// How quickly an old drain fades to leave room for newer ones.
const EVICT_SECONDS: f64 = 0.05;
/// Outgoing chains that may ring out at once, over every bus and the song.
pub const DRAINS: usize = 8;
/// Drains kept free for a burst of swaps (a reopened song changes both
/// tracks and the song at once): past `DRAINS - KEEP_FREE` ringing, the
/// oldest fades.
const KEEP_FREE: usize = 3;
/// The song environment's bit in `drain_mask` (buses use their index).
const SONG: u64 = 1 << 63;
/// The bit any shared channel's rack rings out under.
const SHARED: u64 = 1 << 62;
/// What an outgoing chain was part of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Path {
    Bus(usize),
    Song,
    /// A strip's rack ([`RackPlace`], by [`RackPlace::index`]).
    Rack(usize),
    /// A shared channel's rack, by the channel's serial.
    Shared(u32),
}
impl Path {
    fn bit(self) -> u64 {
        match self {
            Self::Bus(bus) => 1 << bus,
            Self::Song => SONG,
            Self::Rack(rack) => 1 << (RACK_BIT + rack as u32),
            Self::Shared(_) => SHARED,
        }
    }
}
/// The racks' bits in `drain_mask` start here (after every bus's).
const RACK_BIT: u32 = BUSES as u32;
/// A rack per track's input bus, the drums' fader and the master.
pub const RACKS: usize = INPUT_BUSES + 2;
const _: () = assert!(RACK_BIT as usize + RACKS <= 62);
/// Where a strip's insert chain (its rack, a chain of effect units the
/// player builds on the Mixer) plays.
///
/// - `Track(t)`: after track `t`'s sound slot (its input bus: the bus head,
///   the track's attitude and environment), before the song environment.
///   A host plays a track with a rack through its slot.
/// - `Fader`: after the drums' bus and chain, before their fader.
/// - `Master`: after the master strip, before the make-up gain and the
///   output limiter (which always stays last).
/// - `Shared(key)`: a shared channel's own ([`SharedChannel`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RackPlace {
    Track(usize),
    Fader,
    Master,
    Shared(u32),
}
impl RackPlace {
    /// The strip's place among the mixer's own ([`RACKS`]); none for a
    /// shared channel, which is found by its key.
    pub fn index(self) -> Option<usize> {
        match self {
            Self::Track(t) if t < INPUT_BUSES => Some(t),
            Self::Track(_) => None,
            Self::Fader => Some(INPUT_BUSES),
            Self::Master => Some(INPUT_BUSES + 1),
            Self::Shared(_) => None,
        }
    }
}
const FADER_RACK: usize = INPUT_BUSES;
/// Where a bus can play to: a track each, then what belongs to none.
const DESTINATIONS: usize = INPUT_BUSES + 1;
/// The room sends a host can set ([`Mixer::set_room_send`]): one for each
/// track, then the drums'.
pub const ROOM_SENDS: usize = INPUT_BUSES + 1;
/// The drums' room send.
pub const DRUM_SEND: usize = INPUT_BUSES;
/// What belongs to no track (a preview, the demo's backing): the song's
/// room amount ([`Mixer::set_reverb`]).
const OTHER_SEND: usize = ROOM_SENDS;
/// How fast a shared bus's note of who is playing through it falls
/// ([`Bus::room_amounts`]): about 20 ms at 48 kHz.
const ROOM_LEVEL_DECAY: f32 = 0.999;
/// One send's amounts this frame: into the room from a bus that takes the
/// song's room, and from a bus with an environment of its own.
#[derive(Clone, Copy, Default)]
struct RoomAmount {
    plain: f32,
    own: f32,
}
const MASTER_RACK: usize = INPUT_BUSES + 1;

/// Host-prepared gain curves. Only the control thread allocates these.
/// The callback and its workers sample the same absolute frame clock.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct VolumeProgram {
    pub origin: i64,
    pub beats_per_frame: f64,
    pub offset: f64,
    pub repeat: f64,
    pub glide_beats: f64,
    pub points: [Vec<[f64; 2]>; RACKS],
    /// The shared channels', by key.
    pub shared: Vec<(u32, Vec<[f64; 2]>)>,
    /// What moves other controls ([`lanes`]).
    pub lanes: Vec<Lane>,
}
impl VolumeProgram {
    #[inline]
    fn gain(&self, strip: usize, frame: u64) -> f32 {
        self.gain_on(&self.points[strip], frame)
    }
    fn shared_gain(&self, key: u32, frame: u64) -> f32 {
        self.shared.iter().find(|(k, _)| *k == key).map_or(1., |(_, points)| self.gain_on(points, frame))
    }
    #[inline]
    fn gain_on(&self, points: &[[f64; 2]], frame: u64) -> f32 {
        if points.is_empty() { return 1.; }
        let b = (frame as f64 - self.origin as f64).max(0.) * self.beats_per_frame;
        let wrapped = self.repeat > 0. && b >= self.repeat;
        let phase = if wrapped { b % self.repeat } else { b };
        let gain = Self::at(points, self.offset + phase);
        // Meet at the quieter boundary gain. Ramp down just before a
        // falling wrap, or up just after a rising wrap. Never lift a fade.
        let glide = self.glide_beats.min(self.repeat * 0.5);
        if glide > 0. && (phase > self.repeat - glide || (wrapped && phase < glide)) {
            let start = Self::at(points, self.offset);
            let end = Self::at(points, self.offset + self.repeat);
            if end < start && phase < glide {
                return gain.min(end + (1. - end) * (phase / glide) as f32);
            }
            if start < end && phase > self.repeat - glide {
                return gain.min(start + (1. - start) * ((self.repeat - phase) / glide) as f32);
            }
        }
        gain
    }
    #[inline]
    fn at(points: &[[f64; 2]], beat: f64) -> f32 {
        let i = points.partition_point(|p| p[0] <= beat);
        if i == 0 { return points[0][1] as f32; }
        let [a, x] = points[i-1];
        let Some(&[end, y]) = points.get(i) else { return x as f32; };
        (x + (y - x) * ((beat - a) / (end - a))) as f32
    }
}

/// Live mute gates and song automation have independent clocks. The short
/// blend is only for a discontinuity (edit, seek or transport change).
struct StripVolumes {
    gates: [VolumeRamp; RACKS],
    program: Option<Box<VolumeProgram>>,
    previous: [f32; RACKS],
    blend: VolumeRamp,
    /// When the program came.
    since: u64,
}
impl StripVolumes {
    #[inline]
    fn automation(&self, strip: usize, frame: u64) -> f32 {
        let to = self.program.as_ref().map_or(1., |p| p.gain(strip, frame));
        if frame >= self.blend.end { return to; }
        let from = self.previous[strip];
        from + (to - from) * self.blend.gain(frame)
    }
    /// The same for shared channel `key`, whose curve was at `from`.
    fn shared_automation(&self, key: u32, from: f32, frame: u64) -> f32 {
        let to = self.program.as_ref().map_or(1., |p| p.shared_gain(key, frame));
        if frame >= self.blend.end { return to; }
        from + (to - from) * self.blend.gain(frame)
    }
    #[inline]
    fn apply_shared(&self, key: u32, from: f32, x: Stereo, frame: u64) -> Stereo {
        let g = self.shared_automation(key, from, frame);
        if g == 1. { x } else { [x[0] * g, x[1] * g] }
    }
    #[inline]
    fn apply(&self, strip: usize, x: Stereo, frame: u64) -> Stereo {
        let Some(gate) = self.gates.get(strip) else { return x };
        let g = gate.gain(frame) * self.automation(strip, frame);
        [x[0] * g, x[1] * g]
    }
}

/// One independent gain per strip. The realtime mixer reads the same ramp
/// by absolute frame from both its worker jobs and its scalar path.
#[derive(Clone, Copy)]
struct VolumeRamp {
    from: f32,
    to: f32,
    start: u64,
    end: u64,
}
impl VolumeRamp {
    const UNITY: Self = Self { from: 1., to: 1., start: 0, end: 0 };
    #[inline]
    fn gain(self, frame: u64) -> f32 {
        if frame >= self.end {
            self.to
        } else {
            let t = frame.saturating_sub(self.start) as f32 / (self.end - self.start) as f32;
            self.from + (self.to - self.from) * t
        }
    }
}
/// A strip's rack: its chain and how long its input has been silent.
#[derive(Default)]
struct Rack {
    chain: Option<Box<Chain>>,
    idle: u64,
    /// The layout the host published it as.
    layout: u64,
}
/// What a rack gave this frame (see [`run_rack`]).
struct RackOut {
    y: Stereo,
    /// The longest a drain on it still rings.
    remaining: u64,
    changed: bool,
}
/// Run the rack on `path` one frame over `x`: its outgoing chains (a live swap)
/// hear their crossfading share and ring out, the live chain hears the
/// rest. A rack whose input has been silent for its tail plus
/// [`CHAIN_IDLE_SECONDS`] sleeps (silence out, nothing runs).
#[allow(clippy::too_many_arguments)]
fn run_rack(
    rack: &mut Rack,
    drains: &mut [Drain],
    mask: u64,
    path: Path,
    x: Stereo,
    span: u32,
    evict: u32,
    cap: u64,
    idle_frames: u64,
) -> RackOut {
    let mut out = RackOut {
        y: [0.0; 2],
        remaining: 0,
        changed: false,
    };
    let mut live = x;
    let draining = mask & path.bit() != 0;
    if draining {
        let d = run_drains(drains, &mut [], path, x, x, &Keys::NONE, span, evict, cap);
        live = [x[0] * d.live, x[1] * d.live];
        out.y = [d.shared[0] + d.own[0], d.shared[1] + d.own[1]];
        out.remaining = d.remaining;
        out.changed = d.changed;
    }
    match rack.chain.as_mut() {
        Some(chain) => {
            let silent =
                !draining && x[0].abs() < CHAIN_SILENCE && x[1].abs() < CHAIN_SILENCE;
            rack.idle = if silent { rack.idle.saturating_add(1) } else { 0 };
            if rack.idle <= chain.tail_frames().saturating_add(idle_frames) {
                let y = chain.process(live, &Keys::NONE);
                out.y = [out.y[0] + y[0], out.y[1] + y[1]];
            }
        }
        None => out.y = [out.y[0] + live[0], out.y[1] + live[1]],
    }
    out
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Free,
    Running,
    /// Rung out: its chain waits for [`Mixer::take_drained`].
    Done,
}
/// An outgoing chain ringing out after a live swap: it hears its path's
/// input fading out over the crossfade, then silence until its tail has
/// passed. Fixed storage; the chain only moves.
struct Drain {
    phase: Phase,
    path: Path,
    /// `None`: a bus's dry path (it had no chain), which only crossfades.
    chain: Option<Box<Chain>>,
    own_environment: bool,
    /// The input share it had at the swap; it hears `share * left / span`.
    share: f32,
    left: u32,
    /// Frames since its crossfade ended.
    elapsed: u64,
    /// Frames left of an eviction fade (0: none).
    fade: u32,
    /// Swap order (the oldest fades first).
    order: u64,
    /// Aligned mode: it hears its bus without the look-ahead.
    bypass: bool,
    /// Its strip had a rack when it left: it goes on through the rack (and
    /// the bus's pad) with the live path, never around it.
    racked: bool,
}
impl Drain {
    const FREE: Self = Self {
        phase: Phase::Free,
        path: Path::Song,
        chain: None,
        own_environment: false,
        share: 0.0,
        left: 0,
        elapsed: 0,
        fade: 0,
        order: 0,
        bypass: false,
        racked: false,
    };
    fn feed(&self, span: u32) -> f32 {
        if self.phase == Phase::Running && self.left > 0 {
            self.share * self.left as f32 / span as f32
        } else {
            0.0
        }
    }
}
/// The room ringing out after a song environment took its place.
#[derive(Clone, Copy, Debug)]
struct RoomDrain {
    share: f32,
    left: u32,
    elapsed: u64,
}
/// What a path's drains gave this frame.
struct Drained {
    /// The share the path's live processing hears.
    live: f32,
    /// Into the song environment (or the output, for song drains).
    shared: Stereo,
    /// Past the song environment (buses with their own environment).
    own: Stereo,
    /// Into the strip's rack, with the live path (`Drain::racked`).
    racked: Stereo,
    /// The longest a drain still rings (frames).
    remaining: u64,
    /// A drain finished.
    changed: bool,
}
/// Advance `path`'s drains one frame over input `x` (`bypassed`: the
/// same without the bus look-ahead, for drains that play that way). In
/// aligned mode a bus's drains each play through their own pad (`pads`,
/// by drain; empty otherwise), the one their path had when it went out.
#[allow(clippy::too_many_arguments)]
fn run_drains(
    drains: &mut [Drain],
    pads: &mut [Pad],
    path: Path,
    x: Stereo,
    bypassed: Stereo,
    keys: &Keys,
    span: u32,
    evict: u32,
    cap: u64,
) -> Drained {
    let mut out = Drained {
        live: 1.0,
        shared: [0.0; 2],
        own: [0.0; 2],
        racked: [0.0; 2],
        remaining: 0,
        changed: false,
    };
    for (i, d) in drains.iter_mut().enumerate() {
        if d.phase != Phase::Running || d.path != path {
            continue;
        }
        let feed = d.feed(span);
        if d.left > 0 {
            d.left -= 1;
        }
        out.live -= feed;
        let x = if d.bypass { bypassed } else { x };
        let input = [x[0] * feed, x[1] * feed];
        let mut y = match d.chain.as_mut() {
            Some(chain) => chain.process(input, keys),
            None => input,
        };
        let mut tail = d.chain.as_ref().map_or(0, |c| c.tail_frames().min(cap));
        if let Some(pad) = pads.get_mut(i).filter(|_| !d.racked) {
            // What is still in its pad plays out too.
            tail += pad.longest() as u64;
            y = pad.process(y, span);
        }
        let mut finished = false;
        if d.fade > 0 {
            let gain = d.fade as f32 / evict as f32;
            y = [y[0] * gain, y[1] * gain];
            d.fade -= 1;
            finished = d.fade == 0;
        }
        if d.left == 0 {
            if d.elapsed >= tail {
                finished = true;
            } else {
                d.elapsed += 1;
            }
        }
        let target = if d.racked {
            &mut out.racked
        } else if d.own_environment {
            &mut out.own
        } else {
            &mut out.shared
        };
        target[0] += y[0];
        target[1] += y[1];
        if finished {
            d.phase = if d.chain.is_some() {
                Phase::Done
            } else {
                Phase::Free
            };
            out.changed = true;
        } else {
            out.remaining = out
                .remaining
                .max(u64::from(d.left) + tail.saturating_sub(d.elapsed));
        }
    }
    out.live = out.live.max(0.0);
    out
}
pub struct Mixer {
    block_mix: Option<Box<block::BlockMix>>,
    rate: f64,
    frame: u64,
    bands: [Band; 3],
    tracks: Box<[Track]>,
    buses: Box<[Bus]>,
    order: [usize; BUSES],
    active_buses: usize,
    master: Strip,
    master_values: Parameters,
    room: Convolver,
    /// The song's room amount, `dry` its complement: what every send that
    /// has none of its own takes.
    dry: Target,
    wet: Target,
    /// A host sends strips into the room by their own amounts
    /// ([`Self::set_room_send`]). Until one does, the song's amount is one
    /// level over the whole sum, as it always was.
    per_send: bool,
    /// Each track's and the drums' own amounts ([`Self::set_room_send`]),
    /// plain and own-environment.
    sends: [Option<[Target; 2]>; ROOM_SENDS],
    monitor: Target,
    monitor_guard: MonitorGuard,
    settings: Monitor,
    reverb: f64,
    guard: Curve,
    kernel: Kernel2x,
    /// On the heap (12 KiB), boxed as the mixer is built: a mixer moves by
    /// value through its preparation and every move would cost it in stack.
    guards: Box<[Shaper4x; 2]>,
    /// The desktop's output limiter (in place of the guard), its make-up
    /// gain (1 without it) and the deepest gain it applied since it was
    /// last read ([`Self::take_output_reduction`]).
    limiter: Option<Box<Limiter>>,
    makeup: f32,
    deepest: f64,
    /// Frames the output stage (the guard or the limiter) delays the
    /// music, and rings on after it.
    output_latency: usize,
    output_tail: usize,
    tail_until: u64,
    room_tail: u64,
    source_tail: u64,
    received_music: bool,
    meters: Box<[crate::meter::Meter]>,
    /// The Mixer display's live spectrum (crate::spectrum): one strip's output (a track's, or the master's at
    /// `tracks.len()`), only while a host asks (`set_spectrum`). A tap: it reads, never writes the signal.
    spectrum: Box<crate::spectrum::Analyser>,
    spectrum_strip: Option<usize>,
    /// The song environment: when set, it replaces the room and its
    /// dry/wet stage for every bus without its own environment.
    environment: Option<Box<Chain>>,
    beat: Option<BeatGrid>,
    volume_lanes: StripVolumes,
    rests: lanes::Rests,
    next_beat: f64,
    /// The buses in processing order: keyed buses after their sources.
    exec: [usize; BUSES],
    exec_dirty: bool,
    /// Any active bus consumes a track sidechain. Rebuilt with exec.
    track_keys: bool,
    /// Per track (below `MAX_KEY_TRACKS`), a bit per bus it has sounded
    /// through since that bus was last configured.
    fed: [u32; MAX_KEY_TRACKS],
    /// Buses whose track key was cut because it closed a cycle.
    key_cut: u32,
    /// Buses with a chain (the per-frame chain work runs only then).
    chained: u32,
    own_buses: u32,
    /// Per key track and bus, the frame until which the bus still sounds
    /// the track (its look-ahead and chain tail after the track's last
    /// sound there): then its `fed` bit ages out.
    /// The web suite keeps every stock bus active. Allocate this matrix
    /// once at construction so adding buses stays within the export stack budget.
    fed_until: Box<[[u64; BUSES]; MAX_KEY_TRACKS]>,
    /// Outgoing chains ringing out after live swaps (`set_sound`,
    /// `set_environment`).
    drains: [Drain; DRAINS],
    /// Paths (`Path::bit`) with a running drain.
    drain_mask: u64,
    room_drain: Option<RoomDrain>,
    swaps: u64,
    crossfade: u32,
    evict: u32,
    chain_cap: u64,
    /// [`Options::aligned`].
    aligned: bool,
    /// The instrument buses' compressor look-ahead: the least every path
    /// is held back to in aligned mode.
    look_ahead: usize,
    /// Aligned mode: the frames from a bus's input to the master (every
    /// bus's processing plus its pad).
    align_target: usize,
    /// The most `align_target` may be ([`MAX_ALIGN_SECONDS`]).
    align_cap: usize,
    /// Aligned mode: each bus's live pad, each drain's pad, the click's and
    /// the external music's (no storage otherwise).
    bus_pads: Box<[Pad]>,
    drain_pads: Box<[Pad]>,
    click_pad: Pad,
    external_pad: Pad,
    /// One bus's own fader ([`Self::set_bus_fader`]: the drums' strip on
    /// the kit's bus), and which bus it is on.
    fader: Box<BusFader>,
    fader_bus: Option<usize>,
    /// The strips' racks ([`RackPlace`]), and a bit per bus with a rack or
    /// a rack still ringing out on it (the per-frame rack work runs only
    /// there).
    racks: Box<[Rack]>,
    racked: u32,
    /// The shared effect channels.
    shared: SharedBoard,
    /// What of the mix reaches the output ([`Mix`]).
    mix: Mix,
    /// Without the master stage: the output stage's latency as a pure
    /// delay (no storage otherwise).
    output_delay: Pad,
}
/// A gain and pan stage on one bus, after its chain, with its own meter
/// (the drums' strip, after the kit's drum bus and before the room and
/// master). At unity gain and centre it changes nothing: every sample
/// passes bit for bit.
struct BusFader {
    gain: Target,
    pan: Target,
    cut: crate::strip::LowCut,
    meter: crate::meter::Meter,
}
impl BusFader {
    fn new() -> Self {
        Self {
            gain: Target::constant(1.0),
            pan: Target::constant(0.0),
            cut: crate::strip::LowCut::new(0.0),
            meter: crate::meter::Meter::default(),
        }
    }
    #[inline]
    fn process(&mut self, mut x: Stereo, frame: u64, rate: f64) -> Stereo {
        x = self.cut.process(x, frame, rate);
        let pan = self.pan.value(frame, rate);
        let ramping = self.pan.audio_rate(frame, rate);
        if pan != 0.0 || ramping {
            x = crate::strip::pan(x, pan, ramping);
        }
        let gain = self.gain.value(frame, rate);
        if gain != 1.0 {
            x = [x[0] * gain, x[1] * gain];
        }
        self.meter.process(x);
        x
    }
}
/// The song room's levels this frame.
#[derive(Clone, Copy)]
struct RoomLevels {
    dry: f32,
    wet: f32,
    /// [`Mixer::per_send`].
    per_send: bool,
}
/// The song room: one room for every send. While no host sends strips into
/// it, `x` crossfades with the room's answer to it. Otherwise each bus's
/// share (`send`, at its own amount) leaves the dry sound and the room's
/// answer to all of it comes back. Without the space ([`Mix::space`]), `x`
/// at unity.
#[inline]
fn room_stage(
    room: &mut Convolver,
    space: bool,
    x: Stereo,
    send: Stereo,
    levels: RoomLevels,
) -> Stereo {
    if !space {
        return x;
    }
    if levels.per_send {
        let ringing = room.process(send);
        [x[0] - send[0] + ringing[0], x[1] - send[1] + ringing[1]]
    } else {
        let ringing = room.process(x);
        [
            x[0] * levels.dry + ringing[0] * levels.wet,
            x[1] * levels.dry + ringing[1] * levels.wet,
        ]
    }
}
/// Note what strip `destination` just put into a bus several strips share.
fn hear(levels: &mut [f32; DESTINATIONS], destination: usize, x: Stereo, isolate: Option<usize>) {
    if isolate.is_some_and(|strip| strip != destination) {
        return;
    }
    let level = &mut levels[destination];
    *level = (*level * ROOM_LEVEL_DECAY).max(x[0].abs() + x[1].abs());
    if *level < CHAIN_SILENCE {
        *level = 0.0;
    }
}
/// How much each effect of a rack turns the sound down now (positive dB).
fn chain_reductions_db<const N: usize>(chain: Option<&Chain>) -> [f32; N] {
    let Some(chain) = chain.filter(|c| !c.resting()) else {
        return [0.0; N];
    };
    std::array::from_fn(|i| {
        if chain.enabled(i) != Some(true) {
            return 0.0;
        }
        let db = -chain.reduction(i, None).unwrap_or(0.0);
        if db.is_finite() && db > 0.0 { db as f32 } else { 0.0 }
    })
}
/// What `x` sends into the room at `amount`.
#[inline]
fn add_send(send: &mut Stereo, x: Stereo, amount: f32) {
    send[0] += x[0] * amount;
    send[1] += x[1] * amount;
}
/// `x` at `gain`, bit for bit at 1.
#[inline]
fn quiet(x: Stereo, gain: f32) -> Stereo {
    if gain == 1.0 { x } else { [x[0] * gain, x[1] * gain] }
}
/// Below this a master sample is silence for the tail's bookkeeping (not
/// for the audio: samples pass unchanged). About -200 dBFS.
const SILENT: f32 = 1e-10;
/// The longest tail a chain extends the music history by (an always-on
/// noise floor never ends; the mixer counts this much).
const MAX_CHAIN_TAIL_SECONDS: f64 = 60.0;
/// A bus chain that has heard silence for its tail plus this long stops
/// running until sound returns (its compressors have released, its
/// reverbs and echoes are silent): an idle instrument costs nothing.
const CHAIN_IDLE_SECONDS: f64 = 4.0;
/// Below this a bus sample counts as silence for [`CHAIN_IDLE_SECONDS`].
const CHAIN_SILENCE: f32 = 1e-10;
/// A freshly configured bus's idle count: 0, so its chain runs (on
/// silence) for its tail plus [`CHAIN_IDLE_SECONDS`] before it may sleep.
/// A prepared chain is not yet in its running state: its wow and flutter
/// wander, delay wobble and reverb modulation start from rest and settle
/// over the first fraction of a second, and its parameters glide from
/// their prepared values to the ones the host sends next. Starting idle
/// (as this once did) skipped that settling, so it landed on the first
/// note: a tape's wow read three times its depth, an echo came in under
/// its level. Run, the chain settles in silence, as it always did.
const FRESH: u64 = 0;
fn unit(value: f64) -> bool {
    value.is_finite() && (0.0..=1.0).contains(&value)
}
fn value(parameters: Parameters, field: Field) -> f64 {
    match field {
        Field::Gain => parameters.gain,
        Field::Pan => parameters.pan,
        Field::LowCut => parameters.cut,
        _ => parameters.eq[field as usize - 2],
    }
}
fn process_chain(
    chain: &mut Chain,
    idle: &mut u64,
    silent: bool,
    idle_frames: u64,
    sample: Stereo,
    keys: &Keys<'_>,
) -> Stereo {
    *idle = if silent { idle.saturating_add(1) } else { 0 };
    if *idle > chain.tail_frames().saturating_add(idle_frames) {
        [0.0; 2]
    } else {
        chain.process(sample, keys)
    }
}
impl Mixer {
    /// The mixer with the hand-written instrument buses
    /// (`Instrument::bus_profile`, bus `code()`). Parity reference only.
    #[cfg(feature = "reference")]
    pub fn new(configuration: Configuration<'_>, room: Convolver) -> Result<Self, Error> {
        Self::new_with(configuration, room, Options::default())
    }
    /// [`Self::new`] with `options`. Parity reference only.
    #[cfg(feature = "reference")]
    pub fn new_with(
        configuration: Configuration<'_>,
        room: Convolver,
        options: Options,
    ) -> Result<Self, Error> {
        let buses = std::array::from_fn(|code| {
            crate::instrument::Instrument::from_code(code as u32)
                .unwrap()
                .bus_profile()
        });
        Self::with_options(configuration, room, &buses, options)
    }
    /// A mixer whose instrument bus `i` processes with `buses[i]` (the
    /// host's instrument at bus id `i`; a compiled definition's
    /// `bus_profile()`). The custom buses (`COUNT..BUSES`) start with bus 0's
    /// processing until a host configures them (`configure_bus`).
    pub fn with_buses(
        configuration: Configuration<'_>,
        room: Convolver,
        buses: &[BusProfile; COUNT],
    ) -> Result<Self, Error> {
        Self::with_options(configuration, room, buses, Options::default())
    }
    /// [`Self::with_buses`] with `options` (the desktop host aligns).
    pub fn with_options(
        configuration: Configuration<'_>,
        room: Convolver,
        buses: &[BusProfile; COUNT],
        options: Options,
    ) -> Result<Self, Error> {
        Self::with_mix(configuration, room, buses, options, Mix::FULL)
    }
    /// [`Self::with_options`] keeping `mix` of the mix: an offline render
    /// of one strip, without the master stage or the space ([`Mix`]).
    pub fn with_mix(
        configuration: Configuration<'_>,
        room: Convolver,
        buses: &[BusProfile; COUNT],
        options: Options,
        mix: Mix,
    ) -> Result<Self, Error> {
        let Configuration {
            rate,
            bands,
            tracks,
            master,
            reverb,
            monitor,
            frame,
        } = configuration;
        let rate = f64::from(rate as f32);
        if tracks.is_empty()
            || !unit(reverb)
            || !unit(monitor.volume)
            || room.frame() != 0
            || room.prepared().impulse().rate() != rate
            || mix.isolate.is_some_and(|strip| strip > tracks.len())
        {
            return Err(Error::InvalidParameter);
        }
        let specification = Specification { bands, pan: true };
        let mut strips = Vec::with_capacity(tracks.len());
        for parameters in tracks {
            Strip::new(rate, specification, *parameters)?;
            strips.push(Track {
                values: *parameters,
                instances: std::array::from_fn(|_| None),
                input: [[0.0; 2]; BUSES],
                sample: [0.0; 2],
            });
        }
        let profiles = buses;
        let mut buses = Vec::with_capacity(BUSES);
        for profile in profiles.iter().chain([&profiles[0]; BUSES - COUNT]) {
            buses.push(Bus::new(rate, *profile, tracks.len())?);
        }
        let limiter = options.limiter.then(|| {
            Box::new(Limiter::with_lookahead(
                rate,
                &[OUTPUT_CEILING_DB, OUTPUT_RELEASE_SECONDS, 0.0, 1.0],
                OUTPUT_LOOKAHEAD_SECONDS,
            ))
        });
        let output_latency = limiter.as_ref().map_or(Shaper4x::latency_frames(), |l| l.latency());
        debug_assert_eq!(output_latency, output_latency_frames(rate, options));
        // The limiter rings on until its delay line drains.
        let output_tail = limiter.as_ref().map_or(Shaper4x::tail_frames(), |l| l.latency());
        let room_tail = room.prepared().tail_frames() as u64 + output_tail as u64;
        let look_ahead = buses
            .iter()
            .map(|bus| bus.compressor.latency_frames())
            .max()
            .unwrap();
        let source_tail = room_tail + look_ahead as u64;
        let aligned = options.aligned;
        let align_cap = (MAX_ALIGN_SECONDS * rate) as usize;
        // A bus pad holds at most the whole target, the click's the target
        // and the guard.
        let pad = align_cap + output_latency + 1;
        let pads = |count: usize| {
            (0..if aligned { count } else { 0 })
                .map(|_| Pad::new(pad))
                .collect::<Vec<_>>()
                .into_boxed_slice()
        };
        let one = || if aligned { Pad::new(pad) } else { Pad::none() };
        if aligned {
            for bus in buses.iter_mut() {
                bus.bypass = Bus::bypasses(bus.profile);
            }
        }
        let mut mixer = Self {
            block_mix: None,
            meters: (0..tracks.len() + 1)
                .map(|_| crate::meter::Meter::default())
                .collect::<Vec<_>>()
                .into_boxed_slice(),
            spectrum: Box::new(crate::spectrum::Analyser::new(rate)),
            spectrum_strip: None,
            rate,
            frame,
            bands,
            tracks: strips.into_boxed_slice(),
            buses: buses.into_boxed_slice(),
            order: [0; BUSES],
            active_buses: 0,
            master: Strip::new_at(rate, Specification { bands, pan: false }, master, frame)?,
            master_values: master,
            room,
            dry: Target::constant(1.0 - reverb),
            wet: Target::constant(reverb),
            per_send: false,
            sends: [None; ROOM_SENDS],
            monitor: Target::constant(if monitor.muted { 0.0 } else { monitor.volume }),
            monitor_guard: MonitorGuard::new(rate),
            settings: monitor,
            reverb,
            guard: Curve::output_guard(),
            kernel: Kernel2x::new(),
            guards: Box::new([Shaper4x::new(); 2]),
            limiter,
            makeup: if options.limiter {
                10f32.powf(OUTPUT_MAKEUP_DB / 20.0)
            } else {
                1.0
            },
            deepest: 1.0,
            output_latency,
            output_tail,
            tail_until: frame,
            room_tail,
            source_tail,
            received_music: false,
            environment: None,
            beat: None,
            volume_lanes: StripVolumes {
                gates: [VolumeRamp::UNITY; RACKS],
                program: None, previous: [1.; RACKS], blend: VolumeRamp::UNITY, since: 0,
            },
            rests: lanes::Rests::default(),
            next_beat: f64::INFINITY,
            exec: [0; BUSES],
            exec_dirty: true,
            track_keys: false,
            fed: [0; MAX_KEY_TRACKS],
            key_cut: 0,
            chained: 0,
            own_buses: 0,
            fed_until: Box::new([[0; BUSES]; MAX_KEY_TRACKS]),
            drains: std::array::from_fn(|_| Drain::FREE),
            drain_mask: 0,
            room_drain: None,
            swaps: 0,
            crossfade: ((CROSSFADE_SECONDS * rate) as u32).max(1),
            evict: ((EVICT_SECONDS * rate) as u32).max(1),
            chain_cap: (MAX_CHAIN_TAIL_SECONDS * rate) as u64,
            aligned,
            look_ahead,
            align_target: look_ahead,
            align_cap,
            bus_pads: pads(BUSES),
            drain_pads: pads(DRAINS),
            // The click waits for the master rack and the shared ones too.
            click_pad: if aligned { Pad::new(pad + 2 * align_cap) } else { Pad::none() },
            external_pad: one(),
            fader: Box::new(BusFader::new()),
            fader_bus: None,
            racks: (0..RACKS).map(|_| Rack::default()).collect(),
            racked: 0,
            shared: SharedBoard::new(one()),
            mix,
            output_delay: if mix.master {
                Pad::none()
            } else {
                let mut delay = Pad::new(output_latency + 1);
                delay.jump(output_latency);
                delay
            },
        };
        mixer.realign();
        Ok(mixer)
    }
    /// The deepest gain reduction the output limiter applied since this was
    /// last called, in dB (>= 0; 0 without a limiter or when it was idle).
    pub fn take_output_reduction(&mut self) -> f32 {
        let deepest = std::mem::replace(&mut self.deepest, 1.0);
        (-20.0 * deepest.log10()).max(0.0) as f32
    }
    /// Frames the output stage delays the music (the guard's resampling, or
    /// the desktop limiter's look-ahead).
    pub fn output_latency(&self) -> usize {
        self.output_latency
    }
    /// Whether the graph lines its paths up ([`Options::aligned`]).
    pub fn aligned(&self) -> bool {
        self.aligned
    }
    /// Frames from [`Self::add`] on bus `bus` to the `pre_master` and
    /// `monitor` taps: the bus's processing (compressor look-ahead, chain,
    /// song environment) and the output guard. Aligned, every running bus
    /// takes [`Self::monitor_latency`]; a bus not running whose path is
    /// longer would raise it when it starts. 0 for a bus that does not exist.
    pub fn bus_latency(&self, bus: usize) -> u64 {
        if bus >= self.buses.len() {
            return 0;
        }
        let path = self.path_latency(bus);
        let through = if self.aligned {
            self.align_target.max(path.min(self.align_cap))
        } else {
            path
        };
        (through + self.output_latency + self.after_latency()) as u64
    }
    /// Frames from a music frame entering the graph to the monitor. Aligned,
    /// it is where every bus and the click lane meet: the instrument
    /// look-ahead plus the output guard, or more while a chain's latency
    /// exceeds the look-ahead. Unaligned, it is the instrument buses'
    /// (the click lane arrives at once).
    pub fn monitor_latency(&self) -> u64 {
        let through = if self.aligned {
            self.align_target
        } else {
            self.look_ahead
        };
        (through + self.output_latency + self.after_latency()) as u64
    }
    /// The song environment's latency (the room has none).
    fn environment_latency(&self) -> usize {
        self.environment.as_ref().map_or(0, |e| e.latency())
    }
    /// Frames bus `bus`'s live path delays its input before the master,
    /// not counting its pad.
    fn path_latency(&self, bus: usize) -> usize {
        let b = &self.buses[bus];
        let own = b.chain.is_some() && b.own_environment;
        b.latency(b.bypass)
            + b.chain.as_ref().map_or(0, |c| c.latency())
            + self.bus_rack_latency(bus)
            + if own { 0 } else { self.environment_latency() }
    }
    /// The rack on bus `bus` (a track's slot, or the drums' fader bus).
    fn bus_rack(&self, bus: usize) -> Option<usize> {
        if (input_bus(0)..input_bus(0) + INPUT_BUSES).contains(&bus) {
            Some(bus - input_bus(0))
        } else if self.fader_bus == Some(bus) {
            Some(FADER_RACK)
        } else {
            None
        }
    }
    fn bus_rack_latency(&self, bus: usize) -> usize {
        self.bus_rack(bus)
            .and_then(|r| self.racks[r].chain.as_ref())
            .map_or(0, |c| c.latency())
    }
    /// The master rack's latency (it delays the whole mix).
    fn master_rack_latency(&self) -> usize {
        self.racks[MASTER_RACK].chain.as_ref().map_or(0, |c| c.latency())
    }
    /// What delays the whole mix after the buses meet: the shared channels'
    /// racks and the master's.
    fn after_latency(&self) -> usize {
        self.shared_latency() + self.master_rack_latency()
    }
    /// Recompute which buses run rack work each frame.
    fn rack_flags(&mut self) {
        let mut racked = 0;
        for bus in 0..self.buses.len() {
            if let Some(r) = self.bus_rack(bus) {
                if self.racks[r].chain.is_some()
                    || self.drain_mask & Path::Rack(r).bit() != 0
                {
                    racked |= 1 << bus;
                }
            }
        }
        self.racked = racked;
    }
    /// The same for drain `d` (it plays out the way its path was).
    fn drain_latency(&self, d: &Drain, bus: usize) -> usize {
        let own = d.chain.is_some() && d.own_environment;
        self.buses[bus].latency(d.bypass)
            + d.chain.as_ref().map_or(0, |c| c.latency())
            + self.bus_rack_latency(bus)
            + if own { 0 } else { self.environment_latency() }
    }
    /// Aligned mode: hold every path back to the slowest running one (at
    /// least the instrument look-ahead), gliding pads that change on paths
    /// that may be sounding. Allocation-free; after every change of a bus's
    /// activity, look-ahead, chain or the song environment.
    fn realign(&mut self) {
        if !self.aligned {
            return;
        }
        let mut target = self.look_ahead;
        for &bus in &self.order[..self.active_buses] {
            target = target.max(self.path_latency(bus));
        }
        let target = target.min(self.align_cap);
        self.align_target = target;
        let span = self.crossfade;
        for bus in 0..self.buses.len() {
            let pad = target.saturating_sub(self.path_latency(bus));
            if self.buses[bus].active {
                self.bus_pads[bus].retarget(pad, span);
            } else {
                self.bus_pads[bus].jump(pad);
            }
        }
        for i in 0..DRAINS {
            let d = &self.drains[i];
            if let (Phase::Running, Path::Bus(bus), false) = (d.phase, d.path, d.racked) {
                let pad = target.saturating_sub(self.drain_latency(d, bus));
                self.drain_pads[i].retarget(pad, span);
            }
        }
        self.click_pad
            .retarget(target + self.output_latency + self.after_latency(), span);
        self.external_pad.retarget(target, span);
        // A bus's sound leaves its pad `target` frames after it came in.
        self.source_tail = self.room_tail + target as u64;
        self.realign_shared();
    }
    pub fn frame(&self) -> u64 {
        self.frame
    }
    pub fn can_resume_suspended(&self, frame: u64, maximum_gap_frames: u64) -> bool {
        maximum_gap_frames != 0
            && maximum_gap_frames <= 16_384
            && maximum_gap_frames.is_multiple_of(128)
            && frame >= self.frame
            && frame - self.frame <= maximum_gap_frames
            && (frame - self.frame).is_multiple_of(128)
            && self.master.frame() == self.frame
            && self
                .tracks
                .iter()
                .flat_map(|t| t.instances.iter().flatten())
                .all(|s| s.frame() == self.frame)
    }
    /// Preserve sample/filter/room histories across an explicitly observed
    /// missing host batch. Parameter times stay absolute; no silence is rendered.
    pub fn resume_suspended_frame(
        &mut self,
        frame: u64,
        maximum_gap_frames: u64,
    ) -> Result<(), Error> {
        if !self.can_resume_suspended(frame, maximum_gap_frames) {
            return Err(Error::InvalidParameter);
        }
        if frame == self.frame {
            return Ok(());
        }
        for target in [&mut self.dry, &mut self.wet, &mut self.monitor]
            .into_iter()
            .chain(self.sends.iter_mut().flatten().flatten())
        {
            target.resume_suspended(self.frame, frame, self.rate);
        }
        self.master.resume_suspended_frame(frame);
        for strip in self
            .tracks
            .iter_mut()
            .flat_map(|t| t.instances.iter_mut().flatten())
        {
            strip.resume_suspended_frame(frame);
        }
        self.tail_until = if self.tail_until > self.frame {
            self.tail_until.saturating_add(frame - self.frame)
        } else {
            frame
        };
        self.frame = frame;
        Ok(())
    }
    pub fn tracks(&self) -> usize {
        self.tracks.len()
    }
    /// Conservative remaining music history, excluding the monitor-only click.
    /// Keep advancing this graph after sources retire until the result is zero.
    pub fn pending_tail_frames(&self) -> u64 {
        self.tail_until.saturating_sub(self.frame)
    }
    pub fn reverb(&self) -> f64 {
        self.reverb
    }
    pub fn monitor(&self) -> Monitor {
        self.settings
    }
    /// The device mute has reached zero gain on the render clock.
    pub fn monitor_silent(&self) -> bool {
        self.settings.muted && self.monitor.value == 0.0
    }
    pub fn track_values(&self, track: usize) -> Option<Parameters> {
        self.tracks.get(track).map(|t| t.values)
    }
    pub fn master_values(&self) -> Parameters {
        self.master_values
    }
    /// One ordered transaction for reset/restore. Restore is admitted only before
    /// any route or external music, and takes effect immediately even if the
    /// otherwise-silent device clock has already advanced.
    /// Give custom instrument bus `bus` (`COUNT..BUSES`) new post-voice
    /// processing, as a fresh mixer would start it: the bus's compressor,
    /// lowpass and pending input start over, and so do its track strips
    /// (from the tracks' current values). For a host that binds the bus to
    /// another instrument plan once nothing plays on it; built-in buses keep
    /// their processing. Allocation-free.
    ///
    /// `chain` (prepared at this mixer's rate on an ordinary thread) runs
    /// after the preset processing; the bus's previous chain is handed back
    /// for the host to drop off the audio thread. A refused configuration
    /// hands the new chain back instead and changes nothing.
    pub fn configure_bus(
        &mut self,
        bus: usize,
        profile: BusProfile,
        chain: Option<Box<Chain>>,
    ) -> Swap {
        if !(COUNT..BUSES).contains(&bus) || chain.as_ref().is_some_and(|c| c.rate() != self.rate) {
            return Err((Error::InvalidParameter, chain));
        }
        let specification = Specification {
            bands: self.bands,
            pan: true,
        };
        // Check the strips the bus will restart before changing anything.
        for track in self.tracks.iter() {
            if track.instances[bus].is_some() {
                if let Err(error) =
                    Strip::new_at(self.rate, specification, track.values, self.frame)
                {
                    return Err((error, chain));
                }
            }
        }
        let lowpass = match Bus::lowpass_for(self.rate, profile) {
            Ok(lowpass) => lowpass,
            Err(error) => return Err((error, chain)),
        };
        let chain = self.spaced(chain);
        // In place: a bus (its compressor's look-ahead) is never built on
        // the audio thread's stack.
        let own_environment = chain
            .as_ref()
            .is_some_and(|c| c.has_field(crate::chain::Field::Environment));
        let b = &mut self.buses[bus];
        b.restart(profile, lowpass);
        b.bypass = self.aligned && Bus::bypasses(profile);
        let previous = std::mem::replace(&mut b.chain, chain);
        b.own_environment = own_environment;
        self.chain_flags(bus);
        if self.aligned {
            // A fresh bus: its pad starts from silence too.
            self.bus_pads[bus].clear();
        }
        for fed in self.fed.iter_mut() {
            *fed &= !(1 << bus);
        }
        self.exec_dirty = true;
        for (t, track) in self.tracks.iter_mut().enumerate() {
            track.input[bus] = [0.0; 2];
            if track.instances[bus].is_some() {
                let values = self.volume_lanes.starting(t, track.values, self.frame, self.rate);
                track.instances[bus] = Some(
                    Strip::new_at(self.rate, specification, values, self.frame)
                        .expect("checked above"),
                );
            }
        }
        self.realign();
        Ok(previous)
    }
    /// Swap bus `bus`'s (`COUNT..BUSES`) sound while it may be sounding:
    /// the live path of a track's sound slot. Nothing is muted, cut or
    /// restarted. The compressor, lowpass, pending input and track strips
    /// carry on; a changed `profile` retunes them in place (a bus that has
    /// not been running starts warm). The outgoing processing crossfades
    /// into `chain` over 20 ms and its chain then rings out, fed silence,
    /// until its tail has passed ([`Self::take_drained`] hands it back for
    /// the host to drop off the audio thread). Allocation-free.
    ///
    /// `Ok` carries a chain to retire now: the old one when nothing rang
    /// (the bus was not running), or one cut because every drain was busy.
    /// A refused swap hands `chain` back and changes nothing.
    pub fn set_sound(
        &mut self,
        bus: usize,
        profile: BusProfile,
        chain: Option<Box<Chain>>,
    ) -> Swap {
        if !(COUNT..BUSES).contains(&bus) || chain.as_ref().is_some_and(|c| c.rate() != self.rate) {
            return Err((Error::InvalidParameter, chain));
        }
        let lowpass = match Bus::lowpass_for(self.rate, profile) {
            Ok(lowpass) => lowpass,
            Err(error) => return Err((error, chain)),
        };
        let chain = self.spaced(chain);
        let own_environment = chain
            .as_ref()
            .is_some_and(|c| c.has_field(crate::chain::Field::Environment));
        let active = self.buses[bus].active;
        self.buses[bus].retune(profile, lowpass);
        // Aligned: a bus moving between look-ahead and none plays its old
        // way out behind the crossfade like an outgoing chain.
        let had_bypass = self.buses[bus].bypass;
        self.buses[bus].bypass = self.aligned && Bus::bypasses(profile);
        let old = std::mem::replace(&mut self.buses[bus].chain, chain);
        let had_own = std::mem::replace(&mut self.buses[bus].own_environment, own_environment);
        self.chain_flags(bus);
        self.exec_dirty = true;
        if !active || (self.pending_tail_frames() == 0 && self.drain_mask & (1 << bus) == 0) {
            // Nothing has run here, or nothing sounds: nothing rings.
            self.realign();
            return Ok(old);
        }
        if old.is_none() && self.buses[bus].chain.is_none() && had_bypass == self.buses[bus].bypass
        {
            self.realign();
            return Ok(None);
        }
        let path = Path::Bus(bus);
        let share = self.share(path);
        if self.racked & (1 << bus) != 0 && had_own != self.buses[bus].own_environment {
            // Old and new leave the rack as one: that turns to the new way.
            self.buses[bus].turn = self.crossfade - self.buses[bus].turn;
        }
        let cut = self.push_drain(path, old, had_own, share, had_bypass);
        self.realign();
        Ok(cut)
    }
    /// A bus chain as this mix plays it: without the space
    /// ([`Mix::space`]), its environment's blocks are off.
    fn spaced(&self, mut chain: Option<Box<Chain>>) -> Option<Box<Chain>> {
        if let (false, Some(chain)) = (self.mix.space, chain.as_mut()) {
            switch_off(chain, Some(crate::chain::Field::Environment));
        }
        chain
    }
    /// The input share `path`'s live processing has now (the rest goes to
    /// its crossfading drains).
    fn share(&self, path: Path) -> f32 {
        let mut share = 1.0;
        if self.drain_mask & path.bit() != 0 {
            for d in self.drains.iter().filter(|d| d.path == path) {
                share -= d.feed(self.crossfade);
            }
        }
        if path == Path::Song {
            if let Some(room) = &self.room_drain {
                share -= room.share * room.left as f32 / self.crossfade as f32;
            }
        }
        share.max(0.0)
    }
    /// Let `chain` (or a dry path) ring out on `path` from input share
    /// `share`; a chain cut to make room comes back.
    fn push_drain(
        &mut self,
        path: Path,
        mut chain: Option<Box<Chain>>,
        own_environment: bool,
        share: f32,
        bypass: bool,
    ) -> Option<Box<Chain>> {
        if let Some(chain) = chain.as_mut() {
            chain.release_sources();
        }
        let tail = chain
            .as_ref()
            .map_or(0, |c| c.tail_frames().min(self.chain_cap));
        // A free drain, else a rung-out one (its chain goes back now, not
        // cut), else the oldest still ringing (cut).
        let index = self
            .drains
            .iter()
            .position(|d| d.phase == Phase::Free)
            .or_else(|| self.drains.iter().position(|d| d.phase == Phase::Done))
            .unwrap_or_else(|| {
                (0..DRAINS)
                    .min_by_key(|&i| self.drains[i].order)
                    .expect("drains")
            });
        let evicted = self.drains[index].chain.take();
        let racked = matches!(path, Path::Bus(bus) if self.racked & (1 << bus) != 0);
        self.swaps += 1;
        self.drains[index] = Drain {
            phase: Phase::Running,
            path,
            chain,
            own_environment,
            share,
            left: self.crossfade,
            elapsed: 0,
            fade: 0,
            order: self.swaps,
            bypass,
            racked,
        };
        // (Into a rack, the bus's pad comes after and carries both on.)
        if let (true, Path::Bus(bus), false) = (self.aligned, path, racked) {
            // The outgoing path keeps the bus's pad, with what it still
            // holds, at the delay it had; the live path starts a silent one
            // (it fades in from silence).
            std::mem::swap(&mut self.bus_pads[bus], &mut self.drain_pads[index]);
            self.bus_pads[bus].clear();
        }
        self.drain_mask |= path.bit();
        self.rack_flags();
        // Keep room for a burst: past the limit, the oldest rung-in drains
        // fade out quickly.
        loop {
            let ringing = self
                .drains
                .iter()
                .filter(|d| d.phase == Phase::Running && d.fade == 0)
                .count();
            if ringing <= DRAINS - KEEP_FREE {
                break;
            }
            let Some(oldest) = self
                .drains
                .iter_mut()
                .filter(|d| d.phase == Phase::Running && d.fade == 0 && d.left == 0)
                .min_by_key(|d| d.order)
            else {
                break;
            };
            oldest.fade = self.evict;
        }
        let ring = u64::from(self.crossfade) + tail + 1;
        self.tail_until = self
            .tail_until
            .max(self.frame.saturating_add(ring + self.source_tail));
        if let Path::Bus(bus) = path {
            // The tracks heard on the bus are heard while it rings.
            let until = self.frame.saturating_add(ring + self.source_tail);
            for (fed, until_of) in self.fed.iter().zip(self.fed_until.iter_mut()) {
                if fed & (1 << bus) != 0 {
                    until_of[bus] = until_of[bus].max(until);
                }
            }
        }
        evicted
    }
    /// Replace the rack at `place` (a chain prepared at this mixer's rate on
    /// an ordinary thread; `None`: no rack) while music may be sounding.
    /// As [`Self::set_sound`]: the outgoing rack (or the dry path, when
    /// there was none) crossfades into the new one over 20 ms, then rings
    /// out its tail fed silence ([`Self::take_drained`] hands it back).
    /// `Ok` carries a chain to retire now (the old one when nothing rang,
    /// or one cut because every drain was busy); a refused swap hands
    /// `chain` back and changes nothing. Allocation-free.
    pub fn set_rack(&mut self, place: RackPlace, mut chain: Option<Box<Chain>>) -> Swap {
        if self.rack_at(place).is_none() {
            return Err((Error::InvalidParameter, chain));
        }
        if chain.as_ref().is_some_and(|c| c.rate() != self.rate) {
            return Err((Error::InvalidParameter, chain));
        }
        if let (RackPlace::Master, false, Some(chain)) = (place, self.mix.master, chain.as_mut()) {
            // Without the master stage (`Mix::master`) its blocks only delay.
            switch_off(chain, None);
        }
        let path = match place {
            RackPlace::Shared(key) => self.shared_channel(key).expect("checked place").path(),
            _ => Path::Rack(place.index().expect("checked place")),
        };
        let has = chain.is_some();
        let rack = self.rack_at(place).expect("checked place");
        let had = rack.chain.is_some();
        let old = std::mem::replace(&mut rack.chain, chain);
        // A fresh rack runs (settles) before it may sleep.
        rack.idle = FRESH;
        let sounding = match place {
            RackPlace::Track(t) => self.buses[input_bus(t)].active,
            RackPlace::Fader => self.fader_bus.is_some_and(|b| self.buses[b].active),
            RackPlace::Master | RackPlace::Shared(_) => true,
        };
        let quiet = self.pending_tail_frames() == 0 && self.drain_mask & path.bit() == 0;
        if !sounding || quiet || (!had && !has) {
            self.rack_flags();
            self.realign();
            return Ok(old);
        }
        let share = self.share(path);
        let cut = self.push_drain(path, old, false, share, false);
        self.rack_flags();
        self.realign();
        Ok(cut)
    }
    /// The rack at `place` (meters, parameter values).
    pub fn rack(&self, place: RackPlace) -> Option<&Chain> {
        match place {
            RackPlace::Shared(key) => self.shared_channel(key)?.rack_ref().chain.as_deref(),
            _ => self.racks.get(place.index()?)?.chain.as_deref(),
        }
    }
    fn rack_at(&mut self, place: RackPlace) -> Option<&mut Rack> {
        match place {
            RackPlace::Shared(key) => self.shared_channel_mut(key).map(SharedChannel::rack),
            _ => self.racks.get_mut(place.index()?),
        }
    }
    /// Apply a parameter batch to the rack at `place`. Allocation-free.
    pub fn set_rack_params(&mut self, place: RackPlace, set: &ParamSet) -> Result<(), Error> {
        let rack = self.rack_at(place).ok_or(Error::InvalidParameter)?;
        let chain = rack.chain.as_mut().ok_or(Error::NotPrepared)?;
        // A sleeping rack wakes to glide in silence.
        rack.idle = 0;
        if chain.apply(set) == 0 {
            Ok(())
        } else {
            Err(Error::InvalidParameter)
        }
    }
    /// Switch unit `block` of the rack at `place` on or off (a click-free
    /// crossfade; `Chain::set_enabled`). Allocation-free.
    pub fn set_rack_enabled(
        &mut self,
        place: RackPlace,
        block: usize,
        on: bool,
    ) -> Result<(), Error> {
        // Without the master stage, the master rack's blocks stay off.
        let on = on && (self.mix.master || place != RackPlace::Master);
        let rack = self.rack_at(place).ok_or(Error::InvalidParameter)?;
        let chain = rack.chain.as_mut().ok_or(Error::NotPrepared)?;
        rack.idle = 0;
        chain
            .set_enabled(block, on)
            .map_err(|_| Error::InvalidParameter)
    }
    /// A chain that has rung out (after a live swap), for the host to drop
    /// off the audio thread. Call until `None` while there is room to hand
    /// them back; until then each waits in its drain.
    pub fn take_drained(&mut self) -> Option<Box<Chain>> {
        let d = self.drains.iter_mut().find(|d| d.phase == Phase::Done)?;
        d.phase = Phase::Free;
        d.chain.take()
    }
    /// Outgoing chains still ringing out (diagnostics, tests).
    pub fn draining(&self) -> usize {
        self.drains
            .iter()
            .filter(|d| d.phase == Phase::Running && d.chain.is_some())
            .count()
            + usize::from(self.room_drain.is_some())
    }
    fn refresh_drain_mask(&mut self) {
        self.drain_mask = self
            .drains
            .iter()
            .filter(|d| d.phase == Phase::Running)
            .fold(0, |m, d| m | d.path.bit());
        self.rack_flags();
    }
    fn chain_flags(&mut self, bus: usize) {
        let b = &self.buses[bus];
        if b.chain.is_some() {
            self.chained |= 1 << bus;
        } else {
            self.chained &= !(1 << bus);
        }
        if b.chain.is_some() && b.own_environment {
            self.own_buses |= 1 << bus;
        } else {
            self.own_buses &= !(1 << bus);
        }
    }
    /// Take custom bus `bus`'s chain out (for retirement off the audio
    /// thread once the bus is freed); the bus then runs only its preset
    /// processing.
    pub fn take_chain(&mut self, bus: usize) -> Option<Box<Chain>> {
        let chain = self.buses.get_mut(bus)?.chain.take();
        self.chain_flags(bus);
        self.exec_dirty = true;
        self.realign();
        chain
    }
    /// The bus's chain (meters, parameter values).
    pub fn chain(&self, bus: usize) -> Option<&Chain> {
        self.buses.get(bus)?.chain.as_deref()
    }
    /// Apply a parameter batch to bus `bus`'s chain. Allocation-free.
    pub fn set_chain_params(&mut self, bus: usize, set: &ParamSet) -> Result<(), Error> {
        let b = self.buses.get_mut(bus).ok_or(Error::NotPrepared)?;
        let chain = b.chain.as_mut().ok_or(Error::NotPrepared)?;
        // A sleeping chain wakes to glide to its new settings in silence,
        // so the next note does not hear the glide (it sleeps again after
        // its tail plus the idle time).
        b.idle = 0;
        if chain.apply(set) == 0 {
            Ok(())
        } else {
            Err(Error::InvalidParameter)
        }
    }
    /// Replace the song environment (prepared at this mixer's rate) while
    /// music may be sounding. It takes the room's place for every bus
    /// without its own environment; `None` restores the room. As with
    /// [`Self::set_sound`], the outgoing environment (or room) crossfades
    /// into the new one and then rings out its tail ([`Self::take_drained`]
    /// hands an environment back). `Ok` carries a chain to retire now (one
    /// cut because every drain was busy); a chain at another rate is
    /// handed back refused.
    pub fn set_environment(&mut self, mut environment: Option<Box<Chain>>) -> Swap {
        if environment.as_ref().is_some_and(|c| c.rate() != self.rate) {
            return Err((Error::InvalidParameter, environment));
        }
        if let (false, Some(chain)) = (self.mix.space, environment.as_mut()) {
            // Without the space (`Mix::space`) its blocks only delay.
            switch_off(chain, None);
        }
        if self.pending_tail_frames() == 0 && self.drain_mask & SONG == 0 {
            // Nothing sounds: nothing to ring out. The room starts from
            // silence whenever it comes back.
            self.room_drain = None;
            self.room.reset();
            let old = std::mem::replace(&mut self.environment, environment);
            self.realign();
            return Ok(old);
        }
        let share = self.share(Path::Song);
        let coming = environment.is_some();
        let evicted = match std::mem::replace(&mut self.environment, environment) {
            Some(old) => self.push_drain(Path::Song, Some(old), false, share, false),
            None if coming => {
                // The room rings out behind the environment.
                self.room_drain = Some(RoomDrain {
                    share,
                    left: self.crossfade,
                    elapsed: 0,
                });
                self.tail_until = self.tail_until.max(self.frame.saturating_add(
                    u64::from(self.crossfade) + self.room_tail + self.source_tail + 1,
                ));
                None
            }
            None => None,
        };
        if !coming {
            // The room is live again, carrying on from its own drain.
            self.room_drain = None;
        }
        self.realign();
        Ok(evicted)
    }
    pub fn environment(&self) -> Option<&Chain> {
        self.environment.as_deref()
    }
    pub fn set_environment_params(&mut self, set: &ParamSet) -> Result<(), Error> {
        let chain = self.environment.as_mut().ok_or(Error::NotPrepared)?;
        if chain.apply(set) == 0 {
            Ok(())
        } else {
            Err(Error::InvalidParameter)
        }
    }
    /// Transfer ownership both ways without allocating or freeing in the callback.
    pub fn set_volume_program(&mut self, next: Option<Box<VolumeProgram>>) -> Option<Box<VolumeProgram>> {
        let start = self.frame;
        let lanes = &mut self.volume_lanes;
        lanes.previous = std::array::from_fn(|i| lanes.automation(i, start));
        for c in &mut self.shared.channels {
            c.volume_from = lanes.shared_automation(c.key(), c.volume_from, start);
        }
        lanes.since = start;
        let end = if start == 0 { start } else { start + (self.rate * 0.008).ceil() as u64 };
        lanes.blend = VolumeRamp { from: 0., to: 1., start, end };
        let old = std::mem::replace(&mut lanes.program, next);
        if let Some(old) = old.as_deref() {
            self.let_go(old);
        }
        old
    }
    /// Smooth all strip changes together without replacing any effects.
    pub fn set_volume_lanes(&mut self, values: [f32; RACKS]) -> Result<(), Error> {
        if !values.iter().all(|v| (0.0..=1.0).contains(v)) {
            return Err(Error::InvalidParameter);
        }
        let start = self.frame;
        let end = if start == 0 { start } else { start + (self.rate * 0.008).ceil() as u64 };
        for (lane, to) in self.volume_lanes.gates.iter_mut().zip(values) {
            if lane.to != to {
                *lane = VolumeRamp { from: lane.gain(start), to, start, end };
            }
        }
        Ok(())
    }
    /// Follow the transport's beat grid (`None` when it stops). Keys of
    /// kind `beat` pulse on each beat.
    pub fn set_beat(&mut self, grid: Option<BeatGrid>) -> Result<(), Error> {
        match grid {
            Some(g) if !(g.period.is_finite() && g.period >= 1.0 && g.origin.is_finite()) => {
                Err(Error::InvalidParameter)
            }
            Some(g) => {
                let k = ((self.frame as f64 - g.origin) / g.period).ceil();
                self.next_beat = g.origin + k * g.period;
                self.beat = Some(g);
                Ok(())
            }
            None => {
                self.beat = None;
                self.next_beat = f64::INFINITY;
                Ok(())
            }
        }
    }
    /// A note-on of velocity `velocity` sounds on bus `bus` at `frame`
    /// (for `notes` keys). Buses without a chain ignore it.
    pub fn note_on(&mut self, bus: usize, frame: u64, velocity: f32) {
        if self.chained & (1 << bus) != 0 && velocity.is_finite() {
            self.buses[bus].onsets.push(frame, velocity.clamp(0.0, 1.0));
        }
    }
    /// Buses whose track key closes a cycle with the current routing: their
    /// key hears silence until the routing changes. Hosts surface this as
    /// a configuration error.
    pub fn key_cycles(&self) -> u32 {
        self.key_cut
    }
    /// Check the current keys and routing; the first cycle, if any.
    pub fn check_keys(&self) -> Result<(), ChainError> {
        let mut keys = [None; BUSES];
        for (i, b) in self.buses.iter().enumerate() {
            keys[i] = b.chain.as_ref().and_then(|c| c.key_track());
        }
        let mut out = [0; BUSES];
        key_order(&self.order[..self.active_buses], &self.fed, &keys, &mut out).map(|_| ())
    }
    fn reorder(&mut self) {
        self.exec_dirty = false;
        self.key_cut = 0;
        let active = &self.order[..self.active_buses];
        let mut keys = [None; BUSES];
        for &i in active {
            keys[i] = self.buses[i].chain.as_ref().and_then(|c| c.key_track());
        }
        self.track_keys = keys.iter().any(Option::is_some);
        for _ in 0..=BUSES {
            match key_order(active, &self.fed, &keys, &mut self.exec) {
                Ok(_) => return,
                Err(ChainError::KeyCycle { bus, .. }) => {
                    keys[bus] = None;
                    self.key_cut |= 1 << bus;
                }
                Err(_) => break,
            }
        }
        self.exec[..active.len()].copy_from_slice(active);
    }
    pub fn set_strips(
        &mut self,
        values: &[Parameters],
        tau: f64,
        initial: bool,
    ) -> Result<(), Error> {
        if values.len() != self.tracks.len() + 1 || !tau.is_finite() || tau <= 0.0 {
            return Err(Error::InvalidParameter);
        }
        if initial && (self.received_music || self.buses.iter().any(|b| b.route_count != 0)) {
            return Err(Error::PreparationAfterStart);
        }
        for (index, parameters) in values.iter().enumerate() {
            Strip::new_at(
                self.rate,
                Specification {
                    bands: self.bands,
                    pan: index < self.tracks.len(),
                },
                *parameters,
                self.frame,
            )?;
        }
        for (index, parameters) in values.iter().copied().enumerate() {
            if initial {
                if index < self.tracks.len() {
                    self.tracks[index].values = parameters;
                } else {
                    self.master = Strip::new_at(
                        self.rate,
                        Specification {
                            bands: self.bands,
                            pan: false,
                        },
                        parameters,
                        self.frame,
                    )?;
                    self.master_values = parameters;
                }
            } else {
                for field in [Field::Gain, Field::Pan, Field::Low, Field::Mid, Field::High, Field::LowCut] {
                    if index == self.tracks.len() && field == Field::Pan {
                        continue;
                    }
                    self.set_strip(index, field, value(parameters, field), tau)?;
                }
            }
        }
        Ok(())
    }
    pub fn track_sample(&self, track: usize) -> Option<Stereo> {
        self.tracks.get(track).map(|t| t.sample)
    }
    /// Put the bus fader on `bus` (none: off) at linear `gain` and `pan`
    /// (−1…1), gliding there with time constant `tau` on the same bus, or
    /// at once on a new one. No allocation.
    pub fn set_bus_fader(
        &mut self,
        bus: Option<usize>,
        gain: f64,
        pan: f64,
        tau: f64,
    ) -> Result<(), Error> {
        if bus.is_some_and(|b| b >= BUSES)
            || !gain.is_finite()
            || gain < 0.0
            || !(gain as f32).is_finite()
            || !pan.is_finite()
            || pan.abs() > 1.0
            || !tau.is_finite()
            || tau <= 0.0
        {
            return Err(Error::InvalidParameter);
        }
        if bus != self.fader_bus {
            self.fader.gain = Target::constant(gain);
            self.fader.pan = Target::constant(pan);
            self.fader_bus = bus;
            self.volume_lanes.since = self.frame;
            self.rack_flags();
            if self.racks[FADER_RACK].chain.is_some() {
                self.realign();
            }
        } else {
            self.fader
                .gain
                .set_current(gain, self.frame, tau, self.rate);
            if !self.volume_lanes.holds(LaneTarget::Pan(FADER_RACK)) {
                self.fader.pan.set_current(pan, self.frame, tau, self.rate);
            }
        }
        self.rests.fader_pan = pan;
        Ok(())
    }
    /// The low cut ahead of the bus fader: its corner in Hz (0: off),
    /// gliding once music has played. No allocation.
    pub fn set_bus_low_cut(&mut self, hz: f64, tau: f64) -> Result<(), Error> {
        if !Parameters::valid_cut(hz) || !tau.is_finite() || tau <= 0.0 {
            return Err(Error::InvalidParameter);
        }
        self.rests.fader_cut = hz;
        if self.volume_lanes.holds(LaneTarget::LowCut(FADER_RACK)) {
            return Ok(());
        }
        if self.received_music {
            self.fader.cut.set(hz, self.frame, tau, self.rate);
        } else {
            self.fader.cut = crate::strip::LowCut::new(hz);
        }
        Ok(())
    }
    /// The bus fader's meter (post-fader): reads once enabled.
    pub fn enable_fader_meter(&mut self) {
        self.fader.meter.enable();
    }
    pub fn fader_meter(&self) -> crate::meter::Reading {
        self.fader.meter.read()
    }
    pub fn enable_meter(&mut self, strip: usize) -> Result<(), Error> {
        self.meters
            .get_mut(strip)
            .ok_or(Error::InvalidParameter)?
            .enable();
        Ok(())
    }
    pub fn meter(&self, strip: usize) -> Option<crate::meter::Reading> {
        self.meters.get(strip).map(crate::meter::Meter::read)
    }
    /// Current gain reduction of each insert in signal order (positive dB).
    /// Read the active chains only, after the parallel audio jobs have joined.
    pub fn rack_reductions_db<const N: usize>(&self) -> [[f32; N]; RACKS] {
        std::array::from_fn(|slot| chain_reductions_db(self.racks[slot].chain.as_deref()))
    }
    /// Analyse one strip's output for the live spectrum (a track's, or the master's at the track count), or none.
    /// A change starts the analyser from silence; no allocation.
    pub fn set_spectrum(&mut self, strip: Option<usize>) {
        let strip = strip.filter(|&s| s <= self.tracks.len());
        if strip != self.spectrum_strip {
            self.spectrum_strip = strip;
            self.spectrum.reset();
        }
    }
    /// The analysed strip and its bands since the last take (crate::spectrum::Analyser::take).
    pub fn take_spectrum(&mut self) -> Option<(usize, [f32; crate::spectrum::BANDS])> {
        let strip = self.spectrum_strip?;
        self.spectrum.take().map(|bands| (strip, bands))
    }
    /// Prepare an instrument chain ahead of a note, as the website does when
    /// selecting a sound. No track instance or voice is manufactured here.
    /// `bus` is an instrument bus id below `instrument::BUSES`.
    pub fn warm(&mut self, bus: impl Into<usize>) {
        let index = bus.into();
        if !self.buses[index].active {
            self.buses[index].active = true;
            self.order[self.active_buses] = index;
            self.active_buses += 1;
            self.exec_dirty = true;
            self.realign();
        }
    }
    /// Whether bus `bus` runs (it was warmed or activated and not since
    /// deactivated).
    pub fn bus_active(&self, bus: usize) -> bool {
        self.buses.get(bus).is_some_and(|b| b.active)
    }
    /// Stop running custom instrument bus `bus` (`COUNT..BUSES`): its
    /// compressor, lowpass and track strips no longer process each frame.
    /// For a host whose plan layer freed the bus: no voice has played on it
    /// for the plan layer's quiet time (the compressor look-ahead and filter
    /// history), so its tail is silent. A later warm or activation runs it
    /// again (a host reconfigures it first, `configure_bus`). The order of
    /// the other running buses is kept. While off, [`Self::add`] takes
    /// silence on it (finished voices) and refuses sound. Built-in buses
    /// always run once warmed. Allocation-free.
    pub fn deactivate(&mut self, bus: usize) -> Result<(), Error> {
        if !(COUNT..BUSES).contains(&bus) {
            return Err(Error::InvalidParameter);
        }
        if !self.buses[bus].active {
            return Ok(());
        }
        let position = self.order[..self.active_buses]
            .iter()
            .position(|b| *b == bus)
            .ok_or(Error::InvalidParameter)?;
        self.order
            .copy_within(position + 1..self.active_buses, position);
        self.active_buses -= 1;
        self.exec_dirty = true;
        // Its tail is silent: any drain there has nothing left to say.
        let rack = self.bus_rack(bus).map(Path::Rack);
        for d in self.drains.iter_mut() {
            if d.phase == Phase::Running && (d.path == Path::Bus(bus) || Some(d.path) == rack) {
                d.phase = if d.chain.is_some() {
                    Phase::Done
                } else {
                    Phase::Free
                };
            }
        }
        self.refresh_drain_mask();
        let b = &mut self.buses[bus];
        b.active = false;
        b.turn = 0;
        b.backing = [0.0; 2];
        b.onsets = Onsets::EMPTY;
        if self.aligned {
            // Its tail is silent: so is its pad.
            self.bus_pads[bus].clear();
        }
        self.realign();
        Ok(())
    }
    /// Resolve a destination before its first voice starts, in command order.
    /// `tracks()` denotes backing. Creating a strip later uses stored targets
    /// immediately, independently of another instance's smoothing progress.
    pub fn activate(&mut self, destination: usize, bus: impl Into<usize>) -> Result<(), Error> {
        let index = bus.into();
        if destination > self.tracks.len() || index >= BUSES {
            return Err(Error::InvalidParameter);
        }
        self.warm(index);
        let bus = &mut self.buses[index];
        let exists = if destination == self.tracks.len() {
            bus.routes[..bus.route_count].contains(&destination)
        } else {
            self.tracks[destination].instances[index].is_some()
        };
        if !exists {
            if let Some(track) = self.tracks.get_mut(destination) {
                let values = self.volume_lanes.starting(destination, track.values, self.frame, self.rate);
                track.instances[index] = Some(Strip::new_at(
                    self.rate,
                    Specification {
                        bands: self.bands,
                        pan: true,
                    },
                    values,
                    self.frame,
                )?);
            }
            bus.routes[bus.route_count] = destination;
            bus.route_count += 1;
        }
        Ok(())
    }
    /// Accumulate normalized finite post-voice samples before process(). The
    /// destination must already exist; invalid input does not change its sum.
    pub fn add(
        &mut self,
        destination: usize,
        bus: impl Into<usize>,
        input: Stereo,
    ) -> Result<(), Error> {
        let index = bus.into();
        if destination > self.tracks.len() || index >= BUSES || !input.iter().all(|s| s.is_finite())
        {
            return Err(Error::InvalidParameter);
        }
        let bus = &mut self.buses[index];
        if !bus.active {
            // A deactivated custom bus still hears its finished voices'
            // silent frames until their engine slots are reused.
            if index >= COUNT && input == [0.0; 2] {
                return Ok(());
            }
            return Err(Error::NotPrepared);
        }
        let target = if destination == self.tracks.len() {
            if !bus.routes[..bus.route_count].contains(&destination) {
                return Err(Error::NotPrepared);
            }
            &mut bus.backing
        } else {
            let t = &mut self.tracks[destination];
            if t.instances[index].is_none() {
                return Err(Error::NotPrepared);
            }
            &mut t.input[index]
        };
        if let Some(block) = self.block_mix.as_mut().filter(|b| b.capturing()) {
            return block.add(destination, index, input);
        }
        let sum = [target[0] + input[0], target[1] + input[1]];
        if !sum.iter().all(|s| s.is_finite()) {
            return Err(Error::InvalidParameter);
        }
        *target = sum;
        if input != [0.0; 2] {
            self.mark_input(destination, index);
        }
        Ok(())
    }
    fn mark_input(&mut self, destination: usize, index: usize) {
        // Tracks only (backing is not a track a key can name).
        if destination < self.tracks.len().min(MAX_KEY_TRACKS) {
            let tail = self.buses[index]
                .chain
                .as_ref()
                .map_or(0, |c| c.tail_frames().min(self.chain_cap));
            let until = &mut self.fed_until[destination][index];
            *until = (*until).max(self.frame.saturating_add(self.source_tail + tail + 1));
            if self.fed[destination] & (1 << index) == 0 {
                self.fed[destination] |= 1 << index;
                self.exec_dirty = true;
            }
        }
        self.received_music = true;
        self.tail_until = self
            .tail_until
            .max(self.frame.saturating_add(self.source_tail + 1));
    }
    pub fn set_strip(
        &mut self,
        strip: usize,
        field: Field,
        amount: f64,
        tau: f64,
    ) -> Result<(), Error> {
        if strip > self.tracks.len() {
            return Err(Error::InvalidParameter);
        }
        // A drag changes one target. Leave the live filter histories and
        // all other ramps in place, even while the channel is idle.
        let master = strip == self.tracks.len();
        Strip::validate_target(
            f64::from(self.rate as f32),
            Specification { bands: self.bands, pan: !master },
            field, amount, tau,
        )?;
        let held = match field {
            Field::Pan => self.volume_lanes.holds(LaneTarget::Pan(strip)),
            Field::LowCut => self.volume_lanes.holds(LaneTarget::LowCut(if master { MASTER_RACK } else { strip })),
            _ => false,
        };
        if master {
            if !held && value(self.master_values, field) != amount {
                self.master.apply_target(field, amount, tau);
            }
            self.master_values.keep(field, amount);
        } else {
            let track = &mut self.tracks[strip];
            if !held && value(track.values, field) != amount {
                for instance in track.instances.iter_mut().flatten() {
                    instance.apply_target(field, amount, tau);
                }
            }
            track.values.keep(field, amount);
        }
        Ok(())
    }
    pub fn set_reverb(&mut self, amount: f64) -> Result<(), Error> {
        if !unit(amount) {
            return Err(Error::InvalidParameter);
        }
        self.dry
            .set_current(1.0 - amount, self.frame, 0.05, self.rate);
        self.wet.set_current(amount, self.frame, 0.05, self.rate);
        self.reverb = amount;
        Ok(())
    }
    /// Give send `slot` (a track, or [`DRUM_SEND`]) its own amount of the
    /// song's room: `plain` for a bus that takes the room, `own` for one
    /// with an environment of its own (an instrument that brings its own
    /// room, which the song's is then added to). A change glides; before
    /// any music it is simply the value. Never allocates.
    pub fn set_room_send(&mut self, slot: usize, plain: f64, own: f64) -> Result<(), Error> {
        if slot >= ROOM_SENDS || !unit(plain) || !unit(own) {
            return Err(Error::InvalidParameter);
        }
        self.rests.rooms[slot] = Some([plain, own]);
        if self.volume_lanes.holds(LaneTarget::Room(slot)) {
            return Ok(());
        }
        let now = self.wet;
        self.per_send = true;
        if !self.received_music {
            self.sends[slot] = Some([Target::constant(plain), Target::constant(own)]);
            return Ok(());
        }
        let targets = self.sends[slot].get_or_insert([now, Target::constant(0.0)]);
        for (target, amount) in targets.iter_mut().zip([plain, own]) {
            target.set_current(amount, self.frame, 0.05, self.rate);
        }
        Ok(())
    }
    /// The amounts send `slot` heads for (plain, own environment), if it
    /// has its own.
    pub fn room_send(&self, slot: usize) -> Option<(f32, f32)> {
        let [plain, own] = self.sends.get(slot).copied().flatten()?;
        Some((plain.target, own.target))
    }
    /// Every send's amounts this frame ([`OTHER_SEND`] last).
    fn room_amounts(&mut self) -> [RoomAmount; ROOM_SENDS + 1] {
        let (frame, rate) = (self.frame, self.rate);
        let song = RoomAmount {
            plain: self.wet.value(frame, rate),
            own: 0.0,
        };
        let mut amounts = [song; ROOM_SENDS + 1];
        for (amount, targets) in amounts.iter_mut().zip(&mut self.sends) {
            if let Some([plain, own]) = targets {
                *amount = RoomAmount {
                    plain: plain.value(frame, rate),
                    own: own.value(frame, rate),
                };
            }
        }
        amounts
    }
    pub fn set_volume(&mut self, volume: f64) -> Result<(), Error> {
        if !unit(volume) {
            return Err(Error::InvalidParameter);
        }
        self.settings.volume = volume;
        if !self.settings.muted {
            self.monitor
                .set_current(volume, self.frame, 0.05, self.rate);
        }
        Ok(())
    }
    pub fn set_muted(&mut self, muted: bool) {
        self.settings.muted = muted;
        self.monitor.set_current(
            if muted { 0.0 } else { self.settings.volume },
            self.frame,
            0.01,
            self.rate,
        );
    }
    /// Forget the buses a track no longer sounds through (its last sound
    /// there and the bus's tail have passed), so a sidechain key stops
    /// hearing them and the processing order stops waiting on them.
    fn age_keys(&mut self) {
        for (track, fed) in self.fed.iter_mut().enumerate() {
            let mut bits = *fed;
            while bits != 0 {
                let bus = bits.trailing_zeros() as usize;
                bits &= bits - 1;
                if self.fed_until[track][bus] < self.frame {
                    *fed &= !(1 << bus);
                    self.exec_dirty = true;
                }
            }
        }
    }
    /// The song stage while the song environment (or the room) changes:
    /// the outgoing ones hear their crossfading share of the buses and
    /// ring out, the live one hears the rest.
    fn swapping_song(
        &mut self,
        combined: Stereo,
        beat: f32,
        post: &[Stereo; MAX_KEY_TRACKS],
        [shared_send, own_send]: [Stereo; 2],
        levels: RoomLevels,
        changed: &mut bool,
    ) -> Stereo {
        let keys = Keys {
            notes: 0.0,
            beat,
            tracks: &post[..self.tracks.len().min(MAX_KEY_TRACKS)],
        };
        let d = run_drains(
            &mut self.drains,
            &mut [],
            Path::Song,
            combined,
            combined,
            &keys,
            self.crossfade,
            self.evict,
            self.chain_cap,
        );
        *changed |= d.changed;
        let mut out = [d.shared[0] + d.own[0], d.shared[1] + d.own[1]];
        let mut live = d.live;
        // What the strips send into the room; under an environment only
        // the room on its way out still takes it.
        let send = [shared_send[0] + own_send[0], shared_send[1] + own_send[1]];
        if d.remaining > 0 {
            self.tail_until = self.tail_until.max(
                self.frame
                    .saturating_add(d.remaining + self.output_tail as u64 + 1),
            );
        }
        if let Some(room) = self.room_drain.as_mut() {
            let feed = room.share * room.left as f32 / self.crossfade as f32;
            live -= feed;
            let x = [combined[0] * feed, combined[1] * feed];
            let sent = send.map(|s| s * feed);
            let y = room_stage(&mut self.room, self.mix.space, x, sent, levels);
            out[0] += y[0];
            out[1] += y[1];
            if x != [0.0; 2] || sent != [0.0; 2] {
                self.tail_until = self
                    .tail_until
                    .max(self.frame.saturating_add(self.room_tail + 1));
            }
            if room.left > 0 {
                room.left -= 1;
            } else if room.elapsed >= self.room_tail {
                // Rung out: it starts from silence when it returns.
                self.room_drain = None;
                self.room.reset();
            } else {
                room.elapsed += 1;
            }
        }
        let live = live.max(0.0);
        let x = [combined[0] * live, combined[1] * live];
        let main = if let Some(environment) = self.environment.as_mut() {
            let y = environment.process(x, &keys);
            if x != [0.0; 2] {
                let tail = environment.tail_frames().min(self.chain_cap);
                self.tail_until = self.tail_until.max(
                    self.frame
                        .saturating_add(tail + self.output_tail as u64 + 1),
                );
            }
            y
        } else {
            let sent = send.map(|s| s * live);
            let y = room_stage(&mut self.room, self.mix.space, x, sent, levels);
            if x != [0.0; 2] || sent != [0.0; 2] {
                self.tail_until = self
                    .tail_until
                    .max(self.frame.saturating_add(self.room_tail + 1));
            }
            y
        };
        [out[0] + main[0], out[1] + main[1]]
    }
    pub fn process(&mut self, external: Stereo, click: Stereo) -> Result<Taps, Error> {
        self.process_with_monitor(external, click, [0.0; 2])
    }
    /// External music enters the master strip; input monitoring enters after
    /// its recording tap and guard, alongside the monitor-only click lane.
    pub fn process_with_monitor(
        &mut self,
        external: Stereo,
        click: Stereo,
        input_monitor: Stereo,
    ) -> Result<Taps, Error> {
        if !external
            .iter()
            .chain(click.iter())
            .chain(input_monitor.iter())
            .all(|x| x.is_finite())
        {
            return Err(Error::InvalidParameter);
        }
        // A stem: the external music is not a strip.
        let external = if self.mix.isolate.is_some() || self.mix.shared.is_some() {
            [0.0; 2]
        } else {
            external
        };
        self.received_music |= external != [0.0; 2];
        let (external, click) = if self.aligned {
            if external != [0.0; 2] {
                // It plays out of its pad later, and rings in the guard.
                self.tail_until =
                    self.tail_until.max(self.frame.saturating_add(
                        self.align_target as u64 + self.output_tail as u64 + 1,
                    ));
            }
            (
                self.external_pad.process(external, self.crossfade),
                self.click_pad.process(click, self.crossfade),
            )
        } else {
            (external, click)
        };
        self.ride_lanes();
        let prepared = self.block_mix.as_ref().and_then(|b| b.offset(self.frame));
        if let Some(offset) = prepared {
            let fed = self.block_mix.as_ref().unwrap().feeds(offset);
            for (destination, mut buses) in fed.into_iter().enumerate() {
                while buses != 0 {
                    let index = buses.trailing_zeros() as usize;
                    buses &= buses - 1;
                    self.mark_input(destination, index);
                }
            }
        }
        for track in &mut self.tracks {
            track.sample = [0.0; 2];
        }
        if self.frame.is_multiple_of(128) {
            self.age_keys();
        }
        if self.exec_dirty {
            self.reorder();
        }
        let beat = if self.frame as f64 >= self.next_beat {
            if let Some(g) = self.beat {
                while self.next_beat <= self.frame as f64 {
                    self.next_beat += g.period;
                }
            }
            1.0
        } else {
            0.0
        };
        // Sidechain taps feed only keyed chains, not strip or rack meters.
        // Keep tracking bus lifetimes regardless, so adding a key mid-note
        // hears all producers, including a ringing or fading predecessor.
        let need_post = self.track_keys
            || self.drain_mask != 0
            || self.environment.as_ref().is_some_and(|c| c.key_track().is_some());
        let mut post = [[0.0_f32; 2]; MAX_KEY_TRACKS];
        // A track with a rack: what its slot plays after the rack (its
        // meter and spectrum read that).
        let mut rack_taps = [None::<Stereo>; INPUT_BUSES];
        let mut own = [0.0_f32; 2];
        let mut combined = [0.0_f32; 2];
        // Evaluated every frame (they glide on the frame clock), so a room
        // that returns never catches up over the frames it was away. What
        // goes into the room: from the buses that take the song's room,
        // and from the ones with their own.
        let amounts = self.room_amounts();
        let mut shared_send = [0.0_f32; 2];
        let mut own_send = [0.0_f32; 2];
        let levels = RoomLevels {
            dry: self.dry.value(self.frame, self.rate),
            wet: self.wet.value(self.frame, self.rate),
            per_send: self.per_send,
        };
        let mut drains_changed = false;
        // The shared channels take their sends where the room takes its
        // own: after every strip's fader, rack and pad.
        let sharing = !self.shared.channels.is_empty();
        if sharing {
            self.shared.begin(self.frame, self.rate);
        }
        for position in 0..self.active_buses {
            let index = self.exec[position];
            let bus = &mut self.buses[index];
            // A stem (`Mix::isolate`): a bus that carries the strip hears
            // only the strip and reaches the output; any other runs as in
            // the mix, unheard.
            let isolate = self.mix.isolate;
            let reaches =
                isolate.is_none_or(|strip| bus.routes[..bus.route_count].contains(&strip));
            let cached = prepared.map(|i| self.block_mix.as_ref().unwrap().prepared(index, i));
            // Several strips on one bus: its room amount is theirs, by
            // how much of the bus is each's.
            let several = bus.route_count > 1;
            let (sum, mut sample, bypassed) = if let Some((out, _, _)) = cached {
                let block = self.block_mix.as_ref().unwrap();
                for &dest in &bus.routes[..bus.route_count] {
                    if several {
                        hear(&mut bus.room_level, dest, block.strip(index, dest, prepared.unwrap()), isolate);
                    }
                    if let Some(track) = self.tracks.get_mut(dest) {
                        let x = block.strip(index, dest, prepared.unwrap());
                        track.sample[0] += x[0];
                        track.sample[1] += x[1];
                    }
                }
                (out.sum, out.sample, out.bypassed)
            } else {
                let mut sum = [0.0_f32; 2];
                for destination in bus.routes[..bus.route_count].iter().copied() {
                    let sample = if destination == self.tracks.len() {
                        std::mem::replace(&mut bus.backing, [0.0; 2])
                    } else {
                        let track = &mut self.tracks[destination];
                        let input = std::mem::replace(&mut track.input[index], [0.0; 2]);
                        let strip = track.instances[index].as_mut().unwrap();
                        self.volume_lanes.ride_strip(destination, strip, self.frame, !self.received_music);
                        let sample = strip.process(input);
                        let sample = self.volume_lanes.apply(destination, sample, self.frame);
                        track.sample[0] += sample[0];
                        track.sample[1] += sample[1];
                        sample
                    };
                    if several {
                        hear(&mut bus.room_level, destination, sample, isolate);
                    }
                    if reaches && isolate.is_some_and(|strip| strip != destination) {
                        continue;
                    }
                    sum[0] += sample[0];
                    sum[1] += sample[1];
                }
                let (sample, bypassed) = bus.render_head(sum, self.aligned);
                (sum, sample, bypassed)
            };
            if sum != [0.0; 2] {
                self.tail_until = self
                    .tail_until
                    .max(self.frame.saturating_add(self.source_tail + 1));
            }
            let room = bus.room_amounts(
                &amounts,
                self.tracks.len(),
                self.fader_bus == Some(index),
            );
            let from = if sharing {
                bus.send_from(self.tracks.len(), self.fader_bus == Some(index))
            } else {
                SendFrom::None
            };
            let dry = if sharing { self.shared.dry(&from, self.frame) } else { 1.0 };
            let cut = self.key_cut & (1 << index) != 0;
            // Outgoing chains that go on through the strip's rack.
            let mut leaving = [0.0_f32; 2];
            if self.drain_mask & (1 << index) != 0 {
                // A live swap: the outgoing chains hear their crossfading
                // share and ring out; the live path hears the rest.
                let keys = Keys {
                    notes: 0.0,
                    beat,
                    tracks: if cut {
                        &[]
                    } else {
                        &post[..self.tracks.len().min(MAX_KEY_TRACKS)]
                    },
                };
                // `run_drains` takes the compressed sample first: put the
                // live one back in that order.
                let (compressed, without) = if bus.bypass {
                    (bypassed, sample)
                } else {
                    (sample, bypassed)
                };
                let d = run_drains(
                    &mut self.drains,
                    &mut self.drain_pads,
                    Path::Bus(index),
                    compressed,
                    without,
                    &keys,
                    self.crossfade,
                    self.evict,
                    self.chain_cap,
                );
                sample = [sample[0] * d.live, sample[1] * d.live];
                leaving = d.racked;
                drains_changed |= d.changed;
                if d.remaining > 0 {
                    self.tail_until = self.tail_until.max(
                        self.frame
                            .saturating_add(d.remaining + self.source_tail + 1),
                    );
                }
                let heard = [d.shared[0] + d.own[0], d.shared[1] + d.own[1]];
                for (track, fed) in self.fed.iter().enumerate() {
                    if fed & (1 << index) != 0 {
                        post[track][0] += heard[0];
                        post[track][1] += heard[1];
                    }
                }
                if sharing {
                    self.shared.take(&from, d.own, true);
                    self.shared.take(&from, d.shared, false);
                }
                let (d_own, d_shared) = (quiet(d.own, dry), quiet(d.shared, dry));
                if reaches {
                    own[0] += d_own[0];
                    own[1] += d_own[1];
                    combined[0] += d_shared[0];
                    combined[1] += d_shared[1];
                    add_send(&mut own_send, d_own, room.own);
                    add_send(&mut shared_send, d_shared, room.plain);
                }
            }
            if let Some(chain) = bus.chain.as_mut() {
                sample = if let Some((out, true, _)) = cached {
                    out.chained
                } else {
                    let notes = bus.onsets.take(self.frame);
                    let silent = notes == 0.0
                        && sample[0].abs() < CHAIN_SILENCE
                        && sample[1].abs() < CHAIN_SILENCE
                        && self.drain_mask & (1 << index) == 0;
                    let keys = Keys {
                        notes,
                        beat,
                        tracks: if cut {
                            &[]
                        } else {
                            &post[..self.tracks.len().min(MAX_KEY_TRACKS)]
                        },
                    };
                    process_chain(
                        chain,
                        &mut bus.idle,
                        silent,
                        (CHAIN_IDLE_SECONDS * self.rate) as u64,
                        sample,
                        &keys,
                    )
                };
                if leaving != [0.0; 2] {
                    sample = [sample[0] + leaving[0], sample[1] + leaving[1]];
                }
                if self.racked & (1 << index) != 0 {
                    let r = if index >= input_bus(0) {
                        index - input_bus(0)
                    } else {
                        FADER_RACK
                    };
                    let x = sample;
                    let out = if let Some((out, _, true)) = cached {
                        RackOut {
                            y: out.racked,
                            remaining: 0,
                            changed: false,
                        }
                    } else {
                        let place = if r == FADER_RACK { RackPlace::Fader } else { RackPlace::Track(r) };
                        self.volume_lanes.ride_rack(place, &mut self.racks[r], self.frame, self.rate);
                        run_rack(
                            &mut self.racks[r],
                            &mut self.drains,
                            self.drain_mask,
                            Path::Rack(r),
                            x,
                            self.crossfade,
                            self.evict,
                            self.chain_cap,
                            (CHAIN_IDLE_SECONDS * self.rate) as u64,
                        )
                    };
                    sample = out.y;
                    drains_changed |= out.changed;
                    if x != [0.0; 2] || out.remaining > 0 {
                        let tail = self.racks[r]
                            .chain
                            .as_ref()
                            .map_or(0, |c| c.tail_frames().min(self.chain_cap));
                        self.tail_until = self.tail_until.max(
                            self.frame
                                .saturating_add(self.source_tail + tail.max(out.remaining) + 1),
                        );
                    }
                    if r < INPUT_BUSES {
                        rack_taps[r] = Some(sample);
                    }
                }
                if self.fader_bus == Some(index) {
                    sample = self.fader.process(sample, self.frame, self.rate);
                    sample = self.volume_lanes.apply(FADER_RACK, sample, self.frame);
                }
                if sum != [0.0; 2] {
                    let tail = chain
                        .tail_frames()
                        .min((MAX_CHAIN_TAIL_SECONDS * self.rate) as u64);
                    self.tail_until = self
                        .tail_until
                        .max(self.frame.saturating_add(self.source_tail + tail + 1));
                }
                if need_post {
                    for (track, fed) in self.fed.iter().enumerate() {
                        if fed & (1 << index) != 0 {
                            post[track][0] += sample[0];
                            post[track][1] += sample[1];
                        }
                    }
                }
                if bus.own_environment && bus.turn == 0 {
                    if self.aligned {
                        sample = self.bus_pads[index].process(sample, self.crossfade);
                    }
                    if sharing {
                        self.shared.take(&from, sample, true);
                        sample = quiet(sample, dry);
                    }
                    if reaches {
                        own[0] += sample[0];
                        own[1] += sample[1];
                        add_send(&mut own_send, sample, room.own);
                    }
                    continue;
                }
            } else {
                if leaving != [0.0; 2] {
                    sample = [sample[0] + leaving[0], sample[1] + leaving[1]];
                }
                if self.racked & (1 << index) != 0 {
                    let r = if index >= input_bus(0) {
                        index - input_bus(0)
                    } else {
                        FADER_RACK
                    };
                    let x = sample;
                    let out = if let Some((out, _, true)) = cached {
                        RackOut {
                            y: out.racked,
                            remaining: 0,
                            changed: false,
                        }
                    } else {
                        let place = if r == FADER_RACK { RackPlace::Fader } else { RackPlace::Track(r) };
                        self.volume_lanes.ride_rack(place, &mut self.racks[r], self.frame, self.rate);
                        run_rack(
                            &mut self.racks[r],
                            &mut self.drains,
                            self.drain_mask,
                            Path::Rack(r),
                            x,
                            self.crossfade,
                            self.evict,
                            self.chain_cap,
                            (CHAIN_IDLE_SECONDS * self.rate) as u64,
                        )
                    };
                    sample = out.y;
                    drains_changed |= out.changed;
                    if x != [0.0; 2] || out.remaining > 0 {
                        let tail = self.racks[r]
                            .chain
                            .as_ref()
                            .map_or(0, |c| c.tail_frames().min(self.chain_cap));
                        self.tail_until = self.tail_until.max(
                            self.frame
                                .saturating_add(self.source_tail + tail.max(out.remaining) + 1),
                        );
                    }
                    if r < INPUT_BUSES {
                        rack_taps[r] = Some(sample);
                    }
                }
                if self.fader_bus == Some(index) {
                    sample = self.fader.process(sample, self.frame, self.rate);
                    sample = self.volume_lanes.apply(FADER_RACK, sample, self.frame);
                }
                if need_post && (self.chained != 0 || self.racked != 0) {
                    for (track, fed) in self.fed.iter().enumerate() {
                        if fed & (1 << index) != 0 {
                            post[track][0] += sample[0];
                            post[track][1] += sample[1];
                        }
                    }
                }
            }
            if self.aligned {
                // Held back to the slowest path (sidechain keys hear it
                // before its pad).
                sample = self.bus_pads[index].process(sample, self.crossfade);
            }
            if bus.turn > 0 {
                let old = bus.turn as f32 / self.crossfade as f32;
                bus.turn -= 1;
                let past = if bus.own_environment { 1.0 - old } else { old };
                if sharing {
                    self.shared.take(&from, sample.map(|x| x * past), true);
                    self.shared.take(&from, sample.map(|x| x * (1.0 - past)), false);
                    sample = quiet(sample, dry);
                }
                if reaches {
                    own[0] += sample[0] * past;
                    own[1] += sample[1] * past;
                    add_send(&mut own_send, sample.map(|x| x * past), room.own);
                }
                sample = sample.map(|x| x * (1.0 - past));
            } else if sharing {
                self.shared.take(&from, sample, false);
                sample = quiet(sample, dry);
            }
            if reaches {
                combined[0] += sample[0];
                combined[1] += sample[1];
                add_send(&mut shared_send, sample, room.plain);
            }
        }
        let mut sum = if self.drain_mask & SONG != 0 || self.room_drain.is_some() {
            let song = self.swapping_song(
                combined,
                beat,
                &post,
                [shared_send, own_send],
                levels,
                &mut drains_changed,
            );
            [song[0] + external[0], song[1] + external[1]]
        } else if let Some(environment) = self.environment.as_mut() {
            let keys = Keys {
                notes: 0.0,
                beat,
                tracks: &post[..self.tracks.len().min(MAX_KEY_TRACKS)],
            };
            let wet = environment.process(combined, &keys);
            if combined != [0.0; 2] {
                let tail = environment
                    .tail_frames()
                    .min((MAX_CHAIN_TAIL_SECONDS * self.rate) as u64);
                self.tail_until = self.tail_until.max(
                    self.frame
                        .saturating_add(tail + self.output_tail as u64 + 1),
                );
            }
            [wet[0] + external[0], wet[1] + external[1]]
        } else {
            let send = [shared_send[0] + own_send[0], shared_send[1] + own_send[1]];
            let room = room_stage(&mut self.room, self.mix.space, combined, send, levels);
            if combined != [0.0; 2] || send != [0.0; 2] {
                self.tail_until = self
                    .tail_until
                    .max(self.frame.saturating_add(self.room_tail + 1));
            }
            [room[0] + external[0], room[1] + external[1]]
        };
        if self.own_buses != 0 || self.drain_mask != 0 || own != [0.0; 2] {
            sum[0] += own[0];
            sum[1] += own[1];
        }
        if drains_changed {
            self.refresh_drain_mask();
        }
        if self.shared.running() {
            sum = self.shared_stage(sum);
        } else if self.mix.shared.is_some() {
            sum = [0.0; 2];
        }
        let mut master_strip = self.master.process(sum);
        let master_bit = Path::Rack(MASTER_RACK).bit();
        if self.racks[MASTER_RACK].chain.is_some() || self.drain_mask & master_bit != 0 {
            let x = master_strip;
            let out = run_rack(
                &mut self.racks[MASTER_RACK],
                &mut self.drains,
                self.drain_mask,
                Path::Rack(MASTER_RACK),
                x,
                self.crossfade,
                self.evict,
                self.chain_cap,
                (CHAIN_IDLE_SECONDS * self.rate) as u64,
            );
            master_strip = out.y;
            if out.changed {
                self.refresh_drain_mask();
            }
            if x != [0.0; 2] || out.remaining > 0 {
                let tail = self.racks[MASTER_RACK]
                    .chain
                    .as_ref()
                    .map_or(0, |c| c.tail_frames().min(self.chain_cap));
                self.tail_until = self.tail_until.max(self.frame.saturating_add(
                    tail.max(out.remaining) + self.output_tail as u64 + 1,
                ));
            }
        }
        // Master fades include the tails of the mix effects.
        master_strip = self.volume_lanes.apply(MASTER_RACK, master_strip, self.frame);
        // The desktop's make-up gain (the website's stage has none).
        let output = if self.makeup == 1.0 {
            master_strip
        } else {
            [master_strip[0] * self.makeup, master_strip[1] * self.makeup]
        };
        for (t, (track, meter)) in self.tracks.iter().zip(self.meters.iter_mut()).enumerate() {
            meter.process(rack_taps.get(t).copied().flatten().unwrap_or(track.sample));
        }
        self.meters.last_mut().unwrap().process(output);
        if let Some(strip) = self.spectrum_strip {
            self.spectrum.process(self.tracks.get(strip).map_or(output, |t| {
                rack_taps.get(strip).copied().flatten().unwrap_or(t.sample)
            }));
        }
        // The output's guard rings on while the master is audible. A song
        // environment's feedback network can settle into a residue far
        // below any sample's resolution (about -200 dBFS) that never
        // reaches exact zero; it is not music and must not hold the tail
        // open forever.
        if master_strip.iter().any(|x| x.abs() > SILENT) || external != [0.0; 2] {
            self.tail_until = self.tail_until.max(
                self.frame
                    .saturating_add(self.output_tail as u64 + 1),
            );
        }
        let pre_master = if !self.mix.master {
            // Without the master stage: its latency alone.
            self.output_delay.process(output, self.crossfade)
        } else if let Some(limiter) = self.limiter.as_mut() {
            let y = limiter.process(output);
            self.deepest = self.deepest.min(limiter.gain());
            y
        } else {
            Shaper4x::process_pair(&mut self.guards, master_strip, &self.guard, &self.kernel)
        };
        let gain = self.monitor.value(self.frame, self.rate);
        let monitor = self
            .monitor_guard
            .process(pre_master, input_monitor, click, gain);
        self.frame += 1;
        Ok(Taps {
            pre_master,
            monitor,
            master_strip,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::convolver::{Impulse, Prepared};
    use crate::instrument::Instrument;
    #[test]
    fn volume_wraps_never_jump_from_silence_to_full_scale() {
        let mut program = VolumeProgram {
            origin: 0, beats_per_frame: 1. / 24000., offset: 4.,
            repeat: 4., glide_beats: 0.016, points: std::array::from_fn(|_| Vec::new()),
            ..Default::default()
        };
        for (a,b) in [(0.,1.), (1.,0.)] {
            program.points[0] = vec![[4.,a], [8.,b]];
            for frame in 95500..96500 {
                assert!((program.gain(0, frame) - program.gain(0, frame + 1)).abs() < 0.003);
            }
            assert_eq!(program.gain(0, 96000), 0.);
            assert_eq!(program.gain(0, 48000), 0.5);
        }
    }

    fn bands() -> [Band; 3] {
        [
            Band {
                kind: Kind::Lowshelf,
                frequency: 120.0,
                q: 1.0,
            },
            Band {
                kind: Kind::Peaking,
                frequency: 1000.0,
                q: 0.8,
            },
            Band {
                kind: Kind::Highshelf,
                frequency: 6000.0,
                q: 1.0,
            },
        ]
    }
    #[test]
    fn meters_sum_post_fader_instruments_and_exclude_monitor_and_click_without_changing_music() {
        let mut a = graph(
            [Parameters::default(); 2],
            Parameters::default(),
            Monitor {
                volume: 0.0,
                muted: true,
            },
        );
        let mut b = graph(
            [Parameters::default(); 2],
            Parameters::default(),
            Monitor {
                volume: 0.0,
                muted: true,
            },
        );
        for strip in 0..3 {
            a.enable_meter(strip).unwrap();
        }
        assert!(a.enable_meter(3).is_err());
        assert!(a.meter(3).is_none());
        for g in [&mut a, &mut b] {
            g.activate(0, Instrument::Glass).unwrap();
            g.activate(0, Instrument::Rhodes).unwrap();
        }
        for _ in 0..crate::meter::WINDOW {
            for g in [&mut a, &mut b] {
                g.add(0, Instrument::Glass, [0.5; 2]).unwrap();
                g.add(0, Instrument::Rhodes, [0.1; 2]).unwrap();
            }
            let x = a.process([0.0; 2], [10.0; 2]).unwrap();
            let y = b.process([0.0; 2], [10.0; 2]).unwrap();
            assert_eq!(x.pre_master, y.pre_master);
            assert_eq!(x.monitor, y.monitor);
            assert_eq!(x.master_strip, y.master_strip);
        }
        let expected = 20.0 * f64::from(0.5_f32 + 0.1_f32).log10();
        assert_eq!(a.meter(0).unwrap().peak, expected);
        assert!((a.meter(0).unwrap().rms - expected).abs() < 1e-12);
        assert_eq!(a.meter(1).unwrap(), crate::meter::Reading::default());
        assert!(a.meter(2).unwrap().peak.is_finite());
        assert!(a.meter(2).unwrap().peak < 0.0);
        assert_eq!(b.meter(0).unwrap(), crate::meter::Reading::default());
    }
    #[test]
    fn a_bus_fader_at_unity_is_bit_for_bit_and_otherwise_levels_pans_and_meters_its_bus() {
        let monitor = Monitor {
            volume: 0.8,
            muted: false,
        };
        let mut plain = graph([Parameters::default(); 2], Parameters::default(), monitor);
        let mut unity = graph([Parameters::default(); 2], Parameters::default(), monitor);
        let mut down = graph([Parameters::default(); 2], Parameters::default(), monitor);
        let drums = Instrument::Glass as usize;
        unity.set_bus_fader(Some(drums), 1.0, 0.0, 0.01).unwrap();
        down.set_bus_fader(Some(drums), 0.5, 0.0, 0.01).unwrap();
        down.enable_fader_meter();
        assert!(down.set_bus_fader(Some(BUSES), 1.0, 0.0, 0.01).is_err());
        assert!(down.set_bus_fader(Some(drums), -1.0, 0.0, 0.01).is_err());
        assert!(down.set_bus_fader(Some(drums), 1.0, 2.0, 0.01).is_err());
        for g in [&mut plain, &mut unity, &mut down] {
            g.activate(2, Instrument::Glass).unwrap();
            g.activate(0, Instrument::Rhodes).unwrap();
        }
        let mut quieter = false;
        for i in 0..6000 {
            let x = [((i as f32) * 0.01).sin() * 0.4, ((i as f32) * 0.013).cos() * 0.3];
            for g in [&mut plain, &mut unity, &mut down] {
                g.add(2, Instrument::Glass, x).unwrap();
                g.add(0, Instrument::Rhodes, [x[1] * 0.5, x[0] * 0.5]).unwrap();
            }
            let a = plain.process([0.0; 2], [0.0; 2]).unwrap();
            let b = unity.process([0.0; 2], [0.0; 2]).unwrap();
            let c = down.process([0.0; 2], [0.0; 2]).unwrap();
            assert_eq!(a.pre_master.map(f32::to_bits), b.pre_master.map(f32::to_bits));
            assert_eq!(a.monitor.map(f32::to_bits), b.monitor.map(f32::to_bits));
            quieter |= c.pre_master != a.pre_master;
        }
        assert!(quieter);
        let reading = down.fader_meter();
        assert!(reading.peak.is_finite() && reading.peak < 0.0, "{reading:?}");
        // Hard left: the right channel folds into the left.
        let mut left = graph([Parameters::default(); 2], Parameters::default(), monitor);
        left.set_bus_fader(Some(drums), 1.0, -1.0, 0.01).unwrap();
        left.activate(2, Instrument::Glass).unwrap();
        let mut right = 0.0f32;
        for _ in 0..4000 {
            left.add(2, Instrument::Glass, [0.0, 0.5]).unwrap();
            right = right.max(left.process([0.0; 2], [0.0; 2]).unwrap().pre_master[1].abs());
        }
        assert!(right < 1e-6, "{right}");
    }
    /// [`graph`] with the desktop's output stage (unaligned, so the music
    /// meets the master without pads).
    fn limited(monitor: Monitor) -> Mixer {
        let room = Convolver::new(
            Prepared::new(Impulse::new(48000.0, vec![1.0], None, false).unwrap()).unwrap(),
        )
        .unwrap();
        Mixer::new_with(
            Configuration {
                rate: 48000.0,
                frame: 0,
                bands: bands(),
                tracks: &[Parameters::default(); 2],
                master: Parameters::default(),
                reverb: 0.0,
                monitor,
            },
            room,
            Options {
                aligned: false,
                limiter: true,
            },
        )
        .unwrap()
    }
    /// Below the ceiling the desktop's output stage is the make-up gain and
    /// a pure delay: every `pre_master` sample is the master strip's times
    /// the make-up, `output_latency` frames later, bit for bit (no
    /// distortion, no gain riding), and the limiter reports no reduction.
    #[test]
    fn the_output_limiter_is_make_up_and_a_delay_under_its_ceiling() {
        let monitor = Monitor {
            volume: 1.0,
            muted: false,
        };
        let mut m = limited(monitor);
        let latency = m.output_latency();
        assert_eq!(latency, 63);
        // (External music: straight into the master strip.)
        assert_eq!(latency, output_latency_frames(48000.0, Options { aligned: true, limiter: true }));
        assert_eq!(output_latency_frames(48000.0, Options::default()), Shaper4x::latency_frames());
        m.activate(0, Instrument::Glass).unwrap();
        let makeup = 10f32.powf(OUTPUT_MAKEUP_DB / 20.0);
        let mut strip = Vec::new();
        let mut out = Vec::new();
        for i in 0..48000 {
            // A chord of partials peaking about -4 dBFS after the make-up.
            let t = i as f32 / 48000.0;
            let x = 0.24 * (std::f32::consts::TAU * 220.0 * t).sin()
                + 0.18 * (std::f32::consts::TAU * 331.0 * t).sin()
                + 0.12 * (std::f32::consts::TAU * 1250.0 * t).sin();
            let taps = m.process([x, -x], [0.0; 2]).unwrap();
            strip.push(taps.master_strip);
            out.push(taps.pre_master);
        }
        let peak = out.iter().fold(0.0f32, |p, f| p.max(f[0].abs()));
        assert!(peak > 0.5 && peak < 0.8, "it sounds near the ceiling: {peak}");
        for i in latency..out.len() {
            let want = strip[i - latency].map(|x| x * makeup);
            assert_eq!(out[i].map(f32::to_bits), want.map(f32::to_bits), "frame {i}");
        }
        assert_eq!(m.take_output_reduction(), 0.0);
    }
    /// Driven 12 dB over its ceiling, the output stage holds every sample
    /// (and the 4x interpolated peaks between them) at -1 dBTP, and reports
    /// the reduction it applied; it recovers to unity once the level drops.
    #[test]
    fn the_output_limiter_holds_the_true_peak_at_its_ceiling() {
        let mut m = limited(Monitor {
            volume: 1.0,
            muted: false,
        });
        m.activate(0, Instrument::Glass).unwrap();
        let ceiling = 10f64.powf(OUTPUT_CEILING_DB / 20.0);
        let mut out = Vec::new();
        let mut deepest = 0.0f32;
        for i in 0..96000 {
            let t = i as f64 / 48000.0;
            // Loud for the first second (3.5 + 12 dB over), then quiet.
            let level = if i < 48000 { 2.5 } else { 0.05 };
            let x = (level * ((std::f64::consts::TAU * 3001.0 * t).sin() * 0.6 + (std::f64::consts::TAU * 97.0 * t).sin() * 0.4)) as f32;
            out.push(m.process([x, x * 0.8], [0.0; 2]).unwrap().pre_master);
            if i % 512 == 511 {
                deepest = deepest.max(m.take_output_reduction());
            }
        }
        // Interpolated (8x windowed sinc) peaks, in dBFS.
        let mut peak = 0.0f64;
        for ch in 0..2 {
            let s: Vec<f64> = out.iter().map(|f| f64::from(f[ch])).collect();
            for n in 16..s.len() - 16 {
                for phase in 0..8 {
                    let d0 = f64::from(phase) / 8.0;
                    let mut v = 0.0;
                    for k in -15i64..=16 {
                        let d = k as f64 - d0;
                        let w = if d == 0.0 { 1.0 } else { (std::f64::consts::PI * d).sin() / (std::f64::consts::PI * d) * (0.5 + 0.5 * (std::f64::consts::PI * d / 17.0).cos()) };
                        v += s[(n as i64 + k) as usize] * w;
                    }
                    peak = peak.max(v.abs());
                }
            }
        }
        assert!(peak <= ceiling * 1.005, "true peak {} dBFS", 20.0 * peak.log10());
        assert!(deepest > 10.0, "{deepest} dB");
        // It releases (0.2 s): a second after the drop the quiet part
        // passes within 0.1 dB of unity.
        let late = &out[96000 - 4800..];
        assert!(late.iter().all(|f| f[0].abs() < 0.1));
        let left = m.take_output_reduction();
        assert!(left < 0.1, "{left} dB");
    }
    fn graph(tracks: [Parameters; 2], master: Parameters, monitor: Monitor) -> Mixer {
        let room = Convolver::new(
            Prepared::new(Impulse::new(48000.0, vec![1.0], None, false).unwrap()).unwrap(),
        )
        .unwrap();
        Mixer::new(
            Configuration {
                rate: 48000.0,
                frame: 0,
                bands: bands(),
                tracks: &tracks,
                master,
                reverb: 0.0,
                monitor,
            },
            room,
        )
        .unwrap()
    }
    #[test]
    fn a_configured_custom_bus_processes_as_a_fresh_built_in_bus_with_that_profile() {
        use crate::instrument::{BUSES, COUNT};
        let rhodes = Instrument::Rhodes.bus_profile();
        let mut custom = normal();
        assert!(matches!(
            custom.configure_bus(Instrument::Rhodes.code() as usize, rhodes, None),
            Err((Error::InvalidParameter, None))
        ));
        assert!(matches!(
            custom.configure_bus(BUSES, rhodes, None),
            Err((Error::InvalidParameter, None))
        ));
        // Play something else on the custom bus first: reconfiguring starts
        // its compressor, lowpass and strips over.
        custom.activate(1, COUNT + 2).unwrap();
        custom.activate(2, COUNT + 2).unwrap();
        for i in 0..2000 {
            custom.add(1, COUNT + 2, [(i % 7) as f32 * 0.3; 2]).unwrap();
            custom.process([0.0; 2], [0.0; 2]).unwrap();
        }
        for _ in 0..48000 {
            custom.process([0.0; 2], [0.0; 2]).unwrap();
        }
        assert!(custom
            .configure_bus(COUNT + 2, rhodes, None)
            .unwrap()
            .is_none());
        let mut fresh = normal();
        for _ in 0..50000 {
            fresh.process([0.0; 2], [0.0; 2]).unwrap();
        }
        fresh.activate(1, Instrument::Rhodes).unwrap();
        for i in 0..4000 {
            let x = [((i * 31 % 97) as f32 - 48.0) / 40.0, (i % 5) as f32 * 0.2];
            custom.add(1, COUNT + 2, x).unwrap();
            fresh.add(1, Instrument::Rhodes, x).unwrap();
            let (a, b) = (
                custom.process([0.0; 2], [0.0; 2]).unwrap(),
                fresh.process([0.0; 2], [0.0; 2]).unwrap(),
            );
            assert_eq!(a.pre_master, b.pre_master, "frame {i}");
        }
    }
    #[test]
    fn a_deactivated_custom_bus_stops_and_the_others_keep_their_order() {
        use crate::instrument::{BUSES, COUNT};
        let mut g = normal();
        let mut reference = normal();
        assert_eq!(
            g.deactivate(Instrument::Rhodes.code() as usize),
            Err(Error::InvalidParameter)
        );
        assert_eq!(g.deactivate(BUSES), Err(Error::InvalidParameter));
        for (mixer, custom) in [(&mut g, true), (&mut reference, false)] {
            mixer.activate(0, Instrument::Glass).unwrap();
            if custom {
                mixer.activate(0, COUNT + 1).unwrap();
            }
            mixer.activate(1, Instrument::Rhodes).unwrap();
        }
        // The custom bus plays, then falls silent and is turned off.
        for i in 0..4000 {
            g.add(0, COUNT + 1, [((i % 13) as f32 - 6.0) * 0.05; 2])
                .unwrap();
            g.process([0.0; 2], [0.0; 2]).unwrap();
            reference.process([0.0; 2], [0.0; 2]).unwrap();
        }
        for _ in 0..48000 {
            g.process([0.0; 2], [0.0; 2]).unwrap();
            reference.process([0.0; 2], [0.0; 2]).unwrap();
        }
        assert!(g.bus_active(COUNT + 1));
        g.deactivate(COUNT + 1).unwrap();
        g.deactivate(COUNT + 1).unwrap();
        assert!(!g.bus_active(COUNT + 1));
        assert_eq!(g.active_buses, 2);
        assert_eq!(
            g.order[..2],
            [Instrument::Glass as usize, Instrument::Rhodes as usize]
        );
        assert_eq!(g.add(0, COUNT + 1, [0.1; 2]), Err(Error::NotPrepared));
        assert_eq!(g.add(0, COUNT + 1, [0.0; 2]), Ok(()));
        assert_eq!(g.add(0, Instrument::Ice, [0.0; 2]), Err(Error::NotPrepared));
        // The built-in buses keep sounding exactly as without the custom one.
        for i in 0..2000 {
            let x = [((i * 17 % 31) as f32 - 15.0) / 30.0; 2];
            for mixer in [&mut g, &mut reference] {
                mixer.add(0, Instrument::Glass, x).unwrap();
                mixer.add(1, Instrument::Rhodes, [x[0] * 0.5; 2]).unwrap();
            }
            assert_eq!(
                g.process([0.0; 2], [0.0; 2]).unwrap().pre_master,
                reference.process([0.0; 2], [0.0; 2]).unwrap().pre_master,
                "frame {i}"
            );
        }
        // Warming it again runs it again.
        g.warm(COUNT + 1);
        assert!(g.bus_active(COUNT + 1));
        g.add(0, COUNT + 1, [0.1; 2]).unwrap();
    }
    #[test]
    fn a_full_onset_queue_merges_a_pulse_instead_of_losing_one() {
        let mut onsets = Onsets::EMPTY;
        for i in 0..ONSETS as u64 + 8 {
            onsets.push(100 + 2 * i, 0.5);
        }
        onsets.push(101, 1.0);
        let heard: Vec<(u64, f32)> = (0..300)
            .map(|f| (f, onsets.take(f)))
            .filter(|(_, v)| *v > 0.0)
            .collect();
        // The first pulse still fires, with the loudest velocity merged
        // into it; the later ones join the nearest pending pulse.
        assert_eq!(heard[0], (100, 1.0));
        assert_eq!(heard.len(), ONSETS);
        assert_eq!(heard.last().unwrap().0, 100 + 2 * (ONSETS as u64 - 1));
        assert_eq!(onsets.count, 0);
    }
    #[test]
    fn a_track_that_stops_sounding_through_a_bus_ages_out_of_its_keys() {
        use crate::chain::{BlockSpec, ChainSpec, Detector, Field as Block, KeySource};
        use crate::instrument::COUNT;
        let mut g = normal();
        // Bus A ducks to track 1; track 1 once played on bus A, which
        // makes the key a cycle (A hears itself).
        let ducker = Chain::prepare(
            &ChainSpec {
                blocks: vec![BlockSpec::new(
                    crate::chain::Kind::Compressor {
                        key: KeySource::Track(1),
                        detector: Detector::Peak,
                    },
                    Block::Attitude,
                )],
                seed: 1,
            },
            48000.0,
        )
        .unwrap();
        g.configure_bus(
            COUNT,
            Instrument::Glass.bus_profile(),
            Some(Box::new(ducker)),
        )
        .unwrap();
        g.activate(0, COUNT).unwrap();
        g.activate(1, COUNT).unwrap();
        for _ in 0..256 {
            g.add(1, COUNT, [0.2; 2]).unwrap();
            g.process([0.0; 2], [0.0; 2]).unwrap();
        }
        assert_ne!(g.key_cycles() & (1 << COUNT), 0, "the cycle is cut");
        // Track 1 plays elsewhere now; once the bus's tail has passed it is
        // no longer heard there, and the key works again.
        for _ in 0..48000 {
            g.add(0, COUNT, [0.1; 2]).unwrap();
            g.process([0.0; 2], [0.0; 2]).unwrap();
        }
        assert_eq!(g.fed[1] & (1 << COUNT), 0);
        assert_eq!(g.key_cycles(), 0, "the key is back");
        assert!(g.check_keys().is_ok());
    }
    #[test]
    fn an_idle_chain_stops_running_and_wakes_with_the_next_sound() {
        use crate::chain::{BlockSpec, ChainSpec, Field as Block};
        let hall = Chain::prepare(
            &ChainSpec {
                blocks: vec![
                    BlockSpec::new(crate::chain::Kind::Reverb, Block::Environment)
                        .with("decay", None, 1.0)
                        .unwrap(),
                ],
                seed: 3,
            },
            48000.0,
        )
        .unwrap();
        let mut g = normal();
        g.configure_bus(COUNT, Instrument::Glass.bus_profile(), Some(Box::new(hall)))
            .unwrap();
        g.activate(0, COUNT).unwrap();
        let level = |g: &mut Mixer, frames: usize, input: f32| {
            let mut energy = 0.0f64;
            for i in 0..frames {
                let x = if i % 64 < 32 { input } else { -input };
                g.add(0, COUNT, [x; 2]).unwrap();
                let taps = g.process([0.0; 2], [0.0; 2]).unwrap();
                energy += f64::from(taps.pre_master[0]).powi(2);
            }
            energy
        };
        assert!(level(&mut g, 4800, 0.2) > 0.0);
        // Its tail rings out; then, silent for the tail plus the idle time,
        // the chain stops running.
        let tail = g.buses[COUNT].chain.as_ref().unwrap().tail_frames();
        level(&mut g, tail as usize + 5 * 48000, 0.0);
        let rest = tail + (CHAIN_IDLE_SECONDS * 48000.0) as u64;
        assert!(
            g.buses[COUNT].idle > rest,
            "idle {} of {rest}",
            g.buses[COUNT].idle
        );
        // The next sound wakes it at once, the hall answering as before.
        assert!(level(&mut g, 480, 0.2) > 0.0);
        assert_eq!(g.buses[COUNT].idle, 0);
        let ring = level(&mut g, 24000, 0.0);
        assert!(ring > 1e-6, "the hall rings after the sound: {ring}");
    }
    /// A freshly configured chain runs on silence until it has settled (its
    /// tail plus the idle time), so its modulators' start-up does not land
    /// on the first note; a parameter change wakes a sleeping chain to
    /// glide in silence. The first sound after a silent lead-in therefore
    /// meets the same chain state whether or not the bus could sleep.
    #[test]
    fn a_fresh_chain_settles_in_silence_and_a_parameter_change_wakes_it() {
        use crate::chain::{BlockSpec, ChainSpec, Field as Block};
        let tape = || {
            Box::new(
                Chain::prepare(
                    &ChainSpec {
                        blocks: vec![BlockSpec::new(crate::chain::Kind::Tape, Block::Attitude)
                            .with("wow", None, 0.6)
                            .unwrap()
                            .with("drift", None, 1.0)
                            .unwrap()],
                        seed: 9,
                    },
                    48000.0,
                )
                .unwrap(),
            )
        };
        let render = |lead: usize| {
            let mut g = normal();
            g.configure_bus(COUNT, Instrument::Glass.bus_profile(), Some(tape()))
                .unwrap();
            g.activate(0, COUNT).unwrap();
            assert_eq!(g.buses[COUNT].idle, 0, "a fresh chain runs");
            let mut out = Vec::new();
            for i in 0..lead + 9600 {
                let x = if i >= lead {
                    0.2 * (i as f32 * 0.05).sin()
                } else {
                    0.0
                };
                g.add(0, COUNT, [x; 2]).unwrap();
                out.push(g.process([0.0; 2], [0.0; 2]).unwrap().pre_master[0]);
            }
            out.split_off(lead)
        };
        // After a lead-in the chain has run through it: the music is not the
        // music of a chain started at its first note.
        let lead = 24000;
        assert_ne!(render(lead), render(0));
        // It sleeps only after its tail and the idle time.
        let mut g = normal();
        g.configure_bus(COUNT, Instrument::Glass.bus_profile(), Some(tape()))
            .unwrap();
        g.activate(0, COUNT).unwrap();
        let rest = g.buses[COUNT].chain.as_ref().unwrap().tail_frames()
            + (CHAIN_IDLE_SECONDS * 48000.0) as u64;
        for _ in 0..rest + 10 {
            g.add(0, COUNT, [0.0; 2]).unwrap();
            g.process([0.0; 2], [0.0; 2]).unwrap();
        }
        assert!(g.buses[COUNT].idle > rest);
        // A setting wakes it.
        let mut set = ParamSet::default();
        set.push(0, 0.3);
        g.set_chain_params(COUNT, &set).unwrap();
        assert_eq!(g.buses[COUNT].idle, 0);
    }
    #[test]
    fn a_live_sound_swap_keeps_the_bus_and_rings_the_old_chain_out() {
        use crate::chain::{BlockSpec, ChainSpec, Field as Block};
        use crate::instrument::input_bus;
        let hall = || {
            Box::new(
                Chain::prepare(
                    &ChainSpec {
                        blocks: vec![BlockSpec::new(
                            crate::chain::Kind::Reverb,
                            Block::Environment,
                        )
                        .with("decay", None, 2.0)
                        .unwrap()],
                        seed: 3,
                    },
                    48000.0,
                )
                .unwrap(),
            )
        };
        let bus = input_bus(0);
        let profile = Instrument::Glass.bus_profile();
        let mut g = normal();
        assert!(g.set_sound(bus, profile, Some(hall())).unwrap().is_none());
        g.activate(0, bus).unwrap();
        for i in 0..4800 {
            g.add(0, bus, [((i % 50) as f32 - 25.0) / 50.0; 2]).unwrap();
            g.process([0.0; 2], [0.0; 2]).unwrap();
        }
        let frame = g.buses[bus].compressor.frame();
        // Republished: nothing cut, the bus carries on, one drain rings.
        assert!(g.set_sound(bus, profile, Some(hall())).unwrap().is_none());
        assert_eq!(
            g.buses[bus].compressor.frame(),
            frame,
            "the same compressor"
        );
        assert_eq!(g.draining(), 1);
        assert!(g.take_drained().is_none(), "still ringing");
        let mut back = None;
        for _ in 0..10 * 48000 {
            g.process([0.0; 2], [0.0; 2]).unwrap();
            back = back.or_else(|| g.take_drained());
        }
        assert!(back.is_some(), "rung out and handed back");
        assert_eq!(g.draining(), 0);
        // A rate it cannot run is refused and handed back.
        let other = Box::new(Chain::prepare(&ChainSpec::default(), 44100.0).unwrap());
        assert!(matches!(
            g.set_sound(bus, profile, Some(other)),
            Err((Error::InvalidParameter, Some(_)))
        ));
    }
    fn normal() -> Mixer {
        graph(
            [Parameters::default(); 2],
            Parameters::default(),
            Monitor {
                volume: 1.0,
                muted: false,
            },
        )
    }
    #[test]
    fn saved_strips_apply_immediately_on_an_advanced_silent_clock_and_late_restore_is_rejected() {
        let mut g = normal();
        g.warm(Instrument::Glass);
        for _ in 0..1280 {
            g.process([0.0; 2], [0.0; 2]).unwrap();
        }
        let mut values = [Parameters::default(); 3];
        values[0].gain = 0.0;
        values[0].eq = [6.0, -3.0, 9.0];
        values[2].gain = 0.25;
        g.set_strips(&values, 0.007, true).unwrap();
        assert_eq!(g.frame(), 1280);
        assert_eq!(g.master.smoothed()[0], 0.25);
        g.activate(0, Instrument::Glass).unwrap();
        assert_eq!(
            g.tracks[0].instances[0].as_ref().unwrap().smoothed(),
            [0.0, 0.0, 6.0, -3.0, 9.0]
        );
        assert_eq!(
            g.set_strips(&[Parameters::default(); 3], 0.007, true),
            Err(Error::PreparationAfterStart)
        );
        assert_eq!(g.master_values().gain, 0.25);
    }
    #[test]
    fn batch_controls_validate_every_strip_before_mutating_any_and_live_reset_glides() {
        let mut g = normal();
        let mut values = [Parameters::default(); 3];
        values[0].gain = 0.25;
        values[2].pan = 0.5;
        assert!(g.set_strips(&values, 0.007, false).is_err());
        assert_eq!(g.track_values(0).unwrap().gain, 1.0);
        values[2].pan = 0.0;
        g.activate(0, Instrument::Glass).unwrap();
        g.set_strips(&values, 0.007, false).unwrap();
        assert_eq!(g.track_values(0).unwrap().gain, 0.25);
        assert_eq!(
            g.tracks[0].instances[0].as_ref().unwrap().smoothed()[0],
            1.0
        );
        for _ in 0..128 {
            g.process([0.0; 2], [0.0; 2]).unwrap();
        }
        let gain = g.tracks[0].instances[0].as_ref().unwrap().smoothed()[0];
        assert!(gain > 0.25 && gain < 1.0);
        g.process([0.1; 2], [0.0; 2]).unwrap();
        assert_eq!(
            g.set_strips(&values, 0.007, true),
            Err(Error::PreparationAfterStart)
        );
    }
    #[test]
    fn click_bypasses_master_strip_and_guard_but_never_enters_recording_tap() {
        let mut g = graph(
            [Parameters::default(); 2],
            Parameters {
                gain: 0.0,
                ..Default::default()
            },
            Monitor {
                volume: 1.0,
                muted: false,
            },
        );
        for _ in 0..1024 {
            let taps = g.process([0.8, -0.6], [0.4, -0.2]).unwrap();
            assert_eq!(taps.pre_master, [0.0; 2]);
            assert_eq!(taps.master_strip, [0.0; 2]);
            assert_eq!(taps.monitor, [0.2, -0.1]);
        }
    }
    #[test]
    fn the_monitor_guard_lowers_the_music_under_a_loud_click_never_the_click() {
        let mut guard = MonitorGuard::new(48_000.0);
        // Below the ceiling: the plain sum, bit for bit.
        assert_eq!(
            guard.process([0.5, -0.25], [0.0; 2], [0.4, -0.2], 0.85),
            [
                (0.5 + 0.4 * CLICK_BUS_GAIN) * 0.85,
                (-0.25 - 0.2 * CLICK_BUS_GAIN) * 0.85
            ]
        );
        // A click on a loud chord: the music gives way, the click is whole.
        let out = guard.process([0.89, -0.89], [0.0; 2], [1.67, 1.67], 0.85);
        let click = 1.67 * CLICK_BUS_GAIN * 0.85;
        assert!(
            out.iter().all(|x| x.abs() <= MONITOR_CEILING + 1e-6),
            "{out:?}"
        );
        assert!((out[0] - MONITOR_CEILING).abs() < 1e-6);
        let duck = guard.gain();
        assert!(duck < 1.0);
        assert!((out[1] - (-0.89 * 0.85 * duck + click)).abs() < 1e-6);
        // The music comes back over the release, then the plain sum again.
        let mut last = duck;
        for _ in 0..48_000 {
            guard.process([0.5, 0.5], [0.0; 2], [0.0; 2], 0.85);
            assert!(guard.gain() >= last);
            last = guard.gain();
        }
        assert_eq!(guard.gain(), 1.0);
        assert_eq!(
            guard.process([0.5, 0.5], [0.0; 2], [0.0; 2], 0.85),
            [0.5 * 0.85; 2]
        );
    }
    #[test]
    fn global_volume_mute_and_click_do_not_change_the_music_recording_signal() {
        let mut a = graph(
            [Parameters::default(); 2],
            Parameters::default(),
            Monitor {
                volume: 0.2,
                muted: true,
            },
        );
        let mut b = normal();
        let mut peak = 0.0_f32;
        for frame in 0..4096 {
            if frame == 512 {
                a.set_volume(0.6).unwrap();
            }
            if frame == 1024 {
                a.set_muted(false);
            }
            if frame == 2048 {
                a.set_muted(true);
            }
            let input = [
                (frame as f32 * 0.071).sin() * 0.2,
                (frame as f32 * 0.029).cos() * 0.15,
            ];
            let x = a.process(input, [0.0; 2]).unwrap();
            let y = b.process(input, [0.3; 2]).unwrap();
            assert_eq!(x.pre_master, y.pre_master);
            peak = peak.max(x.pre_master[0].abs());
            if frame == 0 {
                assert_eq!(x.monitor, [0.0; 2]);
                assert_eq!(y.monitor, [0.15; 2]);
            }
        }
        assert!(peak > 0.1);
        assert_eq!(a.monitor().volume, 0.6);
    }
    #[test]
    fn backing_bypasses_a_silent_track_strip() {
        let mut a = graph(
            [
                Parameters {
                    gain: 0.0,
                    ..Default::default()
                },
                Parameters::default(),
            ],
            Parameters::default(),
            Monitor {
                volume: 1.0,
                muted: false,
            },
        );
        let mut b = normal();
        a.activate(0, Instrument::Glass).unwrap();
        a.activate(2, Instrument::Glass).unwrap();
        b.activate(2, Instrument::Glass).unwrap();
        let mut peak = 0.0_f32;
        for _ in 0..2048 {
            a.add(0, Instrument::Glass, [0.7; 2]).unwrap();
            a.add(2, Instrument::Glass, [0.2; 2]).unwrap();
            b.add(2, Instrument::Glass, [0.2; 2]).unwrap();
            let x = a.process([0.0; 2], [0.0; 2]).unwrap();
            let y = b.process([0.0; 2], [0.0; 2]).unwrap();
            assert_eq!(x.pre_master, y.pre_master);
            assert_eq!(a.track_sample(0), Some([0.0; 2]));
            peak = peak.max(x.pre_master[0].abs());
        }
        assert!(peak > 0.01);
    }
    #[test]
    fn tracks_on_one_instrument_meet_before_one_compressor() {
        let mut a = normal();
        let mut b = normal();
        a.activate(0, Instrument::Glass).unwrap();
        a.activate(1, Instrument::Glass).unwrap();
        b.activate(0, Instrument::Glass).unwrap();
        for frame in 0..2048 {
            a.add(0, Instrument::Glass, [1.0; 2]).unwrap();
            a.add(1, Instrument::Glass, [1.0; 2]).unwrap();
            b.add(0, Instrument::Glass, [2.0; 2]).unwrap();
            assert_eq!(
                a.process([0.0; 2], [0.0; 2]).unwrap().pre_master,
                b.process([0.0; 2], [0.0; 2]).unwrap().pre_master
            );
            assert_eq!(a.buses[0].compressor.frame(), frame + 1);
        }
        assert_eq!(a.active_buses, 1);
    }
    #[test]
    fn new_instrument_instance_uses_latest_track_targets_without_inheriting_a_glide() {
        let mut g = normal();
        g.activate(0, Instrument::Glass).unwrap();
        for _ in 0..128 {
            g.process([0.0; 2], [0.0; 2]).unwrap();
        }
        g.set_strip(0, Field::Gain, 0.0, 0.007).unwrap();
        g.activate(0, Instrument::Waves).unwrap();
        assert_eq!(
            g.tracks[0].instances[3].as_ref().unwrap().smoothed()[0],
            0.0
        );
        assert_eq!(
            g.tracks[0].instances[0].as_ref().unwrap().smoothed()[0],
            1.0
        );
        for _ in 0..64 {
            g.process([0.0; 2], [0.0; 2]).unwrap();
        }
        assert_eq!(
            g.tracks[0].instances[3].as_ref().unwrap().smoothed()[0],
            0.0
        );
        assert!(g.tracks[0].instances[0].as_ref().unwrap().smoothed()[0] > 0.5);
    }
    #[test]
    fn invalid_controls_and_samples_are_rejected_before_live_state_changes() {
        let mut g = normal();
        let before = g.master_values();
        assert!(g.set_strip(2, Field::Pan, 0.0, 0.007).is_err());
        assert!(g.set_strip(2, Field::Gain, 1.0, 0.0).is_err());
        assert!(g.set_strip(0, Field::Low, f64::NAN, 0.007).is_err());
        assert!(g.set_reverb(2.0).is_err());
        assert!(g.set_volume(f64::NAN).is_err());
        assert!(g.activate(3, Instrument::Glass).is_err());
        assert_eq!(g.master_values(), before);
        assert_eq!(g.active_buses, 0);
        assert!(g.add(0, Instrument::Glass, [0.1; 2]).is_err());
        g.activate(0, Instrument::Glass).unwrap();
        g.add(0, Instrument::Glass, [0.1; 2]).unwrap();
        assert!(g.add(0, Instrument::Glass, [f32::NAN; 2]).is_err());
        assert_eq!(g.tracks[0].input[0], [0.1; 2]);
        assert!(g.process([f32::NAN; 2], [0.0; 2]).is_err());
        assert_eq!(g.frame(), 0);
        assert_eq!(g.tracks[0].input[0], [0.1; 2]);
        g.set_strip(2, Field::Low, -0.0, 0.007).unwrap();
        assert!(g.master_values().eq[0].is_sign_negative());
    }
    #[test]
    fn music_tail_keeps_lookahead_and_filter_history_after_sources_retire() {
        let mut g = normal();
        g.activate(0, Instrument::Glass).unwrap();
        g.add(0, Instrument::Glass, [0.2; 2]).unwrap();
        assert!(g.pending_tail_frames() > 384);
        let mut heard = false;
        for frame in 0..2048 {
            let pending = g.pending_tail_frames();
            let taps = g.process([0.0; 2], [0.0; 2]).unwrap();
            if taps.pre_master != [0.0; 2] {
                assert!(pending > 0, "history retired before frame {frame}");
                heard = true;
            }
        }
        assert!(heard);
        assert_eq!(g.pending_tail_frames(), 0);
    }
    #[test]
    fn monitor_click_does_not_extend_music_history() {
        let mut g = normal();
        for _ in 0..2048 {
            g.process([0.0; 2], [0.5; 2]).unwrap();
            assert_eq!(g.pending_tail_frames(), 0);
        }
    }
    #[test]
    fn warming_advances_one_bus_without_creating_a_track_or_restarting_it_on_a_note() {
        let mut g = normal();
        g.warm(Instrument::Glass);
        for _ in 0..512 {
            g.process([0.0; 2], [0.0; 2]).unwrap();
        }
        assert_eq!(g.buses[0].compressor.frame(), 512);
        assert_eq!(g.buses[0].route_count, 0);
        assert!(g.tracks[0].instances[0].is_none());
        assert_eq!(g.pending_tail_frames(), 0);
        g.activate(0, Instrument::Glass).unwrap();
        assert_eq!(g.buses[0].compressor.frame(), 512);
        assert_eq!(g.active_buses, 1);
    }
}
