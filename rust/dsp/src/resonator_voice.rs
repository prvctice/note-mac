//! The resonator piano as an engine family: a compiled definition's
//! note plays one [`resonator_piano::Voice`] through a stereo voice chain
//! (an optional lowpass, then an optional low shelf), under the shared
//! controller's output envelope.
//!
//! **Where the voices live.** A resonator voice is tens of kilobytes, far
//! too large for an engine voice (which is copied on admission) or the
//! audio thread's stack (a CoreAudio IO thread has about 512 KiB). The
//! engine keeps one per voice slot in a [`Pool`] on the heap, built once by
//! `InstrumentEngine::prepare_resonator_voices` on an ordinary thread. A
//! note's admission strikes the pool voice of the slot it lands in, in
//! place ([`resonator_piano::Voice::start`] copies the key into the
//! voice's fixed arrays); the engine voice keeps only a small
//! [`State`]. Nothing on the audio thread allocates, frees or moves a
//! resonator voice.
//!
//! **The key up is the damper.** A resonator voice's release is its damper
//! (the tables' felt where a key has one, else a plain damper at the
//! profile's `damper` T60), lifted off the strings by the profile's `lift`
//! (the pedal), not a fade: the controller's release envelope
//! is the key coming up, and the voice ends when its modes have died (the
//! engine reports its source ended, and the host cleans it). The logical
//! release ([`ResonatorProfile::release`]) is only the controller's
//! backstop. A stop or a steal still fades over its short ramp.
//!
//! **Frames, seeds, bends.** The engine renders a voice a frame at a time
//! (`Voice::next_frame`, bit for bit the block render), strikes it with the
//! profile's hardness and a seed drawn from the note's onset frame and key
//! (so a render repeats whatever the slot played before), bends it at
//! control rate from the source's detune, and drops its modes at
//! [`FLOOR_DB`].
//!
//! [`resonator_piano::Voice`]: crate::resonator_piano::Voice
//! [`resonator_piano::Voice::start`]: crate::resonator_piano::Voice::start
use crate::biquad::{Biquad, Coefficients, Kind};
use crate::resonator_piano::{self, Tables, Voice, Voicing};
use crate::Error;
use std::collections::VecDeque;

/// The pool's voices drop a mode once it falls under this level (dB full
/// scale): over 100 dB under a note's peak, and a pedalled chord's long
/// tails stop costing time sooner than at the voice's default floor.
pub const FLOOR_DB: f32 = -110.0;
/// Frames between bend updates (control rate).
pub const BEND_FRAMES: u64 = 32;
/// The most frames a pool voice renders ahead in one block ([`Pool::frame`]):
/// one control period, so a bend or a fold always lands between blocks.
pub const AHEAD: usize = BEND_FRAMES as usize;

/// The strike's noise seed: SplitMix64 of the note's onset frame and key.
pub fn seed(frame: u64, key: u8) -> u32 {
    let mut z = frame ^ u64::from(key).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    z = z.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    (z ^ (z >> 31)) as u32
}

