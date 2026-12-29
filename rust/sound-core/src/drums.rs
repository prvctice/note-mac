//! The drum machine's sound rules: which stock kit a song plays, a hit's
//! sound as its pad's offsets and voice parameters, the cap on the voices
//! drum hits hold (counted by onset), which choked hits are silent and may
//! be cleaned, the drums' strip on the kit's bus, and installing the kit a
//! song wants. The desktop host (`rust/native-audio`, `control/drum_host.rs`)
//! and the web session (`rust/web-session`) both call these, so a hit
//! sounds the same on both (docs/web/WEB-DRUMS.md).
//!
//! Nothing here allocates once made ([`DrumVoices::new`] makes its storage
//! for the cap), except [`kits`] (once) and [`sync_kit`] (it installs a
//! definition: the host's put compiles it).
use note_core::drum_machine::{DrumStrip, HitSound};
use note_dsp::live_timing::VoiceToken;
use note_dsp::GlassParams;

/// How long every hit counts against the cap (seconds): the scheduler's
/// lookahead plus room for the engine to clean what was choked.
pub const HELD_WINDOW: f64 = 0.25;
/// How long an unsuperseded hit counts at most (a long cymbal tail).
pub const HELD_HORIZON: f64 = 4.0;
/// A choked voice is silent (exactly) this long after the onset that
/// choked it (the choke's fade is 3–5 ms): its slot can be cleaned then.
pub const CHOKED_SILENT: f64 = 0.01;
/// The voice level the kit plays as written (`drum_machine::Voice::new`).
pub const UNITY_LEVEL: f64 = 0.8;
/// How long a hit's scene light stays lit (seconds).
pub const LIGHT_SECONDS: f64 = 0.12;

/// A hit as the voice cap counts it: its voice (none when it was refused
/// a voice for another reason, or once it was cleaned), kit plan, pad,
/// choke group and onset.
#[derive(Clone, Copy, Debug)]
pub struct Held {
    pub voice: Option<(u32, VoiceToken)>,
    pub plan: usize,
    pub pad: u8,
    pub choke: u8,
    pub onset: f64,
}
impl Held {
    /// A later hit `other` of the same kit chokes this one at its onset.
    pub fn superseded_by(&self, other: &Held) -> bool {
        other.onset > self.onset
            && other.plan == self.plan
            && (other.pad == self.pad || (other.choke != 0 && other.choke == self.choke))
    }
}

/// The most voices drum hits hold at once out of a renderer's `pool`:
/// half, so dense ratchets never starve the tracks' notes.
pub const fn voice_cap(pool: usize) -> usize {
    pool / 2
}

