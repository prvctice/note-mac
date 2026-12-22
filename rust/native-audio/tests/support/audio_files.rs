//! Audio files made on the spot for the import tests: nothing is committed.
#![allow(dead_code)]
use std::f64::consts::TAU;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};

/// A fresh folder under $TMPDIR, removed on drop.
pub struct Folder(pub PathBuf);
impl Folder {
    pub fn new(tag: &str) -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "note-audio-import-{tag}-{}-{n}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
    pub fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
    pub fn names(&self) -> Vec<String> {
        let mut names: Vec<_> = std::fs::read_dir(&self.0)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|n| !n.starts_with("._"))
            .collect();
        names.sort();
        names
    }
}
impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A float32 WAV of interleaved `samples`; more than two channels carry
/// `mask` as their speaker layout.
pub fn wav(path: &Path, rate: u32, channels: u16, mask: u32, samples: &[f32]) {
    let extensible = channels > 2;
    let data = samples.len() as u32 * 4;
    let format_bytes: u32 = if extensible { 40 } else { 16 };
    let mut b = Vec::with_capacity(samples.len() * 4 + 80);
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(4 + 8 + format_bytes + 8 + data).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&format_bytes.to_le_bytes());
    b.extend_from_slice(&(if extensible { 0xfffeu16 } else { 3 }).to_le_bytes());
    b.extend_from_slice(&channels.to_le_bytes());
    b.extend_from_slice(&rate.to_le_bytes());
    b.extend_from_slice(&(rate * 4 * u32::from(channels)).to_le_bytes());
    b.extend_from_slice(&(4 * channels).to_le_bytes());
    b.extend_from_slice(&32u16.to_le_bytes());
    if extensible {
        b.extend_from_slice(&22u16.to_le_bytes());
        b.extend_from_slice(&32u16.to_le_bytes());
        b.extend_from_slice(&mask.to_le_bytes());
        b.extend_from_slice(&[
            3, 0, 0, 0, 0, 0, 0x10, 0, 0x80, 0, 0, 0xaa, 0, 0x38, 0x9b, 0x71,
        ]);
    }
    b.extend_from_slice(b"data");
    b.extend_from_slice(&data.to_le_bytes());
    for s in samples {
        b.extend_from_slice(&s.to_le_bytes());
    }
    std::fs::write(path, b).unwrap();
}

/// Run macOS's converter (every Mac has it).
pub fn afconvert(input: &Path, output: &Path, args: &[&str]) {
    let status = Command::new("/usr/bin/afconvert")
        .args(args)
        .arg(input)
        .arg(output)
        .status()
        .expect("afconvert");
    assert!(status.success(), "afconvert {args:?}");
}

/// Encode an MP3 with FFmpeg, which macOS cannot do itself; `false` when
/// this computer has none.
pub fn mp3(input: &Path, output: &Path, args: &[&str]) -> bool {
    Command::new("ffmpeg")
        .args(["-nostdin", "-v", "error", "-y", "-i"])
        .arg(input)
        .args(["-codec:a", "libmp3lame"])
        .args(args)
        .arg(output)
        .status()
        .is_ok_and(|s| {
            assert!(s.success(), "ffmpeg");
            true
        })
}

/// `lead` seconds of silence, then `seconds` of a cosine on each channel at
/// its own frequency, so the first sample of the music is unmistakable.
pub fn tones(rate: u32, lead: f64, seconds: f64, frequencies: &[f64], level: f64) -> Vec<f32> {
    let before = (lead * f64::from(rate)).round() as usize;
    let total = before + (seconds * f64::from(rate)).round() as usize;
    (0..total)
        .flat_map(|i| {
            frequencies.iter().map(move |f| {
                if i < before {
                    0.0
                } else {
                    (level * (TAU * f * (i - before) as f64 / f64::from(rate)).cos()) as f32
                }
            })
        })
        .collect()
}

pub fn channel(samples: &[f32], channels: usize, c: usize) -> Vec<f32> {
    samples.iter().skip(c).step_by(channels).copied().collect()
}

/// The first frame reaching `threshold`.
pub fn onset(x: &[f32], threshold: f32) -> usize {
    x.iter().position(|v| v.abs() >= threshold).expect("sound")
}

/// Frequency from rising zero crossings, interpolated.
pub fn frequency(x: &[f32], rate: u32) -> f64 {
    let crossings: Vec<f64> = (1..x.len())
        .filter(|&i| x[i - 1] < 0.0 && x[i] >= 0.0)
        .map(|i| (i - 1) as f64 + f64::from(-x[i - 1] / (x[i] - x[i - 1])))
        .collect();
    assert!(crossings.len() > 10);
    (crossings.len() - 1) as f64 / (crossings[crossings.len() - 1] - crossings[0]) * f64::from(rate)
}

pub fn rms(x: &[f32]) -> f64 {
    (x.iter().map(|&v| f64::from(v) * f64::from(v)).sum::<f64>() / x.len().max(1) as f64).sqrt()
}
