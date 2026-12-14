//! A survey, not a bound: each stock instrument at rest through the app's
//! live-keys path (`Host::interactive`, the suite definition, notes from the
//! player as the computer keys send them), a C3 and a C4 held 1.1 s at velocity
//! 0.5, 0.6, 0.7 (the computer keys' fixed velocity) and 0.8: the level of
//! the first 0.5 s and of the next 0.5 s (dB RMS) and the first 0.5 s's
//! tone (spectral centroid, Hz). Silent: it
//! only prints.
//!
//! ```sh
//! cargo test --release --test velocity_survey -- --ignored --nocapture
//! ```
use note_native_audio::control::{Choice, Host};
use note_native_audio::note_instrument;
use note_native_audio::render::{Renderer, BLOCK};

const RATE: u32 = 48000;

fn until(host: &mut Host, renderer: &mut Renderer, t: f64) {
    let mut out = [0.0f32; BLOCK * 2];
    while host.now() < t {
        renderer.output(&mut out, 2, false);
        let now = host.now();
        host.pump(now).unwrap();
    }
}

fn note(id: &str, key: u8, velocity: f64) -> Vec<f64> {
    let (mut renderer, port) = Renderer::new(RATE).unwrap();
    let mut host = Host::interactive(port, RATE, Some(10.0)).unwrap();
    host.set_library_characters(note_instrument::signature_characters()).unwrap();
    host.put_instrument(id, note_instrument::suite(id).unwrap()).unwrap();
    until(&mut host, &mut renderer, 0.05);
    host.select_instrument(Choice::Custom(id.into())).unwrap();
    until(&mut host, &mut renderer, 0.6);
    let start = host.now();
    host.positioned_on(key, velocity, None, None).unwrap();
    until(&mut host, &mut renderer, start + 1.1);
    host.player_off(key).unwrap();
    until(&mut host, &mut renderer, start + 1.2);
    let f = host.capture.frames();
    let a = (start * f64::from(RATE)) as usize;
    let mono: Vec<f64> = f[a..a + RATE as usize].iter().map(|s| 0.5 * (f64::from(s[0]) + f64::from(s[1]))).collect();
    let _ = host.stop("survey");
    mono
}

fn centroid(x: &[f64]) -> f64 {
    // A plain DFT over 8192 samples (Hann), 20 Hz-16 kHz.
    let n = 8192.min(x.len());
    let (mut num, mut den) = (0.0, 0.0);
    for k in 1..n / 2 {
        let hz = k as f64 * f64::from(RATE) / n as f64;
        if !(20.0..16000.0).contains(&hz) {
            continue;
        }
        let (mut re, mut im) = (0.0, 0.0);
        for (i, v) in x[..n].iter().enumerate() {
            let w = 0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / n as f64).cos();
            let p = std::f64::consts::TAU * (k * i) as f64 / n as f64;
            re += v * w * p.cos();
            im -= v * w * p.sin();
        }
        let m = re * re + im * im;
        num += hz * m;
        den += m;
    }
    num / den.max(1e-30)
}

#[test]
#[ignore = "a survey: prints each stock instrument's level and tone by velocity"]
fn velocity_survey() {
    for (id, _) in note_instrument::SUITE {
        for key in [48u8, 60] {
            let mut row = Vec::new();
            for v in [0.5, 0.6, 0.7, 0.8] {
                let x = note(id, key, v);
                let db = |s: &[f64]| 10.0 * (s.iter().map(|v| v * v).sum::<f64>() / s.len() as f64).max(1e-24).log10();
                let half = x.len() / 2;
                row.push(format!("{v}: {:.1} / {:.1} dB {:.0} Hz", db(&x[..half]), db(&x[half..]), centroid(&x[..half])));
            }
            println!("VELOCITY {id} key {key}: {}", row.join(" | "));
        }
    }
}
