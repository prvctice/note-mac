//! Monitor-path latency, measured headlessly: an impulse is fed through the
//! input callback (`InputProcessor`, as the virtual and device inputs use it)
//! and found again at the output.
//!
//! "Excluding device latency" uses CPAL's own accounting. An input frame's
//! capture time is its callback time minus one input buffer (plus the
//! driver's safety offset), and an output buffer plays one output buffer
//! (plus safety) after its callback. Both of those are device latency. What
//! is left, and measured here, is the time the monitor path itself adds:
//!
//! `extra = (output callback time + slot / rate) - capture time - input buffer`
//!
//! A duplex host that copies each input buffer straight into the same
//! cycle's output adds 0. NOTE runs separate input and output streams, so a
//! ring sits between them: its fill is the extra.
//!
//! Two levels:
//! - `ring`: the input callback, the monitor ring and the resampler, on a
//!   simulated clock, swept over every callback phase.
//! - `renderer`: the whole native renderer (input bus, mixer, master), with
//!   the output pulled straight after each input delivery.
//!
//! Run `cargo test --release --test monitor_latency -- --nocapture` for the table.
//!
//! Baseline before the P5 pass (ring target `max(2·pull, pull+burst, 256) + 64`),
//! same input and output rate and block, loop settled, mean over 16 phases:
//!
//! | rate  | block | ring ms | renderer ms (ring at phase 0 + mixer) |
//! |-------|-------|---------|---------------------------------------|
//! | 44.1k | 128   | 5.66    | 16.17 (5.84 + 10.33)                  |
//! | 44.1k | 512   | 17.62   | 28.68 (18.34 + 10.34)                 |
//! | 48k   | 128   | 5.20    | 15.35 (5.36 + 9.99)                   |
//! | 48k   | 256   | 8.85    |                                       |
//! | 48k   | 512   | 16.19   | 26.85 (16.85 + 10.00)                 |
//! | 96k   | 128   | 2.60    | 10.68 (2.68 + 8.00)                   |
//! | 96k   | 512   | 8.09    | 16.43 (8.43 + 8.00)                   |
//!
//! After (ring target `pull + burst + 32 frames at 48 kHz`, floor 128 frames
//! at 48 kHz, both scaled with the rate):
//!
//! | rate  | block | ring ms | renderer ms (ring at phase 0 + mixer) |
//! |-------|-------|---------|---------------------------------------|
//! | 44.1k | 128   | 4.77    | 15.28 (4.95 + 10.34)                  |
//! | 44.1k | 512   | 16.73   | 27.80 (17.46 + 10.34)                 |
//! | 48k   | 128   | 4.45    | 14.60 (4.61 + 10.00)                  |
//! | 48k   | 256   | 8.10    |                                       |
//! | 48k   | 512   | 15.44   | 26.10 (16.10 + 10.00)                 |
//! | 96k   | 128   | 2.60    | 10.68 (2.68 + 8.00) (same target)     |
//! | 96k   | 512   | 8.09    | 16.43 (8.43 + 8.00)                   |
//!
//! The device now asks for 256-frame buffers at 48 kHz where macOS defaults
//! to 512, which moves the ring from the 512 row (16.19 ms before) to the
//! 256 row (8.10 ms) once the input asks for the same size.
//!
//! The mixer share is the input bus's 6 ms compressor look-ahead plus the
//! master's 4x guard (480 frames at 48 kHz); package P6 owns it.
use note_native_audio::audio_input::{input_rings, MonitorResampler};
use note_native_audio::render::{AudioRoute, MixerControl, Renderer};
use std::sync::atomic::Ordering;

/// Long enough for the monitor's fill loop (4 s proportional time) to settle.
const SETTLE_SECONDS: f64 = 12.0;

/// One run of the ring path. The output callback runs `phase` (0..1) of an
/// output period after an input delivery. Returns the impulse's extra delay
/// in output frames (fractional, from the energy centroid).
fn ring_extra(rate: u32, in_block: usize, out_block: usize, phase: f64) -> f64 {
    let (mut processor, _record, monitor, shared) = input_rings();
    processor.attach(rate, 2);
    shared.monitoring.store(true, Ordering::Release);
    let mut resampler = MonitorResampler::new(rate, monitor, shared.clone());
    let r = rate as f64;
    let in_period = in_block as f64 / r;
    let out_period = out_block as f64 / r;
    // Input deliveries at k·in_period (the block's last frame is captured
    // then); output callbacks at phase·out_period + k·out_period.
    let mut t_in = in_period;
    let mut t_out = in_period + phase * out_period;
    let mut next_frame = 0u64;
    let impulse_frame = (SETTLE_SECONDS * r) as u64 + (in_block as u64 * 3) / 7;
    let impulse_capture = impulse_frame as f64 / r;
    let mut buf = vec![0.0f32; in_block * 2];
    let mut out = vec![[0.0f32; 2]; out_block];
    let (mut energy, mut moment) = (0.0f64, 0.0f64);
    let end = impulse_capture + 0.2;
    while t_out < end {
        if t_in <= t_out {
            buf.fill(0.0);
            if (next_frame..next_frame + in_block as u64).contains(&impulse_frame) {
                let k = (impulse_frame - next_frame) as usize;
                buf[2 * k] = 1.0;
                buf[2 * k + 1] = 1.0;
            }
            let first_capture = t_in - in_period;
            processor.process_at(&buf, 2, (first_capture * 1e9) as u64, (t_in * 1e9) as u64);
            next_frame += in_block as u64;
            t_in += in_period;
        } else {
            resampler.render_at(&mut out, (t_out * 1e9) as u64);
            for (j, f) in out.iter().enumerate() {
                let x = f[0] as f64;
                if x != 0.0 {
                    let extra = t_out + j as f64 / r - impulse_capture - in_period;
                    energy += x * x;
                    moment += x * x * extra;
                }
            }
            t_out += out_period;
        }
    }
    let stats = resampler.stats();
    assert_eq!(stats.underruns, 0, "{stats:?}");
    assert!(energy > 0.5, "the impulse came out ({energy})");
    moment / energy * r
}

