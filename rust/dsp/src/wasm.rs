//! Scalar boundary for an isolated host. Handles are created/freed once; their
//! buffers never move or grow. The portable engine remains the sole DSP code.
//!
//! Pointer contract: callers pass a live handle returned by `note_glass_new`,
//! free it exactly once, and never use returned buffers after freeing it. A
//! handle belongs to one host thread; calls must not overlap.

use super::instrument::{Instrument, InstrumentProfile};
use super::{Command, Error, GlassEngine, GlassParams, GlassProfile, RenderCommand, VoiceId};

const BUFFER_FRAMES: usize = 2048;
const VOICES: usize = 64;
const INVALID_LENGTH: u32 = 8;
const INVALID_COMMAND: u32 = 9;
const INVALID_CLOCK: u32 = 10;
const MAX_SAFE_FRAME: f64 = 9_007_199_254_740_991.0;

pub struct Host {
    engine: GlassEngine<VOICES>,
    left: [f32; BUFFER_FRAMES],
    right: [f32; BUFFER_FRAMES],
    begun: bool,
    piano_upload: Option<PianoUpload>,
}

struct PianoUpload {
    key: crate::piano::Key,
    rate: f64,
    frames: usize,
    channels: usize,
    data: Box<[f32]>,
    prepared: bool,
}
/// # Safety
/// Live exclusive host, before any rendering or voice admission. Returned
/// upload views are scratch storage and must not be retained after a new begin.
#[no_mangle]
pub unsafe extern "C" fn note_piano_sample_begin(
    host: *mut Host,
    root: u32,
    layer: u32,
    rate: f64,
    frames: u32,
    channels: u32,
) -> u32 {
    let h = &mut *host;
    if h.engine.frame() != 0 || h.engine.active_voices() != 0 {
        return 12;
    }
    if root > 255
        || layer > 255
        || frames == 0
        || frames as usize > crate::sample::MAX_FRAMES
        || !(1..=2).contains(&channels)
        || !rate.is_finite()
        || !(8000.0..=384000.0).contains(&rate)
    {
        return 2;
    }
    let key = crate::piano::Key {
        root: root as u8,
        layer: layer as u8,
    };
    if !key.valid() || h.piano_upload.as_ref().is_some_and(|p| !p.prepared) {
        return 2;
    }
    h.piano_upload = Some(PianoUpload {
        key,
        rate,
        frames: frames as usize,
        channels: channels as usize,
        data: vec![0.0; frames as usize * channels as usize].into_boxed_slice(),
        prepared: false,
    });
    0
}
/// # Safety
/// Live exclusive host; planar upload is writable before preparation.
#[no_mangle]
pub unsafe extern "C" fn note_piano_sample_upload(host: *mut Host) -> *mut f32 {
    (*host)
        .piano_upload
        .as_mut()
        .map_or(std::ptr::null_mut(), |p| p.data.as_mut_ptr())
}
/// # Safety
/// Live exclusive host before the clock starts; copies immutable PCM once.
#[no_mangle]
pub unsafe extern "C" fn note_piano_sample_prepare(host: *mut Host) -> u32 {
    let h = &mut *host;
    let Some(p) = &mut h.piano_upload else {
        return 2;
    };
    if p.prepared {
        return 2;
    }
    if h.engine.frame() != 0 || h.engine.active_voices() != 0 {
        return 12;
    }
    let left = p.data[..p.frames].to_vec().into_boxed_slice();
    let right = (p.channels == 2).then(|| p.data[p.frames..].to_vec().into_boxed_slice());
    let pcm = match crate::sample::Pcm::new(p.rate, left, right) {
        Ok(pcm) => pcm,
        Err(e) => return status(Err(e)),
    };
    let result = h.engine.prepare_piano_sample(p.key, pcm);
    if result.is_ok() {
        p.prepared = true;
    }
    status(result)
}
/// # Safety
/// Live exclusive host, outside the sample callback. Cancels only scratch
/// loading; a previously prepared resource remains owned by the render bank.
#[no_mangle]
pub unsafe extern "C" fn note_piano_sample_cancel(host: *mut Host) {
    (*host).piano_upload = None;
}

