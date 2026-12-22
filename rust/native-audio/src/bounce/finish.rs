//! Mastering on the way out: the **finish** an export may wear, and the
//! loudness step it ends with (the assistant's `master_song_export` uses the
//! same step).
//!
//! - **As is**: nothing here runs. The export is the bounce, byte for byte.
//! - **Warm**: a gentle low lift with a touch off the top, and soft
//!   saturation, to -14 LUFS.
//! - **Loud**: light glue compression and a soft clip that rounds off the
//!   tallest hits (so the limiter is not left to crush them), to -10 LUFS.
//!
//! **A finish never turns a song down.** Those loudnesses are floors: a song
//! already louder than one is brought back to its own loudness instead (that
//! of the render, before the feel's tone), by one gain pass and the limiter,
//! with no correction passes to push it harder. What the ceiling takes is not
//! made up, so such an export may sit up to about 1 dB under As is: that is
//! where the difference comes from (-1 dBTP, or -2 into a lossy encoder,
//! which can cost a little more).
//!
//! Both finished feels keep their true peak under [`CEILING_DBTP`]
//! ([`LOSSY_CEILING_DBTP`] into AAC and MP3, whose decoders overshoot).
//!
//! The song is rendered once to a scratch file of float frames, then read in
//! blocks: measured, shaped ([`Tone`], at one working level so a quiet song
//! and a loud one get the same treatment), measured again, and played
//! through the gain and the look-ahead limiter into the encoder
//! ([`plan`], [`apply`]). No song is held whole in memory, and `stop` is
//! heard between blocks.
use super::{Bounce, Rendered, Result, Setup, Song, Stop, STOPPED};
use note_dsp::biquad::{Biquad, Coefficients, Kind};
use note_dsp::chain::{Chain, Keys};
use note_dsp::compressor::{Compressor, Parameters};
use note_dsp::loudness::{Loudness, TruePeak};
use note_dsp::waveshaper::{Kernel2x, Shaper2x};
use std::fs::File;
use std::io::{BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

/// How an export is mastered.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Finish {
    #[default]
    AsIs,
    Warm,
    Loud,
}
impl Finish {
    /// The feels, in the order they are offered.
    pub const ALL: [Self; 3] = [Self::AsIs, Self::Warm, Self::Loud];
    /// The integrated loudness a finished export is brought up to (none: as
    /// is). A louder song keeps its own.
    pub fn target_lufs(self) -> Option<f64> {
        match self {
            Self::AsIs => None,
            Self::Warm => Some(-14.0),
            Self::Loud => Some(-10.0),
        }
    }
}
/// A finished export's true-peak ceiling.
pub const CEILING_DBTP: f64 = -1.0;
/// The ceiling into a lossy encoder: AAC and MP3 decode with peaks above
/// what went in.
pub const LOSSY_CEILING_DBTP: f64 = -2.0;
/// The share of a finished export's progress that is its render (the rest is
/// the mastering passes).
const RENDER_SHARE: f64 = 0.8;
/// The level the mix is brought to before it is shaped, LUFS.
const WORKING_LUFS: f64 = -18.0;
/// The limiter's release, seconds.
const RELEASE_SECONDS: f64 = 0.1;
/// Correction passes for the loudness the limiter takes, and the most extra
/// gain they may add, dB: past it a sparse mix would only be crushed.
const CORRECTIONS: u32 = 8;
const MAX_EXTRA_DB: f64 = 9.0;
/// Frames per block read from a take.
const BLOCK: usize = 4096;

/// A recording the passes read from its start, a block at a time.
pub trait Take {
    fn read(&mut self, block: &mut dyn FnMut(&[[f32; 2]]) -> Result<()>) -> Result<()>;
}

/// The look-ahead true-peak limiter (the chain's `limiter` block) holding
/// `ceiling_db`, released over `release` seconds, at `rate`.
pub fn limiter(rate: f64, ceiling_db: f64, release: f64) -> Result<Box<Chain>> {
    let doc = serde_json::json!({"format": "note.character/1", "field": "attitude", "id": "output-limiter",
        "name": "Output", "description": "The desktop's output limiter.", "words": ["output"],
        "chain": [{"type": "limiter", "id": "output", "ceiling_db": ceiling_db, "release": release}]});
    let c = note_instrument::chain::compile_character_value(&doc).map_err(|e| e.to_string())?;
    c.prepare(rate, c.info().axes, &note_instrument::chain::NoFiles)
        .map_err(|e| format!("limiter {e:?}"))
}

