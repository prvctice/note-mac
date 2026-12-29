//! The independent part of each active mixer bus, rendered up to the next
//! command boundary. The frame mixer consumes those results in its original
//! routing order. Track-keyed chains follow their producers in dependency
//! waves. Crossfades and changing routes use the frame mixer for those edges.
use super::*;

pub const MIX_BLOCK_FRAMES: usize = 256;
const DESTINATIONS: usize = super::DESTINATIONS;

#[derive(Clone, Copy, Default)]
pub(super) struct PreparedBus {
    pub sum: Stereo,
    pub sample: Stereo,
    pub bypassed: Stereo,
    pub chained: Stereo,
    pub racked: Stereo,
}

struct BusBlock {
    // Index by actual destination. Strip processing overwrites the source
    // with its output; backing has no strip.
    routes: [[Stereo; MIX_BLOCK_FRAMES]; DESTINATIONS],
    out: [PreparedBus; MIX_BLOCK_FRAMES],
    key: [Stereo; MIX_BLOCK_FRAMES],
    chain_ready: bool,
    rack_ready: bool,
}

pub(super) struct BlockMix {
    buses: Vec<BusBlock>,
    fed: [[u32; DESTINATIONS]; MIX_BLOCK_FRAMES],
    start: u64,
    len: usize,
    capture: Option<usize>,
}
impl BlockMix {
    fn new() -> Self {
        Self {
            buses: (0..BUSES)
                .map(|_| BusBlock {
                    routes: [[[0.0; 2]; MIX_BLOCK_FRAMES]; DESTINATIONS],
                    out: [PreparedBus::default(); MIX_BLOCK_FRAMES],
                    key: [[0.0; 2]; MIX_BLOCK_FRAMES],
                    chain_ready: false,
                    rack_ready: false,
                })
                .collect(),
            fed: [[0; DESTINATIONS]; MIX_BLOCK_FRAMES],
            start: 0,
            len: 0,
            capture: None,
        }
    }
    pub(super) fn capturing(&self) -> bool {
        self.capture.is_some()
    }
    pub(super) fn add(&mut self, dest: usize, bus: usize, input: Stereo) -> Result<(), Error> {
        let i = self.capture.expect("capturing a mixer block");
        let target = &mut self.buses[bus].routes[dest][i];
        let sum = [target[0] + input[0], target[1] + input[1]];
        if !sum.iter().all(|s| s.is_finite()) {
            return Err(Error::InvalidParameter);
        }
        *target = sum;
        if input != [0.0; 2] {
            self.fed[i][dest] |= 1 << bus;
        }
        Ok(())
    }
    pub(super) fn offset(&self, frame: u64) -> Option<usize> {
        let n = frame.checked_sub(self.start)? as usize;
        (self.capture.is_none() && n < self.len).then_some(n)
    }
    pub(super) fn feeds(&self, i: usize) -> [u32; DESTINATIONS] {
        self.fed[i]
    }
    pub(super) fn prepared(&self, bus: usize, i: usize) -> (PreparedBus, bool, bool) {
        let b = &self.buses[bus];
        (b.out[i], b.chain_ready, b.rack_ready)
    }
    pub(super) fn strip(&self, bus: usize, dest: usize, i: usize) -> Stereo {
        self.buses[bus].routes[dest][i]
    }
}

