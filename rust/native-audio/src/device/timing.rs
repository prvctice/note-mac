//! When a device's buffers are heard and captured.
//!
//! Core Audio stamps every buffer with a host time (`mHostTime`): for an
//! output, the moment its first frame is passed to the hardware (ahead of the
//! callback, by a buffer and the safety offset); for an input, the moment its
//! first frame was acquired from it. The device's latency and its stream's
//! latency lie between that moment and the speaker or the microphone, and
//! both must be added (output) or taken off (input). CPAL hands the host time
//! on as `callback`; its `playback` and `capture` count the buffer and the
//! safety offset a second time and leave the stream's latency out, so they
//! are not used here.
#[cfg(target_os = "macos")]
use super::hal::{self, Property};

/// Which half of a device a buffer belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Side {
    Output,
    Input,
}

fn ns(at: cpal::StreamInstant) -> u64 {
    u64::try_from(at.as_nanos()).unwrap_or(u64::MAX)
}

/// The clock Core Audio stamps buffers with, now, in ns (its own timebase
/// conversion: exact on Intel and Apple silicon). Callback-safe.
#[cfg(target_os = "macos")]
fn device_now_ns() -> u64 {
    unsafe extern "C" {
        fn clock_gettime_nsec_np(clock: u32) -> u64;
    }
    /// `mach_absolute_time`, in ns.
    const CLOCK_UPTIME_RAW: u32 = 8;
    // SAFETY: a libSystem clock read with a valid clock id; no pointers.
    unsafe { clock_gettime_nsec_np(CLOCK_UPTIME_RAW) }
}

/// An output callback's stamp for `Renderer::output_to_device_at`: when its
/// first frame is heard, and the device clock now.
#[cfg(target_os = "macos")]
pub(crate) fn output_stamp(at: cpal::OutputStreamTimestamp, latency_ns: u64) -> (u64, u64) {
    heard(at, latency_ns, device_now_ns())
}
/// When an input callback's first frame was captured.
#[cfg(target_os = "macos")]
pub(crate) fn input_stamp(at: cpal::InputStreamTimestamp, latency_ns: u64) -> u64 {
    captured(at, latency_ns)
}
#[cfg(not(target_os = "macos"))]
pub(crate) fn output_stamp(at: cpal::OutputStreamTimestamp, _latency_ns: u64) -> (u64, u64) {
    (ns(at.playback), ns(at.callback))
}
#[cfg(not(target_os = "macos"))]
pub(crate) fn input_stamp(at: cpal::InputStreamTimestamp, _latency_ns: u64) -> u64 {
    ns(at.capture)
}

/// [`output_stamp`] with the device clock at `now_ns`. The first frame is
/// never heard before the callback that renders it (a callback past its
/// deadline, or a stamp the device did not fill in).
#[cfg(any(target_os = "macos", test))]
pub(crate) fn heard(at: cpal::OutputStreamTimestamp, latency_ns: u64, now_ns: u64) -> (u64, u64) {
    let heard = ns(at.callback).saturating_add(latency_ns);
    (heard.max(now_ns), now_ns)
}
#[cfg(any(target_os = "macos", test))]
pub(crate) fn captured(at: cpal::InputStreamTimestamp, latency_ns: u64) -> u64 {
    ns(at.callback).saturating_sub(latency_ns)
}

/// No device takes longer than this (AirPlay's two seconds are real); a
/// longer answer is a broken driver's.
const MAX_LATENCY_SECONDS: f64 = 5.0;

/// `frames` a device says its latency is, at its own `rate`, in ns; 0 for an
/// answer that cannot be one.
fn frames_ns(frames: u32, rate: f64) -> u64 {
    let seconds = f64::from(frames) / rate;
    if rate > 0.0 && (0.0..=MAX_LATENCY_SECONDS).contains(&seconds) {
        (seconds * 1e9).round() as u64
    } else {
        0
    }
}

