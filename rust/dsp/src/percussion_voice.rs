//! Synthesized percussion as an engine family: a compiled kit's note plays
//! one [`percussion::PercussionVoice`] (the pad the note maps to), under the
//! shared controller's output envelope.
//!
//! **Where the voices live.** As with the resonator piano, the engine keeps
//! one percussion voice per voice slot in a [`Pool`] on the heap, built by
//! `InstrumentEngine::prepare_percussion_voices` on an ordinary thread. A
//! hit's admission strikes the pool voice of the slot it lands in, in
//! place; the engine voice keeps only a small [`State`].
//!
//! **One-shot.** A drum hit is not held: the key up changes nothing (no
//! fade, no damper); the voice ends when its layers have died, the engine
//! reports its source ended and the host cleans it. The logical release
//! ([`PercussionProfile::release`]) is only the controller's backstop, long
//! enough never to cut a tail. A stop or a steal still fades over its
//! short ramp.
//!
//! **Monophonic per pad, and choke groups.** A new hit chokes, at its own
//! onset frame, every earlier hit on the same bus and destination that is
//! the same pad or shares its non-zero choke group (a closed hat chokes
//! the open hat). The choked voice fades over
//! [`percussion::CHOKE_SECONDS`], never a hard cut, so a ratchet never
//! piles up voices and never clicks. A hit admitted ahead of an earlier
//! one (hosts queue ahead) is choked at that later hit's onset in the same
//! way; of two hits on one frame the later admitted plays.
//!
//! **Chokes happen at onsets, not admissions.** A hit is built ahead, so it
//! decides its chokes only when it is *struck*: the engine's frame reaches
//! its onset (the engine's `strike_percussion`, run before the frame
//! renders). A hit withdrawn
//! before its onset (a Cancel or Stop of a queued hit) is never struck: it
//! chokes nothing and never sounds.
//!
//! **Seeds.** A hit's variation is drawn from [`seed`] of its onset frame
//! and pad, so a render repeats bit for bit whatever the slot played
//! before, and an offline bounce equals a real-time play.
use crate::percussion::{PadParams, PercussionVoice, SampleParams};
use crate::piano::SampleToken;
use crate::Error;

/// The hit's seed: SplitMix64 of its onset frame and pad.
pub fn seed(frame: u64, pad: u8) -> u32 {
    let mut z = frame ^ u64::from(pad).wrapping_mul(0xD1B5_4A32_D192_ED03);
    z = z.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    (z ^ (z >> 31)) as u32
}

/// A hit, as a compiled kit evaluates it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PercussionProfile {
    /// The output envelope's attack (seconds) and level, as every family's.
    pub attack: f64,
    pub level: f64,
    /// The logical release (seconds): the controller's backstop after a
    /// key up. The key up itself changes nothing.
    pub release: f64,
    /// The velocity of the hit (0..1).
    pub velocity: f64,
    /// The pad's identity (its note): hits of the same pad on one bus are
    /// monophonic.
    pub pad: u8,
    /// The pad's choke group; 0 is none.
    pub choke: u8,
    /// What the pad plays; `None` is a note outside the kit's pad map,
    /// admitted silent (its source ends on its first frame).
    pub sound: Option<PadParams>,
    /// A user sample in place of the pad's synthesized layers (the drum
    /// machine's sampler), with `sound`'s drive, level and pan. `sound`
    /// stays the kit's pad: the hit plays it when the recording is not
    /// resident (never published, or retiring).
    pub sample: Option<SampleParams>,
}
impl PercussionProfile {
    /// Finite values, a positive attack and release, a velocity in 0..1, a
    /// non-negative level and valid pad parameters.
    pub fn valid(&self) -> bool {
        let finite = |x: f64| x.is_finite() && (x as f32).is_finite();
        [self.attack, self.level, self.release, self.velocity]
            .into_iter()
            .all(finite)
            && self.attack > 0.0
            && self.level >= 0.0
            && self.release > 0.0
            && (0.0..=1.0).contains(&self.velocity)
            && self.sound.is_none_or(|s| s.valid())
            && self.sample.is_none_or(|s| s.valid() && self.sound.is_some())
    }
}

/// The engine voice's part of a hit (small and `Copy`; the voice itself is
/// in the [`Pool`] at the engine voice's slot).
#[derive(Clone, Copy, Debug)]
pub(crate) struct State {
    pub pad: u8,
    pub choke: u8,
    /// The frame a later hit chokes this one at (`u64::MAX`: none yet).
    pub choke_at: u64,
    pub choked: bool,
    /// The controller stopped the source; the voice is silent.
    pub stopped: bool,
    /// Admission order (ties on one onset frame: the later admitted wins).
    pub order: u64,
    /// Its onset has come and its chokes are decided.
    pub struck: bool,
    /// Stopped before its onset: it never sounds and chokes nothing.
    pub withdrawn: bool,
    /// The recording a sampled hit plays, retained in the sample bank
    /// until the voice has finished.
    pub sample: Option<SampleToken>,
}
impl State {
    pub(crate) fn new(profile: &PercussionProfile) -> Self {
        Self {
            pad: profile.pad,
            choke: profile.choke,
            choke_at: u64::MAX,
            choked: false,
            stopped: false,
            order: 0,
            struck: false,
            withdrawn: false,
            sample: None,
        }
    }
    /// Whether a hit of `pad` in `choke` group silences this one.
    pub(crate) fn choked_by(&self, pad: u8, choke: u8) -> bool {
        self.pad == pad || (choke != 0 && self.choke == choke)
    }
}

/// One percussion voice per engine voice slot, on the heap.
pub(crate) struct Pool {
    pub(crate) voices: Box<[PercussionVoice]>,
    /// Hits admitted so far (each hit's [`State::order`]).
    admitted: u64,
    /// The earliest onset of a hit not yet struck (`u64::MAX`: none), so a
    /// frame without one costs a compare.
    pub(crate) next_strike: u64,
}
impl Pool {
    /// `count` silent voices at `rate`. Ordinary-thread work.
    pub(crate) fn new(rate: f64, count: usize) -> Result<Self, Error> {
        let voice = PercussionVoice::new(rate)?;
        Ok(Self {
            voices: vec![voice; count].into_boxed_slice(),
            admitted: 0,
            next_strike: u64::MAX,
        })
    }
    /// A hit admitted for `onset`: its admission order.
    pub(crate) fn admit(&mut self, onset: u64) -> u64 {
        self.admitted += 1;
        self.next_strike = self.next_strike.min(onset);
        self.admitted
    }
    pub(crate) fn len(&self) -> usize {
        self.voices.len()
    }
    /// Strike slot `index` (audio thread, no allocation); `None` leaves it
    /// silent.
    /// `sample`: a sampled pad's recording (its params, frames and
    /// whether it is stereo), played with `sound`'s drive, level and pan.
    pub(crate) fn start(
        &mut self,
        index: usize,
        sound: Option<&PadParams>,
        sample: Option<(&SampleParams, usize, bool)>,
        velocity: f64,
        seed: u32,
    ) {
        let voice = &mut self.voices[index];
        // A reused slot starts clean: no carry from what it played before
        // (that voice has ended or been stolen).
        voice.stop();
        match (sound, sample) {
            (Some(sound), Some((sample, frames, stereo))) => {
                voice.start_sample(sound, sample, frames, stereo, velocity as f32, seed);
            }
            (Some(sound), None) => {
                voice.start(sound, velocity as f32, seed);
            }
            _ => {}
        }
    }
}
