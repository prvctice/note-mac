//! Each signature character's 2D control moves its measured effect
//! monotonically. Attitude: worn raises hiss and saturation and lowers the
//! bandwidth; pushed raises gain reduction. Environment: far raises the
//! reverb ratio and lowers the predelay (as engineers do: predelay keeps a
//! source forward, so a far source has less); vast lengthens the decay.
//! Measured on the prepared chains with synthetic signals at 48 kHz.
use note_dsp::chain::{Chain, Keys};
use note_instrument::chain::{character, compile_character, CompiledCharacter, Field, NoFiles};
use std::f64::consts::TAU;

const RATE: f64 = 48000.0;
const STEPS: [f64; 5] = [0.0, 0.25, 0.5, 0.75, 1.0];

fn load(id: &str) -> CompiledCharacter {
    compile_character(character(id).unwrap()).unwrap()
}
fn chain(c: &CompiledCharacter, x: f64, y: f64) -> Box<Chain> {
    c.prepare(RATE, [x, y], &NoFiles).unwrap()
}
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0
    }
}
/// Energy near each harmonic of `hz` (±3 %, so wow does not hide it), by
/// a fine DFT scan.
fn band_energy(x: &[f64], hz: f64) -> f64 {
    let mut e = 0.0;
    for k in -12..=12 {
        let f = hz * (1.0 + 0.0025 * k as f64);
        let (mut s, mut c) = (0.0, 0.0);
        for (n, v) in x.iter().enumerate() {
            let (a, b) = (TAU * f * n as f64 / RATE).sin_cos();
            s += v * a;
            c += v * b;
        }
        e += s * s + c * c;
    }
    e
}
/// Harmonic distortion: energy of harmonics 2-5 over the fundamental (dB).
fn distortion(c: &CompiledCharacter, x: f64, y: f64) -> f64 {
    let mut ch = chain(c, x, y);
    let hz = 220.0;
    let n = (RATE * 0.6) as usize;
    let out: Vec<f64> = (0..n)
        .map(|i| {
            let v = (0.35 * (TAU * hz * i as f64 / RATE).sin()) as f32;
            f64::from(ch.process([v, v], &Keys::NONE)[0])
        })
        .collect();
    let tail = &out[n - 8192..];
    let fundamental = band_energy(tail, hz);
    let harmonics: f64 = (2..=5).map(|k| band_energy(tail, hz * k as f64)).sum();
    10.0 * (harmonics / fundamental).log10()
}
/// Fraction (dB) of a white-noise input's output energy above 8 kHz.
fn bandwidth(c: &CompiledCharacter, x: f64, y: f64) -> f64 {
    let mut ch = chain(c, x, y);
    let mut rng = Rng(0x1234_5678);
    let mut high = [note_dsp::biquad::Biquad::new(
        note_dsp::biquad::Coefficients::rbj(
            note_dsp::biquad::Kind::Highpass,
            RATE,
            8000.0,
            std::f64::consts::FRAC_1_SQRT_2,
            0.0,
        )
        .unwrap(),
    ); 2];
    let (mut all, mut top) = (0.0, 0.0);
    for i in 0..(RATE * 1.0) as usize {
        let v = (0.05 * rng.next()) as f32;
        let y = ch.process([v, v], &Keys::NONE);
        let h = high[0].process(y[0]);
        let h2 = high[1].process(h);
        if i > 4800 {
            all += f64::from(y[0]).powi(2);
            top += f64::from(h2).powi(2);
        }
    }
    10.0 * (top / all).log10()
}
/// The noise left once the music stops (hiss, crackle, rumble), dBFS RMS,
/// 0.2-1.0 s into the silence.
fn floor(c: &CompiledCharacter, x: f64, y: f64) -> f64 {
    let mut ch = chain(c, x, y);
    for i in 0..(RATE * 1.0) as usize {
        let v = (0.2 * (TAU * 330.0 * i as f64 / RATE).sin()) as f32;
        ch.process([v, v], &Keys::NONE);
    }
    let mut power = 0.0;
    let n = (RATE * 1.0) as usize;
    let mut count = 0;
    for i in 0..n {
        let y = ch.process([0.0, 0.0], &Keys::NONE);
        if i as f64 > 0.2 * RATE {
            power += f64::from(y[0]).powi(2);
            count += 1;
        }
    }
    10.0 * (power / count as f64).max(1e-30).log10()
}
/// Mean gain reduction (dB, positive) of the chain's keyed blocks over 1 s
/// of a -14 dBFS tone, with note-ons every 0.25 s, beats every 0.5 s and a
/// voice on track 1.
fn reduction(c: &CompiledCharacter, x: f64, y: f64) -> f64 {
    let mut ch = chain(c, x, y);
    let blocks: Vec<(usize, Option<usize>)> = c
        .chain()
        .blocks()
        .iter()
        .enumerate()
        .filter_map(|(i, b)| match b.kind_name {
            "compressor" => Some((i, None)),
            "dynamic_eq" => Some((i, Some(0))),
            _ => None,
        })
        .collect();
    assert!(!blocks.is_empty());
    let mut sum = 0.0;
    let n = (RATE * 1.5) as usize;
    for i in 0..n {
        let t = i as f64 / RATE;
        let v = (0.2 * (TAU * 330.0 * t).sin() + 0.08 * (TAU * 2600.0 * t).sin()) as f32;
        let voice = (0.25 * (TAU * 1800.0 * t).sin() * (TAU * 3.0 * t).sin().abs()) as f32;
        let tracks = [[0.0f32; 2], [voice, voice]];
        let notes = if i % (RATE as usize / 4) == 0 {
            0.9
        } else {
            0.0
        };
        let beat = if i % (RATE as usize / 2) == 0 {
            1.0
        } else {
            0.0
        };
        ch.process(
            [v, v],
            &Keys {
                notes,
                beat,
                tracks: &tracks,
            },
        );
        if t > 0.5 {
            for (b, band) in &blocks {
                sum -= ch.reduction(*b, *band).unwrap();
            }
        }
    }
    sum / (n as f64 - 0.5 * RATE)
}
/// Impulse response measures: reverb ratio (dB, reverb energy over the
/// direct sound), first arrival after the direct sound (s) and RT60 (s).
fn space(c: &CompiledCharacter, x: f64, y: f64) -> (f64, f64, f64) {
    let mut ch = chain(c, x, y);
    let n = (RATE * 12.0) as usize;
    let h: Vec<f64> = (0..n)
        .map(|i| {
            let v = if i == 0 { 1.0 } else { 0.0 };
            let y = ch.process([v, v], &Keys::NONE);
            0.5 * f64::from(y[0] + y[1])
        })
        .collect();
    let direct = h[0] * h[0];
    let reverb: f64 = h[1..].iter().map(|v| v * v).sum();
    let peak = h[1..].iter().fold(0.0f64, |m, v| m.max(v.abs()));
    let first = h[1..].iter().position(|v| v.abs() > 0.05 * peak).unwrap() as f64 / RATE;
    // Schroeder decay of the reverb part, -5 to -35 dB.
    let mut edc = vec![0.0; n];
    let mut acc = 0.0;
    for i in (1..n).rev() {
        acc += h[i] * h[i];
        edc[i] = acc;
    }
    let level = |i: usize| 10.0 * (edc[i] / edc[1]).log10();
    let start = (1..n).find(|&i| level(i) < -5.0).unwrap();
    let end = (1..n).find(|&i| level(i) < -35.0).unwrap();
    let rt60 = (end - start) as f64 / RATE * 2.0;
    (10.0 * (reverb / direct).log10(), first, rt60)
}