/// The voices drum hits hold, and the cap on them: at most `cap` hits count
/// at once (the hosts' cap is half the renderer's voices, so dense ratchets
/// never starve the tracks' notes; per-pad monophony keeps real patterns
/// far below it: a hit every 5 ms holds 7).
///
/// The cap decides by onset, never by when the engine cleans an ended
/// voice, so a live play and a bounce refuse the same hits: a hit counts
/// until a later hit of its pad or choke group chokes it more than
/// [`HELD_WINDOW`] before the new one's onset, or [`HELD_HORIZON`] passes.
/// Choked voices are cleaned once silent ([`Self::mark_choked`]), well
/// inside the window, so the count is never below the voices held.
#[derive(Debug)]
pub struct DrumVoices {
    cap: usize,
    /// Oldest first.
    held: Vec<Held>,
    /// Scratch, made ahead: which held hits still count; the choked ones
    /// marked by [`Self::mark_choked`] (index, voice to clean) and how many
    /// of them [`Self::next_choked`] has given out.
    keep: Vec<bool>,
    choked: Vec<(usize, Option<u32>)>,
    given: usize,
}
impl DrumVoices {
    /// Room for `cap` counted hits (and the one being admitted), made now.
    pub fn new(cap: usize) -> Self {
        Self {
            cap,
            held: Vec::with_capacity(cap + 1),
            keep: Vec::with_capacity(cap + 1),
            choked: Vec::with_capacity(cap + 1),
            given: 0,
        }
    }
    /// The most hits that count at once.
    pub fn cap(&self) -> usize {
        self.cap
    }
    /// Whether a hit at audio-clock `at` fits under the cap. Pure in the
    /// hits' onsets and pads; the caller counts it ([`Self::hold`]) once it
    /// holds a voice.
    pub fn admit(&mut self, at: f64) -> bool {
        // Forget what no longer counts: past the horizon, or choked at an
        // onset out of the window (its voice is silent and cleaned by
        // then). Everything else counts, held voice or not. Each judged
        // against every hit counted before this call.
        self.keep.clear();
        for h in &self.held {
            let keeps = h.onset > at - HELD_HORIZON
                && !self
                    .held
                    .iter()
                    .any(|o| h.superseded_by(o) && o.onset <= at - HELD_WINDOW);
            self.keep.push(keeps);
        }
        let mut n = 0;
        let keep = &self.keep;
        self.held.retain(|_| {
            n += 1;
            keep[n - 1]
        });
        self.held.len() < self.cap
    }
    /// A hit admitted holds a voice: it counts from now.
    pub fn hold(&mut self, held: Held) {
        self.held.push(held);
    }
    /// Mark the hits whose voices may go, judged now (audio clock `now`):
    /// a voice the engine has cleaned (`alive` says it is not there any
    /// more) is forgotten; a voice a later hit of its kit choked
    /// [`CHOKED_SILENT`] or more ago is silent and is cleaned now, exactly
    /// what the engine would clean later, so the pool's room never depends
    /// on when ended voices are cleaned. Then take them in order with
    /// [`Self::next_choked`].
    pub fn mark_choked(&mut self, now: f64, alive: impl Fn(u32, VoiceToken) -> bool) {
        self.choked.clear();
        self.given = 0;
        for (i, h) in self.held.iter().enumerate() {
            let Some((id, token)) = h.voice else { continue };
            if !alive(id, token) {
                self.choked.push((i, None));
            } else if self
                .held
                .iter()
                .any(|o| o.voice.is_some() && h.superseded_by(o) && o.onset <= now - CHOKED_SILENT)
            {
                self.choked.push((i, Some(id)));
            }
        }
    }
    /// The next hit [`Self::mark_choked`] marked, oldest first: it no
    /// longer holds a voice; `Some(id)`: clean voice `id` now (`None`: the
    /// engine already did). `None` when all are taken.
    pub fn next_choked(&mut self) -> Option<Option<u32>> {
        let &(i, id) = self.choked.get(self.given)?;
        self.given += 1;
        self.held[i].voice = None;
        Some(id)
    }
    /// A hit withdrawn before its onset (a Cancel): its voice `id` never
    /// counted.
    pub fn withdrawn(&mut self, id: u32) {
        self.held
            .retain(|h| h.voice.is_none_or(|(voice, _)| voice != id));
    }
    /// The voices drum hits hold now.
    pub fn voices(&self) -> usize {
        self.held.iter().filter(|h| h.voice.is_some()).count()
    }
    /// Whether voice `id` is a drum hit's.
    pub fn holds(&self, id: u32) -> bool {
        self.held
            .iter()
            .any(|h| h.voice.is_some_and(|(voice, _)| voice == id))
    }
}

