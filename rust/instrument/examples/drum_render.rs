//! Render the stock drum kits offline and silently, and measure them.
//!
//! ```sh
//! export CARGO_INCREMENTAL=0 CARGO_TARGET_DIR="${TMPDIR:-/tmp}/note-drums"
//! cargo run --release --example drum_render [kit-id ...] [--out DIR]
//! ```
//!
//! For each kit (default: every stock kit) it writes, under
//! `artifacts/drums-voice/<kit>/` in the checkout (32-bit float WAV,
//! 48 kHz, stereo):
//!
//! - `pads/<pad>.wav`: the pad struck at velocities 0.3, 0.7 and 1.0;
//! - `groove.wav`: four bars at 96 BPM (kick, snare with ghosts, closed hats
//!   with ratchets, an open hat the closed hat chokes, a clap, a tom fill,
//!   a crash, a shaker) and a landing downbeat.
//!
//! Every hit plays the app's path: the compiled kit's profile started on an
//! `InstrumentEngine` (percussion pool, chokes and all), then the kit's bus
//! head (gain, lowpass, the preset compressor, trim) and its attitude and
//! environment chain. It also writes `artifacts/drums-voice/measure.md`:
//! per pad and velocity the peak, true-peak margin, loudness, crest factor,
//! spectral centroid, DC offset and decay; per kit the groove's figures, a
//! click check at every choke and retrigger, and an aliasing check of the
//! hats' metal bank.
use note_dsp::biquad::{Biquad, Coefficients, Kind};
use note_dsp::compressor::Compressor;
use note_dsp::percussion::{PadParams, PercussionVoice, Variation};
use note_dsp::{Command, InstrumentEngine, Route, VoiceId, VoiceParams};
use note_instrument::chain::NoFiles;
use note_instrument::{compile, CompiledInstrument, ControlValues, KITS};
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

const RATE: f64 = 48000.0;
const VOICES: usize = 96;
/// How far ahead of its onset a hit is admitted (as a host queues).
const LOOKAHEAD: f64 = 0.012;
const BPM: f64 = 96.0;

#[derive(Clone, Copy, Debug)]
struct Hit {
    time: f64,
    note: u8,
    velocity: f64,
}

/// The kit's bus: head, then chain.
struct Bus {
    gain: f32,
    lowpass: Option<[Biquad; 2]>,
    compressor: Compressor,
    trim: f32,
    chain: Option<Box<note_dsp::chain::Chain>>,
    reduction: f32,
}
impl Bus {
    fn new(kit: &CompiledInstrument) -> Self {
        let profile = kit.bus_profile();
        let chain = kit.chain().map(|c| {
            c.prepare(RATE, &c.default_inputs(), &NoFiles)
                .expect("chain prepares")
        });
        let mut compressor = Compressor::new(RATE, profile.compressor).unwrap();
        compressor.warm();
        Self {
            gain: profile.input_gain as f32,
            lowpass: profile.lowpass.map(|hz| {
                [Biquad::new(Coefficients::new(Kind::Lowpass, RATE, hz, 1.0, 0.0).unwrap()); 2]
            }),
            compressor,
            trim: profile.output_gain as f32,
            chain,
            reduction: 0.0,
        }
    }
    fn process(&mut self, x: [f32; 2], notes: f32) -> [f32; 2] {
        let mut y = x.map(|s| s * self.gain);
        if let Some(f) = &mut self.lowpass {
            y[0] = f[0].process(y[0]);
            y[1] = f[1].process(y[1]);
        }
        let y = self.compressor.process(y).map(|s| s * self.trim);
        self.reduction = self.reduction.max(self.compressor.reduction().abs());
        match &mut self.chain {
            Some(chain) => chain.process(
                y,
                &note_dsp::chain::Keys {
                    notes,
                    beat: 0.0,
                    tracks: &[],
                },
            ),
            None => y,
        }
    }
}

/// A rendered piece: the dry engine sum and the bus output.
struct Rendered {
    dry: Vec<[f32; 2]>,
    wet: Vec<[f32; 2]>,
    /// For each choked or retriggered hit: (its onset, the choke frame,
    /// the voice's own samples from 50 ms before the choke to 10 ms after).
    chokes: Vec<(u8, usize, Vec<f32>)>,
    refused: usize,
}

