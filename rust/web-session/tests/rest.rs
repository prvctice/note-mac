//! Resting bus chains change nothing (note_dsp::chain, `Chain::process`,
//! "Resting"): whole web sessions (every stock instrument installed, the
//! default drum kit, the desktop renderer and mixer) rendered with chains
//! allowed to rest and with every chain kept running in full
//! (`set_resting(false)`) are bit-identical. The scripts: silence, then
//! notes late; a Sound square moved in silence and while notes ring; a
//! knob moved; notes on one track while the others stay silent; an
//! instrument change mid-session; the pedal; long tails, then notes again
//! after a silence past every chain's tail plus the mixer's 4 s.
use note_dsp::chain::set_resting;
use note_web_session::{WebSession, BLOCK, SUITE};

const RATE: u32 = 48000;

#[derive(Clone, Debug)]
enum Do {
    Select(usize, usize),
    Arm(usize),
    On(usize, f64, f64),
    Off(usize, f64),
    Pedal(usize, bool),
    Square(usize, f64, f64),
    Control(usize, usize, f64),
}

/// Actions at seconds, sorted.
type Script = Vec<(f64, Do)>;

fn chord(s: &mut Script, at: f64, track: usize, keys: &[f64], length: f64, velocity: f64) {
    for &k in keys {
        s.push((at, Do::On(track, k, velocity)));
        s.push((at + length, Do::Off(track, k)));
    }
}

fn scripts() -> Vec<(String, Script, f64)> {
    let mut out = Vec::new();
    for (i, instrument) in SUITE.iter().enumerate() {
        let mut s = vec![(0.0, Do::Select(0, i)), (0.0, Do::Arm(0))];
        chord(&mut s, 2.7, 0, &[48.0, 55.0, 64.0], 0.6, 0.7);
        s.push((4.0, Do::Square(0, 0.8, 0.25)));
        chord(&mut s, 4.3, 0, &[50.0, 57.0, 65.0, 72.0], 0.3, 0.9);
        s.push((5.0, Do::Control(0, 4, 0.9)));
        chord(&mut s, 5.5, 0, &[36.0, 43.0], 1.5, 1.0);
        // Past every tail plus the mixer's idle time: the chain that slept
        // wakes here.
        chord(&mut s, 20.0, 0, &[60.0, 64.0, 67.0], 0.5, 0.7);
        out.push((format!("late {}", instrument.0), s, 22.0));
    }
    let mut s = Vec::new();
    for (track, index) in [0, 3, 5, 9].into_iter().enumerate() {
        s.push((0.0, Do::Select(track, index)));
    }
    s.push((0.0, Do::Arm(2)));
    chord(&mut s, 0.5, 2, &[60.0, 67.0], 0.8, 0.7);
    s.push((1.7, Do::Select(2, 1)));
    chord(&mut s, 2.0, 2, &[62.0, 69.0], 0.4, 0.7);
    s.push((2.5, Do::Square(1, 0.2, 0.9)));
    s.push((3.0, Do::Arm(0)));
    chord(&mut s, 3.1, 0, &[40.0, 52.0, 59.0], 2.0, 0.7);
    s.push((5.5, Do::Pedal(0, true)));
    chord(&mut s, 5.6, 0, &[45.0, 57.0], 0.2, 0.7);
    s.push((7.0, Do::Pedal(0, false)));
    s.push((7.5, Do::Select(3, 6)));
    s.push((7.6, Do::Arm(3)));
    chord(&mut s, 7.8, 3, &[33.0, 40.0], 0.5, 0.7);
    s.push((9.0, Do::Square(2, 0.6, 0.6)));
    chord(&mut s, 10.5, 2, &[64.0], 0.3, 0.5);
    out.push(("four tracks".into(), s, 13.0));
    out
}

/// The session's output bits for `script` over `seconds`.
fn render(script: &Script, seconds: f64, resting: bool) -> Vec<u32> {
    set_resting(resting);
    let mut s = WebSession::new(RATE, 0, 7).unwrap();
    s.install_suite().unwrap();
    let mut script = script.clone();
    script.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut next = 0;
    let mut out = Vec::new();
    let quanta = (seconds * f64::from(RATE) / BLOCK as f64) as usize;
    for q in 0..quanta {
        let now = (q * BLOCK) as f64 / f64::from(RATE);
        while next < script.len() && script[next].0 <= now {
            let done = match script[next].1 {
                Do::Select(t, i) => s.select(t, i),
                Do::Arm(t) => s.arm(t),
                Do::On(t, k, v) => s.play(t, k, v).map(|_| ()),
                Do::Off(t, k) => s.release(t, k),
                Do::Pedal(t, d) => s.pedal(t, d),
                Do::Square(t, x, y) => s.square(t, x, y),
                Do::Control(t, n, v) => s.set_control(t, n, v),
            };
            // A refusal (an instrument without that control) is the same
            // either way; it changes nothing.
            let _ = done;
            next += 1;
        }
        assert_eq!(s.pull(BLOCK), 0);
        out.extend(s.output[..BLOCK * 2].iter().map(|x| x.to_bits()));
        s.service().unwrap();
    }
    set_resting(true);
    out
}

/// The only test in this file: it switches the process-wide resting
/// switch.
#[test]
fn sessions_sound_the_same_with_chains_resting_or_running() {
    for (name, script, seconds) in scripts() {
        let a = render(&script, seconds, true);
        let b = render(&script, seconds, false);
        assert_eq!(a.len(), b.len());
        let peak = a.iter().fold(0f32, |m, x| m.max(f32::from_bits(*x).abs()));
        assert!(peak > 1e-3, "{name} is silent");
        if let Some(i) = a.iter().zip(&b).position(|(x, y)| x != y) {
            panic!(
                "{name}: resting differs from running at frame {} ({:.3} s): {} vs {}",
                i / 2,
                (i / 2) as f64 / f64::from(RATE),
                f32::from_bits(a[i]),
                f32::from_bits(b[i])
            );
        }
        println!("{name}: {} frames bit-identical, peak {peak:.3}", a.len() / 2);
    }
}