fn status(result: Result<(), Error>) -> u32 {
    match result {
        Ok(()) => 0,
        Err(Error::InvalidSampleRate) => 1,
        Err(Error::InvalidParameter) => 2,
        Err(Error::StartInPast) => 3,
        Err(Error::DuplicateVoice) => 4,
        Err(Error::Capacity) => 5,
        Err(Error::UnknownVoice) => 6,
        Err(Error::UnequalChannels) => 7,
        Err(Error::NotPrepared) => 11,
        Err(Error::PreparationAfterStart) => 12,
    }
}

#[no_mangle]
pub extern "C" fn note_glass_abi_version() -> u32 {
    1
}
/// The existing host, buffer and effect ABI is retained. These additions select
/// the portable instrument without introducing another renderer or handle owner.
#[no_mangle]
pub extern "C" fn note_instrument_abi_version() -> u32 {
    1
}
/// # Safety
/// Live exclusively owned host, called before its rendering clock advances.
#[no_mangle]
pub unsafe extern "C" fn note_instrument_prepare(host: *mut Host) -> u32 {
    status((*host).engine.prepare_ice())
}
/// # Safety
/// Live exclusive host, before its rendering clock advances.
#[no_mangle]
pub unsafe extern "C" fn note_organ_prepare(host: *mut Host) -> u32 {
    status((*host).engine.prepare_organ())
}
/// # Safety
/// Live exclusive host before rendering or voice construction. Capacity <= 64.
#[no_mangle]
pub unsafe extern "C" fn note_organ_prepare_destinations(host: *mut Host, count: u32) -> u32 {
    if count > 64 {
        return 2;
    }
    status((*host).engine.prepare_organ_destinations(count as usize))
}
/// # Safety
/// Live exclusive host following this module's clock contract.
#[no_mangle]
pub unsafe extern "C" fn note_organ_speed(host: *mut Host, speed: u32) -> u32 {
    let Some(speed) = crate::organ_cabinet::Speed::from_code(speed) else {
        return 2;
    };
    status((*host).engine.command(Command::OrganSpeed { speed }))
}
/// # Safety
/// Live exclusive host following this module's clock contract.
#[no_mangle]
pub unsafe extern "C" fn note_organ_chorus(host: *mut Host, chorus: u32) -> u32 {
    let Some(chorus) = crate::organ_cabinet::Chorus::from_code(chorus) else {
        return 2;
    };
    status((*host).engine.command(Command::OrganChorus { chorus }))
}
/// Explicit destination-ledger percussion decision; this renders the dry voice.
/// # Safety
/// Live exclusive host following this module's buffer and clock contract.
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn note_organ_start(
    host: *mut Host,
    id: u32,
    midi: f64,
    velocity: f64,
    start: f64,
    brightness: f64,
    volume: f64,
    registration: u32,
    percussion: u32,
    destination: u32,
) -> u32 {
    let h = &mut *host;
    if !h.begun {
        return INVALID_CLOCK;
    }
    let Some(registration) = crate::organ::Registration::from_code(registration) else {
        return 2;
    };
    if percussion > 1 {
        return 2;
    }
    status(h.engine.command(Command::StartOrgan {
        id: VoiceId(id),
        params: GlassParams {
            midi,
            velocity,
            start_time: start,
            brightness,
            volume,
            ..GlassParams::default()
        },
        options: crate::organ::Options {
            registration,
            percussion: percussion == 1,
        },
        destination: (destination != u32::MAX).then_some(destination as usize),
    }))
}
/// Isolated deterministic comparison preparation, never the production entropy adapter.
/// # Safety
/// Live exclusively owned host, before its clock begins.
#[no_mangle]
pub unsafe extern "C" fn note_instrument_prepare_rhodes_test_seed(host: *mut Host) -> u32 {
    let mut seed = 127u32;
    let noise = (0..((*host).engine.sample_rate() * 0.06).floor() as usize)
        .map(|_| {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            seed as f64 / 4294967296.0
        })
        .collect::<Vec<_>>();
    status((*host).engine.prepare_rhodes(&noise))
}
/// # Safety
/// Live host following the scalar boundary ownership contract.
#[no_mangle]
pub unsafe extern "C" fn note_rhodes_output_value(host: *const Host, id: u32) -> f64 {
    (*host)
        .engine
        .rhodes_output_value(VoiceId(id))
        .map_or(f64::NAN, f64::from)
}
#[no_mangle]
pub extern "C" fn note_instrument_profile(
    kind: u32,
    rate: f64,
    midi: f64,
    velocity: f64,
    release: f64,
    field: u32,
) -> f64 {
    let Some(kind) = Instrument::from_code(kind) else {
        return f64::NAN;
    };
    let Ok(profile) = InstrumentProfile::new(
        kind,
        rate,
        GlassParams {
            midi,
            velocity,
            release,
            ..GlassParams::default()
        },
    ) else {
        return f64::NAN;
    };
    match field {
        0 => profile.attack,
        1 => profile.level,
        2 => profile.release,
        3 => profile.mode_mask as f64,
        _ => f64::NAN,
    }
}
/// # Safety
/// `host` follows the module's live-handle contract.
#[no_mangle]
#[allow(clippy::too_many_arguments)] // Stable scalar boundary; native uses typed Command.
pub unsafe extern "C" fn note_instrument_start(
    host: *mut Host,
    id: u32,
    kind: u32,
    midi: f64,
    velocity: f64,
    start: f64,
    release: f64,
    brightness: f64,
    volume: f64,
) -> u32 {
    note_instrument_start_with_attack(
        host, id, kind, midi, velocity, start, release, brightness, volume, 0.016,
    )
}
/// # Safety
/// Live exclusive begun host. Immutable sample storage is prepared beforehand;
/// the logical voice remains silent until an explicit source attachment.
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn note_piano_pending_start(
    host: *mut Host,
    id: u32,
    kind: u32,
    midi: f64,
    velocity: f64,
    start: f64,
    release: f64,
    brightness: f64,
    volume: f64,
) -> u32 {
    let h = &mut *host;
    if !h.begun {
        return INVALID_CLOCK;
    }
    let Some(instrument) = Instrument::from_code(kind) else {
        return 2;
    };
    status(h.engine.command(Command::StartPendingPiano {
        id: VoiceId(id),
        instrument,
        params: GlassParams {
            midi,
            velocity,
            start_time: start,
            release,
            brightness,
            volume,
            attack: 0.016,
        },
    }))
}
/// # Safety
/// Live exclusive begun host. Binds the cached ready pair at the current frame;
/// released/cleaned voices intentionally remain silent.
#[no_mangle]
pub unsafe extern "C" fn note_piano_attach_cached(host: *mut Host, id: u32) -> u32 {
    let h = &mut *host;
    if !h.begun {
        return INVALID_CLOCK;
    }
    status(
        h.engine
            .attach_cached_piano_sources(VoiceId(id))
            .map(|_| ()),
    )
}
/// Existing scalar start plus the instrument's variable attack setting.
/// # Safety
/// `host` follows the module's live-handle contract.
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn note_instrument_start_with_attack(
    host: *mut Host,
    id: u32,
    kind: u32,
    midi: f64,
    velocity: f64,
    start: f64,
    release: f64,
    brightness: f64,
    volume: f64,
    attack: f64,
) -> u32 {
    let host = &mut *host;
    if !host.begun {
        return INVALID_CLOCK;
    }
    let Some(instrument) = Instrument::from_code(kind) else {
        return 2;
    };
    status(host.engine.command(Command::StartInstrument {
        id: VoiceId(id),
        instrument,
        params: GlassParams {
            midi,
            velocity,
            start_time: start,
            release,
            brightness,
            volume,
            attack,
        },
    }))
}
/// Existing state bits plus 8 = first source ended. The host delivers the
/// corresponding onended -> logical Clean; this observation never frees a slot.
/// # Safety
/// `host` follows the module's live-handle contract.
#[no_mangle]
pub unsafe extern "C" fn note_instrument_voice_state(host: *const Host, id: u32) -> u32 {
    note_glass_voice_state(host, id)
        | (*host)
            .engine
            .state(VoiceId(id))
            .map_or(0, |state| u32::from(state.source_ended) << 3)
}