struct JobContext<'a> {
    start: u64,
    len: usize,
    tracks: usize,
    isolate: Option<usize>,
    aligned: bool,
    beats: &'a [f32],
    volume_lanes: &'a StripVolumes,
    idle_frames: u64,
    rate: f64,
}
pub struct MixJob<'a> {
    bus: &'a mut Bus,
    block: &'a mut BusBlock,
    strips: [Option<&'a mut Strip>; INPUT_BUSES],
    rack: Option<&'a mut Rack>,
    /// Whose rack it is.
    place: RackPlace,
    plan: BusPlan,
    ctx: &'a JobContext<'a>,
    ran: bool,
}
impl MixJob<'_> {
    /// This job consumes the completed post-effect audio of another track.
    pub fn has_key_input(&self) -> bool {
        self.plan.producers != 0
    }

    pub fn render(&mut self) {
        if self.ran {
            return;
        }
        self.ran = true;
        let bus = &mut self.bus;
        let b = &mut self.block;
        let c = self.ctx;
        let routes = &bus.routes[..bus.route_count];
        let reaches = c.isolate.is_none_or(|strip| routes.contains(&strip));
        for &dest in routes {
            if let Some(strip) = self.strips.get_mut(dest).and_then(Option::as_mut) {
                for (i, x) in b.routes[dest][..c.len].iter_mut().enumerate() {
                    let frame = c.start + i as u64;
                    c.volume_lanes.ride_strip(dest, strip, frame, false);
                    *x = c.volume_lanes.apply(dest, strip.process(*x), frame);
                }
            }
        }
        for i in 0..c.len {
            let mut sum = [0.0; 2];
            for &dest in &bus.routes[..bus.route_count] {
                if reaches && c.isolate.is_some_and(|strip| strip != dest) {
                    continue;
                }
                let x = b.routes[dest][i];
                sum[0] += x[0];
                sum[1] += x[1];
            }
            let (sample, bypassed) = bus.render_head(sum, c.aligned);
            let out = &mut b.out[i];
            out.sum = sum;
            out.sample = sample;
            out.bypassed = bypassed;
            let mut x = sample;
            if b.chain_ready {
                let notes = bus.onsets.take(c.start + i as u64);
                let silent =
                    notes == 0.0 && x[0].abs() < CHAIN_SILENCE && x[1].abs() < CHAIN_SILENCE;
                let mut tracks = [[0.0; 2]; INPUT_BUSES];
                if let Some(track) = self.plan.key {
                    tracks[track] = b.key[i];
                }
                x = process_chain(
                    bus.chain.as_mut().unwrap(),
                    &mut bus.idle,
                    silent,
                    c.idle_frames,
                    x,
                    &Keys {
                        notes,
                        beat: c.beats[i],
                        tracks: &tracks[..c.tracks],
                    },
                );
                out.chained = x;
            }
            if let Some(rack) = self.rack.as_deref_mut() {
                c.volume_lanes.ride_rack(self.place, rack, c.start + i as u64, c.rate);
                out.racked = run_rack(rack, &mut [], 0, Path::Rack(0), x, 0, 0, 0, c.idle_frames).y;
            }
        }
    }
}

#[derive(Clone, Copy, Default)]
struct BusPlan {
    level: usize,
    producers: u32,
    key: Option<usize>,
    chain_ready: bool,
    rack_ready: bool,
}

impl Mixer {
    /// The live graph changes when the first nonzero sample enters a route,
    /// or when its input and the tail expire at a 128-frame ageing boundary.
    /// A block crossing either event keeps keyed chains on the frame mixer.
    fn block_keys_stable(&self) -> bool {
        let b = self.block_mix.as_ref().unwrap();
        let end = b.start + b.len as u64 - 1;
        let last_age = end / 128 * 128;
        for track in 0..self.tracks.len() {
            if b.fed[..b.len]
                .iter()
                .any(|fed| fed[track] & !self.fed[track] != 0)
            {
                return false;
            }
            if last_age >= b.start {
                let mut bits = self.fed[track];
                while bits != 0 {
                    let bus = bits.trailing_zeros() as usize;
                    bits &= bits - 1;
                    if self.fed_until[track][bus] < last_age {
                        return false;
                    }
                }
            }
        }
        true
    }

