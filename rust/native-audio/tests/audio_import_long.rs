//! A thirty-minute file comes in without being held in memory. Alone in its
//! own test binary, so the process's memory is this import's.
#![cfg(target_vendor = "apple")]
#[path = "support/audio_files.rs"]
mod files;

use files::{wav, Folder};
use note_native_audio::audio_import::{import, stretch_take};
use std::io::{Seek, SeekFrom, Write};

/// The process's largest resident size so far (bytes on macOS).
fn largest_memory() -> u64 {
    // SAFETY: an out structure of the call's own type.
    let mut usage: libc::rusage = unsafe { std::mem::zeroed() };
    unsafe { libc::getrusage(libc::RUSAGE_SELF, &mut usage) };
    usage.ru_maxrss as u64
}

#[test]
fn audio_import_thirty_minutes_stays_in_a_small_memory_budget() {
    let folder = Folder::new("long");
    let source = folder.path("long.wav");
    let (rate, seconds) = (22_050u32, 30 * 60);
    wav(&source, rate, 1, 0, &[]);
    let data = seconds * rate * 4;
    let mut file = std::fs::File::options()
        .read(true)
        .write(true)
        .open(&source)
        .unwrap();
    file.seek(SeekFrom::Start(4)).unwrap();
    file.write_all(&(data + 36).to_le_bytes()).unwrap();
    file.seek(SeekFrom::Start(40)).unwrap();
    file.write_all(&data.to_le_bytes()).unwrap();
    file.seek(SeekFrom::End(0)).unwrap();
    // A tick every half second, a second at a time.
    let second: Vec<u8> = (0..rate)
        .flat_map(|i| {
            let x = if i % (rate / 2) < 200 { 0.5f32 } else { 0.0 };
            x.to_le_bytes()
        })
        .collect();
    for _ in 0..seconds {
        file.write_all(&second).unwrap();
    }
    drop(file);
    let before = largest_memory();
    let started = std::time::Instant::now();
    let got = import(&source, &folder.0, "take-1", 48_000, None, &mut |_| true).unwrap();
    let took = started.elapsed();
    let grew = largest_memory().saturating_sub(before);
    eprintln!(
        "30 minutes mono to 48 kHz in {took:?}, memory grew {} MB",
        grew >> 20
    );
    assert!((got.frames as i64 - i64::from(seconds) * 48_000).abs() <= 2);
    assert!(grew < 150 << 20, "{} MB", grew >> 20);
    let started = std::time::Instant::now();
    let stretched = stretch_take(&got.path, &folder.0, "take-2", 0.9, &mut |_| true).unwrap();
    let grew = largest_memory().saturating_sub(before);
    eprintln!(
        "stretched at 0.9 in {:?}, memory grew {} MB",
        started.elapsed(),
        grew >> 20
    );
    assert_eq!(stretched.frames, (got.frames as f64 / 0.9).round() as u64);
    assert!(grew < 150 << 20, "{} MB", grew >> 20);
}