/// Shared construction fields: attack, level, release, original mode mask.
/// Invalid inputs/fields return NaN; no allocation or retained state.
#[no_mangle]
pub extern "C" fn note_glass_profile(
    rate: f64,
    midi: f64,
    velocity: f64,
    release: f64,
    field: u32,
) -> f64 {
    let Ok(profile) = GlassProfile::new(rate, midi, velocity, release) else {
        return f64::NAN;
    };
    match field {
        0 => profile.attack,
        1 => profile.level,
        2 => profile.release,
        3 => profile.mode_mask as f64,
        _ => f64::NAN,
    }
}

/// Render effects: 0=envelope(at,held,duration), 1=detune(mode,cents,at,tau),
/// 2=volume(value,at,tau), 3=source stop(mode,at), 4=source clean(mode), 5=disconnect.
/// # Safety
/// `host` follows the module's live-handle contract.
#[no_mangle]
pub unsafe extern "C" fn note_glass_effect(
    host: *mut Host,
    id: u32,
    opcode: u32,
    a: f64,
    b: f64,
    c: f64,
    d: f64,
) -> u32 {
    let host = &mut *host;
    if !host.begun {
        return INVALID_CLOCK;
    }
    if matches!(opcode, 1 | 3 | 4)
        && (!a.is_finite()
            || !(0.0..super::instrument::MAX_SOURCES as f64).contains(&a)
            || a.fract() != 0.0)
    {
        return 2;
    }
    let command = match opcode {
        6 => RenderCommand::ExponentialEnvelope {
            at: a,
            held: b,
            duration: c,
        },
        0 => RenderCommand::Envelope {
            at: a,
            held: b,
            duration: c,
        },
        1 => RenderCommand::Detune {
            mode: a as usize,
            cents: b,
            requested_at: c,
            tau: d,
        },
        2 => RenderCommand::Volume {
            value: a,
            requested_at: b,
            tau: c,
        },
        3 => RenderCommand::StopMode {
            mode: a as usize,
            at: b,
        },
        4 => RenderCommand::CleanMode { mode: a as usize },
        5 => RenderCommand::Disconnect,
        _ => return INVALID_COMMAND,
    };
    status(host.engine.render_command(VoiceId(id), command))
}