/// A note's resonator voice, as a compiled definition evaluates it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ResonatorProfile {
    /// The output envelope's attack (seconds) and level, as every family's.
    pub attack: f64,
    pub level: f64,
    /// The logical release (seconds): how long the shared controller
    /// waits after the key comes up before it stops and cleans the voice,
    /// if the voice has not ended by then. The key up itself lands the
    /// damper and applies no fade.
    pub release: f64,
    /// The velocity the key is struck at (0..1).
    pub velocity: f64,
    /// Soften isolated velocity peaks within a chord on this piano.
    pub balance_chords: bool,
    /// The plain damper's T60 at the key up (seconds), for keys whose
    /// tables carry no damper.
    pub damper: f64,
    /// Time scale for the fitted damper's loss. One keeps the original
    /// key-specific response. The strike and free decay never use it.
    pub damper_time: f64,
    /// How far the damper is lifted off the strings at the key up (0..1:
    /// the sustain pedal's travel; 1 lets them ring on).
    pub lift: f64,
    /// The voicing's hardness (`resonator_piano::Voicing`; 0 is the fitted
    /// hammer): octaves of the felt's stiffness on tables with a baked
    /// voicing, else octaves of velocity.
    pub hardness: f64,
    /// The felt strip between hammer and strings, 0..1
    /// (`resonator_piano::Voicing`; 0 is none).
    pub felt: f64,
    /// Modes under this (Hz) imaged in the middle, in phase
    /// (`resonator_piano::Voicing::centre_hz`; 0 is the fitted image).
    pub centre: f64,
    /// The voice chain: a lowpass (cutoff Hz, Q) and a low shelf (corner
    /// Hz, Q, gain dB), each optional.
    pub lowpass: Option<(f64, f64)>,
    pub shelf: Option<(f64, f64, f64)>,
    /// The open strings' coupling (`open_strings::Bank::level`, 0..1; 0
    /// is none: the voice is an island, as before).
    pub sympathy: f64,
}

impl ResonatorProfile {
    /// Finite values, a positive attack, release and damper, a velocity in
    /// 0..1 and a non-negative level.
    pub fn valid(&self) -> bool {
        let finite = |x: f64| x.is_finite() && (x as f32).is_finite();
        [
            self.attack,
            self.level,
            self.release,
            self.velocity,
            self.damper,
            self.lift,
            self.hardness,
            self.felt,
            self.centre,
            self.sympathy,
        ]
        .into_iter()
        .all(finite)
            && (0.0..=1.0).contains(&self.sympathy)
            && self.attack > 0.0
            && self.level >= 0.0
            && self.release > 0.0
            && (0.0..=1.0).contains(&self.velocity)
            && self.damper > 0.0
            && (0.5..=2.0).contains(&self.damper_time)
            && (0.0..=1.0).contains(&self.lift)
            && (0.0..=1.0).contains(&self.felt)
            && (0.0..=resonator_piano::MAX_CENTRE_HZ).contains(&self.centre)
            && self
                .lowpass
                .is_none_or(|(f, q)| finite(f) && finite(q) && q > 0.0)
            && self
                .shelf
                .is_none_or(|(f, q, g)| finite(f) && finite(q) && finite(g) && q > 0.0)
    }
    /// The key this note strikes: its MIDI number rounded, if a key at all.
    pub fn key(midi: f64) -> Option<u8> {
        let k = midi.round();
        (midi.is_finite() && (0.0..=127.0).contains(&k)).then_some(k as u8)
    }
}

/// The voice chain's filters for one note (built before admission, so a
/// refused coefficient never admits a voice).
#[derive(Clone, Copy, Debug)]
pub(crate) struct Chain {
    tone: Option<Biquad>,
    body: Option<Biquad>,
}
impl Chain {
    pub(crate) fn new(rate: f64, profile: &ResonatorProfile) -> Result<Self, Error> {
        Ok(Self {
            tone: profile
                .lowpass
                .map(|(f, q)| Coefficients::new(Kind::Lowpass, rate, f, q, 0.0).map(Biquad::new))
                .transpose()?,
            body: profile
                .shelf
                .map(|(f, q, g)| Coefficients::new(Kind::Lowshelf, rate, f, q, g).map(Biquad::new))
                .transpose()?,
        })
    }
}