    fn block_plan(&mut self) -> ([BusPlan; BUSES], usize) {
        let active = &self.order[..self.active_buses];
        let mut mask = 0u32;
        let mut keys = [None; BUSES];
        for &i in active {
            mask |= 1 << i;
            keys[i] = self.buses[i]
                .chain
                .as_ref()
                .and_then(|chain| chain.key_track());
        }
        let stable = keys.iter().any(Option::is_some) && self.block_keys_stable();
        if stable && self.exec_dirty {
            self.reorder();
        }
        let order = if stable { &self.exec } else { &self.order };
        let mut available = 0u32;
        let mut plans = [BusPlan::default(); BUSES];
        let mut last_level = 0;
        for &i in &order[..self.active_buses] {
            let bit = 1 << i;
            let has_chain = self.buses[i].chain.is_some();
            let live = self.drain_mask & u64::from(bit) == 0;
            let mut p = BusPlan {
                chain_ready: live && has_chain,
                ..Default::default()
            };
            if let Some(track) = keys[i] {
                let producers = if self.key_cut & bit == 0 {
                    self.fed.get(track).copied().unwrap_or(0) & mask
                } else {
                    0 // The serial mixer cuts this input to silence to break a cycle.
                };
                p.chain_ready &= stable && producers & !available == 0;
                if p.chain_ready && producers != 0 {
                    p.key = Some(track);
                    p.producers = producers;
                    let mut remaining = producers;
                    while remaining != 0 {
                        let source = remaining.trailing_zeros() as usize;
                        remaining &= remaining - 1;
                        p.level = p.level.max(plans[source].level + 1);
                    }
                }
            }
            let has_rack = self.racked & bit != 0;
            p.rack_ready = has_rack
                && live
                && (!has_chain || p.chain_ready)
                && self
                    .bus_rack(i)
                    .is_some_and(|r| self.drain_mask & Path::Rack(r).bit() == 0);
            // The fader and live crossfades apply on the frame mixer; until
            // then their downstream keyed chains must also run there.
            if live
                && (!has_chain || p.chain_ready)
                && (!has_rack || p.rack_ready)
                && self.fader_bus != Some(i)
            {
                available |= bit;
            }
            last_level = last_level.max(p.level);
            plans[i] = p;
        }
        (plans, last_level)
    }

