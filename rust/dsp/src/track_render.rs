//! A command-free part of the song rendered on independent lanes. Voices own
//! their private DSP. Shared control clocks are produced once before dispatch;
//! cabinet and bridge inputs are reduced in their original connection order.
use super::{
    blocks, bowed, ice, instrument, organ, partials, percussion, piano, resonator_voice, rhodes,
    CachedVoiceFrame, Error, InstrumentEngine, ModalVoice, VoiceId, WaveBank,
};
#[path = "track_clocks.rs"]
mod clocks;
#[path = "track_groups.rs"]
mod track_groups;

#[path = "track_piano.rs"]
mod coupled_piano;

pub struct TrackBlockCache<const VOICES: usize, const BLOCK: usize> {
    pcm: Box<[[CachedVoiceFrame; BLOCK]]>,
    prepared: [bool; VOICES],
    submix: [usize; VOICES],
    staged: Option<usize>,
    clocks: clocks::Clocks,
    start: u64,
    frames: usize,
}
impl<const V: usize, const B: usize> TrackBlockCache<V, B> {
    pub fn new() -> Self {
        Self {
            pcm: (0..V).map(|_| [CachedVoiceFrame::default(); B]).collect(),
            prepared: [false; V],
            submix: [0; V],
            staged: None,
            clocks: clocks::Clocks::new(B),
            start: 0,
            frames: 0,
        }
    }
}
impl<const V: usize, const B: usize> Default for TrackBlockCache<V, B> {
    fn default() -> Self {
        Self::new()
    }
}
struct VoiceBlock<'a> {
    id: VoiceId,
    connection: usize,
    coupled: bool,
    voice: &'a mut ModalVoice,
    string: Option<&'a mut partials::Bank>,
    section: Option<&'a mut bowed::Section>,
    resonator: Option<&'a mut resonator_voice::Slot>,
    hit: Option<&'a mut percussion::PercussionVoice>,
    delay: Option<&'a mut rhodes::Delay>,
    clocks: clocks::Inputs<'a>,
    noise: Option<&'a [f32]>,
    out: &'a mut [CachedVoiceFrame],
}
#[derive(Clone, Copy)]
struct Sources<'a> {
    waveforms: Option<&'a WaveBank>,
    tines: Option<rhodes::Tables<'a>>,
    piano: Option<&'a piano::Bank>,
    ice: Option<&'a ice::Bank>,
    click: Option<&'a [f32]>,
    start: u64,
    rate: f64,
    sustain: bool,
    render_end: u64,
}
pub struct TrackJob<'list, 'voice> {
    voices: &'list mut [Option<VoiceBlock<'voice>>],
    sources: &'list Sources<'voice>,
    rendered: bool,
}
impl TrackJob<'_, '_> {
    pub fn render(&mut self) {
        if self.rendered {
            return;
        }
        let src = *self.sources;
        if self.voices.iter().flatten().any(|b| b.coupled) {
            let frames = self.voices[0].as_ref().unwrap().out.len();
            coupled_piano::render(self.voices, src, frames);
        }
        for block in self.voices.iter_mut().flatten().filter(|b| !b.coupled) {
            let voice = &mut *block.voice;
            for (offset, out) in block.out.iter_mut().enumerate() {
                let frame = src.start + offset as u64;
                let mut error = None;
                let sample = if voice.percussion.is_some() {
                    voice.sample_percussion(
                        block.hit.as_deref_mut().expect("prepared hit"),
                        src.piano,
                        frame,
                        src.rate,
                    )
                } else if voice.resonator.is_some() {
                    let sample = voice.sample_resonator(
                        block.resonator.as_deref_mut().expect("prepared resonator"),
                        frame,
                        src.rate,
                        src.sustain,
                        src.render_end,
                    );
                    // A lead and its followers render together on the original
                    // clock. This independent voice has no follower to notify.
                    if let Some(s) = voice.resonator.as_mut() {
                        s.landed_now = false;
                        s.stopped_now = false;
                    }
                    sample
                } else if voice.piano.is_some() {
                    match voice.sample_piano(src.piano.expect("prepared piano"), frame, src.rate) {
                        Ok(sample) => Some(sample),
                        Err(e) => {
                            error = Some(e);
                            None
                        }
                    }
                } else if voice.rhodes.is_some() {
                    voice.sample_tine(
                        src.tines.expect("prepared tine tables"),
                        block.delay.as_deref_mut().expect("tine delay"),
                        block.clocks.scope.expect("prepared tine scope"),
                        block.noise,
                        frame,
                        src.rate,
                    )
                } else {
                    let (drawbars, closing, wheels) = block.clocks.at(offset);
                    Some(voice.sample(
                        frame,
                        src.rate,
                        src.waveforms,
                        src.ice.map(|b| (b, block.noise.unwrap_or(&b.noise))),
                        block.clocks.scope,
                        block.noise.or(src.click),
                        drawbars,
                        closing,
                        wheels,
                        block.string.as_deref_mut(),
                        block.section.as_deref_mut(),
                    ))
                };
                *out = CachedVoiceFrame {
                    sample,
                    alive: !voice.life.finished(),
                    error,
                };
            }
        }
        self.rendered = true;
    }
}
impl<const V: usize> InstrumentEngine<V> {
    pub fn prepare_track_block<const B: usize>(
        &mut self,
        cache: &mut TrackBlockCache<V, B>,
        frames: usize,
        dispatch: impl FnOnce(&mut [TrackJob<'_, '_>]),
    ) -> usize {
        self.prepare_track_block_with_limit(cache, frames, instrument::INPUT_BUSES, dispatch)
    }
    /// On success the caller consumes exactly these frames before applying
    /// another command. Return zero when worker overhead would exceed the work.
    pub fn prepare_track_block_with_limit<const B: usize>(
        &mut self,
        cache: &mut TrackBlockCache<V, B>,
        frames: usize,
        available_jobs: usize,
        dispatch: impl FnOnce(&mut [TrackJob<'_, '_>]),
    ) -> usize {
        cache.frames = 0;
        cache.staged = None;
        if frames < 32 || frames > B || available_jobs < 2 || self.voice_order_len < 2 {
            return 0;
        }
        if self.frame >= self.reed_due {
            self.prepare_reed_impacts();
        }
        // A repeat reads another voice at its exact impact frame. Keep
        // crossing blocks on the ordinary path; boundary hits still fan out.
        if self.reed_due < self.frame.saturating_add(frames as u64) {
            return 0;
        }
        let mut tracks = [None; V];
        let mut costs = [0u16; V];
        cache.prepared.fill(false);
        let coupling =
            coupled_piano::Coupling::read(self, self.frame.saturating_add(frames as u64));
        let mut connection = [0usize; V];
        let mut assigned = [false; V];
        for (ordinal, &slot) in self.voice_order[..self.voice_order_len].iter().enumerate() {
            connection[slot] = ordinal;
            let Some((_, v)) = &self.voices[slot] else {
                continue;
            };
            if v.life.finished() && !coupling.member[slot] {
                continue;
            }
            if coupling.serial_dampers && v.resonator.is_some() {
                continue;
            }
            let root = coupling.owner(slot);
            assigned[slot] = true;
            tracks[root] = Some(v.destination.min(instrument::INPUT_BUSES));
            let cost = if v.resonator.is_some() {
                self.resonators.as_ref().unwrap().slots[slot].render_cost()
            } else if v.percussion.is_some() {
                self.percussion.as_ref().unwrap().voices[slot].render_cost()
            } else if v.string {
                self.partials.as_ref().unwrap().banks[slot].render_cost()
            } else if v.bowed {
                self.bowed.as_ref().unwrap().sections[slot].render_cost()
            } else {
                let modes = v.modes.iter().filter(|m| m.active && m.connected).count() as u16;
                // A drifting oscillator retunes and selects its wavetable band
                // every sample. Give that work more lanes than fixed pitches.
                let weight = if v.drift.is_some() { 2 } else { 1 };
                modes.max(1) * weight + if v.rhodes.is_some() { 8 } else { 0 }
            };
            costs[root] = costs[root].saturating_add(cost);
        }
        let mut sizes = [0; V];
        let mut group = [0; V];
        let jobs = track_groups::assign(&tracks, &costs, available_jobs, &mut group, &mut sizes);
        if jobs == 0 {
            return 0;
        }
        for slot in 0..V {
            let root = coupling.owner(slot);
            if assigned[slot] && root != slot {
                group[slot] = group[root];
                sizes[group[root]] += 1;
            }
        }
        self.prepare_percussion_strikes(frames);
        self.prepare_piano_chords(self.frame.saturating_add(frames as u64));
        cache.clocks.prepare(self, frames);
        let mut next = [0; V];
        for i in 1..jobs {
            next[i] = next[i - 1] + sizes[i - 1];
        }
        let mut blocks = [const { None }; V];
        let mut strings = self.partials.as_mut().map(|p| p.banks.iter_mut());
        let mut sections = self.bowed.as_mut().map(|p| p.sections.iter_mut());
        let mut resonators = self.resonators.as_mut().map(|p| p.slots.iter_mut());
        let mut hits = self.percussion.as_mut().map(|p| p.voices.iter_mut());
        let (tines, mut delays) = match self.rhodes_bank.as_mut() {
            Some(bank) => {
                let (t, d) = bank.parts();
                (Some(t), Some(d.iter_mut()))
            }
            None => (None, None),
        };
        for (slot, (item, out)) in self.voices.iter_mut().zip(&mut cache.pcm).enumerate() {
            let string = strings.as_mut().and_then(Iterator::next);
            let section = sections.as_mut().and_then(Iterator::next);
            let resonator = resonators.as_mut().and_then(Iterator::next);
            let hit = hits.as_mut().and_then(Iterator::next);
            let delay = delays.as_mut().and_then(Iterator::next);
            if !assigned[slot] {
                continue;
            }
            let (id, voice) = item.as_mut().expect("assigned voice");
            cache.prepared[slot] = true;
            let lane = group[slot];
            let clocks = cache.clocks.inputs(voice.bus, voice.destination);
            let noise = self
                .bursts
                .as_ref()
                .and_then(|b| b[voice.bus].as_ref())
                .map(blocks::PreparedBurst::noise);
            blocks[next[lane]] = Some(VoiceBlock {
                id: *id,
                connection: connection[slot],
                coupled: coupling.member[slot],
                voice,
                string,
                section,
                resonator,
                hit,
                delay,
                clocks,
                noise,
                out: &mut out[..frames],
            });
            next[lane] += 1;
        }
        let sources = Sources {
            waveforms: self.waveforms.as_ref(),
            tines,
            piano: self.piano_bank.as_ref(),
            ice: self.ice_bank.as_ref(),
            click: self.organ_bank.as_ref().map(organ::Bank::click),
            start: self.frame,
            rate: self.sample_rate,
            sustain: self.sustain,
            render_end: self.render_end,
        };
        let mut pending: [TrackJob; V] = std::array::from_fn(|_| TrackJob {
            voices: &mut [],
            sources: &sources,
            rendered: false,
        });
        let mut remaining = &mut blocks[..];
        for (job, &size) in pending[..jobs].iter_mut().zip(&sizes) {
            let (voices, rest) = remaining.split_at_mut(size);
            job.voices = voices;
            remaining = rest;
        }
        dispatch(&mut pending[..jobs]);
        for job in &mut pending[..jobs] {
            if !job.rendered {
                job.render();
            }
        }
        cache.start = self.frame;
        cache.frames = frames;
        jobs
    }
    /// Route whole voices to a capturing block mixer in connection order.
    /// Only valid between preparation and the first rendered frame. A host
    /// returns None for a route still gliding. Validate the entire plan first
    /// so a live edit or serial damper can fall back without adding twice.
    pub fn stage_cached_voices<const B: usize>(
        &self,
        cache: &mut TrackBlockCache<V, B>,
        mixer: &mut crate::mixer::Mixer,
        route: impl Fn(VoiceId, usize, usize) -> Option<usize>,
    ) -> Result<bool, Error> {
        if cache.frames == 0 || cache.start != self.frame || cache.staged.is_some() {
            return Err(Error::InvalidParameter);
        }
        let mut buses = [None; V];
        let mut shared = 0;
        let order = &self.voice_order[..self.voice_order_len];
        for &slot in order {
            let Some((id, voice)) = &self.voices[slot] else { continue };
            if !cache.prepared[slot] {
                // A disconnected resonator can remain in the order while
                // its damper links expire, but sample_resonator returns None.
                if voice.resonator.is_some() && voice.life.finished() {
                    continue;
                }
                return Ok(false);
            }
            if voice.resonator.is_some() || voice.organ_destination.is_some() {
                cache.submix[shared] = slot;
                shared += 1;
            }
            if voice.organ_destination.is_some() {
                continue;
            }
            let Some(bus) = route(*id, voice.destination, voice.bus) else {
                return Ok(false);
            };
            if !mixer.accepts_voice_block(voice.destination, bus, cache.frames) {
                return Ok(false);
            }
            buses[slot] = Some((voice.destination, bus));
        }
        for &slot in order {
            if let Some((dest, bus)) = buses[slot] {
                mixer.add_voice_block(dest, bus, &cache.pcm[slot][..cache.frames])?;
            }
        }
        cache.staged = Some(shared);
        Ok(true)
    }

    pub fn render_cached_routed_voices<const B: usize>(
        &mut self,
        cache: &TrackBlockCache<V, B>,
        emit: impl FnMut(Option<VoiceId>, usize, usize, [f32; 2]),
    ) -> Result<(), Error> {
        let offset = self
            .frame
            .checked_sub(cache.start)
            .ok_or(Error::InvalidParameter)?;
        if offset >= cache.frames as u64 {
            return Err(Error::InvalidParameter);
        }
        self.render_routed_with_cache(
            true,
            cache.staged.map(|len| &cache.submix[..len]),
            |slot| cache.prepared[slot].then(|| cache.pcm[slot][offset as usize]),
            emit,
        )
    }
}
