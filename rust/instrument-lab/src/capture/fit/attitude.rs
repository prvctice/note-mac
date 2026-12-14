//! The attitude fit: the treatment a recording carries (tone edges and head
//! bump, compression, saturation, tape wow, flutter, losses and hiss, the
//! noise floor's hum and crackle) as a `note.character/1` attitude chain.
//!
//! [`measure`] reads the quantities a chain can reproduce from a capture
//! report. The same function reads the recording (the targets) and the
//! probe render (the fitted chain on a known instrument), so the closed
//! loop compares like with like and the analysis's own biases cancel.
//! [`initial`] maps the targets to block parameters by the blocks' stated
//! laws; [`update`] corrects them from a probe measurement.
use super::super::{CaptureReport, Issue};
use super::report::{Entry, Status};
use super::{clampf, fmt, Correction, STEP};
use serde_json::{json, Value};

/// Speed change (%) of a peak pitch deviation in cents.
pub fn percent(cents: f64) -> f64 {
    100.0 * (2f64.powf(cents / 1200.0) - 1.0)
}

/// The tape block's high edge at `hf_loss`, measured on the block itself:
/// an impulse through a `tape` with wow, flutter, drift, bump, hiss and age
/// at rest, and the frequency above 2 kHz where its response falls 3 dB
/// under its 0.8-2.5 kHz level (as the analysis reads an edge). Whatever
/// law the block gives `hf_loss`, the fit inverts the block as it plays.
pub fn tape_edge(hf_loss: f64) -> Option<f64> {
    use note_dsp::chain::{BlockSpec, Chain, ChainSpec, Field, Keys, Kind};
    const RATE: f64 = 48000.0;
    const N: usize = 16384;
    let mut block = BlockSpec::new(Kind::Tape, Field::Attitude);
    for (name, value) in [
        ("wow", 0.0),
        ("flutter", 0.0),
        ("drift", 0.0),
        ("bump_db", 0.0),
        ("hiss_db", -120.0),
        ("age", 0.0),
        ("hf_loss", hf_loss),
    ] {
        block = block.with(name, None, value).ok()?;
    }
    let spec = ChainSpec {
        blocks: vec![block],
        seed: 1,
    };
    let mut chain = Chain::prepare(&spec, RATE).ok()?;
    let mut re: Vec<f64> = (0..N)
        .map(|i| {
            let x = if i == 0 { 1.0 } else { 0.0 };
            f64::from(chain.process([x, x], &Keys::NONE)[0])
        })
        .collect();
    let mut im = vec![0.0; N];
    super::super::dsp::Fft::new(N).forward(&mut re, &mut im);
    let bin = RATE / N as f64;
    let power: Vec<f64> = (0..=N / 2).map(|k| re[k] * re[k] + im[k] * im[k]).collect();
    let band = |lo: f64, hi: f64| {
        let ks: Vec<usize> = (0..power.len())
            .filter(|&k| (lo..=hi).contains(&(k as f64 * bin)))
            .collect();
        ks.iter().map(|&k| power[k]).sum::<f64>() / ks.len().max(1) as f64
    };
    let target = 0.5 * band(800.0, 2500.0);
    let from = (2000.0 / bin) as usize;
    (from..power.len() - 1).find_map(|k| {
        (power[k] >= target && power[k + 1] < target).then(|| {
            let t = (power[k] - target) / (power[k] - power[k + 1]);
            ((k as f64).ln() + t * ((k + 1) as f64 / k as f64).ln()).exp() * bin
        })
    })
}
/// The third harmonic against the fundamental (dB) that a `saturation`
/// block (`curve`, `bias`, `drive_db`) gives a sine of peak `amplitude`
/// at its input, measured on the block itself after its loudness tracking
/// settles: the level-dependent harmonic growth the analysis reads, by
/// whatever law the block runs (it restores level, so a drive no longer
/// shows as a loss of it).
pub fn saturation_h3_db(curve: &str, bias: f64, drive_db: f64, amplitude: f64) -> Option<f64> {
    use note_dsp::chain::{BlockSpec, Chain, ChainSpec, Field, Keys, Kind, SaturationCurve};
    const RATE: f64 = 48000.0;
    const HZ: f64 = 187.5; // a whole number of cycles in the window
    let curve = match curve {
        "tube" => SaturationCurve::Tube,
        "transformer" => SaturationCurve::Transformer,
        _ => SaturationCurve::Tape,
    };
    let block = BlockSpec::new(
        Kind::Saturation {
            curve,
            oversampling: 2,
        },
        Field::Attitude,
    )
    .with("drive_db", None, drive_db)
    .ok()?
    .with("bias", None, bias)
    .ok()?;
    let mut chain = Chain::prepare(
        &ChainSpec {
            blocks: vec![block],
            seed: 1,
        },
        RATE,
    )
    .ok()?;
    let settle = (1.5 * RATE) as usize;
    let window = 8192usize; // 32 cycles of 187.5 Hz
    let mut out = Vec::with_capacity(window);
    for i in 0..settle + window {
        let x = (amplitude * (2.0 * std::f64::consts::PI * HZ * i as f64 / RATE).sin()) as f32;
        let y = chain.process([x, x], &Keys::NONE)[0];
        if i >= settle {
            out.push(f64::from(y));
        }
    }
    let bin = |k: f64| {
        let (mut re, mut im) = (0.0, 0.0);
        for (i, v) in out.iter().enumerate() {
            let p = 2.0 * std::f64::consts::PI * k * HZ * i as f64 / RATE;
            re += v * p.cos();
            im += v * p.sin();
        }
        (re * re + im * im).sqrt()
    };
    let (h1, h3) = (bin(1.0), bin(3.0));
    (h1 > 0.0).then(|| 20.0 * (h3.max(1e-12) / h1).log10())
}
/// The drive (dB) at which the block gives `h3_db` at `amplitude`: a
/// bisection over its range (the harmonic grows with the drive). `None`
/// when even the most drive gives less.
pub fn drive_for_h3(curve: &str, bias: f64, h3_db: f64, amplitude: f64) -> Option<f64> {
    let at = |d: f64| saturation_h3_db(curve, bias, d, amplitude).unwrap_or(-300.0);
    let (mut lo, mut hi) = (0.0f64, 36.0f64);
    if at(hi) < h3_db {
        return None;
    }
    if at(lo) >= h3_db {
        return Some(0.0);
    }
    for _ in 0..24 {
        let mid = 0.5 * (lo + hi);
        if at(mid) < h3_db {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    Some(0.5 * (lo + hi))
}

/// The `hf_loss` whose measured edge ([`tape_edge`]) is `edge`: a
/// bisection in log frequency over the parameter's range (the edge rises
/// with the parameter). `None` when even the widest setting is darker or
/// the narrowest brighter than `edge`.
pub fn hf_loss_for_edge(edge: f64) -> Option<f64> {
    let (mut lo, mut hi) = (1500.0f64, 22000.0f64);
    // No edge above 2 kHz: darker than any edge the analysis reads there.
    let at = |x: f64| tape_edge(x).unwrap_or(0.0);
    if at(lo) > edge * 1.01 || at(hi) < edge * 0.99 {
        return None;
    }
    for _ in 0..40 {
        let mid = (lo * hi).sqrt();
        if at(mid) < edge {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    Some((lo * hi).sqrt())
}

/// Wow under this peak deviation (cents, 0.09 % of speed) is taken as the
/// analysis's own scatter (a compressor's gain moves read as up to about a
/// cent) and not carried; real tape wow is several cents.
pub const WOW_FLOOR_CENTS: f64 = 1.5;
/// Flutter under this (cents) is likewise not carried.
pub const FLUTTER_FLOOR_CENTS: f64 = 0.75;
/// Wow or flutter read with less confidence than this is not carried on its
/// depth's significance alone: in a reverberant take a reverb's modulated
/// tail reads as flutter at a few hundredths of confidence, and carrying it
/// doubles the wobble.
pub const MOD_CONFIDENCE: f64 = 0.15;
/// Notes whose own fits must carry one wobble, in one phase, for it to be
/// carried below [`MOD_CONFIDENCE`]: the analysis's direct test of what the
/// confidence floor stood in for. A reverb's modulated tail bends each
/// note its own way and fails it; a tape played into a room keeps its one
/// phase through every note even where the room's interference leaves the
/// depth's significance low (a 0.3 % wow through the known room: about 5
/// standard errors, confidence 0.12, three notes agreeing).
pub const MOD_NOTES: usize = 2;
/// Whether a wow or flutter reading is evidence enough to carry.
fn carried(m: &super::super::modulation::Mod) -> bool {
    m.confidence >= MOD_CONFIDENCE || (m.confidence > 0.0 && m.notes >= MOD_NOTES)
}

/// What a chain can reproduce, as the capture analysis reads it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Measure {
    /// Hiss RMS (dBFS) on a clean noise floor.
    pub hiss_db: Option<f64>,
    pub hiss_confidence: f64,
    /// Where the hiss's own spectrum falls 3 dB under its 0.8-2.5 kHz level
    /// (the playback losses, whatever the instrument).
    pub hiss_edge: Option<f64>,
    /// The music's -3 dB edges, when the hiss shares them (the chain's;
    /// an edge only the music shows is the instrument's own tone).
    pub high_edge: Option<f64>,
    pub low_edge: Option<f64>,
    /// How sure the edges are (the hiss spectrum's, the tone's).
    pub edge_confidence: f64,
    /// The tone's head bump (Hz, dB) and how sure it is.
    pub bump: Option<(f64, f64)>,
    pub bump_confidence: f64,
    /// Wow and flutter: (rate Hz, peak cents, confidence).
    pub wow: Option<(f64, f64, f64)>,
    pub flutter: Option<(f64, f64, f64)>,
    /// Saturation: the generated third harmonic against the fundamental
    /// at the loudest frame (dB), the output peak it was read at (linear),
    /// its character and confidence.
    pub drive: Option<(f64, f64, Option<&'static str>, f64)>,
    /// Compression: threshold at the output (dBFS), ratio, release (s,
    /// when told apart), confidence.
    pub compression: Option<(f64, f64, Option<f64>, f64)>,
    /// Hum: (level dBFS, mains Hz, second harmonic re the fundamental).
    pub hum: Option<(f64, f64, f64)>,
    pub hum_confidence: f64,
    /// Crackle: (clicks per second, level dBFS).
    pub crackle: Option<(f64, f64)>,
    pub crackle_confidence: f64,
}

/// 1/3-octave band levels as power density (dB per Hz, up to a constant):
/// a band's level grows with its width, which grows with its centre, so
/// white hiss's band levels rise 3 dB an octave and an edge read on them
/// sits well above the -3 dB point of the loss that shaped it.
fn density(bands: &[(f64, f64)]) -> Vec<(f64, f64)> {
    bands
        .iter()
        .map(|(f, v)| (*f, v - 10.0 * f.log10()))
        .collect()
}

/// Where a 1/3-octave noise spectrum's power density falls 3 dB under its
/// 0.8-2.5 kHz level, above 2.5 kHz (interpolated in log frequency): the
/// -3 dB point of the losses that shaped white hiss.
pub fn noise_edge(bands: &[(f64, f64)]) -> Option<f64> {
    let bands = &density(bands);
    let reference: Vec<f64> = bands
        .iter()
        .filter(|(f, _)| (800.0..=2500.0).contains(f))
        .map(|(_, v)| *v)
        .collect();
    if reference.is_empty() {
        return None;
    }
    let level = 10.0
        * (reference.iter().map(|v| 10f64.powf(v / 10.0)).sum::<f64>() / reference.len() as f64)
            .log10()
        - 3.0;
    let above: Vec<&(f64, f64)> = bands.iter().filter(|(f, _)| *f > 2000.0).collect();
    for w in above.windows(2) {
        let ((f0, v0), (f1, v1)) = (*w[0], *w[1]);
        if v0 >= level && v1 < level {
            let t = (v0 - level) / (v0 - v1);
            return Some((f0.ln() + t * (f1.ln() - f0.ln())).exp());
        }
    }
    None
}

/// Where a 1/3-octave noise spectrum's power density falls 3 dB under its
/// 0.8-2.5 kHz level, below 800 Hz.
pub fn noise_low_edge(bands: &[(f64, f64)]) -> Option<f64> {
    let bands = &density(bands);
    let reference: Vec<f64> = bands
        .iter()
        .filter(|(f, _)| (800.0..=2500.0).contains(f))
        .map(|(_, v)| *v)
        .collect();
    if reference.is_empty() {
        return None;
    }
    let level = 10.0
        * (reference.iter().map(|v| 10f64.powf(v / 10.0)).sum::<f64>() / reference.len() as f64)
            .log10()
        - 3.0;
    let below: Vec<&(f64, f64)> = bands.iter().filter(|(f, _)| *f < 1000.0).collect();
    for w in below.windows(2).rev() {
        let ((f0, v0), (f1, v1)) = (*w[0], *w[1]);
        if v1 >= level && v0 < level {
            let t = (v1 - level) / (v1 - v0);
            return Some((f1.ln() + t * (f0.ln() - f1.ln())).exp());
        }
    }
    None
}

pub fn measure(report: &CaptureReport) -> Measure {
    let a = &report.attitude;
    let nf = &a.noise_floor;
    let mut m = Measure::default();
    if nf.measured && nf.hiss.present && nf.hiss.level_db.is_finite() {
        m.hiss_db = Some(nf.hiss.level_db);
        m.hiss_confidence = if nf.clean {
            nf.confidence
        } else {
            0.3 * nf.confidence
        };
        // An edge in the top octave is a converter's, a microphone's or
        // the resampling's as much as a medium's: not taken as a tape.
        if nf.clean {
            m.hiss_edge = noise_edge(&nf.bands).filter(|e| *e < 14000.0);
        }
    }
    let t = &a.tone;
    // A high edge is the chain's only when the hiss shares it: a dark
    // instrument's own roll-off can be as steep as any filter, and it is
    // already in the samples.
    if let Some(h3) = t.high_3db {
        if !t.limited_by_rate && h3 < 15000.0 && t.edge_in_noise {
            m.high_edge = Some(h3);
        }
    }
    m.edge_confidence = if m.hiss_edge.is_some() {
        nf.confidence
    } else {
        t.confidence
    };
    // A low edge is a filter (not the instrument's own bottom) when the
    // hiss is cut at the same place, within a third of an octave.
    if let (Some(l3), Some(hl)) = (t.low_3db, m.hiss_edge.and(noise_low_edge(&nf.bands))) {
        if l3 > 25.0 && (l3 / hl).log2().abs() < 1.0 / 3.0 {
            m.low_edge = Some(l3);
        }
    }
    if let Some(r) = t.resonances.iter().find(|r| r.kind == "head_bump") {
        m.bump = Some((r.hz, r.gain_db));
        // A bump of a few dB over its flanks is clear; 2.5 dB is the
        // analysis's least.
        m.bump_confidence = t.confidence * clampf(r.gain_db / 6.0, 0.0, 1.0);
    }
    let md = &a.modulation;
    m.wow = md
        .wow
        .as_ref()
        .filter(|w| w.depth_cents >= WOW_FLOOR_CENTS && carried(w))
        .map(|w| (w.rate_hz, w.depth_cents, w.confidence));
    m.flutter = md
        .flutter
        .as_ref()
        .filter(|w| w.depth_cents >= FLUTTER_FLOOR_CENTS && carried(w))
        .map(|w| (w.rate_hz, w.depth_cents, w.confidence));
    let s = &a.saturation;
    if s.verdict == "detected" {
        // The analysis's equivalent tanh drive is the third harmonic it
        // read, on tanh's law: back to that harmonic.
        if let Some(d) = s.drive {
            let peak = 10f64.powf(a.dynamics.peak_db / 20.0);
            if peak > 0.0 && d > 0.0 {
                let h3 = super::super::saturation::tanh_h3_db(d);
                m.drive = Some((h3, peak, s.character, s.confidence));
            }
        }
    }
    // Only a detected compressor is fitted: "possible" (one knee, or knees
    // that disagree) and "unknown" are not evidence of one.
    let c = &a.dynamics.compression;
    if c.verdict == "detected" {
        if let (Some(t), Some(r)) = (c.threshold_db, c.ratio) {
            let release = c
                .release_ms
                .filter(|_| c.confidence >= 0.5)
                .map(|ms| ms / 1000.0);
            m.compression = Some((t, r, release, c.confidence));
        }
    }
    if let Some(h) = &nf.hum {
        let second = h
            .harmonics
            .iter()
            .find(|(k, _, _)| *k == 2)
            .map_or(0.3, |(_, _, l)| 10f64.powf((l - h.level_db) / 20.0));
        m.hum = Some((h.level_db, h.mains_hz, second));
        // Lines 10 dB over the noise between them are where hum counts;
        // 30 dB is unmistakable.
        m.hum_confidence = nf.confidence * clampf((h.prominence_db - 10.0) / 20.0, 0.0, 1.0);
    }
    if nf.crackle.present && nf.crackle.per_second > 0.0 {
        m.crackle = Some((nf.crackle.per_second, nf.crackle.level_db));
        // Each isolated click is one more sighting.
        m.crackle_confidence = 1.0 - 0.85f64.powi(nf.crackle.count as i32);
    }
    m
}

/// The fitted attitude's parameters (each at the captured axes position).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Params {
    pub low_cut: Option<f64>,
    /// An EQ head bump (Hz, dB) when there is no tape to carry it.
    pub bump: Option<(f64, f64)>,
    /// threshold dB, ratio, attack s, release s.
    pub compressor: Option<(f64, f64, f64, f64)>,
    /// curve, drive dB, bias.
    pub saturation: Option<(&'static str, f64, f64)>,
    pub tape: Option<Tape>,
    pub floor: Option<Floor>,
    /// A playback low-pass when there is no tape to carry the edge.
    pub top_cut: Option<f64>,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tape {
    pub wow: f64,
    pub wow_rate: f64,
    pub flutter: f64,
    pub flutter_rate: f64,
    pub bump_db: f64,
    pub bump_hz: f64,
    pub hf_loss: f64,
    pub hiss_db: f64,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Floor {
    pub hiss_db: f64,
    pub hiss_tone: f64,
    pub hum_db: f64,
    pub hum_hz: f64,
    pub hum_harmonics: f64,
    pub crackle: f64,
    pub crackle_db: f64,
}

/// The attitude's starting parameters from the recording's measurements,
/// by the blocks' stated laws:
/// - wow and flutter: a W&F meter's peak speed change, `100 (2^(c/1200) - 1)` %;
/// - HF loss: the setting whose measured edge on the block itself is the
///   hiss's edge ([`hf_loss_for_edge`]);
/// - saturation: the drive at which the block itself gives the measured
///   third harmonic to a sine at the recording's peak ([`drive_for_h3`];
///   the block restores level, so the peak in is about the peak out);
/// - compression: threshold at the output is the knee point (no makeup);
/// - hiss, hum and crackle levels as measured (the loop corrects the
///   blocks' shaping).
pub fn initial(t: &Measure, issues: &mut Vec<Issue>) -> Params {
    let mut p = Params::default();
    let edge = t.hiss_edge.or(t.high_edge);
    let tape = t.wow.is_some() || t.flutter.is_some() || (t.hiss_db.is_some() && edge.is_some());
    if tape {
        let (wow_rate, wow) = t
            .wow
            .map_or((0.55, 0.0), |(r, c, _)| (clampf(r, 0.1, 4.0), percent(c)));
        let (flutter_rate, flutter) = t
            .flutter
            .map_or((7.0, 0.0), |(r, c, _)| (clampf(r, 2.0, 25.0), percent(c)));
        let (bump_hz, bump_db) = t.bump.map_or((85.0, 0.0), |(f, g)| {
            (clampf(f, 30.0, 200.0), clampf(g, 0.0, 6.0))
        });
        p.tape = Some(Tape {
            wow: clampf(wow, 0.0, 2.0),
            wow_rate,
            flutter: clampf(flutter, 0.0, 0.5),
            flutter_rate,
            bump_db,
            bump_hz,
            hf_loss: edge.map_or(22000.0, |e| {
                hf_loss_for_edge(e).unwrap_or(if e < 4000.0 { 1500.0 } else { 22000.0 })
            }),
            hiss_db: t.hiss_db.map_or(-120.0, |h| clampf(h, -120.0, -40.0)),
        });
    } else {
        p.bump = t
            .bump
            .map(|(f, g)| (clampf(f, 30.0, 200.0), clampf(g, -12.0, 12.0)));
        p.top_cut = t.high_edge.map(|e| clampf(e, 1000.0, 20000.0));
    }
    p.low_cut = t.low_edge.map(|e| clampf(e, 20.0, 1000.0));
    if let Some((h3, peak, character, _)) = t.drive {
        let (curve, bias) = match character {
            Some("even") => ("tube", 0.2),
            Some("mixed") => ("tube", 0.08),
            _ => ("tape", 0.0),
        };
        match drive_for_h3(curve, bias, h3, peak) {
            Some(d) => p.saturation = Some((curve, clampf(d, 0.0, 36.0), bias)),
            None => issues.push(Issue::new(
                "attitude.saturation",
                format!(
                    "the third harmonic ({h3:.1} dB at the peak) is more than the {curve} block gives at any drive: no saturation stage"
                ),
            )),
        }
    }
    if let Some((threshold, ratio, release, _)) = t.compression {
        if release.is_none() {
            issues.push(Issue::new(
                "attitude.compressor.release",
                "the compressor's release could not be told apart; 0.2 s stands in",
            ));
        }
        issues.push(Issue::new(
            "attitude.compressor.attack",
            "the attack is not measured; 10 ms stands in",
        ));
        p.compressor = Some((
            clampf(threshold, -60.0, 0.0),
            clampf(ratio, 1.0, 30.0),
            0.01,
            clampf(release.unwrap_or(0.2), 0.005, 3.0),
        ));
    }
    let hiss_in_floor = !tape && t.hiss_db.is_some();
    if hiss_in_floor || t.hum.is_some() || t.crackle.is_some() {
        p.floor = Some(Floor {
            hiss_db: if hiss_in_floor {
                clampf(t.hiss_db.unwrap(), -120.0, -30.0)
            } else {
                -120.0
            },
            hiss_tone: t.hiss_edge.map_or(12000.0, |e| clampf(e, 500.0, 20000.0)),
            hum_db: t.hum.map_or(-120.0, |h| clampf(h.0, -120.0, -30.0)),
            hum_hz: t.hum.map_or(60.0, |h| clampf(h.1, 45.0, 65.0)),
            hum_harmonics: t.hum.map_or(0.3, |h| clampf(h.2, 0.0, 1.0)),
            crackle: t.crackle.map_or(0.0, |c| clampf(c.0, 0.0, 60.0)),
            crackle_db: t.crackle.map_or(-30.0, |c| clampf(c.1, -60.0, -6.0)),
        });
    }
    p
}

/// The chain blocks, in recording order: low cut and bump, saturation,
/// tape, compressor (the glue: its threshold is measured at the output),
/// noise floor, playback low-pass. Saturation ahead of the compressor
/// keeps the harmonics' growth with level that the analysis reads. Parameters move with
/// the field's axes around the captured position (`x0`, `y0`): worn (x)
/// raises hiss, wow and flutter and lowers the HF loss; pushed (y) drives
/// the saturation and the compressor harder. At (x0, y0) each is exactly
/// the fitted value.
pub fn chain(p: &Params, x0: f64, y0: f64) -> Value {
    let x = |base: f64, slope: f64, lo: f64, hi: f64| -> Value {
        json!(format!(
            "clamp({} + {} * (x - {}), {lo}, {hi})",
            fmt(base),
            fmt(slope),
            fmt(x0)
        ))
    };
    let xs = |base: f64, octaves: f64, lo: f64, hi: f64| -> Value {
        json!(format!(
            "clamp({} * pow(2, {} * (x - {})), {lo}, {hi})",
            fmt(base),
            fmt(octaves),
            fmt(x0)
        ))
    };
    let y = |base: f64, slope: f64, lo: f64, hi: f64| -> Value {
        json!(format!(
            "clamp({} + {} * (y - {}), {lo}, {hi})",
            fmt(base),
            fmt(slope),
            fmt(y0)
        ))
    };
    let mut blocks = Vec::new();
    let mut bands = Vec::new();
    if let Some(f) = p.low_cut {
        bands.push(json!({"shape": "highpass", "frequency": num(f), "q": 0.707}));
    }
    if let Some((f, g)) = p.bump {
        bands.push(json!({"shape": "peak", "frequency": num(f), "q": 1.0, "gain_db": num(g)}));
    }
    if !bands.is_empty() {
        blocks.push(json!({"type": "eq", "id": "input", "bands": bands}));
    }
    if let Some((curve, drive, bias)) = p.saturation {
        blocks.push(json!({
            "type": "saturation", "id": "drive", "curve": curve, "oversampling": 2,
            "drive_db": y(drive, 12.0, 0.0, 36.0), "bias": num(bias),
        }));
    }
    if let Some(t) = &p.tape {
        blocks.push(json!({
            "type": "tape", "id": "deck",
            "wow": xs(t.wow, 1.5, 0.0, 2.0), "wow_rate": num(t.wow_rate),
            "flutter": xs(t.flutter, 1.5, 0.0, 0.5), "flutter_rate": num(t.flutter_rate),
            "drift": 0, "bump_db": num(t.bump_db), "bump_hz": num(t.bump_hz),
            "hf_loss": xs(t.hf_loss, -1.5, 1500.0, 22000.0),
            "hiss_db": x(t.hiss_db, 18.0, -120.0, -40.0), "age": 0,
        }));
    }
    if let Some((threshold, ratio, attack, release)) = p.compressor {
        blocks.push(json!({
            "type": "compressor", "id": "glue", "detector": "peak",
            "threshold_db": y(threshold, -10.0, -60.0, 0.0),
            "ratio": json!(format!("clamp(1 + {} * pow(2, 1.5 * (y - {})), 1, 30)", fmt(ratio - 1.0), fmt(y0))),
            "knee_db": 6, "attack": num(attack), "release": num(release),
        }));
    }
    if let Some(f) = &p.floor {
        blocks.push(json!({
            "type": "noise_floor", "id": "floor",
            "hiss_db": x(f.hiss_db, 18.0, -120.0, -30.0), "hiss_tone": num(f.hiss_tone),
            "hum_db": x(f.hum_db, 12.0, -120.0, -30.0), "hum_hz": num(f.hum_hz),
            "hum_harmonics": num(f.hum_harmonics),
            "crackle": xs(f.crackle.max(0.0), 2.0, 0.0, 60.0), "crackle_db": num(f.crackle_db),
        }));
    }
    if let Some(f) = p.top_cut {
        blocks.push(json!({"type": "eq", "id": "playback", "bands": [
            {"shape": "lowpass", "frequency": num(f), "q": 0.707}
        ]}));
    }
    Value::Array(blocks)
}
fn num(x: f64) -> Value {
    json!(fmt(x).parse::<f64>().unwrap())
}

/// One round's corrections of `p` from the probe's measurement `m`
/// against the targets `t`, each a bounded, deterministic step toward its
/// target (levels by their dB error, rates and depths by their ratio).
/// Returns each quantity's error before the step.
pub fn update(p: &mut Params, t: &Measure, m: &Measure) -> Vec<Correction> {
    let mut out = Vec::new();
    if let Some(tape) = p.tape.as_mut() {
        if let (Some(target), Some(probe)) = (t.hiss_db, m.hiss_db) {
            let e = probe - target;
            out.push(Correction::db("tape.hiss_db", e));
            tape.hiss_db = clampf(tape.hiss_db - STEP * clampf(e, -12.0, 12.0), -120.0, -40.0);
        }
        // Only the hiss's edge is the medium's alone: the music's edge
        // moves with the probe's own spectrum, so it is not iterated.
        if let (Some(target), Some(probe)) = (t.hiss_edge, m.hiss_edge) {
            out.push(Correction::ratio("tape.hf_edge_hz", probe / target));
            tape.hf_loss = clampf(
                tape.hf_loss * clampf(target / probe, 0.7, 1.4).powf(STEP),
                1500.0,
                22000.0,
            );
        }
        if let (Some((_, target, _)), Some((_, probe, _))) = (t.wow, m.wow) {
            out.push(Correction::ratio("tape.wow_cents", probe / target));
            tape.wow = clampf(
                tape.wow * clampf(target / probe, 0.6, 1.6).powf(STEP),
                0.0,
                2.0,
            );
        }
        if let (Some((_, target, _)), Some((_, probe, _))) = (t.flutter, m.flutter) {
            out.push(Correction::ratio("tape.flutter_cents", probe / target));
            tape.flutter = clampf(
                tape.flutter * clampf(target / probe, 0.6, 1.6).powf(STEP),
                0.0,
                0.5,
            );
        }
    }
    if let Some(sat) = p.saturation.as_mut() {
        // The third harmonic grows about 2 dB per dB of drive.
        if let (Some((target, ..)), Some((probe, ..))) = (t.drive, m.drive) {
            let e = probe - target;
            out.push(Correction::db("saturation.h3_db", e));
            sat.1 = clampf(sat.1 - STEP * clampf(e / 2.0, -6.0, 6.0), 0.0, 36.0);
        }
    }
    // Compression is set from its reading and not iterated: the analysis
    // reads a compressor through the decays it bends, with about 2 dB of
    // threshold and 30 % of ratio scatter from one material to another,
    // and chasing the probe's reading moved the ratio away from the truth
    // in the known-answer tests. The probe's reading is reported.
    if let Some(f) = p.floor.as_mut() {
        if p.tape.is_none() {
            if let (Some(target), Some(probe)) = (t.hiss_db, m.hiss_db) {
                let e = probe - target;
                out.push(Correction::db("noise_floor.hiss_db", e));
                f.hiss_db = clampf(f.hiss_db - STEP * clampf(e, -12.0, 12.0), -120.0, -30.0);
            }
        }
        if let (Some(target), Some(probe)) = (t.hum, m.hum) {
            let e = probe.0 - target.0;
            out.push(Correction::db("noise_floor.hum_db", e));
            f.hum_db = clampf(f.hum_db - STEP * clampf(e, -12.0, 12.0), -120.0, -30.0);
        }
        if let (Some(target), Some(probe)) = (t.crackle, m.crackle) {
            out.push(Correction::ratio(
                "noise_floor.crackle_per_s",
                probe.0 / target.0,
            ));
            f.crackle = clampf(
                f.crackle * clampf(target.0 / probe.0, 0.5, 2.0).powf(STEP),
                0.0,
                60.0,
            );
            let e = probe.1 - target.1;
            out.push(Correction::db("noise_floor.crackle_db", e));
            f.crackle_db = clampf(f.crackle_db - STEP * clampf(e, -6.0, 6.0), -60.0, -6.0);
        }
    }
    out
}

/// The fit report's attitude entries: targets, fitted parameters and the
/// final probe measurement.
pub fn entries(p: &Params, t: &Measure, m: Option<&Measure>, probe: &str) -> Vec<Entry> {
    let mut out = Vec::new();
    let on = |what: &str| format!("re-measured on {probe} through the fitted attitude ({what})");
    let mut push = |quantity: &str,
                    unit: &'static str,
                    target: Option<f64>,
                    parameter: Option<(&str, f64)>,
                    remeasured: Option<f64>,
                    ratio: bool,
                    tolerance: f64,
                    confidence: f64,
                    note: String| {
        let error = match (target, remeasured) {
            (Some(t), Some(r)) if ratio => Some(100.0 * (r / t - 1.0)),
            (Some(t), Some(r)) => Some(r - t),
            _ => None,
        };
        let status = match (parameter.is_some(), error) {
            (false, _) => Status::NotReproduced,
            (true, Some(e)) if e.abs() <= tolerance => Status::Reproduced,
            _ => Status::Approximate,
        };
        out.push(Entry {
            field: "attitude",
            quantity: quantity.into(),
            unit,
            target,
            parameter: parameter.map(|(id, _)| id.to_string()),
            fitted: parameter.map(|(_, v)| v),
            remeasured,
            error,
            tolerance: Some(tolerance),
            confidence,
            status,
            note,
        });
    };
    if let Some(h) = t.hiss_db {
        let param = p
            .tape
            .as_ref()
            .map(|t| ("attitude.deck.hiss_db", t.hiss_db))
            .or_else(|| {
                p.floor
                    .as_ref()
                    .map(|f| ("attitude.floor.hiss_db", f.hiss_db))
            });
        push(
            "hiss_db",
            "dBFS",
            Some(h),
            param,
            m.and_then(|m| m.hiss_db),
            false,
            1.5,
            t.hiss_confidence,
            on("noise floor"),
        );
    }
    if let Some(e) = t.hiss_edge.or(t.high_edge) {
        let (param, remeasured) = match (&p.tape, p.top_cut) {
            (Some(tape), _) => (
                Some(("attitude.deck.hf_loss", tape.hf_loss)),
                m.and_then(|m| {
                    if t.hiss_edge.is_some() {
                        m.hiss_edge
                    } else {
                        m.high_edge
                    }
                }),
            ),
            (None, Some(f)) => (
                Some(("attitude.playback.bands.0.frequency", f)),
                m.and_then(|m| m.high_edge),
            ),
            _ => (None, None),
        };
        push(
            if t.hiss_edge.is_some() {
                "hiss_high_edge_hz"
            } else {
                "high_edge_hz"
            },
            "Hz",
            Some(e),
            param,
            remeasured,
            true,
            10.0,
            t.edge_confidence,
            if t.hiss_edge.is_some() {
                "the edge of the hiss's own spectrum: the playback losses, whatever the instrument"
                    .into()
            } else {
                "the music's -3 dB edge, which the hiss shares; set from the measurement, not iterated: on another instrument the edge moves with its own spectrum".into()
            },
        );
    }
    if let Some(e) = t.low_edge {
        push(
            "low_edge_hz",
            "Hz",
            Some(e),
            p.low_cut.map(|f| ("attitude.input.bands.0.frequency", f)),
            None,
            true,
            15.0,
            t.edge_confidence,
            "the hiss is cut at the same place; set from the measurement, not iterated".into(),
        );
    }
    if let Some((f, g)) = t.bump {
        push(
            "head_bump_db",
            "dB",
            Some(g),
            p.tape
                .as_ref()
                .map(|t| ("attitude.deck.bump_db", t.bump_db))
                .or_else(|| p.bump.map(|b| ("attitude.input.bands.0.gain_db", b.1))),
            None,
            false,
            2.0,
            t.bump_confidence,
            format!("at {f:.0} Hz; set from the measurement"),
        );
    }
    if let Some((rate, depth, c)) = t.wow {
        push(
            "wow_cents",
            "cents",
            Some(depth),
            p.tape.as_ref().map(|t| ("attitude.deck.wow", t.wow)),
            m.and_then(|m| m.wow.map(|w| w.1)),
            true,
            15.0,
            c,
            format!("{rate:.2} Hz; the parameter is the peak speed change in %"),
        );
    }
    if let Some((rate, depth, c)) = t.flutter {
        push(
            "flutter_cents",
            "cents",
            Some(depth),
            p.tape
                .as_ref()
                .map(|t| ("attitude.deck.flutter", t.flutter)),
            m.and_then(|m| m.flutter.map(|w| w.1)),
            true,
            20.0,
            c,
            format!("{rate:.1} Hz; the parameter is the peak speed change in %"),
        );
    }
    if let Some((h3, peak, character, c)) = t.drive {
        push(
            "saturation_h3_db",
            "dB",
            Some(h3),
            p.saturation.map(|s| ("attitude.drive.drive_db", s.1)),
            m.and_then(|m| m.drive.map(|d| d.0)),
            false,
            3.0,
            c,
            format!(
                "the generated third harmonic at the loudest frame ({:.1} dBFS peak); {} harmonics; the drive set on the block's measured law",
                20.0 * peak.log10(),
                character.unwrap_or("odd")
            ),
        );
    }
    if let Some((threshold, ratio, release, c)) = t.compression {
        push(
            "compressor_threshold_db",
            "dBFS",
            Some(threshold),
            p.compressor.map(|c| ("attitude.glue.threshold_db", c.0)),
            m.and_then(|m| m.compression.map(|c| c.0)),
            false,
            3.0,
            c,
            "threshold at the output".into(),
        );
        push(
            "compressor_ratio",
            ":1",
            Some(ratio),
            p.compressor.map(|c| ("attitude.glue.ratio", c.1)),
            m.and_then(|m| m.compression.map(|c| c.1)),
            true,
            30.0,
            c,
            String::new(),
        );
        if let Some(r) = release {
            push(
                "compressor_release_s",
                "s",
                Some(r),
                p.compressor.map(|c| ("attitude.glue.release", c.3)),
                m.and_then(|m| m.compression.and_then(|c| c.2)),
                true,
                50.0,
                c,
                "release is weakly told apart by the analysis".into(),
            );
        }
    }
    if let Some((level, mains, _)) = t.hum {
        push(
            "hum_db",
            "dBFS",
            Some(level),
            p.floor
                .as_ref()
                .map(|f| ("attitude.floor.hum_db", f.hum_db)),
            m.and_then(|m| m.hum.map(|h| h.0)),
            false,
            2.0,
            t.hum_confidence,
            format!("{mains:.0} Hz mains"),
        );
    }
    if let Some((rate, level)) = t.crackle {
        push(
            "crackle_per_s",
            "/s",
            Some(rate),
            p.floor
                .as_ref()
                .map(|f| ("attitude.floor.crackle", f.crackle)),
            m.and_then(|m| m.crackle.map(|c| c.0)),
            true,
            40.0,
            t.crackle_confidence,
            format!("clicks at about {level:.0} dBFS"),
        );
    }
    out
}

/// What the attitude cannot carry, whatever the recording.
pub fn limits(report: &CaptureReport, issues: &mut Vec<Issue>) {
    let a = &report.attitude;
    if a.tone.tilt_db_per_octave.is_finite() {
        issues.push(Issue::new(
            "attitude.tone.tilt",
            format!(
                "the long-term tilt ({:.1} dB/octave) belongs to the instrument and its treatment together, and one recording cannot split them; the attitude keeps the band edges and the head bump, not the tilt",
                a.tone.tilt_db_per_octave
            ),
        ));
    }
    if !a.tone.resonances.iter().all(|r| r.kind == "head_bump") {
        issues.push(Issue::new(
            "attitude.tone.resonances",
            "resonances other than a head bump are taken as the instrument's body, not the treatment",
        ));
    }
    if a.stereo.is_stereo {
        issues.push(Issue::new(
            "attitude.stereo",
            "the stereo width belongs to the instrument and the room together; the attitude leaves the width alone",
        ));
    }
    let t = &a.tone;
    if let Some(h) = t
        .high_3db
        .filter(|h| *h < 15000.0 && !t.edge_in_noise && !t.limited_by_rate)
    {
        issues.push(Issue::new(
            "attitude.tone.high_edge",
            format!(
                "the music's top falls from {:.1} kHz but the hiss does not share that edge: it is taken as the instrument's own tone (kept in its samples), not a filter or a tape's loss",
                h / 1000.0
            ),
        ));
    }
    match a.saturation.verdict {
        "possible" => issues.push(Issue::new(
            "attitude.saturation",
            "saturation is only possible, not detected (one note, or a minority, shows harmonics growing with level; an instrument's upper partials can mimic it): no saturation stage",
        )),
        "unknown" => issues.push(Issue::new(
            "attitude.saturation",
            "saturation could not be tested (no clean note decays far enough to show harmonics growing with level): no saturation stage",
        )),
        _ => {}
    }
    match a.dynamics.compression.verdict {
        "possible" => issues.push(Issue::new(
            "attitude.compressor",
            format!(
                "compression is only possible ({}): no compressor",
                a.dynamics.compression.evidence
            ),
        )),
        "unknown" => issues.push(Issue::new(
            "attitude.compressor",
            "the analysis could not tell whether the recording is compressed: no compressor",
        )),
        _ => {}
    }
    for (what, m, floor) in [
        ("attitude.tape.wow", &a.modulation.wow, WOW_FLOOR_CENTS),
        (
            "attitude.tape.flutter",
            &a.modulation.flutter,
            FLUTTER_FLOOR_CENTS,
        ),
    ] {
        if let Some(m) = m.as_ref().filter(|m| m.depth_cents < floor) {
            issues.push(Issue::new(
                what,
                format!(
                    "{:.2} cents at {:.1} Hz is under {floor} cents: taken as the analysis's scatter, not tape",
                    m.depth_cents, m.rate_hz
                ),
            ));
        } else if let Some(m) = m.as_ref().filter(|m| !carried(m)) {
            issues.push(Issue::new(
                what,
                format!(
                    "{:.2} cents at {:.1} Hz was read with confidence {:.2} and {} notes carrying it in one phase (a reverb's modulated tail can read so): not carried",
                    m.depth_cents, m.rate_hz, m.confidence, m.notes
                ),
            ));
        } else if let Some(m) = m.as_ref().filter(|m| m.confidence < MOD_CONFIDENCE) {
            issues.push(Issue::new(
                what,
                format!(
                    "{:.2} cents at {:.1} Hz was read with confidence {:.2}, but {} notes carry it in one phase: carried, its depth uncertain",
                    m.depth_cents, m.rate_hz, m.confidence, m.notes
                ),
            ));
        }
    }
    issues.push(Issue::new(
        "attitude.tape.drift_age",
        "random drift, tape age and dropouts are not measured: they stay at zero",
    ));
}
