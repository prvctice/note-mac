//! Changing a take's tempo without changing its pitch: Signalsmith Stretch
//! (vendor/, through stretch.cpp) run over the file in blocks. Offline work
//! for an ordinary thread; it allocates and never goes near the audio
//! callback.
use super::decode::Reader;
use super::take::{self, NewTake};
use super::{ImportError, Progress};
use crate::audio_input::free_bytes;
use serde_json::{json, Value};
use std::ffi::{c_int, c_void};
use std::path::{Path, PathBuf};

/// The speeds a take can be changed by (new tempo over old).
pub const MIN_SPEED: f64 = 0.75;
pub const MAX_SPEED: f64 = 4.0 / 3.0;

/// Output frames a pass.
const BLOCK: usize = 4096;

/// The analysis window and the step between windows, in seconds.
#[derive(Clone, Copy, Debug)]
pub(super) struct Preset {
    pub window: f64,
    pub step: f64,
}
/// Chosen by measurement (`audio_import_stretch_presets`).
pub(super) const PRESET: Preset = Preset {
    window: 0.12,
    step: 0.03,
};

extern "C" {
    fn note_stretch_new(channels: c_int, block: c_int, interval: c_int) -> *mut c_void;
    fn note_stretch_free(stretch: *mut c_void);
    fn note_stretch_input_latency(stretch: *const c_void) -> c_int;
    fn note_stretch_output_latency(stretch: *const c_void) -> c_int;
    fn note_stretch_interval(stretch: *const c_void) -> c_int;
    fn note_stretch_output_seek(
        stretch: *mut c_void,
        input: *const *const f32,
        frames: c_int,
    ) -> c_int;
    fn note_stretch_process(
        stretch: *mut c_void,
        input: *const *const f32,
        in_frames: c_int,
        output: *const *mut f32,
        out_frames: c_int,
    ) -> c_int;
    fn note_stretch_flush(
        stretch: *mut c_void,
        output: *const *mut f32,
        out_frames: c_int,
        playback_rate: f32,
    ) -> c_int;
}

const FAILED: &str = "NOTE couldn't change that take's tempo.";