fn render(kit: &CompiledInstrument, hits: &[Hit], seconds: f64) -> Rendered {
    let controls: ControlValues = kit.default_controls();
    let mut engine = Box::new(InstrumentEngine::<VOICES>::new(RATE).unwrap());
    kit.prepare(&mut engine, &[]).unwrap();
    let mut bus = Bus::new(kit);
    let frames = (seconds * RATE) as usize;
    let mut hits: Vec<Hit> = hits.to_vec();
    hits.sort_by(|a, b| a.time.partial_cmp(&b.time).unwrap());
    // Which hit chokes which: the next later hit of the same pad or choke
    // group.
    let pads = kit.pads().unwrap();
    let group = |note: u8| pads.iter().find(|p| p.note == note).map_or(0, |p| p.choke);
    let mut choke_frame: Vec<Option<usize>> = vec![None; hits.len()];
    for (i, h) in hits.iter().enumerate() {
        for later in &hits[i + 1..] {
            let g = group(h.note);
            if later.time > h.time && (later.note == h.note || (g != 0 && group(later.note) == g)) {
                choke_frame[i] = Some((later.time * RATE).ceil() as usize);
                break;
            }
        }
    }
    let mut traces: BTreeMap<u32, (u8, usize, Vec<f32>)> = BTreeMap::new();
    let mut live: Vec<(u32, usize)> = Vec::new();
    let mut next = 0;
    let mut dry = Vec::with_capacity(frames);
    let mut wet = Vec::with_capacity(frames);
    let mut refused = 0;
    for frame in 0..frames {
        let now = frame as f64 / RATE;
        let mut notes = 0.0f32;
        while next < hits.len() && hits[next].time - LOOKAHEAD <= now {
            let h = hits[next];
            let id = next as u32 + 1;
            let params = VoiceParams {
                midi: f64::from(h.note),
                velocity: h.velocity,
                start_time: h.time.max(now),
                ..Default::default()
            };
            match kit.start(
                &mut engine,
                VoiceId(id),
                params,
                &controls,
                Route::default(),
            ) {
                Ok(()) => live.push((id, next)),
                Err(_) => refused += 1,
            }
            if let Some(c) = choke_frame[next] {
                traces.insert(id, (h.note, c, Vec::new()));
            }
            next += 1;
        }
        if hits[..next]
            .iter()
            .any(|h| (h.time * RATE).ceil() as usize == frame)
        {
            notes = hits[..next]
                .iter()
                .filter(|h| (h.time * RATE).ceil() as usize == frame)
                .map(|h| h.velocity as f32)
                .fold(0.0, f32::max);
        }
        let mut sum = [0.0f32; 2];
        engine
            .render_routed_voices(|id, _, _, s| {
                sum[0] += s[0];
                sum[1] += s[1];
                if let Some(VoiceId(id)) = id {
                    if let Some((_, c, trace)) = traces.get_mut(&id) {
                        if frame + 2400 >= *c && frame < *c + 480 {
                            trace.push(s[0] + s[1]);
                        }
                    }
                }
            })
            .unwrap();
        dry.push(sum);
        wet.push(bus.process(sum, notes));
        if frame % 256 == 0 {
            live.retain(|(id, _)| {
                let ended = engine
                    .state(VoiceId(*id))
                    .is_none_or(|s| s.source_ended || s.ended);
                if ended {
                    let _ = engine.command(Command::Clean { id: VoiceId(*id) });
                }
                !ended
            });
        }
    }
    Rendered {
        dry,
        wet,
        chokes: traces.into_values().collect(),
        refused,
    }
}

// ---------------------------------------------------------------------------
// Files.

fn write_wav(path: &Path, frames: &[[f32; 2]]) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let data = frames.len() * 8;
    let mut out = Vec::with_capacity(data + 44);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&((36 + data) as u32).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&3u16.to_le_bytes()); // IEEE float
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&(RATE as u32).to_le_bytes());
    out.extend_from_slice(&((RATE as u32) * 8).to_le_bytes());
    out.extend_from_slice(&8u16.to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&(data as u32).to_le_bytes());
    for f in frames {
        out.extend_from_slice(&f[0].to_le_bytes());
        out.extend_from_slice(&f[1].to_le_bytes());
    }
    std::fs::write(path, out).unwrap();
}

// ---------------------------------------------------------------------------
// Measurement.

/// In-place radix-2 FFT of (re, im).
fn fft(re: &mut [f64], im: &mut [f64]) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let a = -2.0 * std::f64::consts::PI / len as f64;
        for start in (0..n).step_by(len) {
            for k in 0..len / 2 {
                let (s, c) = (a * k as f64).sin_cos();
                let (i, j) = (start + k, start + k + len / 2);
                let tr = re[j] * c - im[j] * s;
                let ti = re[j] * s + im[j] * c;
                re[j] = re[i] - tr;
                im[j] = im[i] - ti;
                re[i] += tr;
                im[i] += ti;
            }
        }
        len <<= 1;
    }
}