/// # Safety
/// `host` follows the module's live-handle contract.
#[no_mangle]
pub unsafe extern "C" fn note_glass_stop_at(host: *mut Host, id: u32, requested_time: f64) -> u32 {
    let host = &mut *host;
    if !host.begun {
        return INVALID_CLOCK;
    }
    status(host.engine.stop_at(VoiceId(id), requested_time))
}

/// State bits: 1=known, 2=released, 4=rendering resource reclaimed. Logical
/// SuiteVoice.ended remains separate and is not inferred from these bits.
/// # Safety
/// `host` follows the module's live-handle contract.
#[no_mangle]
pub unsafe extern "C" fn note_glass_voice_state(host: *const Host, id: u32) -> u32 {
    (*host).engine.state(VoiceId(id)).map_or(0, |state| {
        1 | (u32::from(state.released) << 1) | (u32::from(state.ended) << 2)
    })
}

#[no_mangle]
pub extern "C" fn note_glass_new(sample_rate: f64) -> *mut Host {
    let Ok(engine) = GlassEngine::new(sample_rate) else {
        return std::ptr::null_mut();
    };
    Box::into_raw(Box::new(Host {
        engine,
        left: [0.0; BUFFER_FRAMES],
        right: [0.0; BUFFER_FRAMES],
        begun: false,
        piano_upload: None,
    }))
}

/// # Safety
/// `host` follows the module's live-handle contract, or is null.
#[no_mangle]
pub unsafe extern "C" fn note_glass_free(host: *mut Host) {
    if !host.is_null() {
        drop(Box::from_raw(host));
    }
}