fn monotone(name: &str, values: &[f64], rising: bool, margin: f64) {
    for w in values.windows(2) {
        let step = if rising { w[1] - w[0] } else { w[0] - w[1] };
        assert!(step > -1e-9, "{name} is not monotone: {values:?}");
    }
    let total = if rising {
        values[4] - values[0]
    } else {
        values[0] - values[4]
    };
    assert!(total > margin, "{name} moves too little: {values:?}");
}

#[test]
fn attitude_axes_are_monotone() {
    // (character, worn raises hiss, worn raises saturation, worn lowers
    // bandwidth, pushed raises reduction, pushed raises saturation)
    let cases = [
        ("worn-cassette", true, true, true, true, true),
        ("dusty-vinyl", true, false, true, true, true),
        ("warm-tube-studio", false, true, true, true, true),
        ("lofi-sampler-pump", true, false, true, true, true),
        ("clean-studio", false, true, true, true, false),
        ("intimate-vocal", false, true, true, true, true),
        ("soul-vocal-70s", false, true, true, true, true),
        ("modern-pop-vocal", false, true, true, true, false),
        ("lofi-vocal", true, true, true, true, true),
        ("radio-vocal", true, false, true, true, true),
        ("basement-tape-4track", true, true, true, true, true),
        ("sunday-morning-soul", false, true, true, true, true),
        ("dusty-boom-bap", true, true, true, true, true),
        ("night-drive-chorus", false, false, true, true, false),
    ];
    for (id, hiss, saturation, band, pushed, pushed_saturates) in cases {
        let c = load(id);
        assert_eq!(c.field, Field::Attitude);
        let [x0, y0] = c.info().axes;
        let mut line = format!("{id}:");
        if hiss {
            let v: Vec<f64> = STEPS.iter().map(|x| floor(&c, *x, y0)).collect();
            line += &format!(" floor {:.1}..{:.1} dBFS", v[0], v[4]);
            monotone(&format!("{id} noise floor along worn"), &v, true, 6.0);
        }
        if saturation {
            let v: Vec<f64> = STEPS.iter().map(|x| distortion(&c, *x, y0)).collect();
            line += &format!(" harmonics {:.1}..{:.1} dB", v[0], v[4]);
            monotone(&format!("{id} harmonics along worn"), &v, true, 1.0);
        }
        if band {
            let v: Vec<f64> = STEPS.iter().map(|x| bandwidth(&c, *x, y0)).collect();
            line += &format!(" >8k {:.1}..{:.1} dB", v[0], v[4]);
            monotone(&format!("{id} top end along worn"), &v, false, 1.0);
        }
        if pushed {
            let v: Vec<f64> = STEPS.iter().map(|y| reduction(&c, x0, *y)).collect();
            line += &format!(" reduction {:.1}..{:.1} dB", v[0], v[4]);
            monotone(&format!("{id} reduction along pushed"), &v, true, 1.0);
        }
        // Pushed also drives the saturation harder where it maps it.
        if pushed_saturates {
            let v: Vec<f64> = STEPS.iter().map(|y| distortion(&c, x0, *y)).collect();
            line += &format!(" (pushed harmonics {:.1}..{:.1} dB)", v[0], v[4]);
            monotone(&format!("{id} harmonics along pushed"), &v, true, 1.0);
        }
        println!("{line}");
    }
    // Make room for the voice: pushed makes more room.
    let c = load("make-room-for-the-voice");
    let v: Vec<f64> = STEPS.iter().map(|y| reduction(&c, 0.5, *y)).collect();
    println!(
        "make-room-for-the-voice: reduction {:.1}..{:.1} dB",
        v[0], v[4]
    );
    monotone("make room along pushed", &v, true, 1.0);
}