/// One stretcher of one or two channels, over planar buffers.
struct Stretcher {
    raw: *mut c_void,
    channels: usize,
}
impl Drop for Stretcher {
    fn drop(&mut self) {
        // SAFETY: the pointer note_stretch_new returned, freed once.
        unsafe { note_stretch_free(self.raw) };
    }
}
impl Stretcher {
    fn new(channels: usize, rate: u32, preset: Preset) -> Result<Self, ImportError> {
        let frames = |seconds: f64| (seconds * f64::from(rate)).round().max(4.0) as c_int;
        // SAFETY: plain values; a null result is checked.
        let raw = unsafe {
            note_stretch_new(
                channels as c_int,
                frames(preset.window),
                frames(preset.step),
            )
        };
        if raw.is_null() || !(1..=2).contains(&channels) {
            return Err(ImportError::refused(FAILED));
        }
        Ok(Self { raw, channels })
    }
    fn input_latency(&self) -> usize {
        // SAFETY: a live stretcher.
        unsafe { note_stretch_input_latency(self.raw) as usize }
    }
    fn output_latency(&self) -> usize {
        // SAFETY: a live stretcher.
        unsafe { note_stretch_output_latency(self.raw) as usize }
    }
    fn interval(&self) -> usize {
        // SAFETY: a live stretcher.
        unsafe { note_stretch_interval(self.raw) as usize }
    }
    fn pointers(&self, input: &[Vec<f32>], from: usize, frames: usize) -> [*const f32; 2] {
        let mut out = [std::ptr::null(); 2];
        for (pointer, plane) in out.iter_mut().zip(input).take(self.channels) {
            *pointer = plane[from..from + frames].as_ptr();
        }
        out
    }
    fn output(&self, planes: &mut [Vec<f32>], frames: usize) -> [*mut f32; 2] {
        let mut out = [std::ptr::null_mut(); 2];
        for (pointer, plane) in out.iter_mut().zip(planes).take(self.channels) {
            plane.resize(frames, 0.0);
            *pointer = plane.as_mut_ptr();
        }
        out
    }
    /// Line the next output up with the first frame of `input`.
    fn seek(&mut self, input: &[Vec<f32>], frames: usize) -> Result<(), ImportError> {
        let pointers = self.pointers(input, 0, frames);
        // SAFETY: every channel pointer covers `frames` samples.
        let ok = unsafe { note_stretch_output_seek(self.raw, pointers.as_ptr(), frames as c_int) };
        (ok == 1)
            .then_some(())
            .ok_or_else(|| ImportError::refused(FAILED))
    }
    fn process(
        &mut self,
        input: &[Vec<f32>],
        from: usize,
        in_frames: usize,
        out: &mut [Vec<f32>],
        out_frames: usize,
    ) -> Result<(), ImportError> {
        let pointers = self.pointers(input, from, in_frames);
        let targets = self.output(out, out_frames);
        // SAFETY: the pointers cover the frame counts passed.
        let ok = unsafe {
            note_stretch_process(
                self.raw,
                pointers.as_ptr(),
                in_frames as c_int,
                targets.as_ptr(),
                out_frames as c_int,
            )
        };
        (ok == 1)
            .then_some(())
            .ok_or_else(|| ImportError::refused(FAILED))
    }
    fn flush(
        &mut self,
        out: &mut [Vec<f32>],
        frames: usize,
        speed: f64,
    ) -> Result<(), ImportError> {
        let targets = self.output(out, frames);
        // SAFETY: the pointers cover `frames` samples.
        let ok = unsafe {
            note_stretch_flush(self.raw, targets.as_ptr(), frames as c_int, speed as f32)
        };
        (ok == 1)
            .then_some(())
            .ok_or_else(|| ImportError::refused(FAILED))
    }
}

/// The source in planes, held only from where the stretcher still reads;
/// silence follows the end.
struct Source {
    reader: Reader,
    planes: Vec<Vec<f32>>,
    /// The frame `planes` begins at.
    start: usize,
    ended: bool,
    chunk: Vec<f32>,
}
impl Source {
    /// Make frames `from..to` available; returns where `from` is in `planes`.
    fn fill(&mut self, from: usize, to: usize) -> Result<usize, ImportError> {
        let channels = self.planes.len();
        let gone = (from - self.start).min(self.planes[0].len());
        for plane in &mut self.planes {
            plane.drain(..gone);
        }
        self.start += gone;
        while self.start + self.planes[0].len() < to {
            self.chunk.clear();
            if !self.ended {
                self.ended = !self.reader.read(&mut self.chunk)?;
            }
            if self.ended && self.chunk.is_empty() {
                let missing = to - self.start - self.planes[0].len();
                self.chunk.resize(missing * channels, 0.0);
            }
            for frame in self.chunk.chunks_exact(channels) {
                for (plane, &x) in self.planes.iter_mut().zip(frame) {
                    plane.push(x);
                }
            }
        }
        Ok(from - self.start)
    }
}

/// A stretched take.
#[derive(Clone, Debug, PartialEq)]
pub struct Stretched {
    pub path: PathBuf,
    pub frames: u64,
    pub channels: u16,
    pub rate: u32,
    pub peak: f32,
}

/// Write take `id` in `dir`: the take file `source` played at `speed` (the
/// new tempo over its own; 0.75 to 4/3), its pitch unchanged. It is exactly
/// `round(frames / speed)` long, and what was at time `t` is at `t / speed`.
/// `progress` hears how far along it is (0 to 1) and returns `false` to
/// cancel; a cancel or failure leaves nothing behind.
pub fn stretch_take(
    source: &Path,
    dir: &Path,
    id: &str,
    speed: f64,
    progress: Progress<'_>,
) -> Result<Stretched, ImportError> {
    stretch_with(source, dir, id, speed, PRESET, progress)
}