/// This trim sits after the string model. The recorded strike, hammer
/// colour, controller automation and other keys all retain their dynamics.
#[derive(Clone, Copy, Debug)]
pub(super) struct ChordTouch {
    pub velocity: f32,
    pub gain: f32,
    target: f32,
    step: f32,
    pub pending: bool,
}
impl Default for ChordTouch {
    fn default() -> Self {
        Self {
            velocity: 0.0,
            gain: 1.0,
            target: 1.0,
            step: 0.0,
            pending: false,
        }
    }
}
impl ChordTouch {
    #[inline]
    pub fn sample(&mut self, slot: &mut Slot, frame: u64, onset: u64, rate: f64) -> f32 {
        if let Some(&(at, target)) = slot.changes.front() {
            if frame >= at {
                slot.changes.pop_front();
                self.target = target;
                if frame == onset {
                    // A simultaneous chord can start at the right level.
                    self.gain = target;
                }
                // Earlier keys have already started. Ease to the new
                // level over 5 ms without delaying their attack.
                self.step = (target - self.gain) / (0.005 * rate as f32);
            }
        }
        if self.gain != self.target {
            let next = self.gain + self.step;
            self.gain = if self.step < 0.0 {
                next.max(self.target)
            } else {
                next.min(self.target)
            };
        }
        self.gain
    }
}

impl<const N: usize> crate::InstrumentEngine<N> {
    /// Resolve strikes in *sound* order, regardless of the host's lookahead
    /// or admission order. Serial renders resolve one frame; workers take
    /// a block of independent per-key changes to the next command boundary.
    #[inline]
    pub(super) fn prepare_piano_chords(&mut self, end: u64) {
        let Some(pool) = self.resonators.as_mut() else {
            return;
        };
        while pool.next_balance < end {
            let at = pool.next_balance;
            pool.next_balance = u64::MAX;
            if std::mem::take(&mut pool.contact_due) {
                // Use the chronological strike boundaries of the existing scheduler.
                // Earlier voices may already follow the newly admitted strike.
                for i in 0..N {
                    if !pool.slots[i].contact_pending {
                        continue;
                    }
                    let Some((_, voice)) = &self.voices[i] else {
                        continue;
                    };
                    if voice.scheduled_frame > at {
                        pool.contact_due = true;
                        continue;
                    }
                    pool.slots[i].contact_pending = false;
                    let Some(r) = voice.resonator.as_ref() else {
                        continue;
                    };
                    if voice.life.finished()
                        || r.stopped
                        || r.key_up <= at
                        || voice.modes[0].stop_frame <= at
                        || !r.touch.pending
                    {
                        continue;
                    }
                    let overtone = pool.slots[i].voice.overtone;
                    let mut recovery = None;
                    let mut history = crate::contact::State::new();
                    let mut damped = 0;
                    let mut latest = None;
                    for (j, prev) in self.voices.iter().enumerate() {
                        if !pool.slots[j].contact_valid {
                            continue;
                        }
                        let Some((_, old)) = prev else {
                            continue;
                        };
                        let Some(s) = old.resonator.as_ref() else {
                            continue;
                        };
                        if old.life.finished()
                            || s.stopped
                            || s.key != r.key
                            || pool.slots[j].voice.overtone != overtone
                            || (old.destination, old.bus) != (voice.destination, voice.bus)
                            || old.modes[0].stop_frame <= at
                            || !pool.is_active(j)
                        {
                            continue;
                        }
                        let slot = &mut pool.slots[j];
                        if !self.sustain {
                            slot.book_contact_loss(s, at, pool.pedal_up);
                        }
                        if latest.is_none_or(|f| old.scheduled_frame >= f) {
                            if overtone {
                                recovery = Some(crate::contact::Recovery {
                                    previous_velocity: f64::from(s.touch.velocity) / 127.0,
                                    key_up: s.key_up,
                                    contact_s: slot.contact_s,
                                });
                            }
                            history = slot.contact;
                            damped = slot.damped_frames;
                            latest = Some(old.scheduled_frame);
                        }
                        slot.contact_valid = false;
                    }
                    let slot = &mut pool.slots[i];
                    slot.contact = history;
                    slot.contact_valid = true;
                    let hit = slot.contact.hit(
                        r.key,
                        f64::from(r.touch.velocity) / 127.0,
                        at,
                        damped,
                        self.sample_rate,
                        recovery,
                    );
                    slot.voice.adjust_attack(&hit, 1.0);
                }
            }
            for i in 0..N {
                let Some((_, voice)) = &mut self.voices[i] else {
                    continue;
                };
                let Some(s) = &mut voice.resonator else {
                    continue;
                };
                if !s.touch.pending {
                    continue;
                }
                if voice.scheduled_frame > at {
                    pool.next_balance = pool.next_balance.min(voice.scheduled_frame);
                    continue;
                }
                s.touch.pending = false;
                if voice.life.finished()
                    || s.stopped
                    || s.key_up <= at
                    || voice.modes[0].stop_frame <= at
                {
                    continue;
                }
                let owner = (voice.destination, voice.bus);
                pool.balance(&mut self.voices, owner, at, self.sample_rate);
            }
        }
    }
}

