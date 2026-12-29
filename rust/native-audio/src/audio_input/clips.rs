//! Playback of loaded takes on the output callback.
//!
//! The control thread owns allocation: it moves PCM boxes to the player
//! through a command ring, and the player hands them back through a return
//! ring for the control thread to free. `ClipPlayer::render` never
//! allocates, frees or locks.
//!
//! Capacity is a byte budget, not a slot count: [`CLIP_SLOTS`] is far more
//! takes than a session holds, and [`ClipControl::fits`] says whether a
//! clip of a given size can be installed now (a free slot, room under the
//! budget and room in the command ring). The control thread unloads takes
//! the song no longer plays to make room.
use rtrb::{Consumer, Producer, RingBuffer};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;

/// Loaded clips at once. The storage is boxed, so this costs the render
/// side no stack.
pub const CLIP_SLOTS: usize = 256;
/// Default PCM held by loaded clips: 2 GiB of f32, about 93 minutes of
/// stereo at 48 kHz.
pub const CLIP_BUDGET_BYTES: usize = 2 << 30;
/// Command-ring entries an install leaves free for plays and stops.
const COMMAND_RESERVE: usize = 32;
pub const CLIP_VOICES: usize = 16;
pub const FADE_SECONDS: f64 = 0.002;
pub const MAX_PULL: usize = 4096;
pub const TRACKS: usize = note_core::config::TRACK_COUNT;
const COMMANDS: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClipHandle {
    pub slot: usize,
    pub generation: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlayRequest {
    /// Caller's identity for this voice; `stop` addresses it.
    pub key: u64,
    pub handle: ClipHandle,
    pub track: usize,
    /// Output frame where file sample 0 sits.
    pub origin_frame: i64,
    /// Output frames [start, end) the voice sounds.
    pub start_frame: u64,
    pub end_frame: u64,
    /// Frames it fades in over where it cuts into the file; 0: the usual
    /// [`FADE_SECONDS`]. One voice taking over from another takes the other's
    /// `stop_over` length, so the two always sum to one.
    pub fade_in: u64,
    /// The part's volume and fades.
    pub shape: Shape,
}

/// A part's volume and its fades in output frames, each `[from, to)` with a
/// quarter-sine shape (an empty range: no fade). The default leaves a take's
/// samples exactly as they are.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shape {
    pub gain: f32,
    pub fade_in: [i64; 2],
    pub fade_out: [i64; 2],
}

// The gain is always finite.
impl Eq for Shape {}

impl Default for Shape {
    fn default() -> Self {
        Self {
            gain: 1.0,
            fade_in: [0, 0],
            fade_out: [0, 0],
        }
    }
}

impl Shape {
    pub fn plain(&self) -> bool {
        self.gain == 1.0 && self.fade_in[1] <= self.fade_in[0] && self.fade_out[1] <= self.fade_out[0]
    }

    /// The gain at output frame `frame`.
    pub fn at(&self, frame: i64) -> f32 {
        let ramp = |part: f32| (part * std::f32::consts::FRAC_PI_2).sin();
        let mut gain = self.gain;
        let [from, to] = self.fade_in;
        if to > from && frame < to {
            gain *= if frame < from {
                0.0
            } else {
                ramp(((frame - from) as f32 + 0.5) / (to - from) as f32)
            };
        }
        let [from, to] = self.fade_out;
        if to > from && frame >= from {
            gain *= if frame >= to {
                0.0
            } else {
                ramp(((to - frame) as f32 - 0.5) / (to - from) as f32)
            };
        }
        gain
    }
}

enum Command {
    Install {
        slot: usize,
        generation: u64,
        pcm: Box<[f32]>,
        channels: u16,
    },
    Unload {
        slot: usize,
        generation: u64,
    },
    Play(PlayRequest),
    Stop {
        key: u64,
        at: u64,
        /// 0: the usual fade.
        fade: u64,
    },
    StopAll {
        at: u64,
    },
}

