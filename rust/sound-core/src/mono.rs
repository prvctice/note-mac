//! Mono (legato) voices. A note of a mono instrument (its controls now:
//! `CompiledInstrument::mono`) played while one of that instrument's notes
//! is held on the same destination takes the held voice over: it slides to
//! the new key, its envelopes running on, and releases with the last key it
//! plays. A note after a full release starts fresh. The mode is the new
//! note's, so moving Glide never cuts a sounding note.
//!
//! The host owns the voices; this keeps which are mono, on which
//! destination, and their keys. `O` is the host's note owner (who played
//! it), kept for the host to read the controls a slide plays with.

use std::borrow::Cow;

/// Keys a mono voice remembers.
pub const MONO_KEYS: usize = 16;

/// A sounding mono voice.
#[derive(Clone, Debug)]
pub struct MonoVoice<O> {
    pub id: u32,
    /// Its instrument's id (borrowed for a stock instrument: starting a
    /// voice allocates nothing).
    pub instrument: Cow<'static, str>,
    pub destination: usize,
    pub owner: O,
    /// The keys it plays that are still down, oldest first (the last one
    /// sounds); a fixed stack, the oldest dropped past [`MONO_KEYS`].
    keys: [f64; MONO_KEYS],
    len: usize,
}
impl<O> MonoVoice<O> {
    pub fn new(
        id: u32,
        instrument: impl Into<Cow<'static, str>>,
        destination: usize,
        owner: O,
        midi: f64,
    ) -> Self {
        let instrument = instrument.into();
        let mut keys = [0.0; MONO_KEYS];
        keys[0] = midi;
        Self {
            id,
            instrument,
            destination,
            owner,
            keys,
            len: 1,
        }
    }
    /// A new key goes down: it sounds.
    pub fn press(&mut self, midi: f64) {
        self.lift(midi);
        if self.len == MONO_KEYS {
            self.keys.copy_within(1.., 0);
            self.len -= 1;
        }
        self.keys[self.len] = midi;
        self.len += 1;
    }
    /// A key comes up; the key that should sound now, if one is still
    /// down.
    pub fn lift(&mut self, midi: f64) -> Option<f64> {
        if let Some(i) = self.keys[..self.len].iter().position(|k| *k == midi) {
            self.keys.copy_within(i + 1..self.len, i);
            self.len -= 1;
        }
        self.len.checked_sub(1).map(|i| self.keys[i])
    }
    pub fn sounding(&self) -> Option<f64> {
        self.len.checked_sub(1).map(|i| self.keys[i])
    }
}

/// What a key coming up on a voice means ([`MonoVoices::key_up`]).
#[derive(Clone, Debug, PartialEq)]
pub enum KeyUp<O> {
    /// Not (or no longer) a held mono voice, or its last key: release it.
    Release,
    /// Another of its keys is still down and still sounds: play on.
    PlayOn,
    /// Another of its keys is still down: play on, sliding back to `midi`
    /// (instrument `instrument`, played by `owner`).
    Slide {
        midi: f64,
        instrument: Cow<'static, str>,
        owner: O,
    },
}

/// The host's mono voices.
#[derive(Clone, Debug)]
pub struct MonoVoices<O> {
    voices: Vec<MonoVoice<O>>,
}
impl<O> Default for MonoVoices<O> {
    fn default() -> Self {
        Self { voices: Vec::new() }
    }
}
impl<O: Clone> MonoVoices<O> {
    pub fn new() -> Self {
        Self::default()
    }
    /// Room for `voices` mono voices before the storage grows.
    pub fn with_capacity(voices: usize) -> Self {
        Self {
            voices: Vec::with_capacity(voices),
        }
    }
    pub fn len(&self) -> usize {
        self.voices.len()
    }
    pub fn is_empty(&self) -> bool {
        self.voices.is_empty()
    }
    /// The mono voice of instrument `id` on `destination` still held
    /// (`held(voice)`: not released, not ended), forgetting any that are
    /// not.
    pub fn held(
        &mut self,
        id: &str,
        destination: usize,
        held: impl Fn(u32) -> bool,
    ) -> Option<u32> {
        self.voices.retain(|m| held(m.id));
        self.voices
            .iter()
            .find(|m| m.instrument == id && m.destination == destination)
            .map(|m| m.id)
    }
    /// Voice `id` took key `midi` over (a legato note).
    pub fn press(&mut self, id: u32, midi: f64) {
        if let Some(m) = self.voices.iter_mut().find(|m| m.id == id) {
            m.press(midi);
        }
    }
    /// A fresh mono voice started.
    pub fn start(&mut self, voice: MonoVoice<O>) {
        self.voices.push(voice);
    }
    /// A key of voice `id` came up (`lifted`, `None` for a release that is
    /// not a key's).
    pub fn key_up(&mut self, id: u32, lifted: Option<f64>) -> KeyUp<O> {
        let Some(i) = self.voices.iter().position(|m| m.id == id) else {
            return KeyUp::Release;
        };
        let Some(midi) = lifted else {
            self.voices.swap_remove(i);
            return KeyUp::Release;
        };
        let was = self.voices[i].sounding();
        let Some(now) = self.voices[i].lift(midi) else {
            self.voices.swap_remove(i);
            return KeyUp::Release;
        };
        if was == Some(now) {
            return KeyUp::PlayOn;
        }
        KeyUp::Slide {
            midi: now,
            instrument: self.voices[i].instrument.clone(),
            owner: self.voices[i].owner.clone(),
        }
    }
    /// Forget every voice (a session reset).
    pub fn clear(&mut self) {
        self.voices.clear();
    }
    /// Forget voices `keep` refuses.
    pub fn retain(&mut self, keep: impl FnMut(&MonoVoice<O>) -> bool) {
        self.voices.retain(keep);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_last_key_down_sounds_and_the_voice_releases_with_the_last_key() {
        let mut v = MonoVoices::<()>::new();
        v.start(MonoVoice::new(7, "bass", 0, (), 40.0));
        assert_eq!(v.held("bass", 0, |_| true), Some(7));
        assert_eq!(v.held("bass", 1, |_| true), None);
        v.press(7, 43.0);
        v.press(7, 45.0);
        // Lifting a key that is not sounding plays on.
        assert_eq!(v.key_up(7, Some(43.0)), KeyUp::PlayOn);
        // Lifting the sounding key slides back to the newest still down.
        assert_eq!(
            v.key_up(7, Some(45.0)),
            KeyUp::Slide {
                midi: 40.0,
                instrument: "bass".into(),
                owner: ()
            }
        );
        assert_eq!(v.key_up(7, Some(40.0)), KeyUp::Release);
        assert!(v.is_empty());
        assert_eq!(v.key_up(7, Some(40.0)), KeyUp::Release);
    }
    #[test]
    fn a_voice_that_is_no_longer_held_is_forgotten() {
        let mut v = MonoVoices::<()>::new();
        v.start(MonoVoice::new(1, "synth", 2, (), 60.0));
        assert_eq!(v.held("synth", 2, |_| false), None);
        assert!(v.is_empty());
    }
}