/// Power spectrum of `x` (Blackman-Harris, zero-padded to `n`).
fn power(x: &[f32], n: usize) -> Vec<f64> {
    let mut re = vec![0.0; n];
    let mut im = vec![0.0; n];
    let m = x.len().min(n);
    for i in 0..m {
        let t = 2.0 * std::f64::consts::PI * i as f64 / (m - 1).max(1) as f64;
        let w = 0.35875 - 0.48829 * t.cos() + 0.14128 * (2.0 * t).cos() - 0.01168 * (3.0 * t).cos();
        re[i] = f64::from(x[i]) * w;
    }
    fft(&mut re, &mut im);
    (0..n / 2).map(|k| re[k] * re[k] + im[k] * im[k]).collect()
}

fn db(x: f64) -> f64 {
    20.0 * x.max(1e-12).log10()
}

/// The highest inter-sample peak, by 8x windowed-sinc interpolation.
fn true_peak(x: &[[f32; 2]]) -> f64 {
    const TAPS: i64 = 16;
    let mut peak = 0.0f64;
    for ch in 0..2 {
        let s: Vec<f64> = x.iter().map(|f| f64::from(f[ch])).collect();
        for n in 0..s.len() {
            peak = peak.max(s[n].abs());
            // Only near a large sample can the inter-sample peak matter.
            if s[n].abs() < peak * 0.7 {
                continue;
            }
            for phase in 1..8 {
                let t = phase as f64 / 8.0;
                let mut v = 0.0;
                for k in -TAPS + 1..=TAPS {
                    let i = n as i64 + k;
                    if i < 0 || i >= s.len() as i64 {
                        continue;
                    }
                    let d = k as f64 - t;
                    let sinc = (std::f64::consts::PI * d).sin() / (std::f64::consts::PI * d);
                    let w = 0.5 + 0.5 * (std::f64::consts::PI * d / TAPS as f64).cos();
                    v += s[i as usize] * sinc * w;
                }
                peak = peak.max(v.abs());
            }
        }
    }
    peak
}

/// Integrated loudness (ITU-R BS.1770-4 at 48 kHz, LUFS).
fn loudness(x: &[[f32; 2]]) -> f64 {
    let stage = |b: [f64; 3], a: [f64; 3], s: &[f64]| -> Vec<f64> {
        let (mut x1, mut x2, mut y1, mut y2) = (0.0, 0.0, 0.0, 0.0);
        s.iter()
            .map(|&x0| {
                let y0 = b[0] * x0 + b[1] * x1 + b[2] * x2 - a[1] * y1 - a[2] * y2;
                x2 = x1;
                x1 = x0;
                y2 = y1;
                y1 = y0;
                y0
            })
            .collect()
    };
    let k = |s: &[f64]| {
        let s = stage(
            [
                1.535_124_859_586_97,
                -2.691_696_189_406_38,
                1.198_392_810_852_85,
            ],
            [1.0, -1.690_659_293_182_41, 0.732_480_774_215_85],
            s,
        );
        stage(
            [1.0, -2.0, 1.0],
            [1.0, -1.990_047_454_833_98, 0.990_072_250_366_21],
            &s,
        )
    };
    let l = k(&x.iter().map(|f| f64::from(f[0])).collect::<Vec<_>>());
    let r = k(&x.iter().map(|f| f64::from(f[1])).collect::<Vec<_>>());
    let block = (0.4 * RATE) as usize;
    let hop = block / 4;
    let mut blocks = Vec::new();
    let mut start = 0;
    while start + block <= l.len().max(block) {
        let end = (start + block).min(l.len());
        let ms: f64 = (start..end).map(|i| l[i] * l[i] + r[i] * r[i]).sum::<f64>() / block as f64;
        blocks.push(ms);
        start += hop;
    }
    let lufs = |ms: f64| -0.691 + 10.0 * ms.max(1e-20).log10();
    let gated: Vec<f64> = blocks
        .iter()
        .copied()
        .filter(|m| lufs(*m) > -70.0)
        .collect();
    if gated.is_empty() {
        return -100.0;
    }
    let mean = gated.iter().sum::<f64>() / gated.len() as f64;
    let relative = lufs(mean) - 10.0;
    let kept: Vec<f64> = gated.into_iter().filter(|m| lufs(*m) > relative).collect();
    lufs(kept.iter().sum::<f64>() / kept.len().max(1) as f64)
}