/// Anchor once, before any command/render call, to the host's actual audio frame.
/// # Safety
/// `host` follows the module's live-handle contract.
#[no_mangle]
pub unsafe extern "C" fn note_glass_begin(host: *mut Host, frame: f64) -> u32 {
    let host = &mut *host;
    if host.begun
        || !frame.is_finite()
        || !(0.0..=MAX_SAFE_FRAME).contains(&frame)
        || frame.fract() != 0.0
    {
        return INVALID_CLOCK;
    }
    host.engine.frame = frame as u64;
    host.begun = true;
    0
}

/// # Safety
/// `host` follows the module's live-handle contract.
#[no_mangle]
pub unsafe extern "C" fn note_glass_frame(host: *const Host) -> f64 {
    (*host).engine.frame() as f64
}

/// Explicit suspension boundary only, bounded by the host's processing batch.
/// # Safety
/// `host` follows the module's live-handle contract.
#[no_mangle]
pub unsafe extern "C" fn note_glass_resume_suspended(
    host: *mut Host,
    frame: f64,
    maximum_gap_frames: u32,
) -> u32 {
    let host = &mut *host;
    if !host.begun
        || !frame.is_finite()
        || !(0.0..=MAX_SAFE_FRAME).contains(&frame)
        || frame.fract() != 0.0
    {
        return INVALID_CLOCK;
    }
    match host
        .engine
        .resume_suspended_frame(frame as u64, maximum_gap_frames as u64)
    {
        Ok(()) => 0,
        Err(_) => INVALID_CLOCK,
    }
}

#[no_mangle]
pub extern "C" fn note_glass_buffer_frames() -> u32 {
    BUFFER_FRAMES as u32
}

/// # Safety
/// `host` follows the module's live-handle contract.
#[no_mangle]
pub unsafe extern "C" fn note_glass_left(host: *const Host) -> *const f32 {
    (*host).left.as_ptr()
}

/// # Safety
/// `host` follows the module's live-handle contract.
#[no_mangle]
pub unsafe extern "C" fn note_glass_right(host: *const Host) -> *const f32 {
    (*host).right.as_ptr()
}

/// Opcode: 0=start, 1=release, 2=stop, 3=bend, 4=volume, 5=clean.
/// Start carries MIDI, velocity, onset seconds, release, brightness and volume.
/// Release uses `a` as seconds; `b=1` instead requests the engine's current time.
/// # Safety
/// `host` follows the module's live-handle contract.
#[no_mangle]
#[allow(clippy::too_many_arguments)] // Stable scalar ABI; the native API uses Command.
pub unsafe extern "C" fn note_glass_command(
    host: *mut Host,
    opcode: u32,
    id: u32,
    a: f64,
    b: f64,
    c: f64,
    d: f64,
    e: f64,
    f: f64,
) -> u32 {
    let host = &mut *host;
    if !host.begun {
        return INVALID_CLOCK;
    }
    let id = VoiceId(id);
    let command = match opcode {
        0 => Command::Start {
            id,
            params: GlassParams {
                midi: a,
                velocity: b,
                start_time: c,
                release: d,
                brightness: e,
                volume: f,
                attack: 0.016,
            },
        },
        1 if b == 0.0 || b == 1.0 => Command::Release {
            id,
            at: if b == 1.0 { None } else { Some(a) },
        },
        2 => Command::Stop { id },
        3 => Command::PitchBend { id, semitones: a },
        4 => Command::Volume { id, value: a },
        5 => Command::Clean { id },
        _ => return INVALID_COMMAND,
    };
    status(host.engine.command(command))
}

/// Render into the stable planar output buffers. Failure does not advance time.
/// # Safety
/// `host` follows the module's live-handle contract.
#[no_mangle]
pub unsafe extern "C" fn note_glass_render(host: *mut Host, frames: u32) -> u32 {
    let host = &mut *host;
    let frames = frames as usize;
    if !host.begun {
        return INVALID_CLOCK;
    }
    if frames > BUFFER_FRAMES {
        return INVALID_LENGTH;
    }
    if host.engine.frame() as f64 + frames as f64 > MAX_SAFE_FRAME {
        return INVALID_CLOCK;
    }
    status(
        host.engine
            .process(&mut host.left[..frames], &mut host.right[..frames]),
    )
}