struct Sweep {
    min: f64,
    mean: f64,
    max: f64,
}

fn ring_sweep(rate: u32, in_block: usize, out_block: usize) -> Sweep {
    let phases = 16;
    let values: Vec<f64> = (0..phases)
        .map(|p| ring_extra(rate, in_block, out_block, (p as f64 + 0.5) / phases as f64))
        .collect();
    Sweep {
        min: values.iter().copied().fold(f64::MAX, f64::min),
        mean: values.iter().sum::<f64>() / phases as f64,
        max: values.iter().copied().fold(f64::MIN, f64::max),
    }
}

/// The whole renderer: input bus, mixer and master. The output is pulled
/// straight after each input delivery (phase 0). Returns the extra delay in
/// frames of the first output sample above half the impulse's peak, and
/// the ring's share of it.
fn renderer_extra(rate: u32, block: usize) -> (f64, f64) {
    let (mut renderer, mut port) = Renderer::new(rate).unwrap();
    let tracks = renderer.take_tracks().unwrap();
    port.commands
        .mixer(MixerControl::Input { track: 0 })
        .unwrap();
    port.shared.monitor_enabled.store(true, Ordering::Release);
    let mut processor = tracks.processor;
    processor.attach(rate, 2);
    tracks.input.monitoring.store(true, Ordering::Release);
    tracks.routes[0].store(AudioRoute::Stereo as u8, Ordering::Release);
    let r = rate as f64;
    let mut buf = vec![0.0f32; block * 2];
    let mut out = vec![0.0f32; block * 2];
    let impulse_frame = (SETTLE_SECONDS * r) as u64 / block as u64 * block as u64 + 5;
    let mut ns = 1_000_000_000u64;
    let mut heard: Vec<(u64, f32)> = Vec::new();
    let mut frame = 0u64;
    while frame < impulse_frame + (0.2 * r) as u64 {
        buf.fill(0.0);
        if (frame..frame + block as u64).contains(&impulse_frame) {
            let k = (impulse_frame - frame) as usize;
            buf[2 * k] = 1.0;
            buf[2 * k + 1] = 1.0;
        }
        processor.process(&buf, 2, ns);
        renderer.output_to_device_at(&mut out, 2, Some((ns, ns)));
        // The output pulled with this delivery starts at input frame `frame
        // + block` on the shared clock (same rate, no drift).
        for (j, s) in out.as_chunks::<2>().0.iter().enumerate() {
            if s[0] != 0.0 {
                heard.push((frame + block as u64 + j as u64, s[0].abs()));
            }
        }
        while port.capture.pop().is_ok() {}
        while port.acknowledgments.pop().is_ok() {}
        frame += block as u64;
        ns += (block as f64 / r * 1e9) as u64;
    }
    assert_eq!(port.shared.fault.load(Ordering::Acquire), 0);
    let peak = heard.iter().fold(0.0f32, |m, h| m.max(h.1));
    assert!(peak > 0.05, "the impulse reached the output ({peak})");
    let first = heard.iter().find(|h| h.1 >= 0.5 * peak).unwrap().0;
    // extra = output time - capture time - one input buffer.
    let extra = first as f64 - impulse_frame as f64 - block as f64;
    let ring = ring_extra(rate, block, block, 1e-6);
    (extra, ring)
}

fn ms(frames: f64, rate: u32) -> f64 {
    frames / rate as f64 * 1e3
}

#[test]
fn monitor_path_latency_table() {
    println!("ring path (input callback -> ring -> resampler), extra over device latency");
    println!("rate   in/out  min ms  mean ms  max ms  (frames mean)");
    for rate in [44100u32, 48000, 96000] {
        for block in [128usize, 256, 512] {
            let s = ring_sweep(rate, block, block);
            println!(
                "{rate:>6} {block:>4}/{block:<4} {:>6.2} {:>7.2} {:>7.2}  ({:.0})",
                ms(s.min, rate),
                ms(s.mean, rate),
                ms(s.max, rate),
                s.mean
            );
        }
    }
    // The ring adds no more than one pull, one input callback and the
    // margin, less half a callback: 4.7 ms at 48 kHz with 128 frames.
    let s = ring_sweep(48000, 128, 128);
    assert!(
        ms(s.max, 48000) <= 4.8,
        "48 kHz, 128 frames: {:.2} ms",
        ms(s.max, 48000)
    );
    let s = ring_sweep(48000, 256, 256);
    assert!(
        ms(s.max, 48000) <= 8.5,
        "48 kHz, 256 frames: {:.2} ms",
        ms(s.max, 48000)
    );
    println!("renderer (ring + input bus + mixer + master), output pulled right after input");
    println!("rate   block  total ms  ring ms  mixer ms");
    for rate in [44100u32, 48000, 96000] {
        for block in [128usize, 512] {
            let (total, ring) = renderer_extra(rate, block);
            println!(
                "{rate:>6} {block:>5} {:>9.2} {:>8.2} {:>9.2}",
                ms(total, rate),
                ms(ring, rate),
                ms(total - ring, rate)
            );
        }
    }
}