struct Figures {
    peak_db: f64,
    true_peak_db: f64,
    lufs: f64,
    crest_db: f64,
    centroid_hz: f64,
    dc: f64,
    decay_ms: f64,
}

fn figures(wet: &[[f32; 2]], dry: &[[f32; 2]]) -> Figures {
    let peak = wet
        .iter()
        .flat_map(|f| f.iter())
        .fold(0.0f32, |m, s| m.max(s.abs())) as f64;
    // RMS over the hit's audible part (down to -60 dB of its peak).
    let mono: Vec<f32> = wet.iter().map(|f| 0.5 * (f[0] + f[1])).collect();
    let last = mono
        .iter()
        .rposition(|s| f64::from(s.abs()) > peak * 1e-3)
        .unwrap_or(0)
        + 1;
    let rms = (wet[..last]
        .iter()
        .map(|f| 0.5 * (f64::from(f[0]).powi(2) + f64::from(f[1]).powi(2)))
        .sum::<f64>()
        / last as f64)
        .sqrt();
    let spectrum = power(&mono[..mono.len().min(16384)], 16384);
    let (mut num, mut den) = (0.0, 0.0);
    for (k, p) in spectrum.iter().enumerate() {
        let f = k as f64 * RATE / 16384.0;
        let m = p.sqrt();
        num += f * m;
        den += m;
    }
    let dc = mono.iter().map(|s| f64::from(*s)).sum::<f64>() / mono.len() as f64;
    // Decay: the dry hit's 5 ms RMS envelope from its peak to 40 dB under.
    let dmono: Vec<f64> = dry.iter().map(|f| 0.5 * f64::from(f[0] + f[1])).collect();
    let w = (0.005 * RATE) as usize;
    let env: Vec<f64> = dmono
        .chunks(w)
        .map(|c| (c.iter().map(|s| s * s).sum::<f64>() / c.len() as f64).sqrt())
        .collect();
    let (top, top_at) = env
        .iter()
        .enumerate()
        .fold((0.0, 0), |m, (i, e)| if *e > m.0 { (*e, i) } else { m });
    let under = env[top_at..]
        .iter()
        .position(|e| *e < top * 0.01)
        .unwrap_or(env.len() - top_at);
    Figures {
        peak_db: db(peak),
        true_peak_db: db(true_peak(wet)),
        lufs: loudness(wet),
        crest_db: db(peak / rms.max(1e-12)),
        centroid_hz: num / den.max(1e-20),
        dc,
        decay_ms: under as f64 * 5.0,
    }
}

/// A trace's high band: a 4th-order highpass at 3 kHz (where a click's
/// energy is and a smooth fade of a low drum has none).
fn high_band(x: &[f32]) -> Vec<f32> {
    let c = Coefficients::new(Kind::Highpass, RATE, 3000.0, 0.707, 0.0).unwrap();
    let (mut a, mut b) = (Biquad::new(c), Biquad::new(c));
    x.iter().map(|s| b.process(a.process(*s))).collect()
}
fn peak(x: &[f32]) -> f32 {
    x.iter().fold(0.0, |m, s| m.max(s.abs()))
}