/// Integrated loudness (none: silent, or too short) and true peak of `take`.
fn measure(take: &mut dyn Take, rate: f64) -> Result<(Option<f64>, f64)> {
    let (mut loudness, mut peak) = (Loudness::new(rate), TruePeak::new());
    take.read(&mut |frames| {
        for &[l, r] in frames {
            loudness.push(l, r);
            peak.push(l, r);
        }
        Ok(())
    })?;
    Ok((loudness.integrated(), peak.db()))
}

/// `take` at `gain_db`, through the limiter when `ceiling_db` names one, its
/// latency taken back out (frame 0 stays frame 0).
fn stage(
    take: &mut dyn Take,
    rate: f64,
    gain_db: f64,
    ceiling_db: Option<f64>,
    sink: &mut dyn FnMut(&[[f32; 2]]) -> Result<()>,
) -> Result<()> {
    let makeup = 10f32.powf(gain_db as f32 / 20.0);
    let mut limiter = ceiling_db
        .map(|c| limiter(rate, c, RELEASE_SECONDS))
        .transpose()?;
    let latency = limiter.as_ref().map_or(0, |l| l.latency());
    let mut skip = latency;
    let mut out = Vec::with_capacity(BLOCK);
    let mut pass = |frames: &[[f32; 2]], sink: &mut dyn FnMut(&[[f32; 2]]) -> Result<()>| {
        out.clear();
        for frame in frames {
            let mut x = [frame[0] * makeup, frame[1] * makeup];
            if let Some(l) = limiter.as_mut() {
                x = l.process(x, &Keys::NONE);
            }
            if skip > 0 {
                skip -= 1;
            } else {
                out.push(x);
            }
        }
        if out.is_empty() {
            Ok(())
        } else {
            sink(&out)
        }
    };
    take.read(&mut |frames| pass(frames, sink))?;
    // The tail the look-ahead holds back, flushed with silence.
    pass(&vec![[0.0; 2]; latency], sink)
}

/// The gain a take is mastered with.
#[derive(Clone, Copy, Debug)]
pub struct Plan {
    pub target_lufs: f64,
    pub ceiling_dbtp: f64,
    /// The take as it came.
    pub before_lufs: f64,
    pub before_dbtp: f64,
    pub gain_db: f64,
    /// What the whole is lowered by after the limiter, so the measured true
    /// peak stays under the ceiling (dB, 0 when it already does).
    pub trim_db: f64,
}

/// The gain that brings `take` to `target` LUFS under `ceiling` dBTP: the
/// difference in loudness, then up to `corrections` further passes for what
/// the limiter took (each at most 3 dB more, `extra` dB in all).
pub fn plan(
    take: &mut dyn Take,
    rate: f64,
    target: f64,
    ceiling: f64,
    corrections: u32,
    extra: f64,
) -> Result<Plan> {
    const SILENT: &str = "The mix is silent or too short for an integrated loudness measurement.";
    let (before, original_peak) = measure(take, rate)?;
    let before = before.ok_or(SILENT)?;
    let mut gain = target - before;
    let most = gain + extra;
    let mastered = |take: &mut dyn Take, gain: f64| -> Result<(f64, f64)> {
        let limit = (original_peak + gain > ceiling - 0.04).then_some(ceiling - 0.04);
        let (mut loudness, mut peak) = (Loudness::new(rate), TruePeak::new());
        stage(take, rate, gain, limit, &mut |frames| {
            for &[l, r] in frames {
                loudness.push(l, r);
                peak.push(l, r);
            }
            Ok(())
        })?;
        Ok((loudness.integrated().ok_or(SILENT)?, peak.db()))
    };
    let (mut loudness, mut peak) = mastered(take, gain)?;
    for _ in 0..corrections {
        let error = target - loudness;
        if error <= 0.2 || gain >= most {
            break;
        }
        gain = (gain + error.min(3.)).min(most);
        (loudness, peak) = mastered(take, gain)?;
    }
    Ok(Plan {
        target_lufs: target,
        ceiling_dbtp: ceiling,
        before_lufs: before,
        before_dbtp: original_peak,
        gain_db: gain,
        trim_db: (peak - (ceiling - 0.02)).max(0.),
    })
}