#[test]
fn environment_axes_are_monotone() {
    for id in [
        "seventies-plate",
        "small-wood-room",
        "big-hall",
        "close-and-dry",
        "cathedral",
        "vocal-plate",
        "slap-room",
        "church-hall-gospel",
    ] {
        let c = load(id);
        assert_eq!(c.field, Field::Environment);
        let [x0, y0] = c.info().axes;
        let far: Vec<(f64, f64, f64)> = STEPS.iter().map(|x| space(&c, *x, y0)).collect();
        let ratio: Vec<f64> = far.iter().map(|s| s.0).collect();
        let first: Vec<f64> = far.iter().map(|s| s.1).collect();
        monotone(&format!("{id} reverb ratio along far"), &ratio, true, 3.0);
        monotone(
            &format!("{id} first arrival along far"),
            &first,
            false,
            0.003,
        );
        let vast: Vec<f64> = STEPS.iter().map(|y| space(&c, x0, *y).2).collect();
        monotone(&format!("{id} RT60 along vast"), &vast, true, 0.1);
        println!(
            "{id}: ratio {:.1}..{:.1} dB, first arrival {:.1}..{:.1} ms, RT60 {:.2}..{:.2} s",
            ratio[0],
            ratio[4],
            first[0] * 1e3,
            first[4] * 1e3,
            vast[0],
            vast[4]
        );
    }
}