/// The hats' metal bank alone (no noise, long decays, no variation): the
/// energy away from the squares' own odd harmonics below the output
/// Nyquist frequency, relative to all, in dB.
fn aliasing(sound: &PadParams) -> (f64, f64) {
    let mut p = *sound;
    p.noise.level = 0.0;
    p.click.level = 0.0;
    p.body.level = 0.0;
    p.body.partials.iter_mut().for_each(|q| q.level = 0.0);
    p.metal.decay = 3.0;
    p.metal.low_decay = 3.0;
    p.metal.level = p.metal.level.max(0.5);
    p.variation = Variation::NONE;
    p.highpass = 0.0;
    p.drive = 0.0;
    let mut v = PercussionVoice::new(RATE).unwrap();
    v.start(&p, 1.0, 1);
    // Past the onset (whose step is broadband by nature), 1.4 s of ring.
    for _ in 0..4800 {
        v.next_frame();
    }
    let n = 1 << 16;
    let x: Vec<f32> = (0..n).map(|_| v.next_frame()[0]).collect();
    let spectrum = power(&x, n);
    let bin = RATE / n as f64;
    let mut legit = vec![false; spectrum.len()];
    for i in 0..usize::from(p.metal.count) {
        let f0 = f64::from(p.metal.hz * p.metal.ratios[i]);
        let mut h = 1.0;
        while f0 * h < RATE / 2.0 {
            let k = (f0 * h / bin).round() as i64;
            for d in -8..=8 {
                let j = k + d;
                if j >= 0 && (j as usize) < legit.len() {
                    legit[j as usize] = true;
                }
            }
            h += 2.0;
        }
    }
    let lo = (20.0 / bin) as usize;
    let hi = (20000.0 / bin) as usize;
    let ratio = |spectrum: &[f64]| {
        let total: f64 = spectrum[lo..hi].iter().sum();
        let alias: f64 = spectrum[lo..hi]
            .iter()
            .zip(&legit[lo..hi])
            .filter(|(_, l)| !**l)
            .map(|(p, _)| *p)
            .sum();
        10.0 * (alias / total.max(1e-30)).max(1e-30).log10()
    };
    // The same bank made the naive way for reference: unfiltered squares
    // at the output rate through the same two filters.
    let m = &p.metal;
    let hp = Coefficients::new(
        Kind::Highpass,
        RATE,
        f64::from(m.highpass.max(20.0)),
        0.707,
        0.0,
    )
    .unwrap();
    let bp = Coefficients::new(
        Kind::Bandpass,
        RATE,
        f64::from(m.bandpass),
        f64::from(m.q),
        0.0,
    )
    .unwrap();
    let (mut hp, mut bp) = (Biquad::new(hp), Biquad::new(bp));
    let mut phases = [0.0f64; 6];
    let naive: Vec<f32> = (0..4800 + n)
        .map(|_| {
            let mut x = 0.0;
            for (i, ph) in phases.iter_mut().enumerate().take(usize::from(m.count)) {
                x += if *ph < 0.5 { 1.0 } else { -1.0 };
                *ph = (*ph + f64::from(m.hz * m.ratios[i]) / RATE).fract();
            }
            bp.process(hp.process(x as f32))
        })
        .skip(4800)
        .collect();
    (ratio(&spectrum), ratio(&power(&naive, n)))
}

// ---------------------------------------------------------------------------
// The groove.

fn groove() -> Vec<Hit> {
    let step = 60.0 / BPM / 4.0;
    let swing = 0.55; // MPC swing: the off 16ths move.
    let at = |bar: usize, s: f64| {
        let whole = s.floor();
        let mut t = (bar as f64 * 16.0 + s) * step;
        if (whole as usize) % 2 == 1 && s == whole {
            t += (swing / 0.5 - 1.0) * step;
        }
        t + 0.05
    };
    // A deterministic touch of human velocity.
    let mut seed = 0x2545_F491_4F6C_DD1Du64;
    let mut wobble = move |v: f64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (v + ((seed >> 40) as f64 / (1u64 << 24) as f64 - 0.5) * 0.08).clamp(0.05, 1.0)
    };
    let mut hits = Vec::new();
    let mut hit = |bar: usize, s: f64, note: u8, v: f64, w: &mut dyn FnMut(f64) -> f64| {
        hits.push(Hit {
            time: at(bar, s),
            note,
            velocity: w(v),
        })
    };
    for bar in 0..4 {
        // Kick.
        for (s, v) in [(0.0, 1.0), (6.0, 0.85), (10.0, 0.95)] {
            hit(bar, s, 36, v, &mut wobble);
        }
        if bar == 1 || bar == 3 {
            hit(bar, 9.0, 36, 0.6, &mut wobble);
        }
        // Snare on 2 and 4, ghosts.
        hit(bar, 4.0, 38, 0.95, &mut wobble);
        hit(bar, 12.0, 38, 1.0, &mut wobble);
        hit(bar, 7.0, 38, 0.3, &mut wobble);
        if bar % 2 == 0 {
            hit(bar, 15.0, 38, 0.28, &mut wobble);
        }
        // Clap layered on the backbeat in bars 2 and 4.
        if bar % 2 == 1 {
            hit(bar, 12.0, 39, 0.85, &mut wobble);
        }
        // Closed hats on the 8ths, accents on the beat.
        for e in 0..8 {
            let s = e as f64 * 2.0;
            if bar < 3 && s == 14.0 {
                continue; // The open hat's place.
            }
            if bar == 3 && s >= 12.0 {
                continue; // The fill.
            }
            hit(bar, s, 42, if e % 2 == 0 { 0.8 } else { 0.55 }, &mut wobble);
        }
        // Ratchets: a 3-hit roll into the next beat, a 2-hit on the "e".
        if bar == 1 {
            for r in 0..3 {
                hit(
                    bar,
                    13.0 + r as f64 / 3.0,
                    42,
                    0.45 + 0.15 * r as f64,
                    &mut wobble,
                );
            }
        }
        if bar == 2 {
            for r in 0..2 {
                hit(bar, 5.0 + r as f64 * 0.5, 42, 0.5, &mut wobble);
            }
        }
        // The open hat, choked by the next closed hat.
        if bar < 3 {
            hit(bar, 14.0, 46, 0.75, &mut wobble);
        }
        // Shaker 16ths in the second half.
        if bar >= 2 {
            for s in 0..16 {
                if s % 2 == 1 {
                    hit(bar, s as f64, 56, 0.35, &mut wobble);
                }
            }
        }
    }
    // A crash on the one.
    hit(0, 0.0, 49, 0.9, &mut wobble);
    // The fill: high, mid, low toms.
    for (s, note, v) in [
        (12.0, 48, 0.8),
        (13.0, 48, 0.7),
        (14.0, 45, 0.85),
        (14.5, 45, 0.6),
        (15.0, 41, 0.95),
        (15.5, 41, 0.8),
    ] {
        hit(3, s, note, v, &mut wobble);
    }
    // The landing.
    hit(4, 0.0, 36, 1.0, &mut wobble);
    hit(4, 0.0, 49, 1.0, &mut wobble);
    hits
}