pub(super) fn stretch_with(
    source: &Path,
    dir: &Path,
    id: &str,
    speed: f64,
    preset: Preset,
    progress: Progress<'_>,
) -> Result<Stretched, ImportError> {
    if !(MIN_SPEED - 1e-9..=MAX_SPEED + 1e-9).contains(&speed) {
        return Err(ImportError::refused(
            "That tempo is too far from the take's own to match.",
        ));
    }
    let reader = Reader::open(source, None)?;
    let (rate, channels) = (reader.rate(), reader.channels());
    let frames = reader
        .expected_frames()
        .ok_or_else(|| ImportError::refused(FAILED))?;
    let total = (frames as f64 / speed).round() as u64;
    if total == 0 {
        return Err(ImportError::refused(FAILED));
    }
    let bytes = total.saturating_mul(u64::from(channels) * 4);
    if bytes >= take::MAX_TAKE_BYTES - 1024 {
        return Err(ImportError::refused(super::TOO_LONG));
    }
    take::room_for(free_bytes(dir), bytes)?;
    // The drift measured when the take was recorded still applies to it.
    let notes: Value = std::fs::read(source.with_extension("json"))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or(Value::Null);
    let drift = notes["drift"].as_f64().unwrap_or(1.0);
    let from = source.file_stem().and_then(|s| s.to_str()).map(str::to_owned);

    let count = usize::from(channels);
    let total = total as usize;
    let mut stretcher = Stretcher::new(count, rate, preset)?;
    let (in_latency, out_latency) = (stretcher.input_latency(), stretcher.output_latency());
    // The input the stretcher has taken when `out` frames have come out.
    let taken = |out: usize| ((out + out_latency) as f64 * speed).round() as usize + in_latency;
    let mut source = Source {
        reader,
        planes: vec![Vec::new(); count],
        start: 0,
        ended: false,
        chunk: Vec::new(),
    };
    let mut take = NewTake::create(dir, id, rate, channels)?;
    let mut planes = vec![Vec::new(); count];
    let mut interleaved = Vec::new();
    source.fill(0, taken(0))?;
    stretcher.seek(&source.planes, taken(0))?;
    // The last step is flushed out of the windows already analysed.
    let last = total.saturating_sub(stretcher.interval());
    let mut done = 0;
    while done < total {
        if !progress(done as f32 / total as f32) {
            return Err(ImportError::Cancelled);
        }
        let count_out = if done < last {
            let n = BLOCK.min(last - done);
            let (from, to) = (taken(done), taken(done + n));
            let at = source.fill(from, to)?;
            stretcher.process(&source.planes, at, to - from, &mut planes, n)?;
            n
        } else {
            let n = total - done;
            stretcher.flush(&mut planes, n, speed)?;
            n
        };
        interleaved.clear();
        for i in 0..count_out {
            interleaved.extend(planes.iter().map(|p| {
                let x = p[i];
                if x.is_finite() {
                    x
                } else {
                    0.0
                }
            }));
        }
        take.write(&interleaved)?;
        done += count_out;
    }
    let written = take.finish()?;
    let mut sidecar = json!({
        "rate": rate, "channels": channels, "frames": written, "outputRate": rate,
        "drift": drift, "offsetMs": 0.0, "truncated": notes["truncated"] == true, "error": null,
        "from": from, "speed": speed,
    });
    if let Some(tempo) = notes["tempo"].as_f64() {
        sidecar["tempo"] = json!(tempo * speed);
    }
    if !notes["imported"].is_null() {
        sidecar["imported"] = notes["imported"].clone();
    }
    let peak = take.peak;
    if !progress(1.0) {
        return Err(ImportError::Cancelled);
    }
    let path = take.keep(sidecar)?;
    Ok(Stretched {
        path,
        frames: written,
        channels,
        rate,
        peak,
    })
}