impl Pool {
    /// Count the newest strike of each held key on this bridge, excluding
    /// pedal tails and other tracks. One decision per bridge and onset.
    fn balance(
        &mut self,
        voices: &mut [crate::VoiceSlot],
        owner: (usize, usize),
        onset: u64,
        rate: f64,
    ) {
        let window = (rate * 0.050).round() as u64;
        let member = |v: &crate::ModalVoice| {
            (v.destination, v.bus) == owner
                && !v.life.finished()
                && v.scheduled_frame <= onset
                && onset - v.scheduled_frame <= window
                && v.resonator.as_ref().is_some_and(|s| {
                    s.touch.velocity > 0.0
                        && s.follows == 0
                        && !s.stopped
                        && s.key_up > onset
                        && v.modes[0].stop_frame > onset
                })
        };
        let (mut count, mut top, mut second) = (0, 0.0f32, 0.0f32);
        for (_, voice) in voices.iter_mut().flatten() {
            if member(voice) {
                let touch = &mut voice.resonator.as_mut().unwrap().touch;
                touch.pending = false;
                let v = touch.velocity;
                second = second.max(top.min(v));
                top = top.max(v);
                count += 1;
            }
        }
        if count < 3 {
            return;
        }
        // Keep ordinary accents. Above a 24-step gap take off 0.12 dB
        // per extra step, up to 4.5 dB, tapering out for softer playing.
        let db =
            ((top - second - 24.0) * 0.12).clamp(0.0, 4.5) * ((top - 76.0) / 16.0).clamp(0.0, 1.0);
        let gain = 10.0f32.powf(-db / 20.0);
        for (slot, item) in self.slots.iter_mut().zip(voices) {
            let Some((_, voice)) = item else { continue };
            if member(voice) {
                let touch = &voice.resonator.as_ref().unwrap().touch;
                let target = if touch.velocity == top { gain } else { 1.0 };
                // A later, equally strong key can remove an earlier trim,
                // but only when it sounds. There can be at most one change
                // per distinct onset in a block, bounded by the voice pool.
                let previous = slot.changes.back().map_or(touch.target, |&(_, g)| g);
                if target != previous && slot.changes.len() < slot.changes.capacity() {
                    slot.changes.push_back((onset, target));
                }
            }
        }
    }
}