/// Each recipe's dry peak and RMS at velocity 1 with neutral controls.
fn calibrate() {
    use note_dsp::percussion::Controls;
    for name in note_instrument::compile::PERCUSSION_RECIPES {
        let base = note_instrument::compile::percussion_recipe(name).unwrap();
        let mut p = base.with_controls(&Controls::NEUTRAL);
        p.variation = Variation::NONE;
        let mut v = PercussionVoice::new(RATE).unwrap();
        v.start(&p, 1.0, 1);
        let x: Vec<f32> = (0..96000).map(|_| v.next_frame()[0]).collect();
        let peak = x.iter().fold(0.0f32, |m, s| m.max(s.abs()));
        let e: f64 = x.iter().map(|s| f64::from(*s).powi(2)).sum();
        let last = x.iter().rposition(|s| s.abs() > peak * 1e-3).unwrap_or(0) + 1;
        println!(
            "{name:12} peak {:6.1} dB  rms {:6.1} dB  energy {:6.1} dB",
            db(f64::from(peak) / std::f64::consts::FRAC_1_SQRT_2),
            db((e / last as f64).sqrt() / std::f64::consts::FRAC_1_SQRT_2),
            10.0 * (e / RATE).log10()
        );
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--calibrate") {
        calibrate();
        return;
    }
    if args.first().is_some_and(|a| a == "--inspect") {
        inspect(
            &args[1],
            args[2].parse().unwrap(),
            args[3].parse().unwrap(),
            args.get(4).is_some_and(|a| a == "dry"),
        );
        return;
    }
    let mut out = PathBuf::from(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../artifacts/drums-voice"
    ));
    let mut wanted: Vec<String> = Vec::new();
    let mut i = 0;
    while i < args.len() {
        if args[i] == "--out" {
            out = PathBuf::from(&args[i + 1]);
            i += 2;
        } else {
            wanted.push(args[i].clone());
            i += 1;
        }
    }
    let mut md = String::new();
    writeln!(
        md,
        "# Drum kits: measurements\n\nRendered by `rust/instrument/examples/drum_render.rs` at 48 kHz through each kit's bus (head, attitude, environment). Peak and true-peak in dBFS (true peak by 8x sinc interpolation; margin = distance under 0 dBTP), loudness in LUFS (BS.1770, integrated), crest = peak / RMS of the audible hit, centroid of the first 340 ms, DC = mean of the hit, decay = the dry voice's 5 ms RMS envelope from its peak to 40 dB under it.\n"
    )
    .unwrap();
    for (id, json) in KITS {
        if !wanted.is_empty() && !wanted.iter().any(|w| w == id) {
            continue;
        }
        let kit = compile(json).unwrap_or_else(|e| panic!("{id}: {e}"));
        let name = kit.metadata().name.clone();
        let dir = out.join(name.to_lowercase());
        writeln!(md, "## {name} (`{id}`), cost {} units\n", kit.cost()).unwrap();
        writeln!(
            md,
            "| pad | vel | peak dBFS | true peak dBFS | margin dB | LUFS | crest dB | centroid Hz | DC | decay ms |\n|---|---|---|---|---|---|---|---|---|---|"
        )
        .unwrap();
        let pads = kit.pads().unwrap();
        let mut worst_dc = 0.0f64;
        for pad in &pads {
            let spacing = 2.5;
            let hits: Vec<Hit> = [0.3, 0.7, 1.0]
                .iter()
                .enumerate()
                .map(|(i, v)| Hit {
                    time: 0.05 + i as f64 * spacing,
                    note: pad.note,
                    velocity: *v,
                })
                .collect();
            let r = render(&kit, &hits, 0.05 + 3.0 * spacing);
            write_wav(&dir.join("pads").join(format!("{}.wav", pad.name)), &r.wet);
            for (i, v) in [0.3, 0.7, 1.0].iter().enumerate() {
                let from = ((0.05 + i as f64 * spacing) * RATE) as usize - 240;
                let to = from + (spacing * RATE) as usize;
                let f = figures(&r.wet[from..to], &r.dry[from..to]);
                worst_dc = worst_dc.max(f.dc.abs());
                writeln!(
                    md,
                    "| {} | {v} | {:.1} | {:.1} | {:.1} | {:.1} | {:.1} | {:.0} | {:.1e} | {:.0} |",
                    pad.label,
                    f.peak_db,
                    f.true_peak_db,
                    -f.true_peak_db,
                    f.lufs,
                    f.crest_db,
                    f.centroid_hz,
                    f.dc,
                    f.decay_ms
                )
                .unwrap();
            }
        }
        let hits = groove();
        let end = hits.iter().map(|h| h.time).fold(0.0, f64::max) + 3.0;
        let r = render(&kit, &hits, end);
        write_wav(&dir.join("groove.wav"), &r.wet);
        let f = figures(&r.wet, &r.dry);
        writeln!(
            md,
            "\n**Groove** (4 bars at 96 BPM, 55% swing, then a landing): peak {:.1} dBFS, true peak {:.1} dBFS (margin {:.1} dB), {:.1} LUFS, crest {:.1} dB, centroid {:.0} Hz, DC {:.1e}; bus head compressor at most {:.1} dB; {} hits refused.\n",
            f.peak_db, f.true_peak_db, -f.true_peak_db, f.lufs, f.crest_db, f.centroid_hz, f.dc,
            r_reduction(&kit, &hits, end), r.refused
        )
        .unwrap();
        // Click check: each choked or retriggered voice's own fade. A click
        // is energy above 3 kHz the voice did not already have: compare the
        // fade's high band (from the choke to 10 ms after) with the 50 ms
        // before it, and the fade's largest step with the steps before it.
        let mut worst = (f32::NEG_INFINITY, 0.0f32, String::new());
        for (note, _, trace) in &r.chokes {
            if trace.len() < 2400 + 240 {
                continue;
            }
            let hp = high_band(trace);
            let before = peak(&hp[480..2400]);
            let fade = peak(&hp[2400..]);
            let rise = 20.0 * fade.max(1e-9).log10();
            let step_before = trace[..2400]
                .windows(2)
                .map(|w| (w[1] - w[0]).abs())
                .fold(0.0, f32::max);
            let step_fade = trace[2399..]
                .windows(2)
                .map(|w| (w[1] - w[0]).abs())
                .fold(0.0, f32::max);
            if rise > worst.0 {
                worst = (
                    rise,
                    step_fade / step_before.max(1e-9),
                    format!(
                        "pad {note}: high band {:.1} dBFS in the fade, {:.1} dBFS before",
                        db(f64::from(fade)),
                        db(f64::from(before))
                    ),
                );
            }
        }
        writeln!(
            md,
            "**Chokes and retriggers**: {} voices faded (4 ms raised cosine). A click is broadband: it would put energy above 3 kHz near the drum's own level (-10 to -40 dBFS). The loudest high band in any fade is {:.1} dBFS ({}); the largest sample step in a fade is {:.2}x the largest before it.\n",
            r.chokes.len(),
            worst.0,
            worst.2,
            worst.1
        )
        .unwrap();
        for note in [42u8, 46] {
            let p = kit
                .percussion_profile(
                    RATE,
                    &VoiceParams {
                        midi: f64::from(note),
                        velocity: 1.0,
                        ..Default::default()
                    },
                    &kit.default_controls(),
                )
                .unwrap();
            if let Some(sound) = p.sound {
                let (ours, naive) = aliasing(&sound);
                writeln!(
                    md,
                    "**Aliasing, pad {note}**: energy off the metal bank's own harmonics, 20 Hz-20 kHz: {ours:.1} dB relative to all (the same squares made naively at 48 kHz through the same filters: {naive:.1} dB).\n"
                )
                .unwrap();
            }
        }
        writeln!(md, "Largest DC offset of any hit: {worst_dc:.1e}.\n").unwrap();
        eprintln!("{name}: done");
    }
    std::fs::create_dir_all(&out).unwrap();
    std::fs::write(out.join("measure.md"), md).unwrap();
    eprintln!("wrote {}", out.display());
}