#[cfg(test)]
mod tests {
    #[test]
    fn scalar_pending_attachment_keeps_cancelled_keys_silent() {
        unsafe {
            for kind in [7, 8] {
                for cancel in [false, true] {
                    let h = super::note_glass_new(48000.0);
                    for layer in [7, 11] {
                        (*h).engine
                            .prepare_piano_sample(
                                crate::piano::Key { root: 60, layer },
                                crate::sample::Pcm::new(
                                    48000.0,
                                    vec![0.2; 4096].into_boxed_slice(),
                                    None,
                                )
                                .unwrap(),
                            )
                            .unwrap();
                    }
                    assert_eq!(
                        super::note_piano_pending_start(h, 1, kind, 60.0, 0.5, 0.0, 0.7, 1.0, 1.0),
                        10
                    );
                    assert_eq!(super::note_glass_begin(h, 0.0), 0);
                    assert_eq!(
                        super::note_piano_pending_start(h, 1, kind, 60.0, 0.5, 0.0, 0.7, 1.0, 1.0),
                        0
                    );
                    assert_eq!(super::note_glass_render(h, 128), 0);
                    assert!(std::slice::from_raw_parts(super::note_glass_left(h), 128)
                        .iter()
                        .all(|v| *v == 0.0));
                    assert_eq!(
                        super::note_glass_command(h, 3, 1, 1.5, 0.0, 0.0, 0.0, 0.0, 0.0),
                        0
                    );
                    if cancel {
                        assert_eq!(
                            super::note_glass_command(h, 2, 1, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0),
                            0
                        );
                    }
                    assert_eq!(super::note_piano_attach_cached(h, 1), 0);
                    assert_eq!(super::note_glass_render(h, 128), 0);
                    assert_eq!(
                        std::slice::from_raw_parts(super::note_glass_left(h), 128)
                            .iter()
                            .any(|v| v.abs() > 0.0001),
                        !cancel
                    );
                    assert_eq!(
                        (*h).engine.state(crate::VoiceId(1)).unwrap().mode_count,
                        if cancel { 0 } else { 2 }
                    );
                    super::note_glass_free(h);
                }
            }
        }
    }
    #[test]
    fn piano_upload_errors_retry_immutability_and_clock_guards_keep_bank_ownership() {
        unsafe {
            let h = super::note_glass_new(48000.0);
            assert!(!h.is_null());
            assert_eq!(super::note_piano_sample_begin(h, 60, 8, 48000.0, 512, 2), 2);
            assert_eq!(super::note_piano_sample_begin(h, 60, 7, 48000.0, 512, 2), 0);
            assert_eq!(
                super::note_piano_sample_begin(h, 60, 11, 48000.0, 512, 2),
                2
            );
            let upload = std::slice::from_raw_parts_mut(super::note_piano_sample_upload(h), 1024);
            upload[..512].fill(0.2);
            upload[512..].fill(-0.3);
            upload[0] = f32::NAN;
            assert_eq!(super::note_piano_sample_prepare(h), 2);
            upload[0] = 0.2;
            assert_eq!(super::note_piano_sample_prepare(h), 0);
            upload.fill(999.0);
            assert_eq!(super::note_piano_sample_prepare(h), 2);
            assert_eq!(
                super::note_piano_sample_begin(h, 60, 11, 48000.0, 512, 1),
                0
            );
            std::slice::from_raw_parts_mut(super::note_piano_sample_upload(h), 512).fill(0.0);
            assert_eq!(super::note_piano_sample_prepare(h), 0);
            assert_eq!(super::note_glass_begin(h, 0.0), 0);
            assert_eq!(
                super::note_instrument_start(h, 1, 7, 60.0, 0.4375, 0.0, 0.7, 1.0, 1.0),
                0
            );
            assert_eq!(
                super::note_piano_sample_begin(h, 60, 15, 48000.0, 512, 1),
                12
            );
            super::note_piano_sample_cancel(h);
            assert_eq!((*h).engine.piano_residency(), (2, 512 * 3 * 4));
            assert_eq!(super::note_glass_render(h, 128), 0);
            assert!((*h).left[127] > 0.0);
            assert!((*h).right[127] < 0.0);
            assert_eq!(
                super::note_piano_sample_begin(h, 60, 15, 48000.0, 512, 1),
                12
            );
            assert_eq!((*h).engine.piano_residency(), (2, 512 * 3 * 4));
            super::note_glass_free(h);
        }
    }