/// The engine voice's part of a resonator note (small and `Copy`; the
/// voice itself is in the [`Pool`] at the engine voice's slot).
#[derive(Clone, Copy, Debug)]
pub(crate) struct State {
    /// The frame the key comes up at (`u64::MAX`: held).
    pub key_up: u64,
    /// The key up has reached the voice.
    pub landed: bool,
    /// The controller stopped the source; the voice is silent.
    pub stopped: bool,
    /// The plain damper's T60 (seconds) and the damper's lift.
    pub damper: f32,
    pub lift: f32,
    /// The bend the voice plays now (semitones).
    pub bend: f32,
    /// Its bridge's open-string bank (`u8::MAX`: none) and its key.
    pub bank: u8,
    pub key: u8,
    pub touch: ChordTouch,
    /// A restruck string: the voice whose strike now
    /// owns this string's damper (0: none). Its own key up is ignored; the
    /// owner's lands it.
    pub follows: u32,
    /// Another voice's string has followed this one (it may fold that
    /// string in at a fold point), so it renders the frame of each fold
    /// point alone ([`Pool::frame`]).
    pub leads: bool,
    /// The damper landed or the source stopped on this frame (for the
    /// voices that follow it).
    pub landed_now: bool,
    pub stopped_now: bool,
}
impl State {
    pub(crate) fn apply_damper(&mut self, slot: &mut Slot, stop: bool) {
        if stop {
            slot.stop();
            self.stopped = true;
            self.stopped_now = true;
        } else if !self.landed {
            slot.release(self.damper, self.lift);
            self.landed = true;
            self.landed_now = true;
        }
    }
    pub(crate) fn take_landing(&mut self) -> Option<bool> {
        let event = (self.landed_now || self.stopped_now).then_some(self.stopped_now);
        self.landed_now = false;
        self.stopped_now = false;
        event
    }
    pub(crate) fn new(profile: &ResonatorProfile) -> Self {
        Self {
            key_up: u64::MAX,
            landed: false,
            stopped: false,
            damper: profile.damper as f32,
            lift: profile.lift as f32,
            bend: 0.0,
            bank: u8::MAX,
            key: 0,
            touch: ChordTouch::default(),
            follows: 0,
            leads: false,
            landed_now: false,
            stopped_now: false,
        }
    }
}

/// One voice slot's resonator voice and its voice chain.
pub(crate) struct Slot {
    /// Boxed (a voice is about 40 KiB): built on the heap one at a time as
    /// the pool is prepared, not moved through the stack into the pool.
    pub(crate) voice: Box<Voice>,
    pub(super) contact_pending: bool,
    contact_valid: bool,
    contact: crate::contact::State,
    contact_s: f32,
    damped_frames: u64,
    changes: VecDeque<(u64, f32)>,
    tone: [Biquad; 2],
    body: [Biquad; 2],
    has_tone: bool,
    has_body: bool,
    /// Frames rendered ahead ([`Pool::frame`]): `len` of them from frame
    /// `at`, `pos` taken; `active` is whether the voice was still active
    /// after each (bit k for frame `at + k`).
    ahead: [[f32; 2]; AHEAD],
    at: u64,
    len: u8,
    pos: u8,
    active: u32,
}