/// Why [`ClipControl::install`] cannot take a clip now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// Every slot is in use.
    Slots,
    /// The clip would take the loaded PCM over the byte budget.
    Budget,
    /// The command ring is nearly full; the next render drains it.
    Busy,
}

impl Refusal {
    pub fn message(self) -> &'static str {
        match self {
            Refusal::Slots => "All clip slots are in use.",
            Refusal::Budget => "Loaded audio is at its memory budget.",
            Refusal::Busy => "The clip player is not keeping up with commands.",
        }
    }
}

#[derive(Default)]
struct Status {
    active: AtomicUsize,
    dropped_plays: AtomicU64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Slot {
    Free,
    /// Generation and PCM bytes.
    Installed(u64, usize),
    /// Bytes still held until the player hands the buffer back.
    Returning(usize),
}

pub struct ClipControl {
    commands: Producer<Command>,
    returns: Consumer<(usize, Box<[f32]>)>,
    slots: Box<[Slot]>,
    next_generation: u64,
    budget: usize,
    status: Arc<Status>,
}

struct Clip {
    pcm: Box<[f32]>,
    channels: usize,
    frames: i64,
    generation: u64,
    unloading: bool,
}

#[derive(Clone, Copy)]
struct Voice {
    key: u64,
    slot: usize,
    generation: u64,
    track: usize,
    origin: i64,
    start: u64,
    end: u64,
    /// Frames of fade at each end (0: none).
    fade_in: u64,
    fade_out: u64,
    shape: Shape,
}

pub struct ClipPlayer {
    commands: Consumer<Command>,
    returns: Producer<(usize, Box<[f32]>)>,
    slots: Box<[Option<Clip>]>,
    /// Clips marked unloading and not yet handed back.
    unloading: usize,
    voices: [Option<Voice>; CLIP_VOICES],
    fade: u64,
    status: Arc<Status>,
}

/// Ordinary thread: creates the connected control and render halves.
pub fn clip_channel(out_rate: u32) -> (ClipControl, ClipPlayer) {
    let (commands, command_rx) = RingBuffer::new(COMMANDS);
    // Each slot returns at most once per install, and installs need a
    // collected slot, so this ring cannot fill.
    let (returns_tx, returns) = RingBuffer::new(CLIP_SLOTS * 2);
    let status = Arc::new(Status::default());
    (
        ClipControl {
            commands,
            returns,
            slots: vec![Slot::Free; CLIP_SLOTS].into_boxed_slice(),
            next_generation: 1,
            budget: CLIP_BUDGET_BYTES,
            status: status.clone(),
        },
        ClipPlayer {
            commands: command_rx,
            returns: returns_tx,
            slots: (0..CLIP_SLOTS).map(|_| None).collect(),
            unloading: 0,
            voices: [None; CLIP_VOICES],
            fade: (FADE_SECONDS * out_rate as f64).round().max(1.0) as u64,
            status,
        },
    )
}

impl ClipControl {
    fn send(&mut self, command: Command) -> Result<(), String> {
        // A full ring hands the command back; any PCM in it is freed here.
        self.commands
            .push(command)
            .map_err(|_| "The clip player is not keeping up with commands.".to_string())
    }

    /// Why a clip of `samples` f32 samples cannot be installed now, if it
    /// cannot: no free slot, over the byte budget, or the command ring is
    /// busy (try again after the next render).
    pub fn refusal(&mut self, samples: usize) -> Option<Refusal> {
        self.collect();
        let bytes = samples.saturating_mul(4);
        if !self.slots.contains(&Slot::Free) {
            Some(Refusal::Slots)
        } else if self.loaded_bytes().saturating_add(bytes) > self.budget {
            Some(Refusal::Budget)
        } else if self.commands.slots() <= COMMAND_RESERVE {
            Some(Refusal::Busy)
        } else {
            None
        }
    }

    /// Whether a clip of `samples` f32 samples can be installed now.
    pub fn fits(&mut self, samples: usize) -> bool {
        self.refusal(samples).is_none()
    }