    use super::*;
    #[test]
    fn organ_scalar_boundary_rejects_bad_controls_and_routes_before_admitting_a_voice() {
        unsafe {
            let host = note_glass_new(48000.0);
            assert!(!host.is_null());
            assert_eq!(note_organ_prepare_destinations(host, 65), 2);
            assert_eq!(note_organ_prepare_destinations(host, 0), 2);
            assert_eq!(note_organ_prepare_destinations(host, 2), 0);
            assert_eq!(note_glass_begin(host, 0.0), 0);
            assert_eq!(note_organ_speed(host, 3), 2);
            assert_eq!(note_organ_chorus(host, 3), 2);
            for (registration, percussion, destination) in [(4, 1, 0), (1, 2, 0), (1, 1, 2)] {
                assert_eq!(
                    note_organ_start(
                        host,
                        1,
                        60.0,
                        0.7,
                        0.0,
                        1.0,
                        1.0,
                        registration,
                        percussion,
                        destination
                    ),
                    2
                );
                assert_eq!(note_instrument_voice_state(host, 1), 0);
            }
            assert_eq!(
                note_organ_start(host, 1, 60.0, 0.7, 0.0, 1.0, 1.0, 1, 1, 1),
                0
            );
            assert_eq!((*host).engine.state(VoiceId(1)).unwrap().mode_count, 11);
            assert_eq!(note_glass_render(host, 1024), 0);
            assert!((&(*host).left)[..1024].iter().any(|s| *s != 0.0));
            note_glass_free(host);
        }
    }
    #[test]
    fn rhodes_scalar_effect_and_observed_gain_share_the_actual_renderer() {
        unsafe {
            let host = note_glass_new(48000.0);
            assert_eq!(note_instrument_prepare_rhodes_test_seed(host), 0);
            assert_eq!(note_glass_begin(host, 0.0), 0);
            assert_eq!(
                note_instrument_start(host, 1, 5, 60.0, 0.7, 0.0, 0.7, 1.0, 1.0),
                0
            );
            assert_eq!(note_rhodes_output_value(host, 1), 1.0);
            assert_eq!(note_glass_effect(host, 1, 6, 0.0, 0.37, 0.006, 0.0), 0);
            assert_eq!(note_glass_render(host, 1), 0);
            assert_eq!(note_rhodes_output_value(host, 1), 0.37_f32 as f64);
            assert_eq!(note_glass_effect(host, 1, 1, 4.0, 100.0, 0.0, 0.025), 2);
            assert_eq!(note_glass_effect(host, 1, 3, 4.0, 0.1, 0.0, 0.0), 0);
            assert_eq!(note_glass_effect(host, 1, 4, 4.0, 0.0, 0.0, 0.0), 0);
            assert!(note_rhodes_output_value(host, 999).is_nan());
            note_glass_free(host);
        }
    }
    #[test]
    fn waves_scalar_admission_uses_explicit_preparation_and_variable_attack() {
        unsafe {
            let host = note_glass_new(48000.0);
            assert_eq!(note_glass_begin(host, 0.0), 0);
            assert_eq!(
                note_instrument_start_with_attack(host, 1, 3, 60.0, 0.7, 0.0, 0.7, 1.0, 1.0, 0.4),
                11
            );
            assert_eq!(note_instrument_voice_state(host, 1), 0);
            assert_eq!(note_instrument_prepare(host), 0);
            assert_eq!(
                note_instrument_start_with_attack(
                    host,
                    1,
                    3,
                    60.0,
                    0.7,
                    0.0,
                    0.7,
                    1.0,
                    1.0,
                    f64::NAN
                ),
                2
            );
            assert_eq!(note_instrument_voice_state(host, 1), 0);
            assert_eq!(
                note_instrument_start_with_attack(host, 1, 3, 60.0, 0.7, 0.0, 0.7, 1.0, 1.0, 0.4),
                0
            );
            assert_eq!((&(*host).engine.voices)[0].unwrap().1.attack, 0.4);
            assert_eq!(note_glass_render(host, 128), 0);
            assert_eq!(note_instrument_prepare(host), 0);
            note_glass_free(host);
        }
    }
    #[test]
    fn instrument_abi_uses_the_existing_owner_and_source_completion_is_not_cleanup() {
        unsafe {
            let host = note_glass_new(48000.0);
            assert_eq!(
                note_instrument_start(host, 1, 1, 60.0, 0.7, 0.0, 0.7, 1.0, 1.0),
                INVALID_CLOCK
            );
            assert_eq!(note_glass_begin(host, 0.0), 0);
            assert_eq!(
                note_instrument_start(host, 1, 99, 60.0, 0.7, 0.0, 0.7, 1.0, 1.0),
                2
            );
            assert_eq!(note_instrument_voice_state(host, 1), 0);
            assert_eq!(
                note_instrument_start(host, 1, 1, 60.0, 0.7, 0.0, 0.7, 1.0, 1.0),
                0
            );
            for _ in 0..212 {
                assert_eq!(note_glass_render(host, 2048), 0);
            }
            assert_eq!(note_instrument_voice_state(host, 1), 9);
            assert_eq!(
                note_glass_command(host, 5, 1, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0),
                0
            );
            assert_eq!(note_instrument_voice_state(host, 1), 15);
            note_glass_free(host);
        }
    }