/// The drum kits the engine plays, in the panel's order: id and name. The
/// stock kits are `rust/instrument/kits` (the `percussion` family). Read
/// once: the state poll asks for them every time.
pub fn kits() -> &'static [(String, String)] {
    static KITS: std::sync::OnceLock<Vec<(String, String)>> = std::sync::OnceLock::new();
    KITS.get_or_init(|| {
        note_instrument::KITS
            .iter()
            .map(|(id, json)| {
                let name = serde_json::from_str::<serde_json::Value>(json)
                    .ok()
                    .and_then(|v| v["name"].as_str().map(str::to_owned))
                    .unwrap_or_else(|| (*id).to_owned());
                ((*id).to_owned(), name)
            })
            .collect()
    })
}
/// The stock kit a song's kit id plays (the default for one this app
/// does not have).
pub fn kit_for(id: &str) -> &'static str {
    note_instrument::KITS
        .iter()
        .find(|(k, _)| *k == id)
        .map_or(note_instrument::DEFAULT_KIT, |(k, _)| k)
}
/// Whether `id` is a stock kit.
pub fn is_kit(id: &str) -> bool {
    note_instrument::kit(id).is_some()
}
/// The kit a host should have installed: the song's (its drums name it:
/// `song` is `Some(Some(kit))`), else with live pads (`pads`: a session
/// that plays pads before the song has drums) the default one (what the
/// first pad recorded makes the song play), else none.
pub fn wanted_kit(song: Option<Option<&str>>, pads: bool) -> Option<&'static str> {
    match song {
        Some(Some(kit)) => Some(kit_for(kit)),
        _ => pads.then_some(note_instrument::DEFAULT_KIT),
    }
}

/// A hit's sound as offsets to its pad: the voice's knobs (0.5 is the kit
/// as written; level 0.8 is unity) and its choke group.
pub fn adjust(sound: &HitSound) -> note_instrument::PadAdjust {
    note_instrument::PadAdjust {
        tune: sound.tune,
        decay: sound.decay - 0.5,
        tone: sound.tone - 0.5,
        drive: sound.drive,
        level_db: 20.0 * (sound.level.max(1e-5) / UNITY_LEVEL).log10(),
        pan: sound.pan,
        choke: Some(sound.choke),
        ..note_instrument::PadAdjust::NONE
    }
}
/// The voice parameters a hit of `pad` at `velocity` starts with at audio
/// clock `at`: one-shot (the key is up at once; the voice ends when its
/// layers have died or a later hit chokes it).
pub fn hit_params(pad: u8, velocity: f64, at: f64) -> GlassParams {
    GlassParams {
        midi: f64::from(pad),
        velocity: velocity.clamp(0.0, 1.0),
        start_time: at,
        release: 0.05,
        brightness: 1.0,
        volume: 1.0,
        attack: 0.002,
    }
}

/// The drums' strip as the renderer has it: on the bus of the kit's plan
/// (slot, generation), linear gain and pan.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fader {
    pub plan: Option<(usize, u64)>,
    pub gain: f64,
    pub pan: f64,
    /// The low cut's corner in Hz (0: off).
    pub cut: f64,
}
/// The drums' strip to send, if any: from the song's drums (`song`: their
/// strip; unity and centre without drums), on the bound kit's bus (`plan`),
/// when it differs from what the renderer has (`sent`). Never sent before
/// the song has drums (at unity and centre the stage passes samples bit for
/// bit anyway; it is there for its meter).
pub fn fader_to_send(
    song: Option<DrumStrip>,
    plan: Option<(usize, u64)>,
    sent: Option<Fader>,
) -> Option<Fader> {
    let strip = song.unwrap_or_default();
    let wanted = Fader {
        plan,
        gain: note_core::mixer::gain(strip.level),
        pan: strip.pan,
        cut: strip.low_cut,
    };
    if sent == Some(wanted) || (sent.is_none() && (song.is_none() || plan.is_none())) {
        return None;
    }
    Some(wanted)
}

