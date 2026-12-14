//! Exercises the actual shared runtime in native and WebAssembly builds. The
//! program is test input, not a second renderer or a production browser adapter.
use crate::*;
use note_dsp::{
    piano::{Bindings, Key, PreparedSample, SampleToken},
    sample::Pcm as Sample,
    strip::Field,
    VoiceParams,
};
static LIVE: AtomicU32 = AtomicU32::new(0);
/// The probe state's first meter field: fields before it are fixed (13..=18
/// are unused since meters moved after them); each mixer strip (every track,
/// then the master) holds its peak then its rms from here, so a track
/// capacity change only lengthens the state.
pub const STATE_METERS: usize = 24;
pub const STATE: usize = STATE_METERS + 2 * (TRACKS as usize + 1);
pub struct Probe {
    renderer: Renderer,
    port: Port,
    channels: usize,
    stage: usize,
    rate: u32,
    source_mask: u32,
    tokens: [SampleToken; 2],
    output: Box<[f32]>,
    capture: Box<[f32]>,
    state: [f64; STATE],
}
impl Probe {
    pub fn new(rate: u32, channels: usize) -> Result<Self, String> {
        Self::with_sources(rate, channels, 0x1ff)
    }
    pub fn with_sources(rate: u32, channels: usize, source_mask: u32) -> Result<Self, String> {
        if !(1..=6).contains(&channels) {
            return Err("Invalid probe channels".into());
        }
        if source_mask == 0 || source_mask & !0x1ff != 0 {
            return Err("Invalid probe source mask".into());
        }
        let (renderer, mut port) = Renderer::new(rate, |count| {
            let mut state = 0x14722ab_u64;
            Ok((0..count)
                .map(|_| {
                    let mut b = [0u8; 8];
                    for byte in &mut b {
                        state ^= state << 13;
                        state ^= state >> 7;
                        state ^= state << 17;
                        *byte = state as u8;
                    }
                    (u64::from_le_bytes(b) >> 11) as f64 * (1.0 / 9007199254740992.0)
                })
                .collect())
        })?;
        let tokens = [
            port.commands.reserve_piano_sample().unwrap(),
            port.commands.reserve_piano_sample().unwrap(),
        ];
        for (token, layer) in tokens.into_iter().zip([7, 11]) {
            port.commands
                .publish_piano_sample(PreparedSample {
                    token,
                    key: Key { root: 60, layer },
                    pcm: Sample::new(
                        rate as f64,
                        (0..4096)
                            .map(|i| ((i * 17 % 193) as f32 - 96.0) / 512.0)
                            .collect::<Vec<_>>()
                            .into_boxed_slice(),
                        Some(
                            (0..4096)
                                .map(|i| ((i * 11 % 137) as f32 - 68.0) / 512.0)
                                .collect::<Vec<_>>()
                                .into_boxed_slice(),
                        ),
                    )
                    .map_err(|e| e.to_string())?,
                })
                .map_err(|e| e.error.to_string())?;
        }
        for code in 0..9 {
            if source_mask & (1 << code) == 0 {
                continue;
            }
            let params = VoiceParams {
                midi: 60.0,
                velocity: 0.6,
                start_time: 0.012,
                ..Default::default()
            };
            // Tracks 0 and 1, then the backing bus (destination TRACKS).
            let destination = [0, 1, TRACKS as usize][code as usize % 3];
            let control = match code {
                0 => Control::Start {
                    params,
                    destination,
                },
                6 => Control::StartOrgan {
                    params,
                    destination,
                    options: Default::default(),
                },
                7 | 8 => Control::StartPendingPiano {
                    params,
                    destination,
                    instrument: Instrument::from_code(code).unwrap(),
                },
                _ => Control::StartInstrument {
                    params,
                    destination,
                    instrument: Instrument::from_code(code).unwrap(),
                },
            };
            let token = VoiceToken {
                slot: code + 1,
                generation: 1,
            };
            port.commands.push(Message { token, control }).unwrap();
            if code >= 7 {
                port.commands
                    .push(Message {
                        token,
                        control: Control::AttachPiano {
                            bindings: Bindings(tokens.map(Some)),
                            semitones: 0.0,
                        },
                    })
                    .unwrap();
            }
        }
        port.shared.monitor_enabled.store(true, Ordering::Release);
        port.shared.meters_requested.store(true, Ordering::Release);
        Ok(Self {
            renderer,
            port,
            channels,
            stage: 0,
            rate,
            source_mask,
            tokens,
            output: vec![0.0; BLOCK * channels].into_boxed_slice(),
            capture: vec![0.0; BLOCK * 2].into_boxed_slice(),
            state: [0.0; STATE],
        })
    }
    pub fn pull(&mut self, frames: usize) -> u32 {
        if frames == 0 || frames > BLOCK {
            return 8;
        }
        if self.stage == 0 && self.state[0] >= self.rate as f64 * 0.08 {
            self.port
                .commands
                .mixer(MixerControl::Strip {
                    strip: 0,
                    field: Field::Low,
                    value: 6.0,
                })
                .unwrap();
            self.port
                .commands
                .mixer(MixerControl::Sound {
                    volume: 0.4,
                    reverb: 0.7,
                })
                .unwrap();
            self.stage = 1;
        }
        if self.stage == 1 && self.state[0] >= self.rate as f64 * 0.10 {
            self.port
                .shared
                .monitor_enabled
                .store(false, Ordering::Release);
            self.stage = 2;
        }
        if self.stage == 2 && self.state[0] >= self.rate as f64 * 0.14 {
            self.port
                .shared
                .monitor_enabled
                .store(true, Ordering::Release);
            self.stage = 3;
        }
        if self.stage == 3 && self.state[0] >= self.rate as f64 * 0.18 {
            for slot in 1..=9 {
                if self.source_mask & (1 << (slot - 1)) == 0 {
                    continue;
                }
                self.port
                    .commands
                    .push(Message {
                        token: VoiceToken {
                            slot,
                            generation: 1,
                        },
                        control: Control::Render(RenderCommand::Disconnect),
                    })
                    .unwrap();
            }
            self.stage = 4;
        }
        if self.stage == 4 && self.state[0] >= self.rate as f64 * 0.19 {
            for token in self.tokens {
                self.port.commands.retire_piano_sample(token).unwrap();
            }
            self.stage = 5;
        }
        self.renderer
            .output_to_device(&mut self.output[..frames * self.channels], self.channels);
        let fault = self.port.shared.fault.load(Ordering::Acquire);
        if fault != 0 {
            return fault;
        }
        let Ok(pcm) = self.port.capture.pop() else {
            return 20;
        };
        if pcm.len != frames {
            return 20;
        }
        for i in 0..frames {
            self.capture[i * 2] = pcm.left[i];
            self.capture[i * 2 + 1] = pcm.right[i];
        }
        while let Ok(ack) = self.port.acknowledgments.pop() {
            self.state[8] += 1.0;
            match ack {
                Ack::Retired(_) => self.state[22] += 1.0,
                Ack::SourceEnded { .. } => self.state[21] += 1.0,
                _ => {}
            }
        }
        while self.port.take_returned_piano_sample().is_some() {
            self.state[9] += 1.0;
        }
        self.state[0] = self.port.shared.frame.load(Ordering::Acquire) as f64;
        self.state[1] = self.port.shared.callbacks.load(Ordering::Acquire) as f64;
        self.state[2] = self.port.shared.active.load(Ordering::Acquire) as f64;
        self.state[3] = self.port.shared.mixer_tail_frames.load(Ordering::Acquire) as f64;
        self.state[4] = self.port.shared.device_nonzero.load(Ordering::Acquire) as f64;
        self.state[5] = self.port.shared.late_starts.load(Ordering::Acquire) as f64;
        self.state[6] = fault as f64;
        self.state[7] = self.port.commands.piano_sample_credits() as f64;
        self.state[10] = pcm.frame as f64;
        self.state[11] = pcm.len as f64;
        if let Some(m) = pcm.meters {
            self.state[12] = m.frame as f64;
            for (i, r) in m.strips.iter().enumerate() {
                self.state[STATE_METERS + i * 2] = r.peak;
                self.state[STATE_METERS + i * 2 + 1] = r.rms;
            }
        }
        self.state[19] = self
            .port
            .shared
            .rhodes_output_value(VoiceToken {
                slot: 6,
                generation: 1,
            })
            .unwrap_or(0.0) as f64;
        self.state[20] = self.port.shared.click_active.load(Ordering::Acquire) as f64;
        self.state[23] += 1.0;

        0
    }
    pub fn output(&self) -> &[f32] {
        &self.output
    }
    pub fn capture(&self) -> &[f32] {
        &self.capture
    }
    pub fn state(&self) -> &[f64; STATE] {
        &self.state
    }
}
#[no_mangle]
pub extern "C" fn note_render_probe_version() -> u32 {
    3
}
/// The probe state's length in f64s ([`STATE`]).
#[no_mangle]
pub extern "C" fn note_render_probe_state_len() -> u32 {
    STATE as u32
}
#[no_mangle]
pub extern "C" fn note_render_probe_live() -> u32 {
    LIVE.load(Ordering::Relaxed)
}
#[no_mangle]
pub extern "C" fn note_render_probe_new(rate: u32, channels: u32) -> *mut Probe {
    note_render_probe_new_mask(rate, channels, 0x1ff)
}
#[no_mangle]
pub extern "C" fn note_render_probe_new_mask(
    rate: u32,
    channels: u32,
    source_mask: u32,
) -> *mut Probe {
    match Probe::with_sources(rate, channels as usize, source_mask) {
        Ok(p) => {
            LIVE.fetch_add(1, Ordering::Relaxed);
            Box::into_raw(Box::new(p))
        }
        Err(_) => std::ptr::null_mut(),
    }
}
/// # Safety
/// Live exclusively owned probe, no overlapping views or calls.
#[no_mangle]
pub unsafe extern "C" fn note_render_probe_pull(h: *mut Probe, frames: u32) -> u32 {
    (*h).pull(frames as usize)
}
/// # Safety
/// Live probe. Output view is borrowed until the next pull/free.
#[no_mangle]
pub unsafe extern "C" fn note_render_probe_output(h: *mut Probe) -> *const f32 {
    (*h).output.as_ptr()
}
/// # Safety
/// Live probe. Capture view is borrowed until the next pull/free.
#[no_mangle]
pub unsafe extern "C" fn note_render_probe_capture(h: *mut Probe) -> *const f32 {
    (*h).capture.as_ptr()
}
/// # Safety
/// Live probe. Exactly STATE f64s, borrowed until the next pull/free.
#[no_mangle]
pub unsafe extern "C" fn note_render_probe_state(h: *mut Probe) -> *const f64 {
    (*h).state.as_ptr()
}
/// # Safety
/// Live exclusively owned probe, freed once after all views are released.
#[no_mangle]
pub unsafe extern "C" fn note_render_probe_free(h: *mut Probe) {
    if !h.is_null() {
        drop(Box::from_raw(h));
        LIVE.fetch_sub(1, Ordering::Relaxed);
    }
}