/// The latency Core Audio's stamps leave out on this side of `device`: the
/// device's own and its (first) stream's, in ns. What it does not say counts
/// as none. HAL reads: ordinary threads only.
#[cfg(target_os = "macos")]
pub(crate) fn latency_ns(device: &cpal::Device, side: Side) -> u64 {
    let scope = match side {
        Side::Output => b"outp",
        Side::Input => b"inpt",
    };
    let Some(id) = hal::device_id(device) else {
        return 0;
    };
    // SAFETY: each is read as its documented type: a Float64 rate, UInt32
    // frame counts, and the first of a list of AudioObjectIDs.
    unsafe {
        let rate = hal::read(id, &Property::global(b"nsrt"), 0.0f64).unwrap_or(0.0);
        let own = hal::read(id, &Property::scoped(b"ltnc", scope), 0u32).unwrap_or(0);
        let stream = hal::read(id, &Property::scoped(b"stm#", scope), [0u32; 64])
            .and_then(|streams| hal::read(streams[0], &Property::global(b"ltnc"), 0u32))
            .unwrap_or(0);
        frames_ns(own, rate) + frames_ns(stream, rate)
    }
}
/// The rate `device` runs at now, whichever app chose it.
#[cfg(target_os = "macos")]
pub(super) fn device_rate(device: &cpal::Device) -> Option<u32> {
    // SAFETY: a Float64, as documented.
    let rate = unsafe { hal::read(hal::device_id(device)?, &Property::global(b"nsrt"), 0.0f64) }?;
    (rate > 0.0).then_some(rate.round() as u32)
}
#[cfg(not(target_os = "macos"))]
pub(super) fn device_rate(device: &cpal::Device) -> Option<u32> {
    use cpal::traits::DeviceTrait;
    Some(device.default_output_config().ok()?.sample_rate())
}
#[cfg(not(target_os = "macos"))]
pub(crate) fn latency_ns(_device: &cpal::Device, _side: Side) -> u64 {
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_latency_the_device_cannot_mean_counts_as_none() {
        assert_eq!(frames_ns(639, 44_100.0), 14_489_796);
        assert_eq!(frames_ns(96_000, 48_000.0), 2_000_000_000, "AirPlay");
        assert_eq!(frames_ns(0, 48_000.0), 0);
        assert_eq!(frames_ns(639, 0.0), 0, "no rate");
        assert_eq!(frames_ns(639, f64::NAN), 0);
        assert_eq!(frames_ns(639, -48_000.0), 0);
        assert_eq!(frames_ns(u32::MAX, 48_000.0), 0, "a day");
        // A stamp the device did not fill in, or a callback past its
        // deadline: heard now at the earliest.
        let at = |ns| cpal::StreamInstant::from_nanos(ns);
        let stamp = |ns| cpal::OutputStreamTimestamp {
            callback: at(ns),
            playback: at(ns),
        };
        assert_eq!(heard(stamp(0), 0, 5_000), (5_000, 5_000));
        assert_eq!(heard(stamp(9_000), 500, 5_000), (9_500, 5_000));
    }

    /// Core Audio's host time and the clock paired with it are one clock, in
    /// one unit, on this Mac's timebase.
    #[cfg(target_os = "macos")]
    #[test]
    fn the_device_clock_is_core_audios_host_time() {
        #[link(name = "CoreAudio", kind = "framework")]
        unsafe extern "C" {
            fn AudioGetCurrentHostTime() -> u64;
            fn AudioConvertHostTimeToNanos(host: u64) -> u64;
        }
        for _ in 0..100 {
            let before = device_now_ns();
            // SAFETY: Core Audio clock reads; no pointers.
            let host = unsafe { AudioConvertHostTimeToNanos(AudioGetCurrentHostTime()) };
            let after = device_now_ns();
            assert!(before <= host && host <= after, "{before} {host} {after}");
        }
    }

    /// `cargo test ... -- --ignored --nocapture this_macs_latencies`: what
    /// the devices connected now say (reads properties; opens nothing).
    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "reads the connected devices"]
    fn this_macs_latencies() {
        use cpal::traits::HostTrait;
        let host = cpal::default_host();
        for (side, device) in [
            (Side::Output, host.default_output_device()),
            (Side::Input, host.default_input_device()),
        ] {
            let Some(device) = device else { continue };
            println!("{side:?} {device}: {:.2} ms", latency_ns(&device, side) as f64 / 1e6);
        }
    }
}