/// One resonator voice per engine voice slot, on the heap.
pub(crate) struct Pool {
    pub(crate) slots: Box<[Slot]>,
    pub(super) next_balance: u64,
    pub(super) pedal_up: u64,
    pub(super) contact_due: bool,
}
impl Pool {
    /// `count` silent voices at `rate`. Ordinary-thread work: it allocates
    /// about 40 KB per voice.
    pub(crate) fn new(rate: f64, count: usize) -> Result<Self, Error> {
        let pass = Biquad::new(Coefficients::new(
            Kind::Lowpass,
            rate,
            rate * 0.5,
            0.707,
            0.0,
        )?);
        let mut slots = Vec::with_capacity(count);
        for _ in 0..count {
            let mut voice = Box::new(Voice::new(rate as f32)?);
            voice.set_floor(FLOOR_DB);
            slots.push(Slot {
                voice,
                contact_pending: false,
                contact_valid: false,
                contact: crate::contact::State::new(),
                contact_s: 0.0,
                damped_frames: 0,
                changes: VecDeque::with_capacity(count),
                tone: [pass; 2],
                body: [pass; 2],
                has_tone: false,
                has_body: false,
                ahead: [[0.0; 2]; AHEAD],
                at: 0,
                len: 0,
                pos: 0,
                active: 0,
            });
        }
        Ok(Self {
            slots: slots.into_boxed_slice(),
            next_balance: u64::MAX,
            pedal_up: 0,
            contact_due: false,
        })
    }
    pub(crate) fn len(&self) -> usize {
        self.slots.len()
    }
    /// Strike slot `index`'s voice in place with `hardness`, `felt` and the
    /// strike's `seed` (audio thread, no allocation). False when the tables
    /// have no such key: the voice stays silent.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn start(
        &mut self,
        index: usize,
        tables: &Tables,
        key: Option<u8>,
        velocity: f64,
        hardness: f64,
        felt: f64,
        centre: f64,
        damper_time: f64,
        seed: u32,
        chain: &Chain,
    ) -> bool {
        let slot = &mut self.slots[index];
        if tables.overtone {
            slot.contact_s = key.and_then(|m| tables.key(m)).map_or(0.0, |k| k.excitation.contact_s);
        }
        slot.contact_pending = false;
        slot.contact_valid = false;
        slot.damped_frames = 0;
        slot.changes.clear();
        slot.len = 0;
        slot.pos = 0;
        if let Some(tone) = chain.tone {
            slot.tone = [tone; 2];
        }
        if let Some(body) = chain.body {
            slot.body = [body; 2];
        }
        slot.has_tone = chain.tone.is_some();
        slot.has_body = chain.body.is_some();
        match key {
            Some(key) => slot.voice.start_with_return(
                tables,
                key,
                velocity as f32,
                Voicing {
                    hardness: hardness as f32,
                    felt: felt as f32,
                    centre_hz: centre as f32,
                },
                Some(seed),
                damper_time,
            ),
            None => {
                slot.voice.stop();
                false
            }
        }
    }
    /// Slot `index`'s key goes down again: its damper lifts.
    pub(crate) fn relift(&mut self, index: usize) {
        self.settle(index);
        self.slots[index].voice.relift();
    }
    /// Fold slot `older`'s strings into slot `index`'s (the same key struck again), `scale` times,
    /// when `index` has settled and both
    /// voice chains filter alike; then `older` is silent. False (nothing
    /// done) otherwise. No allocation.
    pub(crate) fn absorb(&mut self, index: usize, older: usize, scale: f32) -> bool {
        if index == older {
            return false;
        }
        let (a, b) = if index < older {
            let (lo, hi) = self.slots.split_at_mut(older);
            (&mut lo[index], &mut hi[0])
        } else {
            let (lo, hi) = self.slots.split_at_mut(index);
            (&mut hi[0], &mut lo[older])
        };
        Slot::absorb(a, b, scale)
    }
    pub(crate) fn is_active(&self, index: usize) -> bool {
        self.slots[index].is_active()
    }
    fn settle(&mut self, index: usize) {
        self.slots[index].settle()
    }
    /// Slot `index`'s next frame through its voice chain, one at a time.
    #[inline]
    #[cfg(test)]
    pub(crate) fn next_frame(&mut self, index: usize) -> [f32; 2] {
        let slot = &mut self.slots[index];
        let [mut l, mut r] = slot.voice.next_frame();
        if slot.has_tone {
            l = slot.tone[0].process(l);
            r = slot.tone[1].process(r);
        }
        if slot.has_body {
            l = slot.body[0].process(l);
            r = slot.body[1].process(r);
        }
        [l, r]
    }
}

impl Slot {
    pub(super) fn book_contact_loss(&mut self, r: &State, at: u64, up: u64) {
        if !self.contact_valid {
            return;
        }
        let start = r.key_up.max(up).saturating_add(self.voice.contact_delay());
        let duration = at.saturating_sub(start);
        // The moving-string prediction must lose as much motion as the
        // actual strings did between the previous lift and this strike.
        let time = self.voice.damper_time();
        self.damped_frames += (duration as f64 * (1.0 - r.lift as f64) / time) as u64;
    }