    #[test]
    fn host_starts_on_nonzero_clock_and_keeps_buffers_stable() {
        unsafe {
            let host = note_glass_new(48000.0);
            assert!(!host.is_null());
            let left = note_glass_left(host);
            assert_eq!(note_glass_render(host, 128), INVALID_CLOCK);
            assert_eq!(note_glass_begin(host, 4096.5), INVALID_CLOCK);
            assert_eq!(note_glass_begin(host, 4096.0), 0);
            assert_eq!(note_glass_begin(host, 4096.0), INVALID_CLOCK);
            assert_eq!(
                note_glass_command(host, 0, 1, 60.0, 0.7, 4096.0 / 48000.0, 0.7, 1.0, 1.0),
                0
            );
            assert_eq!(
                note_glass_render(host, BUFFER_FRAMES as u32 + 1),
                INVALID_LENGTH
            );
            assert_eq!(note_glass_frame(host), 4096.0);
            assert_eq!(note_glass_render(host, 128), 0);
            assert_eq!(note_glass_frame(host), 4224.0);
            assert_eq!(note_glass_left(host), left);
            let output = &(*host).left;
            assert!(output[..128].iter().any(|value| value.abs() > 0.01));
            assert_eq!(
                note_glass_command(host, 5, 1, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0),
                0
            );
            assert_eq!(note_glass_render(host, 128), 0);
            let output = &(*host).left;
            assert!(output[..128].iter().all(|value| *value == 0.0));
            note_glass_free(host);
        }
    }

    #[test]
    fn rejected_commands_preserve_host_clock_and_existing_voice() {
        unsafe {
            assert!(note_glass_new(f64::NAN).is_null());
            let host = note_glass_new(44100.0);
            assert_eq!(note_glass_begin(host, 128.0), 0);
            assert_eq!(
                note_glass_command(host, 0, 1, 60.0, 0.7, 0.0, 0.7, 1.0, 1.0),
                3
            );
            assert_eq!(
                note_glass_command(host, 99, 1, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0),
                INVALID_COMMAND
            );
            assert_eq!(
                note_glass_command(host, 3, 1, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0),
                6
            );
            assert_eq!(
                note_glass_command(host, 0, 1, 60.0, 0.7, 0.01, 0.7, 1.0, 1.0),
                0
            );
            assert_eq!(
                note_glass_command(host, 0, 1, 60.0, 0.7, 0.01, 0.7, 1.0, 1.0),
                4
            );
            assert_eq!(
                note_glass_command(host, 1, 1, 0.0, 2.0, 0.0, 0.0, 0.0, 0.0),
                INVALID_COMMAND
            );
            assert_eq!(note_glass_frame(host), 128.0);
            assert_eq!((*host).engine.active_voices(), 1);
            note_glass_free(host);
        }
    }
}
