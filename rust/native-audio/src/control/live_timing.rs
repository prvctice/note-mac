//! Keep the time between strikes within a device buffer. For a healthy
//! clock, target the same position in the next buffer plus a control margin.
//! Never ask for samples already rendered. A missing, incoherent or stale
//! anchor uses the original conservative scheduling path.
use super::{live_lead, LIVE_HOLD_SECONDS};
use crate::audio_input::OutputAnchor;

pub(super) fn start(
    cursor: u64,
    frames: u32,
    rate: u32,
    anchor: OutputAnchor,
    now_ns: u64,
) -> Option<f64> {
    if frames == 0 || rate == 0 || rate != anchor.rate || anchor.playback_ns < anchor.callback_ns {
        return None;
    }
    let end = anchor.frame.checked_add(u64::from(frames))?;
    if cursor < anchor.frame || cursor > end {
        return None;
    }
    let rate_hz = f64::from(rate);
    let period = f64::from(frames) / rate_hz;
    let phase = now_ns.checked_sub(anchor.mono_ns)? as f64 / 1e9;
    if phase >= period {
        return None;
    }
    // Keep the measured 2 ms control hold and an extra millisecond for
    // callback jitter. Cap the saving at one period. A buffer already
    // rendering is accounted for by end, even midway through a large block.
    let original = cursor as f64 / rate_hz + live_lead(frames, rate);
    let target = end as f64 / rate_hz + phase + LIVE_HOLD_SECONDS + 0.001;
    Some(target.clamp(original - period, original))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn anchor(rate: u32) -> OutputAnchor {
        OutputAnchor {
            frame: 48000,
            playback_ns: 60000000,
            callback_ns: 40000000,
            mono_ns: 1000000,
            rate,
        }
    }

    #[test]
    fn sweep_keys_across_device_periods_without_crossing_the_write_head() {
        for (frames, rate) in [
            (128, 48000),
            (256, 48000),
            (512, 48000),
            (882, 44100),
            (1024, 48000),
        ] {
            let clock = anchor(rate);
            let end = clock.frame + u64::from(frames);
            let hz = f64::from(rate);
            let mut old = vec![];
            let mut new = vec![];
            for offset in 0..frames {
                let elapsed = (u64::from(offset) * 1_000_000_000) / u64::from(rate);
                let at = start(end, frames, rate, clock, clock.mono_ns + elapsed).unwrap();
                let previous = end as f64 / hz + live_lead(frames, rate);
                assert!(at <= previous);
                assert!(at >= end as f64 / hz + LIVE_HOLD_SECONDS);
                assert!(previous - at <= f64::from(frames) / hz + 1e-9);
                // From observed input to the scheduled sample at a regular
                // callback cadence. Excludes DAC, mixer and speaker latency.
                let input = (clock.frame + u64::from(offset)) as f64 / hz;
                old.push((previous - input) * 1000.);
                new.push((at - input) * 1000.);
            }
            old.sort_by(f64::total_cmp);
            new.sort_by(f64::total_cmp);
            let n = old.len();
            eprintln!("live schedule {frames}/{rate}: median {:.3} -> {:.3} ms, slowest {:.3} -> {:.3} ms",old[n/2],new[n/2],old[n-1],new[n-1]);
            assert!(new[n / 2] < old[n / 2]);
            if frames == 882 {
                assert!(old[n / 2] - new[n / 2] > 12.);
            }
            // Also test every possible in-flight render cursor.
            for cursor in clock.frame..end {
                let at = start(cursor, frames, rate, clock, clock.mono_ns).unwrap();
                assert!(at >= end as f64 / hz);
            }
        }
    }

    #[test]
    fn reject_stale_route_change_and_incoherent_anchors() {
        let a = anchor(44100);
        for (frame, frames, rate, now) in [
            (48882, 882, 44100, 21000000),
            (48882, 882, 44100, 999999),
            (48882, 882, 48000, 1000001),
            (47999, 882, 44100, 1000001),
            (48883, 882, 44100, 1000001),
            (48882, 256, 44100, 1000001),
            (48000, 0, 44100, 1000001),
        ] {
            assert_eq!(start(frame, frames, rate, a, now), None);
        }
    }
}