    /// Moves interleaved PCM (at the output rate) into a free slot.
    pub fn install(&mut self, pcm: Box<[f32]>, channels: u16) -> Result<ClipHandle, String> {
        if !(1..=2).contains(&channels)
            || pcm.is_empty()
            || !pcm.len().is_multiple_of(channels as usize)
        {
            return Err("Clips need 1 or 2 channels of whole frames.".into());
        }
        if let Some(refusal) = self.refusal(pcm.len()) {
            return Err(refusal.message().into());
        }
        let slot = self
            .slots
            .iter()
            .position(|s| *s == Slot::Free)
            .ok_or(Refusal::Slots.message())?;
        let generation = self.next_generation;
        let bytes = pcm.len() * 4;
        self.send(Command::Install {
            slot,
            generation,
            pcm,
            channels,
        })?;
        self.next_generation += 1;
        self.slots[slot] = Slot::Installed(generation, bytes);
        Ok(ClipHandle { slot, generation })
    }

    fn check(&self, handle: ClipHandle) -> Result<(), String> {
        match self.slots.get(handle.slot) {
            Some(Slot::Installed(g, _)) if *g == handle.generation => Ok(()),
            _ => Err("That clip is not loaded.".into()),
        }
    }

    /// Whether `handle` is installed (not unloading or stale).
    pub fn is_loaded(&self, handle: ClipHandle) -> bool {
        self.check(handle).is_ok()
    }

    /// PCM bytes held by installed clips and by buffers not yet handed back.
    pub fn loaded_bytes(&self) -> usize {
        self.slots
            .iter()
            .map(|s| match s {
                Slot::Free => 0,
                Slot::Installed(_, b) | Slot::Returning(b) => *b,
            })
            .sum()
    }

    /// Slots installed or still returning.
    pub fn slots_in_use(&self) -> usize {
        self.slots.iter().filter(|s| **s != Slot::Free).count()
    }

    /// Slots and PCM bytes unloaded but not yet handed back by the player
    /// (they come back after its next render).
    pub fn returning(&self) -> (usize, usize) {
        self.slots.iter().fold((0, 0), |(n, bytes), s| match s {
            Slot::Returning(b) => (n + 1, bytes + b),
            _ => (n, bytes),
        })
    }

    pub fn budget(&self) -> usize {
        self.budget
    }

    /// Change the PCM byte budget (clips already loaded stay loaded).
    pub fn set_budget(&mut self, bytes: usize) {
        self.budget = bytes;
    }

    /// Voices on the clip fade out; the buffer comes back through `collect`.
    pub fn unload(&mut self, handle: ClipHandle) -> Result<(), String> {
        self.check(handle)?;
        let Slot::Installed(_, bytes) = self.slots[handle.slot] else {
            unreachable!("checked above");
        };
        self.send(Command::Unload {
            slot: handle.slot,
            generation: handle.generation,
        })?;
        self.slots[handle.slot] = Slot::Returning(bytes);
        Ok(())
    }

    pub fn play(&mut self, request: PlayRequest) -> Result<(), String> {
        self.check(request.handle)?;
        if request.track >= TRACKS || request.start_frame >= request.end_frame {
            return Err("Clip play needs a valid track and a non-empty range.".into());
        }
        self.send(Command::Play(request))
    }

    pub fn stop(&mut self, key: u64, at_frame: u64) -> Result<(), String> {
        self.stop_over(key, at_frame, 0)
    }

    /// `stop`, fading out over `fade` frames (0: the usual fade).
    pub fn stop_over(&mut self, key: u64, at_frame: u64, fade: u64) -> Result<(), String> {
        self.send(Command::Stop {
            key,
            at: at_frame,
            fade,
        })
    }

    pub fn stop_all(&mut self, at_frame: u64) -> Result<(), String> {
        self.send(Command::StopAll { at: at_frame })
    }