/// The impulse response's mono sum at the character's own axes.
fn impulse(id: &str, seconds: f64) -> Vec<f64> {
    let c = load(id);
    let mut ch = chain(&c, c.info().axes[0], c.info().axes[1]);
    (0..(RATE * seconds) as usize)
        .map(|i| {
            let v = if i == 0 { 1.0 } else { 0.0 };
            let y = ch.process([v, v], &Keys::NONE);
            0.5 * f64::from(y[0] + y[1])
        })
        .collect()
}
fn energy(h: &[f64], t0: f64, t1: f64) -> f64 {
    h[(t0 * RATE) as usize..(t1 * RATE) as usize]
        .iter()
        .map(|v| v * v)
        .sum()
}

#[test]
fn the_new_environments_have_their_shapes() {
    // Vocal plate: nothing for the first 50 ms after the direct sound, so
    // a word's consonants land dry; the seventies plate answers sooner.
    let first = |h: &[f64]| {
        let peak = h[1..].iter().fold(0.0f64, |m, v| m.max(v.abs()));
        h[1..].iter().position(|v| v.abs() > 1e-3 * peak).unwrap() as f64 / RATE
    };
    let (vocal, seventies) = (impulse("vocal-plate", 4.0), impulse("seventies-plate", 4.0));
    println!(
        "vocal-plate first reflection {:.1} ms (seventies-plate {:.1} ms)",
        first(&vocal) * 1e3,
        first(&seventies) * 1e3
    );
    assert!(first(&vocal) > 0.05 && first(&vocal) > first(&seventies) + 0.03);
    // Slap room: one strong slap at the delay time, above the room around
    // it, then a short room.
    let slap = impulse("slap-room", 3.0);
    let c = load("slap-room");
    let time = c
        .chain()
        .values(RATE, &c.chain().default_inputs())
        .first()
        .copied()
        .unwrap();
    let window = |t: f64| energy(&slap, t - 0.004, t + 0.004);
    let at = window(time);
    let around = 0.5 * (window(time - 0.03) + window(time + 0.03));
    println!(
        "slap-room: slap at {:.0} ms is {:.1} dB above the room around it",
        time * 1e3,
        10.0 * (at / around).log10()
    );
    assert!(10.0 * (at / around).log10() > 6.0);
    // Church hall: the early reflections bloom (10-100 ms holds more of
    // the reverb's energy than a concert hall's), then a long warm tail.
    let bloom = |h: &[f64]| energy(h, 0.01, 0.1) / energy(h, 0.1, 6.0);
    let (church, hall) = (impulse("church-hall-gospel", 7.0), impulse("big-hall", 7.0));
    println!(
        "church-hall-gospel: early (10-100 ms) to late energy {:.1} dB (big-hall {:.1} dB)",
        10.0 * bloom(&church).log10(),
        10.0 * bloom(&hall).log10()
    );
    assert!(bloom(&church) > 2.0 * bloom(&hall));
}