#[cfg(all(test, target_vendor = "apple"))]
mod tests {
    use super::*;
    use crate::audio_input::{read_wav, WavWriter};
    use std::f64::consts::TAU;

    const RATE: u32 = 48_000;
    /// The pad's notes and the bass under the mix (Hz).
    const PAD: [f64; 3] = [220.0, 277.18, 329.63];
    const BASS: f64 = 55.0;

    /// Eight seconds of hits every quarter second; returns their times.
    fn drums() -> (Vec<f32>, Vec<f64>) {
        let mut out = vec![0.0f32; 8 * RATE as usize];
        let mut seed = 1u32;
        let mut times = Vec::new();
        for n in 0..30 {
            let time = 0.25 + f64::from(n) * 0.25;
            times.push(time);
            let start = (time * f64::from(RATE)) as usize;
            for i in 0..RATE as usize / 5 {
                seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                let noise = f64::from(seed >> 16) / 32_768.0 - 1.0;
                let t = i as f64 / f64::from(RATE);
                let x = match n % 4 {
                    0 => (TAU * 60.0 * t).sin() * (-t / 0.06).exp() + noise * (-t / 0.002).exp(),
                    2 => noise * (-t / 0.04).exp(),
                    _ => noise * (-t / 0.012).exp() * 0.5,
                };
                if let Some(v) = out.get_mut(start + i) {
                    *v += (x * 0.5) as f32;
                }
            }
        }
        (out, times)
    }
    fn pad() -> Vec<f32> {
        (0..8 * RATE as usize)
            .map(|i| {
                let t = i as f64 / f64::from(RATE);
                PAD.iter().map(|f| 0.18 * (TAU * f * t).sin()).sum::<f64>() as f32
            })
            .collect()
    }
    fn mix() -> (Vec<f32>, Vec<f64>) {
        let (drums, times) = drums();
        let out = drums
            .iter()
            .zip(pad())
            .enumerate()
            .map(|(i, (&d, p))| {
                let t = i as f64 / f64::from(RATE);
                d * 0.7 + p * 0.6 + (0.25 * (TAU * BASS * t).sin()) as f32
            })
            .collect();
        (out, times)
    }

    fn level(x: &[f32]) -> f64 {
        (x.iter().map(|&v| f64::from(v).powi(2)).sum::<f64>() / x.len() as f64).sqrt()
    }
    fn db(x: f64) -> f64 {
        20.0 * x.max(1e-12).log10()
    }
    /// The frequency of the strongest partial within 2 % of `near`, in cents
    /// from it.
    fn cents(x: &[f32], near: f64) -> f64 {
        let at = |f: f64| {
            let (mut re, mut im) = (0.0, 0.0);
            for (i, &v) in x.iter().enumerate() {
                let w = 0.5 - 0.5 * (TAU * i as f64 / x.len() as f64).cos();
                let a = TAU * f * i as f64 / f64::from(RATE);
                re += f64::from(v) * w * a.cos();
                im += f64::from(v) * w * a.sin();
            }
            re * re + im * im
        };
        // Coarse, then fine around the best.
        let search = |middle: f64, step: f64, steps: i32| {
            (-steps..=steps)
                .map(|i| middle + near * step * f64::from(i))
                .map(|f| (at(f), f))
                .max_by(|a, b| a.0.total_cmp(&b.0))
                .map_or(middle, |best| best.1)
        };
        let best = search(search(near, 0.001, 20), 0.0001, 10);
        1200.0 * (best / near).log2()
    }
    /// How much of each hit leaks ahead of it (dB under the hit), how much of
    /// its peak is left (dB) and how late it lands (ms).
    fn hits(source: &[f32], out: &[f32], times: &[f64], speed: f64) -> (f64, f64, f64) {
        let span = |x: &[f32], time: f64, from: f64, to: f64| {
            let at = |s: f64| ((time + s) * f64::from(RATE)).max(0.0) as usize;
            x[at(from).min(x.len())..at(to).min(x.len())].to_vec()
        };
        let top = |x: &[f32]| x.iter().fold(0.0f32, |m, v| m.max(v.abs()));
        let (mut leak, mut punch, mut late) = (0.0, 0.0, 0.0);
        for &time in &times[1..times.len() - 1] {
            let there = time / speed;
            leak += db(level(&span(out, there, -0.04, -0.006)))
                - db(level(&span(out, there, -0.002, 0.02)));
            let window = span(out, there, -0.03, 0.03);
            punch +=
                db(f64::from(top(&window))) - db(f64::from(top(&span(source, time, -0.005, 0.02))));
            let first = window
                .iter()
                .position(|v| v.abs() >= top(&window) * 0.5)
                .unwrap_or(0);
            late += (first as f64 / f64::from(RATE) - 0.03) * 1000.0;
        }
        let n = (times.len() - 2) as f64;
        (leak / n, punch / n, late / n)
    }
    /// The largest swing of the level from 50 ms to 50 ms.
    fn wobble(x: &[f32]) -> f64 {
        let levels: Vec<f64> = x.chunks_exact(2400).map(|c| db(level(c))).collect();
        let mean = levels.iter().sum::<f64>() / levels.len() as f64;
        (levels.iter().map(|l| (l - mean).powi(2)).sum::<f64>() / levels.len() as f64).sqrt()
    }