/// `take` mastered by `plan`, into `sink`.
pub fn apply(
    take: &mut dyn Take,
    rate: f64,
    plan: &Plan,
    sink: &mut dyn FnMut(&[[f32; 2]]) -> Result<()>,
) -> Result<()> {
    let ceiling = plan.ceiling_dbtp - 0.04;
    let limit = (plan.before_dbtp + plan.gain_db > ceiling).then_some(ceiling);
    let trim = (plan.trim_db > 0.).then(|| 10f32.powf(-plan.trim_db as f32 / 20.));
    let mut out = Vec::new();
    stage(take, rate, plan.gain_db, limit, &mut |frames| match trim {
        None => sink(frames),
        Some(trim) => {
            out.clear();
            out.extend(frames.iter().map(|f| [f[0] * trim, f[1] * trim]));
            sink(&out)
        }
    })
}

/// A feel's tone, ahead of the loudness step.
enum Tone {
    /// Low shelf and high shelf, then `tanh` at twice the rate.
    Warm {
        eq: [[Biquad; 2]; 2],
        shapers: [Shaper2x; 2],
        kernel: Box<Kernel2x>,
    },
    /// 2:1 glue, slow enough to leave the hits their front, then a soft
    /// clip at twice the rate on what still stands far above the rest.
    Loud {
        glue: Box<Compressor>,
        shapers: [Shaper2x; 2],
        kernel: Box<Kernel2x>,
    },
}
/// Warm's shelves: (kind, Hz, dB).
const WARM_EQ: [(Kind, f64, f64); 2] = [
    (Kind::Lowshelf, 220.0, 1.5),
    (Kind::Highshelf, 7000.0, -0.5),
];
/// Warm's saturation: `tanh(d·x)/d`, unity for small signals.
const WARM_DRIVE: f32 = 1.1;
/// Loud's clip, in dBFS at the working level: untouched below the knee,
/// bent toward the top above it.
const CLIP_KNEE_DB: f32 = -10.0;
const CLIP_TOP_DB: f32 = -6.0;
fn soft_clip(x: f32, knee: f32, top: f32) -> f32 {
    let a = x.abs();
    if a <= knee {
        x
    } else {
        (knee + (top - knee) * ((a - knee) / (top - knee)).tanh()).copysign(x)
    }
}
const LOUD_GLUE: Parameters = Parameters {
    threshold: -18.0,
    knee: 12.0,
    ratio: 2.0,
    attack: 0.02,
    release: 0.2,
};
impl Tone {
    fn new(finish: Finish, rate: f64) -> Result<Self> {
        let error = |e| format!("The finish could not be prepared: {e:?}");
        Ok(match finish {
            Finish::Loud => Self::Loud {
                glue: Box::new(Compressor::new(rate, LOUD_GLUE).map_err(error)?),
                shapers: [Shaper2x::new(), Shaper2x::new()],
                kernel: Box::new(Kernel2x::new()),
            },
            _ => {
                let mut eq = Vec::with_capacity(2);
                for (kind, hz, db) in WARM_EQ {
                    let c = Coefficients::new(kind, rate, hz, 1.0, db).map_err(error)?;
                    eq.push([Biquad::new(c), Biquad::new(c)]);
                }
                Self::Warm {
                    eq: [eq[0], eq[1]],
                    shapers: [Shaper2x::new(), Shaper2x::new()],
                    kernel: Box::new(Kernel2x::new()),
                }
            }
        })
    }
    fn latency(&self) -> usize {
        match self {
            Self::Warm { .. } => Shaper2x::latency_frames(),
            Self::Loud { glue, .. } => glue.latency_frames() + Shaper2x::latency_frames(),
        }
    }
    fn process(&mut self, mut x: [f32; 2]) -> [f32; 2] {
        match self {
            Self::Warm {
                eq,
                shapers,
                kernel,
            } => {
                for pair in eq {
                    for (filter, v) in pair.iter_mut().zip(&mut x) {
                        *v = filter.process(*v);
                    }
                }
                for (shaper, v) in shapers.iter_mut().zip(&mut x) {
                    *v = shaper.process_with(*v, kernel, |u| (u * WARM_DRIVE).tanh() / WARM_DRIVE);
                }
                x
            }
            Self::Loud {
                glue,
                shapers,
                kernel,
            } => {
                let gain = |db: f32| 10f32.powf(db / 20.0);
                let (knee, top) = (gain(CLIP_KNEE_DB), gain(CLIP_TOP_DB));
                let mut x = glue.process(x);
                for (shaper, v) in shapers.iter_mut().zip(&mut x) {
                    *v = shaper.process_with(*v, kernel, |u| soft_clip(u, knee, top));
                }
                x
            }
        }
    }
}