/// What [`sync_kit`] needs of a host: its instrument set and its port.
pub trait KitHost {
    /// The set holds definition `id`.
    fn has(&self, id: &str) -> bool;
    /// Install (or replace) definition `id` from `json` and publish its
    /// plan.
    fn put(&mut self, id: &str, json: &str) -> Result<(), String>;
    /// Remove definition `id` (its sounding notes finish).
    fn remove(&mut self, id: &str) -> Result<(), String>;
    /// An install of `kit` failed with `error` (told once per failure).
    fn failed(&mut self, kit: &str, error: &str);
}
/// Install the `wanted` kit (see [`wanted_kit`]), replacing the one
/// installed (`kit`); the old kit's sounding hits finish on its plan.
/// Nothing without one. A failed install is kept in `failed` and retried on
/// the next call (the hosts make one every pump).
pub fn sync_kit(
    host: &mut impl KitHost,
    kit: &mut Option<String>,
    failed: &mut Option<(&'static str, String)>,
    wanted: Option<&'static str>,
) -> Result<(), String> {
    let Some(wanted) = wanted else {
        return Ok(());
    };
    if kit.as_deref() == Some(wanted) {
        return Ok(());
    }
    let json = note_instrument::kit(wanted).ok_or("A stock kit is missing.")?;
    if !host.has(wanted) {
        let mut put = host.put(wanted, json);
        // Every plan slot taken (the suite and the player's own
        // instruments): the old kit gives its place to the new one first,
        // so a song on another kit always gets its drums. Should the new
        // one still not install, the old one comes back.
        let old = kit
            .clone()
            .filter(|old| old != wanted && note_instrument::kit(old).is_some() && host.has(old));
        if let (Err(_), Some(old)) = (&put, old) {
            if host.remove(&old).is_ok() {
                put = host.put(wanted, json);
                if put.is_err() {
                    if let Some(source) = note_instrument::kit(&old) {
                        let _ = host.put(&old, source);
                    }
                } else {
                    *kit = None;
                }
            }
        }
        if let Err(error) = put {
            if failed.as_ref() != Some(&(wanted, error.clone())) {
                host.failed(wanted, &error);
                *failed = Some((wanted, error));
            }
            return Ok(());
        }
    }
    *failed = None;
    if let Some(old) = kit.replace(wanted.to_owned()) {
        if note_instrument::kit(&old).is_some() && host.has(&old) {
            let _ = host.remove(&old);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use note_core::drum_machine;

    #[test]
    fn a_hit_sound_is_the_pads_offsets_and_unity_at_the_default_voice() {
        let v = drum_machine::Voice::new(4);
        let a = adjust(&drum_machine::pad_sound(None, 4));
        assert!(a.level_db.abs() < 1e-9 && a.decay == 0.0 && a.tone == 0.0 && a.tune == 0.0);
        assert_eq!(a.choke, Some(drum_machine::HAT_CHOKE));
        assert_eq!(v.choke, drum_machine::HAT_CHOKE);
        let b = adjust(&HitSound {
            level: 0.4,
            pan: -0.5,
            tune: 3.0,
            decay: 1.0,
            tone: 0.0,
            drive: 0.3,
            choke: 0,
            sample: None,
        });
        assert!((b.level_db + 6.0206).abs() < 1e-3);
        assert_eq!(
            (b.tune, b.decay, b.tone, b.drive, b.pan, b.choke),
            (3.0, 0.5, -0.5, 0.3, -0.5, Some(0))
        );
        assert_eq!(kit_for("basement"), note_instrument::DEFAULT_KIT);
        assert_eq!(kits().len(), note_instrument::KITS.len());
        assert!(std::ptr::eq(kits(), kits()));
        assert_eq!(wanted_kit(None, false), None);
        assert_eq!(
            wanted_kit(Some(None), true),
            Some(note_instrument::DEFAULT_KIT)
        );
        assert_eq!(
            wanted_kit(Some(Some("note-kit-tight")), false),
            Some("note-kit-tight")
        );
        assert_eq!(
            wanted_kit(Some(Some("nope")), false),
            Some(note_instrument::DEFAULT_KIT)
        );
    }

    /// The cap as the desktop host had it (`drum_host.rs` before the move:
    /// a fresh list each admission, a collected list of choked voices),
    /// kept as the oracle for the storage made ahead.
    struct Reference {
        held: Vec<Held>,
    }
    impl Reference {
        fn admit(&mut self, at: f64, cap: usize) -> bool {
            let held = std::mem::take(&mut self.held);
            self.held = held
                .iter()
                .filter(|h| {
                    h.onset > at - HELD_HORIZON
                        && !held
                            .iter()
                            .any(|o| h.superseded_by(o) && o.onset <= at - HELD_WINDOW)
                })
                .copied()
                .collect();
            self.held.len() < cap
        }
        fn choked(&mut self, now: f64, alive: impl Fn(u32) -> bool) -> Vec<Option<u32>> {
            let mut choked = vec![];
            for (i, h) in self.held.iter().enumerate() {
                let Some((id, _)) = h.voice else { continue };
                if !alive(id) {
                    choked.push((i, None));
                } else if self.held.iter().any(|o| {
                    o.voice.is_some() && h.superseded_by(o) && o.onset <= now - CHOKED_SILENT
                }) {
                    choked.push((i, Some(id)));
                }
            }
            let mut out = vec![];
            for (i, id) in choked {
                self.held[i].voice = None;
                out.push(id);
            }
            out
        }
    }

    #[test]
    fn the_cap_made_ahead_answers_as_the_hosts_list_did() {
        // Random dense hits on 5 pads in 3 choke groups and 2 kits, some
        // refused a voice, some withdrawn, cleaned voices: every admission,
        // every choked list and the count equal, step by step.
        let mut seed = 0x1234_5678_u64;
        let mut next = move |n: u64| {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 33) % n
        };
        for cap in [3usize, 8, 48] {
            let mut made = DrumVoices::new(cap);
            let mut oracle = Reference { held: vec![] };
            let mut now = 0.0;
            let mut id = 0u32;
            let mut gone = std::collections::BTreeSet::new();
            for _ in 0..4000 {
                now += next(40) as f64 * 0.002;
                let alive = |v: u32| !gone.contains(&v);
                made.mark_choked(now, |v, _| alive(v));
                let mut a = vec![];
                while let Some(c) = made.next_choked() {
                    a.push(c);
                }
                assert_eq!(a, oracle.choked(now, alive));
                let at = now + next(60) as f64 * 0.001;
                let (x, y) = (made.admit(at), oracle.admit(at, cap));
                assert_eq!(x, y);
                if x {
                    id += 1;
                    let pad = [36u8, 38, 42, 46, 49][next(5) as usize];
                    let held = Held {
                        voice: (next(10) != 0).then_some((
                            id,
                            VoiceToken {
                                slot: 1,
                                generation: 1,
                            },
                        )),
                        plan: next(2) as usize,
                        pad,
                        choke: if pad == 42 || pad == 46 {
                            1
                        } else {
                            next(2) as u8 * 2
                        },
                        onset: at,
                    };
                    made.hold(held);
                    oracle.held.push(held);
                }
                if next(13) == 0 {
                    let w = id.saturating_sub(next(3) as u32);
                    made.withdrawn(w);
                    oracle.held.retain(|h| h.voice.is_none_or(|(v, _)| v != w));
                }
                if next(7) == 0 {
                    gone.insert(id.saturating_sub(next(6) as u32));
                }
                assert_eq!(
                    made.voices(),
                    oracle.held.iter().filter(|h| h.voice.is_some()).count()
                );
                assert_eq!(made.held.len(), oracle.held.len());
            }
        }
    }

    #[test]
    fn the_strip_is_sent_once_the_song_has_drums_and_its_kit_is_bound() {
        assert_eq!(fader_to_send(None, Some((3, 1)), None), None);
        assert_eq!(fader_to_send(Some(DrumStrip::default()), None, None), None);
        let sent = fader_to_send(Some(DrumStrip::default()), Some((3, 1)), None).unwrap();
        assert_eq!(
            sent,
            Fader {
                plan: Some((3, 1)),
                gain: 1.0,
                pan: 0.0,
                cut: 0.0
            }
        );
        assert_eq!(
            fader_to_send(Some(DrumStrip::default()), Some((3, 1)), Some(sent)),
            None
        );
        // Drums gone: back to unity and centre on no song strip.
        let back = fader_to_send(None, Some((3, 1)), Some(Fader { gain: 0.5, ..sent })).unwrap();
        assert_eq!(back, sent);
    }
}