    pub(crate) fn absorb(a: &mut Slot, b: &mut Slot, scale: f32) -> bool {
        a.settle();
        b.settle();
        let alike = |x: &[Biquad; 2], y: &[Biquad; 2], on_x: bool, on_y: bool| {
            on_x == on_y && (!on_x || x[0].same_coefficients(&y[0]))
        };
        if !a.voice.settled()
            || !alike(&a.tone, &b.tone, a.has_tone, b.has_tone)
            || !alike(&a.body, &b.body, a.has_body, b.has_body)
        {
            return false;
        }
        let _ = a.voice.absorb(&mut b.voice, scale);
        true
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn render_cost(&self) -> u16 {
        // Eight vectorised resonator modes versus one cost unit of modal synthesis.
        (2 + self.voice.work().div_ceil(8)).min(u16::MAX as u32) as u16
    }
    /// Whether slot `index`'s voice still sounds, after the last frame taken
    /// from it ([`Self::frame`]).
    pub(crate) fn is_active(&self) -> bool {
        let slot = self;
        if slot.pos > 0 && slot.pos <= slot.len {
            slot.active & (1 << (slot.pos - 1)) != 0
        } else {
            slot.voice.is_active()
        }
    }
    /// Everything rendered ahead has been taken (or the voice is being
    /// changed before it was: then it is dropped, which the engine's
    /// horizons never let happen to a frame it will play).
    #[inline]
    fn settle(&mut self) {
        let slot = self;
        debug_assert!(
            slot.pos >= slot.len,
            "a pool voice changed with frames rendered ahead"
        );
        slot.len = 0;
        slot.pos = 0;
    }
    /// Slot `index`'s frame `frame` through its voice chain, rendering up
    /// to frame `end` (exclusive) ahead in one block when it is not already
    /// rendered: the engine names as `end` the first frame at which anything
    /// may change the voice (a bend or fold point, its damper landing, its
    /// stop, the host's next commands), so the frames are bit for bit
    /// [`Self::next_frame`]'s, one at a time. No allocation.
    #[inline]
    pub(crate) fn frame(&mut self, frame: u64, end: u64) -> [f32; 2] {
        let slot = self;
        if slot.pos < slot.len && slot.at + u64::from(slot.pos) == frame {
            let s = slot.ahead[usize::from(slot.pos)];
            slot.pos += 1;
            return s;
        }
        debug_assert!(slot.pos >= slot.len, "frames rendered ahead were skipped");
        let n = (end.saturating_sub(frame).max(1) as usize)
            .min(AHEAD)
            .min(slot.voice.frames_to_cull());
        let mut l = [0.0f32; AHEAD];
        let mut r = [0.0f32; AHEAD];
        // Within a block only its last frame can change whether the voice
        // is active (by a cull): before it, it is as it was at the start.
        let was = slot.voice.is_active();
        slot.voice.next_frames(&mut l[..n], &mut r[..n]);
        let last = slot.voice.is_active();
        for k in 0..n {
            let (mut a, mut b) = (l[k], r[k]);
            if slot.has_tone {
                a = slot.tone[0].process(a);
                b = slot.tone[1].process(b);
            }
            if slot.has_body {
                a = slot.body[0].process(a);
                b = slot.body[1].process(b);
            }
            slot.ahead[k] = [a, b];
        }
        let mut active = if was { (1u32 << (n - 1)) - 1 } else { 0 };
        if last {
            active |= 1 << (n - 1);
        }
        slot.active = active;
        slot.at = frame;
        slot.len = n as u8;
        slot.pos = 1;
        slot.ahead[0]
    }

    pub(crate) fn stop(&mut self) {
        self.settle();
        self.voice.stop()
    }
    pub(crate) fn release(&mut self, t60: f32, lift: f32) {
        self.settle();
        self.voice.release_lifted(t60, lift)
    }
    pub(crate) fn bend(&mut self, semitones: f32) {
        self.settle();
        self.voice.bend(semitones)
    }
}