/// The bus head compressor's deepest gain reduction over a render (dB).
fn r_reduction(kit: &CompiledInstrument, hits: &[Hit], seconds: f64) -> f32 {
    let r = render(kit, hits, seconds);
    let mut bus = Bus::new(kit);
    for f in &r.dry {
        bus.process(*f, 0.0);
    }
    bus.reduction
}

/// Print one hit's envelope, pitch and band energies (diagnostics).
fn inspect(kit: &str, note: u8, velocity: f64, dry: bool) {
    let json = note_instrument::kit(kit).expect("a stock kit id");
    let kit = compile(json).unwrap();
    let r = render(
        &kit,
        &[Hit {
            time: 0.05,
            note,
            velocity,
        }],
        2.5,
    );
    let x: Vec<f32> = if dry { &r.dry } else { &r.wet }
        .iter()
        .skip((0.05 * RATE) as usize)
        .map(|f| 0.5 * (f[0] + f[1]))
        .collect();
    let peak = x.iter().fold(0.0f32, |m, s| m.max(s.abs()));
    println!("peak {:.1} dBFS (mono)", db(f64::from(peak)));
    // Envelope in 10 ms steps (RMS dB), first 600 ms.
    let w = (0.01 * RATE) as usize;
    let env: Vec<String> = x
        .chunks(w)
        .take(60)
        .map(|c| {
            let r = (c.iter().map(|s| f64::from(*s).powi(2)).sum::<f64>() / c.len() as f64).sqrt();
            format!("{:.0}", db(r))
        })
        .collect();
    println!("env/10ms: {}", env.join(" "));
    // Pitch by zero crossings over 5 ms windows (meaningful for bodies).
    let mut pitch = Vec::new();
    for k in 0..24 {
        let a = k * (0.005 * RATE) as usize;
        let b = a + (0.005 * RATE) as usize;
        let seg = &x[a..b.min(x.len())];
        let crossings = seg.windows(2).filter(|p| p[0] <= 0.0 && p[1] > 0.0).count();
        pitch.push(format!("{}", crossings * 200));
    }
    println!("pitch/5ms (zero-crossing Hz): {}", pitch.join(" "));
    // Band energies over the hit.
    let n = 1 << 15;
    let spectrum = power(&x[..x.len().min(n)], n);
    let bands = [
        (20.0, 60.0),
        (60.0, 200.0),
        (200.0, 800.0),
        (800.0, 3000.0),
        (3000.0, 8000.0),
        (8000.0, 20000.0),
    ];
    let total: f64 = spectrum.iter().sum();
    let parts: Vec<String> = bands
        .iter()
        .map(|(lo, hi)| {
            let e: f64 = spectrum
                .iter()
                .enumerate()
                .filter(|(k, _)| {
                    let f = *k as f64 * RATE / n as f64;
                    f >= *lo && f < *hi
                })
                .map(|(_, p)| *p)
                .sum();
            format!(
                "{lo:.0}-{hi:.0}: {:.0} dB",
                10.0 * (e / total).max(1e-12).log10()
            )
        })
        .collect();
    println!("bands: {}", parts.join(", "));
    // The front: the first 30 ms, centred in a 60 ms window (so the
    // window does not hide the onset).
    let all: Vec<f32> = if dry { &r.dry } else { &r.wet }
        .iter()
        .map(|f| 0.5 * (f[0] + f[1]))
        .collect();
    let onset = (0.05 * RATE) as usize;
    let front = &all[onset - (0.025 * RATE) as usize..onset + (0.035 * RATE) as usize];
    let spectrum = power(front, 4096);
    let total: f64 = spectrum.iter().sum();
    let _ = &x;
    let parts: Vec<String> = bands
        .iter()
        .map(|(lo, hi)| {
            let e: f64 = spectrum
                .iter()
                .enumerate()
                .filter(|(k, _)| {
                    let f = *k as f64 * RATE / 4096.0;
                    f >= *lo && f < *hi
                })
                .map(|(_, p)| *p)
                .sum();
            format!(
                "{lo:.0}-{hi:.0}: {:.0} dB",
                10.0 * (e / total).max(1e-12).log10()
            )
        })
        .collect();
    println!("front 30 ms: {}", parts.join(", "));
}