/// A take on disk: interleaved float frames in a private temporary file,
/// removed when it is dropped.
pub(super) struct Scratch {
    path: PathBuf,
    out: Option<BufWriter<File>>,
    stop: Option<Stop>,
    bytes: Vec<u8>,
}
impl Scratch {
    pub(super) fn new(stop: Option<Stop>) -> Result<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!(
            "note-finish-{}-{}.f32",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let file = File::options()
            .write(true)
            .create_new(true)
            .open(&path)
            .map_err(failed)?;
        Ok(Self {
            path,
            out: Some(BufWriter::with_capacity(1 << 18, file)),
            stop,
            bytes: Vec::new(),
        })
    }
    pub(super) fn write(&mut self, frames: &[[f32; 2]]) -> Result<()> {
        self.bytes.clear();
        for sample in frames.iter().flatten() {
            self.bytes.extend_from_slice(&sample.to_le_bytes());
        }
        let out = self
            .out
            .as_mut()
            .ok_or("The export's scratch file is closed.")?;
        out.write_all(&self.bytes).map_err(failed)
    }
}
fn failed(e: std::io::Error) -> String {
    format!("The export could not use its temporary file: {e}")
}
fn heard_stop(stop: &Option<Stop>) -> Result<()> {
    match stop {
        Some(s) if s.load(Ordering::Acquire) => Err(STOPPED.to_owned()),
        _ => Ok(()),
    }
}
impl Take for Scratch {
    fn read(&mut self, block: &mut dyn FnMut(&[[f32; 2]]) -> Result<()>) -> Result<()> {
        if let Some(out) = self.out.as_mut() {
            out.flush().map_err(failed)?;
        }
        let mut file = File::open(&self.path).map_err(failed)?;
        file.seek(SeekFrom::Start(0)).map_err(failed)?;
        let mut reader = BufReader::with_capacity(1 << 18, file);
        let mut bytes = vec![0u8; BLOCK * 8];
        let mut frames = Vec::with_capacity(BLOCK);
        loop {
            heard_stop(&self.stop)?;
            let mut filled = 0;
            while filled < bytes.len() {
                match reader.read(&mut bytes[filled..]).map_err(failed)? {
                    0 => break,
                    n => filled += n,
                }
            }
            if filled == 0 {
                return Ok(());
            }
            frames.clear();
            frames.extend(bytes[..filled].as_chunks::<8>().0.iter().map(|b| {
                [
                    f32::from_le_bytes([b[0], b[1], b[2], b[3]]),
                    f32::from_le_bytes([b[4], b[5], b[6], b[7]]),
                ]
            }));
            block(&frames)?;
        }
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        self.out = None;
        let _ = std::fs::remove_file(&self.path);
    }
}

/// `raw` through `finish`'s tone at the working level, as a take of its own,
/// and the loudness `raw` had.
fn shaped(raw: &mut Scratch, finish: Finish, rate: f64) -> Result<(Scratch, f64)> {
    let (loudness, _) = measure(raw, rate)?;
    let loudness = loudness.ok_or(TOO_QUIET)?;
    let gain = 10f32.powf((WORKING_LUFS - loudness) as f32 / 20.0);
    let mut tone = Tone::new(finish, rate)?;
    let latency = tone.latency();
    let mut skip = latency;
    let mut out = Scratch::new(raw.stop.clone())?;
    let mut block = Vec::with_capacity(BLOCK);
    let mut pass = |frames: &[[f32; 2]], out: &mut Scratch| {
        block.clear();
        for frame in frames {
            let x = tone.process([frame[0] * gain, frame[1] * gain]);
            if skip > 0 {
                skip -= 1;
            } else {
                block.push(x);
            }
        }
        out.write(&block)
    };
    raw.read(&mut |frames| pass(frames, &mut out))?;
    pass(&vec![[0.0; 2]; latency], &mut out)?;
    Ok((out, loudness))
}
const TOO_QUIET: &str = "This song is too quiet to finish. Export it with Finish: As is.";