    /// The numbers [`PRESET`] was chosen by:
    /// `cargo test --lib audio_import_stretch_presets -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn audio_import_stretch_presets() {
        let dir = std::env::temp_dir().join(format!("note-stretch-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (drum_loop, drum_times) = drums();
        let (full, mix_times) = mix();
        for (name, audio) in [("drums", &drum_loop), ("mix", &full), ("pad", &pad())] {
            let mut writer = WavWriter::create(&dir.join(format!("{name}.wav")), RATE, 1).unwrap();
            writer.write_frames(audio).unwrap();
            writer.finish().unwrap();
        }
        let mut take = 0;
        for (window, step) in [
            (0.12, 0.03),
            (0.1, 0.04),
            (0.08, 0.02),
            (0.06, 0.015),
            (0.045, 0.01),
        ] {
            for speed in [0.75, 0.9, 1.1, MAX_SPEED] {
                let mut run = |name: &str| {
                    take += 1;
                    let got = stretch_with(
                        &dir.join(format!("{name}.wav")),
                        &dir,
                        &format!("take-{take}"),
                        speed,
                        Preset { window, step },
                        &mut |_| true,
                    )
                    .unwrap();
                    read_wav(&got.path).unwrap().samples
                };
                let (drum_out, mix_out, pad_out) = (run("drums"), run("mix"), run("pad"));
                let (leak, punch, late) = hits(&drum_loop, &drum_out, &drum_times, speed);
                let (mix_leak, ..) = hits(&full, &mix_out, &mix_times, speed);
                let body = |x: &[f32]| x[RATE as usize..x.len() - RATE as usize].to_vec();
                let held = body(&pad_out);
                let pitch = PAD
                    .iter()
                    .map(|&f| cents(&held, f).abs())
                    .fold(0.0, f64::max);
                let bass = cents(&body(&mix_out), BASS).abs();
                eprintln!(
                    "window {:3.0} ms step {:2.0} ms speed {speed:.2}: drums pre-echo {leak:6.1} dB, peak {punch:5.1} dB, \
                     late {late:5.1} ms, level {:5.2} dB | mix pre-echo {mix_leak:6.1} dB, level {:5.2} dB, bass {bass:4.1} c | \
                     pad pitch {pitch:4.1} c, level {:5.2} dB, wobble {:4.2} dB",
                    window * 1000.0,
                    step * 1000.0,
                    db(level(&drum_out) / level(&drum_loop)),
                    db(level(&mix_out) / level(&full)),
                    db(level(&held) / level(&body(&pad()))),
                    wobble(&held),
                );
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