    // Voices are staged in blocks only where tracks render on lanes (track_render.rs), never on the web.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn accepts_voice_block(&self, dest: usize, index: usize, frames: usize) -> bool {
        self.block_mix.as_ref().is_some_and(|b| b.capture == Some(0) && b.len == frames)
            && self.buses.get(index).is_some_and(|bus| {
                bus.active && bus.routes[..bus.route_count].contains(&dest)
            })
    }

    /// The same sums and feed bits as BlockMix::add, visiting consecutive
    /// samples of one validated route. An invalid sample always makes the
    /// sum non-finite, including when the previous value was finite.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn add_voice_block(
        &mut self,
        dest: usize,
        index: usize,
        voice: &[crate::CachedVoiceFrame],
    ) -> Result<(), Error> {
        let b = self.block_mix.as_mut().unwrap();
        let target = &mut b.buses[index].routes[dest][..b.len];
        let bit = 1 << index;
        for ((sample, fed), frame) in target.iter_mut().zip(&mut b.fed).zip(voice) {
            if let Some(e) = frame.error {
                return Err(e);
            }
            let Some(x) = frame.sample else { continue };
            let sum = [sample[0] + x[0], sample[1] + x[1]];
            if !sum.iter().all(|s| s.is_finite()) {
                return Err(Error::InvalidParameter);
            }
            *sample = sum;
            if x != [0.0; 2] {
                fed[dest] |= bit;
            }
        }
        Ok(())
    }

    /// Allocate scratch when opening the native stream, before device playback.
    pub fn enable_block_mix(&mut self) {
        if self.tracks.len() <= INPUT_BUSES && self.block_mix.is_none() {
            self.block_mix = Some(Box::new(BlockMix::new()));
        }
    }
    pub fn begin_mix_block(&mut self, frames: usize) -> bool {
        if !(32..=MIX_BLOCK_FRAMES).contains(&frames) || self.active_buses < 2 {
            return false;
        }
        let Some(b) = self.block_mix.as_mut() else {
            return false;
        };
        // Warming a bus makes its filters tick before a note plays. A quiet
        // session alone is not a reason to wake another render thread.
        if self.order[..self.active_buses]
            .iter()
            .filter(|&&i| self.buses[i].route_count > 0)
            .count()
            < 2
            || !self.received_music
            || self.tail_until <= self.frame
        {
            return false;
        }
        b.start = self.frame;
        b.len = frames;
        b.capture = Some(0);
        b.fed[..frames].fill([0; DESTINATIONS]);
        for &bus in &self.order[..self.active_buses] {
            for &dest in &self.buses[bus].routes[..self.buses[bus].route_count] {
                b.buses[bus].routes[dest][..frames].fill([0.0; 2]);
            }
        }
        true
    }
    pub fn next_mix_input_frame(&mut self) {
        *self.block_mix.as_mut().unwrap().capture.as_mut().unwrap() += 1;
    }
    pub fn prepare_mix_block(&mut self, mut dispatch: impl FnMut(&mut [Option<MixJob<'_>>])) {
        let (plans, last_level) = self.block_plan();
        let b = self.block_mix.as_mut().unwrap();
        assert_eq!(b.capture.take(), Some(b.len));
        let mut beats = [0.0; MIX_BLOCK_FRAMES];
        let mut next = self.next_beat;
        if let Some(grid) = self.beat {
            for (i, beat) in beats[..b.len].iter_mut().enumerate() {
                let frame = (self.frame + i as u64) as f64;
                if frame >= next {
                    *beat = 1.0;
                    while next <= frame {
                        next += grid.period;
                    }
                }
            }
        }
        let ctx = JobContext {
            start: self.frame,
            len: b.len,
            tracks: self.tracks.len(),
            isolate: self.mix.isolate,
            aligned: self.aligned,
            beats: &beats,
            volume_lanes: &self.volume_lanes,
            idle_frames: (CHAIN_IDLE_SECONDS * self.rate) as u64,
            rate: self.rate,
        };
        let mut jobs: [Option<MixJob>; BUSES] = std::array::from_fn(|_| None);
        for (i, (bus, block)) in self.buses.iter_mut().zip(&mut b.buses).enumerate() {
            if !bus.active {
                continue;
            }
            block.chain_ready = plans[i].chain_ready;
            block.rack_ready = plans[i].rack_ready;
            jobs[i] = Some(MixJob {
                bus,
                block,
                strips: Default::default(),
                rack: None,
                place: RackPlace::Fader,
                plan: plans[i],
                ctx: &ctx,
                ran: false,
            });
        }
        for (dest, track) in self.tracks.iter_mut().enumerate() {
            for (job, strip) in jobs.iter_mut().zip(&mut track.instances) {
                if let Some(job) = job {
                    job.strips[dest] = strip.as_mut();
                }
            }
        }
        for (i, rack) in self.racks.iter_mut().enumerate().take(FADER_RACK + 1) {
            let Some(bus) = (if i == FADER_RACK {
                self.fader_bus
            } else {
                Some(input_bus(i))
            }) else {
                continue;
            };
            let Some(job) = &mut jobs[bus] else {
                continue;
            };
            // An input bus always uses its track's rack, even if that same
            // bus was selected for the fader. This matches the frame mixer.
            if job.plan.rack_ready && (i != FADER_RACK || bus < input_bus(0)) {
                job.rack = Some(rack);
                job.place = if i == FADER_RACK { RackPlace::Fader } else { RackPlace::Track(i) };
            }
        }
        // Keep the common independent case to one dispatch and no key copies.
        if last_level == 0 {
            let mut n = 0;
            for i in 0..jobs.len() {
                if jobs[i].is_some() {
                    jobs.swap(i, n);
                    n += 1;
                }
            }
            dispatch(&mut jobs[..n]);
            for job in jobs[..n].iter_mut().flatten() {
                job.render();
            }
            return;
        }
        let order = &self.exec[..self.active_buses];
        let mut wave: [Option<MixJob>; BUSES] = std::array::from_fn(|_| None);
        let mut indices = [0; BUSES];
        for level in 0..=last_level {
            let mut n = 0;
            for &bus in order {
                let plan = plans[bus];
                if plan.level != level {
                    continue;
                }
                let job = jobs[bus].take().unwrap();
                if plan.producers != 0 {
                    let keys = &mut job.block.key[..ctx.len];
                    keys.fill([0.0; 2]);
                    // The key hears post-chain, post-rack and pre-delay audio.
                    // A track may feed several buses; add in the same order
                    // as process_with_monitor, independent of worker timing.
                    for &source in order {
                        if plan.producers & (1 << source) == 0 {
                            continue;
                        }
                        let previous = jobs[source].as_ref().unwrap();
                        for (key, out) in keys.iter_mut().zip(&previous.block.out) {
                            let sample = if previous.block.rack_ready {
                                out.racked
                            } else if previous.block.chain_ready {
                                out.chained
                            } else {
                                out.sample
                            };
                            key[0] += sample[0];
                            key[1] += sample[1];
                        }
                    }
                }
                indices[n] = bus;
                wave[n] = Some(job);
                n += 1;
            }
            dispatch(&mut wave[..n]);
            for (i, slot) in wave[..n].iter_mut().enumerate() {
                let mut job = slot.take().unwrap();
                job.render();
                jobs[indices[i]] = Some(job);
            }
        }
    }
}