    /// Frees buffers the player has returned; returns how many.
    pub fn collect(&mut self) -> usize {
        let mut freed = 0;
        while let Ok((slot, pcm)) = self.returns.pop() {
            drop(pcm);
            if let Some(state) = self.slots.get_mut(slot) {
                if matches!(state, Slot::Returning(_)) {
                    *state = Slot::Free;
                }
            }
            freed += 1;
        }
        freed
    }

    /// Voices sounding after the last render.
    pub fn active_voices(&self) -> usize {
        self.status.active.load(Ordering::Acquire)
    }

    /// Play requests refused because every voice was busy.
    pub fn dropped_plays(&self) -> u64 {
        self.status.dropped_plays.load(Ordering::Relaxed)
    }
}

impl ClipPlayer {
    fn give_back(&mut self, slot: usize, pcm: Box<[f32]>) {
        if let Err(rtrb::PushError::Full((_, pcm))) = self.returns.push((slot, pcm)) {
            // Unreachable by construction (see clip_channel); leaking beats
            // freeing on the audio thread.
            std::mem::forget(pcm);
        }
    }

    fn stop_voice(voice: &mut Voice, at: u64, fade: u64) {
        if at >= voice.end {
            return;
        }
        if at <= voice.start {
            // Not yet sounding: it never will.
            voice.end = voice.start;
            return;
        }
        let end = at + fade;
        if end < voice.end {
            voice.end = end;
            voice.fade_out = fade;
        }
    }

    fn apply(&mut self, command: Command, frame0: u64) {
        match command {
            Command::Install {
                slot,
                generation,
                pcm,
                channels,
            } => {
                let channels = channels.clamp(1, 2) as usize;
                if slot >= CLIP_SLOTS || self.slots[slot].is_some() {
                    return self.give_back(slot, pcm);
                }
                self.slots[slot] = Some(Clip {
                    frames: (pcm.len() / channels) as i64,
                    pcm,
                    channels,
                    generation,
                    unloading: false,
                });
            }
            Command::Unload { slot, generation } => {
                let Some(clip) = self.slots.get_mut(slot).and_then(Option::as_mut) else {
                    return;
                };
                if clip.generation != generation {
                    return;
                }
                if !clip.unloading {
                    clip.unloading = true;
                    self.unloading += 1;
                }
                for voice in self.voices.iter_mut().flatten() {
                    if voice.slot == slot {
                        Self::stop_voice(voice, frame0, self.fade);
                    }
                }
            }
            Command::Play(r) => {
                let Some(clip) = self.slots.get(r.handle.slot).and_then(Option::as_ref) else {
                    return;
                };
                if clip.generation != r.handle.generation
                    || clip.unloading
                    || r.track >= TRACKS
                    || r.start_frame >= r.end_frame
                {
                    return;
                }
                let file_end = r.origin_frame as i128 + clip.frames as i128;
                let voice = Voice {
                    key: r.key,
                    slot: r.handle.slot,
                    generation: r.handle.generation,
                    track: r.track,
                    origin: r.origin_frame,
                    start: r.start_frame,
                    end: r.end_frame,
                    shape: r.shape,
                    // Fade only where the voice cuts into the file.
                    fade_in: match r.fade_in {
                        _ if r.start_frame as i128 <= r.origin_frame as i128 => 0,
                        0 => self.fade,
                        frames => frames,
                    },
                    fade_out: if (r.end_frame as i128) < file_end {
                        self.fade
                    } else {
                        0
                    },
                };
                match self.voices.iter_mut().find(|v| v.is_none()) {
                    Some(free) => *free = Some(voice),
                    None => {
                        self.status.dropped_plays.fetch_add(1, Ordering::Relaxed);
                    }
                }
            }
            Command::Stop { key, at, fade } => {
                let fade = if fade == 0 { self.fade } else { fade };
                for voice in self.voices.iter_mut().flatten() {
                    if voice.key == key {
                        Self::stop_voice(voice, at.max(frame0), fade);
                    }
                }
            }
            Command::StopAll { at } => {
                for voice in self.voices.iter_mut().flatten() {
                    Self::stop_voice(voice, at.max(frame0), self.fade);
                }
            }
        }
    }

