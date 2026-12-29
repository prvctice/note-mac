//! Exclusive graph proof bridge. Configure/prepare before rendering; preparation
//! can grow WASM memory. Reacquire views afterwards. Process scratch is stable
//! until free. No overlapping calls or aliases into the live host are allowed.
use crate::{
    biquad::Kind,
    convolver::{Convolver, Impulse, Prepared},
    instrument::Instrument,
    mixer::{Configuration, Mixer, Monitor},
    strip::{Band, Field, Parameters, Specification, Strip},
};
use std::sync::atomic::{AtomicU32, Ordering};
const CAPACITY: usize = 2048;
static LIVE: AtomicU32 = AtomicU32::new(0);
#[derive(Clone, Copy, Default)]
struct Slot {
    binding: Option<(usize, Instrument)>,
    active: bool,
}
pub struct Host {
    rate: f64,
    bands: [Band; 3],
    parameters: Box<[Parameters]>,
    slots: Box<[Slot]>,
    graph: Option<Mixer>,
    input: Box<[f32]>,
    output: Box<[f32]>,
}
#[no_mangle]
pub extern "C" fn note_mixer_dsp_version() -> u32 {
    1
}
#[no_mangle]
pub extern "C" fn note_mixer_dsp_live_handles() -> u32 {
    LIVE.load(Ordering::Relaxed)
}
#[no_mangle]
pub extern "C" fn note_mixer_dsp_new(
    rate: f64,
    tracks: u32,
    slots: u32,
    low_hz: f64,
    mid_hz: f64,
    mid_q: f64,
    high_hz: f64,
) -> *mut Host {
    if !(1..=64).contains(&tracks) || slots > 64 {
        return std::ptr::null_mut();
    }
    let bands = [
        Band {
            kind: Kind::Lowshelf,
            frequency: low_hz,
            q: 1.0,
        },
        Band {
            kind: Kind::Peaking,
            frequency: mid_hz,
            q: mid_q,
        },
        Band {
            kind: Kind::Highshelf,
            frequency: high_hz,
            q: 1.0,
        },
    ];
    if Strip::new(
        rate,
        Specification { bands, pan: true },
        Parameters::default(),
    )
    .is_err()
    {
        return std::ptr::null_mut();
    }
    let h = Box::into_raw(Box::new(Host {
        rate: f64::from(rate as f32),
        bands,
        parameters: vec![Parameters::default(); tracks as usize + 1].into_boxed_slice(),
        slots: vec![Slot::default(); slots as usize].into_boxed_slice(),
        graph: None,
        input: vec![0.0; CAPACITY * (slots as usize * 2 + 4)].into_boxed_slice(),
        output: vec![0.0; CAPACITY * 6].into_boxed_slice(),
    }));
    LIVE.fetch_add(1, Ordering::Relaxed);
    h
}
/// # Safety
/// Live exclusively owned unprepared host.
#[no_mangle]
pub unsafe extern "C" fn note_mixer_dsp_initial(
    h: *mut Host,
    strip: u32,
    gain: f64,
    pan: f64,
    low: f64,
    mid: f64,
    high: f64,
) -> u32 {
    let h = &mut *h;
    if h.graph.is_some() {
        return 4;
    }
    let index = strip as usize;
    if index >= h.parameters.len() {
        return 2;
    }
    let parameters = Parameters {
        gain,
        pan,
        eq: [low, mid, high],
        cut: 0.0,
    };
    if Strip::new(
        h.rate,
        Specification {
            bands: h.bands,
            pan: index + 1 != h.parameters.len(),
        },
        parameters,
    )
    .is_err()
    {
        return 2;
    }
    h.parameters[index] = parameters;
    0
}
/// # Safety
/// Live exclusively owned unprepared host. Bindings cannot change after prepare.
#[no_mangle]
pub unsafe extern "C" fn note_mixer_dsp_define(
    h: *mut Host,
    slot: u32,
    destination: u32,
    instrument: u32,
) -> u32 {
    let h = &mut *h;
    if h.graph.is_some() {
        return 4;
    }
    if destination as usize >= h.parameters.len() {
        return 2;
    }
    let Some(instrument) = Instrument::from_code(instrument) else {
        return 2;
    };
    let Some(slot) = h.slots.get_mut(slot as usize) else {
        return 2;
    };
    slot.binding = Some((destination as usize, instrument));
    0
}
/// # Safety
/// Live exclusively owned unprepared host. Reacquire all WASM memory views after
/// this call. Frame is an exact JavaScript-safe absolute sample-clock integer.
#[no_mangle]
pub unsafe extern "C" fn note_mixer_dsp_prepare(
    h: *mut Host,
    reverb: f64,
    volume: f64,
    muted: u32,
    frame: f64,
) -> u32 {
    let h = &mut *h;
    if h.graph.is_some() {
        return 4;
    }
    if muted > 1
        || !frame.is_finite()
        || frame.fract() != 0.0
        || !(0.0..=9_007_199_254_740_991.0).contains(&frame)
        || !reverb.is_finite()
        || !(0.0..=1.0).contains(&reverb)
        || !volume.is_finite()
        || !(0.0..=1.0).contains(&volume)
    {
        return 2;
    }
    if h.slots.iter().any(|s| s.binding.is_none()) {
        return 11;
    }
    let result = Impulse::room(h.rate, true)
        .and_then(Prepared::new)
        .and_then(Convolver::new)
        .and_then(|room| {
            Mixer::new(
                Configuration {
                    rate: h.rate,
                    frame: frame as u64,
                    bands: h.bands,
                    tracks: &h.parameters[..h.parameters.len() - 1],
                    master: h.parameters[h.parameters.len() - 1],
                    reverb,
                    monitor: Monitor {
                        volume,
                        muted: muted != 0,
                    },
                },
                room,
            )
        });
    match result {
        Ok(graph) => {
            h.graph = Some(graph);
            0
        }
        Err(_) => 2,
    }
}
/// # Safety
/// Live exclusive prepared host. Slot resolves its destination in command order.
#[no_mangle]
pub unsafe extern "C" fn note_mixer_dsp_activate(h: *mut Host, slot: u32) -> u32 {
    let h = &mut *h;
    let Some(graph) = h.graph.as_mut() else {
        return 11;
    };
    let Some(slot) = h.slots.get_mut(slot as usize) else {
        return 2;
    };
    let Some((destination, instrument)) = slot.binding else {
        return 11;
    };
    match graph.activate(destination, instrument) {
        Ok(()) => {
            slot.active = true;
            0
        }
        Err(_) => 2,
    }
}
/// # Safety
/// Live exclusive prepared host. Invalid controls leave graph state unchanged.
#[no_mangle]
pub unsafe extern "C" fn note_mixer_dsp_strip(
    h: *mut Host,
    strip: u32,
    field: u32,
    value: f64,
    tau: f64,
) -> u32 {
    let Some(field) = Field::from_code(field) else {
        return 2;
    };
    let Some(graph) = (*h).graph.as_mut() else {
        return 11;
    };
    match graph.set_strip(strip as usize, field, value, tau) {
        Ok(()) => 0,
        Err(_) => 2,
    }
}
/// # Safety
/// Live exclusively owned prepared host. Connection is lazy/idempotent.
#[no_mangle]
pub unsafe extern "C" fn note_mixer_dsp_meter_enable(h: *mut Host, strip: u32) -> u32 {
    let Some(g) = (*h).graph.as_mut() else {
        return 11;
    };
    match g.enable_meter(strip as usize) {
        Ok(()) => 0,
        Err(_) => 2,
    }
}
/// # Safety
/// Live exclusive prepared host; field 0 = peak, 1 = RMS, both in dBFS.
/// Silence is negative infinity; invalid geometry/unprepared state is NaN.
#[no_mangle]
pub unsafe extern "C" fn note_mixer_dsp_meter(h: *mut Host, strip: u32, field: u32) -> f64 {
    let Some(r) = (*h).graph.as_ref().and_then(|g| g.meter(strip as usize)) else {
        return f64::NAN;
    };
    match field {
        0 => r.peak,
        1 => r.rms,
        _ => f64::NAN,
    }
}
/// # Safety
/// Live exclusive prepared host.
#[no_mangle]
pub unsafe extern "C" fn note_mixer_dsp_reverb(h: *mut Host, value: f64) -> u32 {
    let Some(g) = (*h).graph.as_mut() else {
        return 11;
    };
    match g.set_reverb(value) {
        Ok(()) => 0,
        Err(_) => 2,
    }
}
/// # Safety
/// Live exclusive prepared host.
#[no_mangle]
pub unsafe extern "C" fn note_mixer_dsp_volume(h: *mut Host, value: f64) -> u32 {
    let Some(g) = (*h).graph.as_mut() else {
        return 11;
    };
    match g.set_volume(value) {
        Ok(()) => 0,
        Err(_) => 2,
    }
}
/// # Safety
/// Live exclusive prepared host.
#[no_mangle]
pub unsafe extern "C" fn note_mixer_dsp_muted(h: *mut Host, value: u32) -> u32 {
    if value > 1 {
        return 2;
    }
    let Some(g) = (*h).graph.as_mut() else {
        return 11;
    };
    g.set_muted(value != 0);
    0
}
/// # Safety
/// Live exclusive host. Scratch contains each stereo stem, external stereo, then
/// raw click stereo per frame. Returned storage expires at free.
#[no_mangle]
pub unsafe extern "C" fn note_mixer_dsp_input(h: *mut Host) -> *mut f32 {
    (*h).input.as_mut_ptr()
}
/// # Safety
/// Live exclusive host. Read-only output is pre-master, monitor, master-strip
/// stereo pairs per frame; its storage expires at free.
#[no_mangle]
pub unsafe extern "C" fn note_mixer_dsp_output(h: *mut Host) -> *const f32 {
    (*h).output.as_ptr()
}
/// # Safety
/// Live exclusive host.
#[no_mangle]
pub unsafe extern "C" fn note_mixer_dsp_stride(h: *mut Host) -> u32 {
    let host = &*h;
    host.slots.len() as u32 * 2 + 4
}
/// # Safety
/// Live exclusive host.
#[no_mangle]
pub unsafe extern "C" fn note_mixer_dsp_frame(h: *mut Host) -> f64 {
    (*h).graph.as_ref().map_or(0.0, |g| g.frame() as f64)
}
/// # Safety
/// Live exclusive prepared host, with initialized normalized finite input for
/// every requested frame. Geometry, finiteness and inactive-stem input are
/// checked for the whole batch before any live history advances.
#[no_mangle]
pub unsafe extern "C" fn note_mixer_dsp_process(h: *mut Host, frames: u32) -> u32 {
    if frames as usize > CAPACITY {
        return 8;
    }
    let h = &mut *h;
    let Some(graph) = h.graph.as_mut() else {
        return 11;
    };
    let stride = h.slots.len() * 2 + 4;
    let input = &h.input[..frames as usize * stride];
    if !input.iter().all(|s| s.is_finite()) {
        return 2;
    }
    for row in input.chunks_exact(stride) {
        for (i, slot) in h.slots.iter().enumerate() {
            if !slot.active && (row[i * 2] != 0.0 || row[i * 2 + 1] != 0.0) {
                return 11;
            }
        }
    }
    for (frame, row) in input.chunks_exact(stride).enumerate() {
        for (i, slot) in h.slots.iter().enumerate() {
            if slot.active {
                let (destination, instrument) = slot.binding.unwrap();
                if graph
                    .add(destination, instrument, [row[i * 2], row[i * 2 + 1]])
                    .is_err()
                {
                    return 2;
                }
            }
        }
        let i = h.slots.len() * 2;
        let taps = match graph.process([row[i], row[i + 1]], [row[i + 2], row[i + 3]]) {
            Ok(t) => t,
            Err(_) => return 2,
        };
        for (ch, sample) in taps
            .pre_master
            .into_iter()
            .chain(taps.monitor)
            .chain(taps.master_strip)
            .enumerate()
        {
            h.output[frame * 6 + ch] = sample;
        }
    }
    0
}
/// # Safety
/// Null or a live exclusive host which has not already been freed.
#[no_mangle]
pub unsafe extern "C" fn note_mixer_dsp_free(h: *mut Host) {
    if !h.is_null() {
        drop(Box::from_raw(h));
        LIVE.fetch_sub(1, Ordering::Relaxed);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preparation_bindings_and_bad_batches_preserve_ownership_clock_and_storage() {
        unsafe {
            let baseline = note_mixer_dsp_live_handles();
            assert!(note_mixer_dsp_new(48000.0, 0, 1, 120.0, 1000.0, 0.8, 6000.0).is_null());
            let h = note_mixer_dsp_new(48000.0, 2, 1, 120.0, 1000.0, 0.8, 6000.0);
            assert!(!h.is_null());
            let input = note_mixer_dsp_input(h);
            let output = note_mixer_dsp_output(h);
            assert_eq!(note_mixer_dsp_meter_enable(h, 0), 11);
            assert!(note_mixer_dsp_meter(h, 0, 0).is_nan());
            assert_eq!(note_mixer_dsp_prepare(h, 0.35, 0.8, 0, 1280.0), 11);
            assert_eq!(note_mixer_dsp_define(h, 0, 0, 9), 2);
            assert_eq!(note_mixer_dsp_define(h, 0, 0, 0), 0);
            assert_eq!(note_mixer_dsp_initial(h, 2, 1.0, 0.2, 0.0, 0.0, 0.0), 2);
            assert_eq!(note_mixer_dsp_prepare(h, 2.0, 0.8, 0, 1280.0), 2);
            assert_eq!(note_mixer_dsp_prepare(h, 0.35, 0.8, 0, 1280.0), 0);
            for strip in 0..3 {
                assert_eq!(note_mixer_dsp_meter_enable(h, strip), 0);
            }
            assert_eq!(note_mixer_dsp_meter_enable(h, 3), 2);
            assert_eq!(note_mixer_dsp_meter(h, 2, 0), f64::NEG_INFINITY);
            assert!(note_mixer_dsp_meter(h, 0, 2).is_nan());
            assert_eq!(note_mixer_dsp_frame(h), 1280.0);
            assert_eq!(note_mixer_dsp_stride(h), 6);
            assert_eq!(note_mixer_dsp_initial(h, 0, 1.0, 0.0, 0.0, 0.0, 0.0), 4);
            assert_eq!(note_mixer_dsp_process(h, 2049), 8);
            *input = 0.2;
            assert_eq!(note_mixer_dsp_process(h, 1), 11);
            assert_eq!(note_mixer_dsp_frame(h), 1280.0);
            assert_eq!(note_mixer_dsp_activate(h, 0), 0);
            *input.add(6) = f32::NAN;
            assert_eq!(note_mixer_dsp_process(h, 2), 2);
            assert_eq!(note_mixer_dsp_frame(h), 1280.0);
            *input.add(6) = 0.0;
            assert_eq!(note_mixer_dsp_process(h, 2), 0);
            assert_eq!(note_mixer_dsp_frame(h), 1282.0);
            assert_eq!(note_mixer_dsp_muted(h, 2), 2);
            assert_eq!(note_mixer_dsp_strip(h, 2, 1, 0.0, 0.007), 2);
            assert_eq!(note_mixer_dsp_input(h), input);
            assert_eq!(note_mixer_dsp_output(h), output);
            *input = 0.0;
            *input.add(2) = 0.5;
            *input.add(3) = 0.5;
            *input.add(4) = 100.0;
            *input.add(5) = 100.0;
            assert_eq!(note_mixer_dsp_process(h, 1), 0);
            assert_eq!(note_mixer_dsp_meter(h, 2, 0), 20.0 * libm::log10(0.5));
            assert_eq!(note_mixer_dsp_meter(h, 1, 0), f64::NEG_INFINITY);
            note_mixer_dsp_free(h);
            note_mixer_dsp_free(std::ptr::null_mut());
            assert_eq!(note_mixer_dsp_live_handles(), baseline);
        }
    }
}
