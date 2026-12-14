//! Constellation's note-response voice bank. No renderer, timer or random source
//! is consulted here. The host supplies scene time, yaw and shell spin at each
//! note edge; the same typed bank feeds either native uniforms or WebAssembly.
use crate::held_notes::HeldNotes;
use std::{cell::RefCell, collections::BTreeMap, f64::consts::PI};

pub const VOICE_COUNT: usize = 16;
pub const VOICE_STRIDE: usize = 17;
pub const FRAME_LEN: usize = VOICE_COUNT * VOICE_STRIDE + 3;
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub time: f64,
    pub yaw: f64,
    pub shell_spin: [f64; 3],
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Voice {
    pub direction: [f64; 3],
    pub onset: f64,
    pub release: f64,
    pub amplitude: f64,
    pub footprint: f64,
    pub swirl: f64,
    pub onset_ease: f64,
    pub release_ease: f64,
    pub wave_speed: f64,
    pub wave_width: f64,
    pub wave_amplitude: f64,
    pub shell_spin: [f64; 3],
    pub band: u32,
}
impl Default for Voice {
    fn default() -> Self {
        Self {
            direction: [0.0, 1.0, 0.0],
            onset: -10.0,
            release: -10.0,
            amplitude: 0.0,
            footprint: 0.5,
            swirl: 0.5,
            onset_ease: 0.1,
            release_ease: 2.0,
            wave_speed: PI / 2.0,
            wave_width: 0.26,
            wave_amplitude: 0.0,
            shell_spin: [0.0; 3],
            band: 7,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HeldNote {
    pub id: f64,
    pub velocity: f64,
    pub pitch: f64,
    pub onset: f64,
    pub slot: usize,
    /// The note that took the slot: a slot reused by a newer note no longer
    /// answers to this one.
    pub generation: u64,
}
/// The fixed render bank is independent of held-key count. Slots are a ring,
/// and each slot remembers which note took it last (its generation). A
/// release reaches its slot only while that note still owns it, so after
/// more than [`VOICE_COUNT`] notes an old key's release never cuts the newer
/// note playing in its reused slot. A repeated ID releases its previous
/// slot (if it still owns it) when it takes a new one.
pub struct VoiceBank {
    voices: [Voice; VOICE_COUNT],
    owners: [u64; VOICE_COUNT],
    generation: u64,
    held: HeldNotes<f64, HeldNote>,
    next_voice: usize,
    note_order: f64,
}
impl Default for VoiceBank {
    fn default() -> Self {
        Self {
            voices: [Voice::default(); VOICE_COUNT],
            owners: [0; VOICE_COUNT],
            generation: 0,
            held: HeldNotes::new(),
            next_voice: 0,
            note_order: 0.0,
        }
    }
}
impl VoiceBank {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn voices(&self) -> &[Voice; VOICE_COUNT] {
        &self.voices
    }
    pub fn held(&self) -> Vec<HeldNote> {
        self.held.values().copied().collect()
    }
    pub fn held_count(&self) -> usize {
        self.held.len()
    }
    pub fn has(&self, id: f64) -> bool {
        self.held.contains(&id)
    }
    pub fn next_slot(&self) -> usize {
        self.next_voice
    }
    pub fn note_order(&self) -> f64 {
        self.note_order
    }
    pub fn note_on(&mut self, id: f64, velocity: f64, pose: Pose) -> usize {
        let velocity = unit(if velocity.is_finite() { velocity } else { 0.7 });
        let pitch = if id.is_finite() { id } else { 60.0 };
        let theta = pitch_theta(pitch);
        let spread = ((((pitch % 12.0) + 12.0) % 12.0) / 11.0 - 0.5) * 2.0 * (60.0 * PI / 180.0);
        self.note_order += 1.0;
        let slot = self.next_voice;
        self.next_voice = (slot + 1) % VOICE_COUNT;
        self.generation = self.generation.wrapping_add(1).max(1);
        self.owners[slot] = self.generation;
        let n = unit((pitch - 36.0) / (84.0 - 36.0));
        let phi = PI / 2.0 + spread;
        let fx = theta.sin() * phi.cos();
        let fy = theta.cos();
        let fz = theta.sin() * phi.sin();
        let cy = pose.yaw.cos();
        let sy = pose.yaw.sin();
        let handedness = if js_round(pitch) % 2.0 == 0.0 {
            1.0
        } else {
            -1.0
        };
        self.voices[slot] = Voice {
            direction: [fx * cy + fz * sy, fy, -fx * sy + fz * cy],
            onset: pose.time,
            release: pose.time + 1e6,
            amplitude: (0.68 + 0.44 * velocity) * (1.0 - 0.25 * n),
            footprint: (0.95 - 0.62 * n) * (0.85 + 0.3 * velocity),
            swirl: (0.55 + 0.25 * n) * handedness,
            onset_ease: 0.08 + 0.04 * (1.0 - n),
            release_ease: 2.0 - 0.8 * n,
            wave_speed: PI / (2.5 - 1.0 * n),
            wave_width: 0.30 - 0.08 * n,
            wave_amplitude: (0.09 - 0.03 * n) * velocity,
            shell_spin: pose.shell_spin,
            band: band_for_t(unit(theta / PI)),
        };
        let held = HeldNote {
            id: if id == 0.0 { 0.0 } else { id },
            velocity,
            pitch,
            onset: pose.time,
            slot,
            generation: self.generation,
        };
        // The registry refuses a press only after 2^64 of them; the voice
        // then sounds and fades with its slot's next owner.
        if let Ok((_, Some(previous))) = self.held.press(id, held) {
            self.end(previous, pose.time);
        }
        slot
    }
    /// The slot `id` played in, if it was held. Its visual voice is released
    /// only while that note still owns the slot.
    pub fn note_off(&mut self, id: f64, time: f64) -> Option<usize> {
        let note = self.held.release(&id)?;
        self.end(note, time);
        Some(note.slot)
    }
    fn end(&mut self, note: HeldNote, time: f64) {
        if self.owners[note.slot] == note.generation {
            self.voices[note.slot].release = time;
        }
    }
    /// resetGyro also resets note-on spin snapshots when shells disappear.
    pub fn reset_shell_spins(&mut self) {
        for voice in &mut self.voices {
            voice.shell_spin = [0.0; 3];
        }
    }
    /// Match the current scene reset exactly: onset/release/amplitude and spin
    /// are cleared, while direction/footprint/wave parameters and noteOrder stay.
    pub fn reset(&mut self) {
        self.held.clear();
        self.owners = [0; VOICE_COUNT];
        self.next_voice = 0;
        for voice in &mut self.voices {
            voice.onset = -10.0;
            voice.release = -10.0;
            voice.amplitude = 0.0;
        }
        self.reset_shell_spins();
    }
    /// Fixed output, AoS: direction[3], onset, release, amplitude, footprint,
    /// swirl, onsetEase, releaseEase, waveSpeed, waveWidth, waveAmplitude,
    /// shellSpin[3], band. Trailer: heldCount, nextSlot, noteOrder.
    /// No allocation, no simulation advancement, no changes to event order.
    pub fn write_frame(&self, output: &mut [f64; FRAME_LEN]) {
        for (i, voice) in self.voices.iter().enumerate() {
            let start = i * VOICE_STRIDE;
            output[start..start + VOICE_STRIDE].copy_from_slice(&[
                voice.direction[0],
                voice.direction[1],
                voice.direction[2],
                voice.onset,
                voice.release,
                voice.amplitude,
                voice.footprint,
                voice.swirl,
                voice.onset_ease,
                voice.release_ease,
                voice.wave_speed,
                voice.wave_width,
                voice.wave_amplitude,
                voice.shell_spin[0],
                voice.shell_spin[1],
                voice.shell_spin[2],
                f64::from(voice.band),
            ]);
        }
        output[VOICE_COUNT * VOICE_STRIDE] = self.held.len() as f64;
        output[VOICE_COUNT * VOICE_STRIDE + 1] = self.next_voice as f64;
        output[VOICE_COUNT * VOICE_STRIDE + 2] = self.note_order;
    }
}
fn unit(value: f64) -> f64 {
    let value = value.clamp(0.0, 1.0);
    // Math.max(0, Math.min(1, -0)) returns positive zero.
    if value == 0.0 {
        0.0
    } else {
        value
    }
}
fn pitch_theta(pitch: f64) -> f64 {
    PI * (1.0 - unit((pitch - 24.0) / (100.0 - 24.0)))
}
fn band_for_t(t: f64) -> u32 {
    let d = (t - 0.5).abs() * 2.0;
    if d > 0.90 {
        0
    } else if d > 0.80 {
        1
    } else if d > 0.66 {
        2
    } else if d > 0.52 {
        3
    } else if d > 0.38 {
        4
    } else if d > 0.24 {
        5
    } else if d > 0.05 {
        6
    } else {
        7
    }
}
fn js_round(n: f64) -> f64 {
    if !n.is_finite() || n == 0.0 {
        return n;
    }
    let floor = n.floor();
    if n - floor < 0.5 {
        floor
    } else {
        let rounded = floor + 1.0;
        if rounded == 0.0 && n < 0.0 {
            -0.0
        } else {
            rounded
        }
    }
}

struct Slot {
    bank: VoiceBank,
    output: [f64; FRAME_LEN],
}
#[derive(Default)]
struct Registry {
    next: u32,
    slots: BTreeMap<u32, Box<Slot>>,
}
impl Registry {
    fn allocate(&mut self) -> u32 {
        let Some(id) = self.next.checked_add(1) else {
            return 0;
        };
        self.next = id;
        self.slots.insert(
            id,
            Box::new(Slot {
                bank: VoiceBank::new(),
                output: [0.0; FRAME_LEN],
            }),
        );
        id
    }
}
thread_local! {static REGISTRY:RefCell<Registry>=RefCell::new(Registry::default());}
#[no_mangle]
pub extern "C" fn note_constellation_voices_version() -> u32 {
    1
}
#[no_mangle]
pub extern "C" fn note_constellation_voices_count() -> u32 {
    VOICE_COUNT as u32
}
#[no_mangle]
pub extern "C" fn note_constellation_voices_stride() -> u32 {
    VOICE_STRIDE as u32
}
#[no_mangle]
pub extern "C" fn note_constellation_voices_frame_len() -> u32 {
    FRAME_LEN as u32
}
#[no_mangle]
pub extern "C" fn note_constellation_voices_new() -> u32 {
    REGISTRY.with(|r| r.borrow_mut().allocate())
}
#[no_mangle]
pub extern "C" fn note_constellation_voices_free(id: u32) {
    REGISTRY.with(|r| {
        r.borrow_mut().slots.remove(&id);
    });
}
#[no_mangle]
pub extern "C" fn note_constellation_voices_on(
    handle: u32,
    id: f64,
    velocity: f64,
    time: f64,
    yaw: f64,
    sx: f64,
    sy: f64,
    sz: f64,
) -> u32 {
    REGISTRY.with(|r| {
        r.borrow_mut().slots.get_mut(&handle).map_or(0, |s| {
            s.bank.note_on(
                id,
                velocity,
                Pose {
                    time,
                    yaw,
                    shell_spin: [sx, sy, sz],
                },
            ) as u32
                + 1
        })
    })
}
#[no_mangle]
pub extern "C" fn note_constellation_voices_off(handle: u32, id: f64, time: f64) -> u32 {
    REGISTRY.with(|r| {
        r.borrow_mut()
            .slots
            .get_mut(&handle)
            .and_then(|s| s.bank.note_off(id, time))
            .map_or(0, |slot| slot as u32 + 1)
    })
}
#[no_mangle]
pub extern "C" fn note_constellation_voices_has(handle: u32, id: f64) -> u32 {
    REGISTRY.with(|r| {
        r.borrow()
            .slots
            .get(&handle)
            .map_or(0, |s| u32::from(s.bank.has(id)))
    })
}
#[no_mangle]
pub extern "C" fn note_constellation_voices_held(handle: u32) -> usize {
    REGISTRY.with(|r| {
        r.borrow()
            .slots
            .get(&handle)
            .map_or(0, |s| s.bank.held_count())
    })
}
#[no_mangle]
pub extern "C" fn note_constellation_voices_reset(handle: u32) {
    REGISTRY.with(|r| {
        if let Some(s) = r.borrow_mut().slots.get_mut(&handle) {
            s.bank.reset();
        }
    });
}
#[no_mangle]
pub extern "C" fn note_constellation_voices_reset_spins(handle: u32) {
    REGISTRY.with(|r| {
        if let Some(s) = r.borrow_mut().slots.get_mut(&handle) {
            s.bank.reset_shell_spins();
        }
    });
}
#[no_mangle]
pub extern "C" fn note_constellation_voices_frame(handle: u32) -> usize {
    REGISTRY.with(|r| {
        r.borrow_mut().slots.get_mut(&handle).map_or(0, |s| {
            s.bank.write_frame(&mut s.output);
            s.output.as_ptr() as usize
        })
    })
}
#[no_mangle]
pub extern "C" fn note_constellation_voices_live() -> usize {
    REGISTRY.with(|r| r.borrow().slots.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn handles_exhaust_without_replacing_live_or_reusing_freed_banks() {
        let mut registry = Registry {
            next: u32::MAX - 1,
            ..Registry::default()
        };
        let last = registry.allocate();
        assert_eq!(last, u32::MAX);
        registry.slots.get_mut(&last).unwrap().bank.note_order = 7.0;
        assert_eq!(registry.allocate(), 0);
        assert_eq!(registry.slots.len(), 1);
        assert_eq!(registry.slots[&last].bank.note_order(), 7.0);
        registry.slots.remove(&last);
        assert_eq!(registry.allocate(), 0);
        assert!(registry.slots.is_empty());
    }
    fn pose(time: f64) -> Pose {
        Pose {
            time,
            yaw: 0.0,
            shell_spin: [0.1, 0.2, 0.3],
        }
    }
    #[test]
    fn native_uniform_packet_and_front_face_follow_explicit_pose() {
        let mut bank = VoiceBank::new();
        let p = Pose {
            yaw: 0.7,
            ..pose(2.0)
        };
        let slot = bank.note_on(60.0, 0.7, p);
        let v = bank.voices()[slot];
        let rotated_z = v.direction[0] * p.yaw.sin() + v.direction[2] * p.yaw.cos();
        assert!(rotated_z > 0.0);
        assert!((v.direction.iter().map(|x| x * x).sum::<f64>() - 1.0).abs() < 1e-14);
        assert_eq!(v.onset, 2.0);
        assert_eq!(v.shell_spin, p.shell_spin);
        assert_eq!(bank.held()[0].pitch, 60.0);
        let mut frame = [0.0; FRAME_LEN];
        bank.write_frame(&mut frame);
        assert_eq!(frame[3], 2.0);
        assert_eq!(frame[VOICE_COUNT * VOICE_STRIDE], 1.0);
    }
    #[test]
    fn an_old_key_release_never_cuts_the_newer_note_in_its_reused_slot() {
        let mut bank = VoiceBank::new();
        for i in 0..17 {
            assert_eq!(
                bank.note_on(40.0 + f64::from(i), 0.8, pose(f64::from(i))),
                i as usize % 16
            );
        }
        assert_eq!(bank.held_count(), 17);
        // Key 40 played in slot 0; key 56 (the 17th note) now plays there.
        let newer = bank.voices()[0];
        assert_eq!(bank.note_off(40.0, 18.0), Some(0));
        assert_eq!(bank.voices()[0], newer, "the newer note keeps sounding");
        assert_eq!(bank.voices()[0].release, 16.0 + 1e6);
        assert!(!bank.has(40.0));
        assert_eq!(bank.note_off(56.0, 19.0), Some(0));
        assert_eq!(bank.voices()[0].release, 19.0, "its own release reaches it");
        // A key that still owns its slot releases as before.
        assert_eq!(bank.note_off(41.0, 20.0), Some(1));
        assert_eq!(bank.voices()[1].release, 20.0);
    }
    #[test]
    fn a_repeated_id_releases_the_slot_it_held_before() {
        let mut bank = VoiceBank::new();
        let old = bank.note_on(60.0, 0.3, pose(20.0));
        let newest = bank.note_on(60.0, 0.9, pose(21.0));
        assert_ne!(old, newest);
        assert_eq!(bank.held_count(), 1);
        assert_eq!(bank.voices()[old].release, 21.0, "the earlier voice fades");
        assert_eq!(bank.note_off(60.0, 22.0), Some(newest));
        assert_eq!(bank.voices()[newest].release, 22.0);
        assert_eq!(bank.voices()[old].release, 21.0);
    }
    #[test]
    fn reset_is_partial_and_spins_can_reset_without_releasing_held_notes() {
        let mut bank = VoiceBank::new();
        bank.note_on(72.0, 0.9, pose(1.0));
        let before = bank.voices()[0];
        bank.reset_shell_spins();
        assert!(bank.has(72.0));
        assert_eq!(bank.voices()[0].shell_spin, [0.0; 3]);
        bank.reset();
        let after = bank.voices()[0];
        assert_eq!(after.direction, before.direction);
        assert_eq!(after.wave_amplitude, before.wave_amplitude);
        assert_eq!(after.footprint, before.footprint);
        assert_eq!(after.amplitude, 0.0);
        assert_eq!(after.onset, -10.0);
        assert_eq!(bank.note_order(), 1.0);
        assert_eq!(bank.held_count(), 0);
        assert_eq!(bank.next_slot(), 0);
    }
    #[test]
    fn map_number_keys_and_finite_input_fallback_are_preserved() {
        let mut bank = VoiceBank::new();
        bank.note_on(-0.0, -0.0, pose(0.0));
        bank.note_on(0.0, 1.0, pose(1.0));
        assert_eq!(bank.held_count(), 1);
        assert!(bank.held()[0].id.is_sign_positive());
        bank.note_on(f64::NAN, f64::NAN, pose(2.0));
        bank.note_on(
            f64::from_bits(0x7ff8_0000_0000_0001),
            f64::INFINITY,
            pose(3.0),
        );
        assert_eq!(bank.held_count(), 2);
        assert_eq!(bank.held()[1].pitch, 60.0);
        assert_eq!(bank.held()[1].velocity, 0.7);
        assert!(bank.note_off(f64::NAN, 4.0).is_some());
        assert!(bank.note_off(999.0, 5.0).is_none());
    }
    #[test]
    fn frame_reuses_caller_storage_without_mutating_state() {
        let mut bank = VoiceBank::new();
        bank.note_on(63.0, 0.4, pose(3.0));
        let mut output = [0.0; FRAME_LEN];
        let pointer = output.as_ptr();
        for _ in 0..1000 {
            bank.write_frame(&mut output);
            assert_eq!(output.as_ptr(), pointer);
        }
        assert_eq!(bank.note_order(), 1.0);
        assert_eq!(bank.held_count(), 1);
        assert_eq!(output[VOICE_COUNT * VOICE_STRIDE + 1], 1.0);
    }
}