    /// Output callback. Writes `out[t][..frames]` for every track (zero where
    /// silent) covering output frames [frame0, frame0 + frames); `frames` is
    /// clamped to MAX_PULL. `used[t]` says whether any voice wrote to track t.
    pub fn render(
        &mut self,
        frame0: u64,
        frames: usize,
        out: &mut [[[f32; 2]; MAX_PULL]; TRACKS],
        used: &mut [bool; TRACKS],
    ) {
        let frames = frames.min(MAX_PULL);
        for (track, used) in out.iter_mut().zip(used.iter_mut()) {
            track[..frames].fill([0.0; 2]);
            *used = false;
        }
        while let Ok(command) = self.commands.pop() {
            self.apply(command, frame0);
        }
        let block_end = frame0 + frames as u64;
        let mut active = 0;
        for slot in self.voices.iter_mut() {
            let Some(voice) = slot else { continue };
            let clip = match self.slots.get(voice.slot).and_then(Option::as_ref) {
                Some(clip) if clip.generation == voice.generation => clip,
                _ => {
                    *slot = None;
                    continue;
                }
            };
            // Overlap of the voice range, the block and the file, as i128.
            let lo = (voice.start.max(frame0) as i128).max(voice.origin as i128);
            let hi =
                (voice.end.min(block_end) as i128).min(voice.origin as i128 + clip.frames as i128);
            let fade_in_end = voice.start as i128 + voice.fade_in as i128;
            let fade_out_start = voice.end as i128 - voice.fade_out as i128;
            let in_step = 1.0 / voice.fade_in.max(1) as f32;
            let out_step = 1.0 / voice.fade_out.max(1) as f32;
            let track = &mut out[voice.track];
            if lo < hi {
                used[voice.track] = true;
            }
            let shaped = !voice.shape.plain();
            for f in lo..hi {
                let p = (f - voice.origin as i128) as usize;
                let i = (f - frame0 as i128) as usize;
                let sample = if clip.channels == 2 {
                    [clip.pcm[2 * p], clip.pcm[2 * p + 1]]
                } else {
                    [clip.pcm[p]; 2]
                };
                let dst = &mut track[i];
                if !shaped && f >= fade_in_end && f < fade_out_start {
                    // Interior: an exact copy, no gain applied.
                    dst[0] += sample[0];
                    dst[1] += sample[1];
                } else {
                    let mut gain = if shaped { voice.shape.at(f as i64) } else { 1.0 };
                    if f < fade_in_end {
                        gain *= ((f - voice.start as i128) as f32 + 0.5) * in_step;
                    }
                    if f >= fade_out_start {
                        gain *= ((voice.end as i128 - 1 - f) as f32 + 0.5) * out_step;
                    }
                    dst[0] += sample[0] * gain;
                    dst[1] += sample[1] * gain;
                }
            }
            if voice.end <= block_end {
                *slot = None;
            } else {
                active += 1;
            }
        }
        let mut slot = 0;
        while self.unloading > 0 && slot < self.slots.len() {
            let unloading = self.slots[slot].as_ref().is_some_and(|c| c.unloading);
            if unloading
                && !self.voices.iter().flatten().any(|v| v.slot == slot)
                && self.returns.slots() > 0
            {
                if let Some(clip) = self.slots[slot].take() {
                    self.unloading -= 1;
                    self.give_back(slot, clip.pcm);
                }
            }
            slot += 1;
        }
        self.status.active.store(active, Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    type Out = Box<[[[f32; 2]; MAX_PULL]; TRACKS]>;

    fn out_buffers() -> Out {
        (0..TRACKS)
            .map(|_| [[0.0; 2]; MAX_PULL])
            .collect::<Vec<_>>()
            .into_boxed_slice()
            .try_into()
            .unwrap()
    }

    /// Renders [from, to) in pulls of `pull` frames; returns the first two
    /// tracks (the others, unused here, are checked silent).
    fn render_span(player: &mut ClipPlayer, from: u64, to: u64, pull: usize) -> [Vec<[f32; 2]>; 2] {
        let mut out = out_buffers();
        let mut used = [false; TRACKS];
        let mut tracks: [Vec<[f32; 2]>; TRACKS] = std::array::from_fn(|_| Vec::new());
        let mut f = from;
        while f < to {
            let n = pull.min((to - f) as usize);
            player.render(f, n, &mut out, &mut used);
            for t in 0..TRACKS {
                tracks[t].extend_from_slice(&out[t][..n]);
                if !used[t] {
                    assert!(out[t][..n].iter().all(|s| *s == [0.0, 0.0]));
                }
            }
            f += n as u64;
        }
        let [a, b, ..] = tracks;
        [a, b]
    }

    fn pcm(frames: usize, channels: usize, seed: f32) -> Box<[f32]> {
        (0..frames * channels)
            .map(|i| ((i as f32 + seed) * 0.618).sin() * 0.7 + 1e-3)
            .collect()
    }

    fn play(
        key: u64,
        handle: ClipHandle,
        track: usize,
        origin: i64,
        start: u64,
        end: u64,
    ) -> PlayRequest {
        PlayRequest {
            key,
            handle,
            track,
            origin_frame: origin,
            start_frame: start,
            end_frame: end,
            fade_in: 0,
            shape: Shape::default(),
        }
    }

    #[test]
    fn audio_input_clips_copy_the_interior_bit_exactly() {
        let (mut control, mut player) = clip_channel(48000);
        let stereo = pcm(3000, 2, 0.0);
        let mono = pcm(2000, 1, 7.0);
        let s = control.install(stereo.clone(), 2).unwrap();
        let m = control.install(mono.clone(), 1).unwrap();
        control.play(play(1, s, 0, 1000, 1000, 4000)).unwrap();
        control.play(play(2, m, 1, 500, 0, 9000)).unwrap();
        let [a, b] = render_span(&mut player, 0, 5000, 333);
        for f in 0..5000usize {
            let want = if (1000..4000).contains(&f) {
                [stereo[2 * (f - 1000)], stereo[2 * (f - 1000) + 1]]
            } else {
                [0.0, 0.0]
            };
            assert_eq!(
                a[f].map(f32::to_bits),
                want.map(f32::to_bits),
                "stereo frame {f}"
            );
            let want = if (500..2500).contains(&f) {
                [mono[f - 500]; 2]
            } else {
                [0.0, 0.0]
            };
            assert_eq!(
                b[f].map(f32::to_bits),
                want.map(f32::to_bits),
                "mono frame {f}"
            );
        }
        assert_eq!(
            control.active_voices(),
            1,
            "mono voice still owns 5000..9000"
        );
        render_span(&mut player, 5000, 9000, 512);
        assert_eq!(control.active_voices(), 0);
    }

    #[test]
    fn audio_input_clips_fade_only_where_a_voice_cuts_into_the_file() {
        let (mut control, mut player) = clip_channel(48000);
        let fade = 96usize;
        let data: Box<[f32]> = vec![0.5f32; 4000].into();
        let h = control.install(data, 1).unwrap();
        // Starts 1000 frames into the file and ends 1000 frames early.
        control.play(play(1, h, 0, 0, 1000, 3000)).unwrap();
        let [a, _] = render_span(&mut player, 0, 4000, 256);
        assert!(a[..1000].iter().all(|s| *s == [0.0, 0.0]));
        for j in 0..fade {
            let g = (j as f32 + 0.5) * (1.0 / fade as f32);
            assert_eq!(a[1000 + j][0], 0.5 * g, "fade-in {j}");
            assert_eq!(a[2999 - j][0], 0.5 * g, "fade-out {j}");
        }
        assert!(a[1000 + fade..3000 - fade].iter().all(|s| *s == [0.5, 0.5]));
        assert!(a[3000..].iter().all(|s| *s == [0.0, 0.0]));
        // A voice that starts before file sample 0 and runs past its end
        // needs no fade: the file's own edges are kept.
        control.play(play(2, h, 1, 5000, 4000, 12000)).unwrap();
        let [_, b] = render_span(&mut player, 4000, 12000, 256);
        assert!(b[..1000].iter().all(|s| *s == [0.0, 0.0]));
        assert_eq!(b[1000], [0.5, 0.5]);
        assert_eq!(b[4999], [0.5, 0.5]);
        assert_eq!(b[5000], [0.0, 0.0]);
    }

    #[test]
    fn audio_input_clips_one_voice_takes_over_from_another_at_full_level() {
        let (mut control, mut player) = clip_channel(48000);
        let h = control.install(vec![0.5f32; 20_000].into(), 1).unwrap();
        control.play(play(1, h, 0, 0, 0, 20_000)).unwrap();
        // The same sound going on under another end, then over a longer fade.
        control.stop(1, 1000).unwrap();
        control.play(play(2, h, 0, 0, 1000, 18_000)).unwrap();
        control.stop_over(2, 5000, 720).unwrap();
        control
            .play(PlayRequest {
                fade_in: 720,
                shape: Default::default(),
                ..play(3, h, 0, 0, 5000, 12_000)
            })
            .unwrap();
        let [a, _] = render_span(&mut player, 0, 12_100, 256);
        for (f, s) in a[..12_000 - 96].iter().enumerate() {
            assert!((s[0] - 0.5).abs() < 1e-6, "{f}: {}", s[0]);
        }
        assert_eq!(a[12_000], [0.0; 2]);
    }

    #[test]
    fn audio_input_clips_stop_ramps_out_and_frees_the_voice() {
        let (mut control, mut player) = clip_channel(48000);
        let h = control.install(vec![0.25f32; 20000].into(), 1).unwrap();
        control.play(play(7, h, 0, 0, 0, 20000)).unwrap();
        render_span(&mut player, 0, 1000, 500);
        assert_eq!(control.active_voices(), 1);
        control.stop(7, 1200).unwrap();
        control.stop(99, 0).unwrap(); // Unknown keys are ignored.
        let [a, _] = render_span(&mut player, 1000, 2000, 500);
        assert!(a[..200].iter().all(|s| *s == [0.25, 0.25]));
        for j in 0..96 {
            let g = (95 - j) as f32 + 0.5;
            assert_eq!(a[200 + j][0], 0.25 * (g * (1.0 / 96.0)), "ramp {j}");
        }
        assert!(a[296..].iter().all(|s| *s == [0.0, 0.0]));
        assert_eq!(control.active_voices(), 0);
        // A stop in the past ramps from the current block.
        control.play(play(8, h, 0, 0, 2000, 20000)).unwrap();
        control.play(play(9, h, 1, 0, 2000, 20000)).unwrap();
        render_span(&mut player, 2000, 2100, 100);
        control.stop_all(0).unwrap();
        let [a, b] = render_span(&mut player, 2100, 2300, 200);
        assert!(a[0][0] < 0.25 && a[0][0] > 0.24 && b[0][0] == a[0][0]);
        assert!(a[96..].iter().chain(&b[96..]).all(|s| *s == [0.0, 0.0]));
        assert_eq!(control.active_voices(), 0);
    }

    #[test]
    fn audio_input_clips_adjacent_voices_cover_each_frame_once() {
        let (mut control, mut player) = clip_channel(44100);
        let first = pcm(500, 2, 1.0);
        let second = pcm(700, 2, 2.0);
        let a = control.install(first.clone(), 2).unwrap();
        let b = control.install(second.clone(), 2).unwrap();
        control.play(play(1, a, 0, 1000, 1000, 1500)).unwrap();
        control.play(play(2, b, 0, 1500, 1500, 2200)).unwrap();
        let [t, _] = render_span(&mut player, 900, 2300, 128);
        let joined: Vec<[f32; 2]> = first
            .chunks(2)
            .chain(second.chunks(2))
            .map(|c| [c[0], c[1]])
            .collect();
        assert!(t[..100].iter().all(|s| *s == [0.0, 0.0]));
        assert_eq!(&t[100..1300], &joined[..]);
        assert!(t[1300..].iter().all(|s| *s == [0.0, 0.0]));
    }

    #[test]
    fn audio_input_clips_unload_returns_the_buffer_to_control() {
        let (mut control, mut player) = clip_channel(48000);
        let mut handles = Vec::new();
        for i in 0..CLIP_SLOTS {
            if !control.fits(10) {
                // The command ring keeps room for plays: a render drains it.
                assert_eq!(control.refusal(10), Some(Refusal::Busy));
                render_span(&mut player, 0, 1, 1);
            }
            handles.push(control.install(pcm(10, 1, i as f32), 1).unwrap());
        }
        render_span(&mut player, 0, 1, 1);
        assert_eq!(control.refusal(10), Some(Refusal::Slots));
        assert!(control.install(pcm(10, 1, 0.0), 1).is_err(), "slots full");
        assert_eq!(control.slots_in_use(), CLIP_SLOTS);
        assert_eq!(control.loaded_bytes(), CLIP_SLOTS * 40);
        assert!(
            control.install(pcm(3, 2, 0.0)[..5].into(), 2).is_err(),
            "ragged"
        );
        let h = control.install(vec![1.0f32; 1].into(), 3).unwrap_err();
        assert!(h.contains("channels"));
        // Unload while a voice plays: it fades, then the buffer comes back.
        let long = handles[0];
        control.unload(long).unwrap();
        control.unload(handles[1]).unwrap();
        assert!(control.unload(long).is_err(), "already unloading");
        assert!(control.play(play(1, long, 0, 0, 0, 10)).is_err());
        render_span(&mut player, 0, 64, 64);
        assert_eq!(control.collect(), 2);
        assert_eq!(control.slots_in_use(), CLIP_SLOTS - 2);
        let again = control.install(vec![0.5f32; 48000].into(), 1).unwrap();
        assert_eq!(again.slot, 0);
        assert_ne!(again.generation, long.generation);
        control.play(play(1, again, 0, 0, 0, 48000)).unwrap();
        render_span(&mut player, 0, 1000, 500);
        control.unload(again).unwrap();
        let [a, _] = render_span(&mut player, 1000, 1200, 200);
        assert!(
            a[0][0] < 0.5 && a[95][0] > 0.0 && a[96][0] == 0.0,
            "faded, not cut"
        );
        assert_eq!(control.collect(), 1);
        assert_eq!(control.active_voices(), 0);
        // Stale handles are refused on both sides.
        assert!(control.play(play(1, long, 0, 0, 0, 10)).is_err());
    }

    #[test]
    fn audio_input_clips_hold_a_byte_budget_and_give_it_back() {
        let (mut control, mut player) = clip_channel(48000);
        control.set_budget(4000 * 4);
        assert_eq!(control.budget(), 16000);
        let a = control.install(vec![0.1f32; 3000].into(), 1).unwrap();
        assert_eq!(control.loaded_bytes(), 12000);
        assert_eq!(control.refusal(1001), Some(Refusal::Budget));
        let err = control.install(vec![0.1f32; 1001].into(), 1).unwrap_err();
        assert!(err.contains("budget"), "{err}");
        let b = control.install(vec![0.2f32; 1000].into(), 1).unwrap();
        assert!(control.is_loaded(a) && control.is_loaded(b));
        // Unloaded bytes count until the player hands the buffer back.
        control.unload(a).unwrap();
        assert!(!control.is_loaded(a));
        assert_eq!(control.loaded_bytes(), 16000);
        render_span(&mut player, 0, 64, 64);
        assert_eq!(control.collect(), 1);
        assert_eq!(control.loaded_bytes(), 4000);
        assert!(control.fits(3000));
        control.unload(b).unwrap();
        render_span(&mut player, 64, 128, 64);
        control.collect();
        assert_eq!((control.loaded_bytes(), control.slots_in_use()), (0, 0));
    }
}