/// The rendered `raw` mastered to `finish` under `ceiling`, into `sink`
/// (as many frames as `raw` holds). `progress` hears 0 to 1. Returns the
/// largest sample written.
pub(super) fn master(
    raw: &mut Scratch,
    finish: Finish,
    rate: u32,
    ceiling: f64,
    sink: &mut dyn FnMut(&[[f32; 2]]) -> Result<()>,
    progress: &mut dyn FnMut(f64),
) -> Result<f32> {
    let Some(target) = finish.target_lufs() else {
        return Err("Nothing to finish.".into());
    };
    let rate = f64::from(rate);
    let (mut toned, own) = shaped(raw, finish, rate)?;
    progress(0.3);
    // Never down: a song louder than the feel keeps its own loudness, and is
    // not pushed further into the limiter to hold it exactly.
    let (target, corrections) = if own > target {
        (own, 0)
    } else {
        (target, CORRECTIONS)
    };
    let plan = plan(&mut toned, rate, target, ceiling, corrections, MAX_EXTRA_DB)?;
    progress(0.8);
    let mut peak = 0f32;
    apply(&mut toned, rate, &plan, &mut |frames| {
        peak = frames
            .iter()
            .fold(peak, |p, f| p.max(f[0].abs()).max(f[1].abs()));
        sink(frames)
    })?;
    progress(1.0);
    Ok(peak)
}

/// [`Bounce::render`] wearing `finish`: as is, the render itself; else the
/// render to a scratch file and its master into `sink`.
pub(super) fn render(
    bounce: Bounce,
    finish: Finish,
    rate: u32,
    ceiling: f64,
    stop: Option<Stop>,
    sink: &mut dyn FnMut(&[[f32; 2]]) -> Result<()>,
    progress: &mut dyn FnMut(f64),
) -> Result<Rendered> {
    if finish == Finish::AsIs {
        return bounce.render(sink, progress);
    }
    let mut raw = Scratch::new(stop)?;
    let mut rendered = bounce.render(&mut |frames| raw.write(frames), &mut |done| {
        progress(done * RENDER_SHARE)
    })?;
    rendered.peak = master(&mut raw, finish, rate, ceiling, sink, &mut |done| {
        progress(RENDER_SHARE + (1.0 - RENDER_SHARE) * done)
    })?;
    Ok(rendered)
}

/// The length of the excerpt Listen… plays.
pub const EXCERPT_SECONDS: f64 = 20.0;
/// The same stretch of the song under every feel, matched in loudness:
/// interleaved stereo at `rate`, in [`Finish::ALL`]'s order.
#[derive(Clone)]
pub struct Excerpts {
    pub rate: u32,
    pub clips: [Box<[f32]>; 3],
}
impl std::fmt::Debug for Excerpts {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "Excerpts({} frames at {} Hz)",
            self.clips[0].len() / 2,
            self.rate
        )
    }
}

/// The first frame of the loudest [`EXCERPT_SECONDS`] of `take` (K-weighted,
/// in tenths of a second) and how many frames it is (the whole of a shorter
/// take).
fn loudest(take: &mut dyn Take, rate: u32) -> Result<(usize, usize)> {
    let hop = rate as usize / 10;
    let mut filters = [
        note_dsp::loudness::k_weighting(f64::from(rate)),
        note_dsp::loudness::k_weighting(f64::from(rate)),
    ];
    let (mut powers, mut sum, mut frames) = (Vec::new(), 0.0, 0usize);
    take.read(&mut |block| {
        for frame in block {
            for (sample, pair) in frame.iter().zip(&mut filters) {
                let shaped = pair[0].process(f64::from(*sample));
                sum += pair[1].process(shaped).powi(2);
            }
            frames += 1;
            if frames % hop == 0 {
                powers.push(sum);
                sum = 0.0;
            }
        }
        Ok(())
    })?;
    let hops = (EXCERPT_SECONDS * 10.0) as usize;
    if powers.len() <= hops {
        return Ok((0, frames));
    }
    let mut window: f64 = powers[..hops].iter().sum();
    let (mut best, mut at) = (window, 0);
    for start in 1..=powers.len() - hops {
        window += powers[start + hops - 1] - powers[start - 1];
        if window > best * (1.0 + 1e-9) {
            (best, at) = (window, start);
        }
    }
    Ok((at * hop, hops * hop))
}

/// Render `song` once and cut Listen…'s three excerpts from what each feel's
/// export would write, each turned down to the quietest's loudness, so only
/// the character differs. `progress` hears 0 to 1.
pub fn previews(
    song: Song,
    setup: &Setup,
    stop: Option<Stop>,
    progress: &mut dyn FnMut(f64),
) -> Result<Excerpts> {
    let bounce = Bounce::prepare_stoppable(song, setup, stop.clone())?;
    let rate = setup.rate;
    let mut raw = Scratch::new(stop)?;
    bounce.render(&mut |frames| raw.write(frames), &mut |done| {
        progress(done * 0.6)
    })?;
    let (start, len) = loudest(&mut raw, rate)?;
    let mut clips: [Vec<[f32; 2]>; 3] = Default::default();
    for (i, finish) in Finish::ALL.into_iter().enumerate() {
        let clip = &mut clips[i];
        let mut at = 0usize;
        let mut keep = |frames: &[[f32; 2]]| {
            let lo = start.saturating_sub(at).min(frames.len());
            let hi = (start + len).saturating_sub(at).min(frames.len());
            clip.extend_from_slice(&frames[lo..hi]);
            at += frames.len();
            Ok(())
        };
        if finish == Finish::AsIs {
            raw.read(&mut keep)?;
        } else {
            master(&mut raw, finish, rate, CEILING_DBTP, &mut keep, &mut |_| {})?;
        }
        progress(0.6 + 0.4 * (i + 1) as f64 / 3.0);
    }
    Ok(Excerpts {
        rate,
        clips: matched(clips, rate),
    })
}

/// Each clip turned down to the quietest's loudness, its ends faded.
fn matched(clips: [Vec<[f32; 2]>; 3], rate: u32) -> [Box<[f32]>; 3] {
    let levels = clips.each_ref().map(|clip| {
        let mut meter = Loudness::new(f64::from(rate));
        clip.iter().for_each(|f| meter.push(f[0], f[1]));
        meter.integrated()
    });
    let quietest = levels
        .iter()
        .flatten()
        .copied()
        .fold(f64::INFINITY, f64::min);
    let mut i = 0;
    clips.map(|clip| {
        let gain = levels[i].map_or(1.0, |l| 10f64.powf((quietest - l) / 20.0));
        i += 1;
        let ramp = (rate as usize / 100).min(clip.len() / 2);
        let len = clip.len();
        clip.iter()
            .enumerate()
            .flat_map(|(n, frame)| {
                let edge = n.min(len - 1 - n);
                let fade = if edge < ramp {
                    edge as f64 / ramp as f64
                } else {
                    1.0
                };
                frame.map(|v| (f64::from(v) * gain * fade) as f32)
            })
            .collect()
    })
}

#[cfg(test)]
mod scratch_tests {
    use super::*;

    /// The scratch take reads back what was written, across blocks, hears a
    /// stop, and is gone when dropped.
    #[test]
    fn a_scratch_take_reads_back_and_goes() {
        let stop: Stop = Default::default();
        let mut scratch = Scratch::new(Some(stop.clone())).unwrap();
        let frames: Vec<[f32; 2]> = (0..BLOCK * 2 + 7)
            .map(|i| [i as f32, -(i as f32)])
            .collect();
        scratch.write(&frames).unwrap();
        let mut back = Vec::new();
        scratch
            .read(&mut |block| {
                back.extend_from_slice(block);
                Ok(())
            })
            .unwrap();
        assert!(back == frames);
        stop.store(true, Ordering::Release);
        assert_eq!(scratch.read(&mut |_| Ok(())).unwrap_err(), STOPPED);
        let path = scratch.path.clone();
        assert!(path.exists());
        drop(scratch);
        assert!(!path.exists());
    }
}
