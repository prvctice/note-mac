//! The tempo guess on generated material: how often it is right, and above
//! all how seldom it is wrong. `--nocapture` prints every miss.
use note_native_audio::audio_import::tempo::{guess_tempo, ANALYSIS_RATE};
use std::f64::consts::TAU;

const RATE: f64 = ANALYSIS_RATE as f64;

/// A repeatable random source (xorshift).
struct Random(u64);
impl Random {
    fn next(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
    fn around(&mut self, spread: f64) -> f64 {
        (self.next() * 2.0 - 1.0) * spread
    }
}

#[derive(Clone, Copy)]
enum Voice {
    Kick,
    Snare,
    Hat,
    /// A struck or plucked note: quick start, ringing tail.
    Key(f64),
    /// A held note that swells in and out.
    Pad(f64),
}

struct Mix {
    samples: Vec<f32>,
    random: Random,
}
impl Mix {
    fn new(seconds: f64, seed: u64) -> Self {
        Self {
            samples: vec![0.0; (seconds * RATE) as usize],
            random: Random(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1),
        }
    }
    fn play(&mut self, time: f64, voice: Voice, level: f64, length: f64) {
        let start = (time.max(0.0) * RATE).round() as usize;
        let count = (length * RATE) as usize;
        let mut last = 0.0;
        for i in 0..count {
            let Some(out) = self.samples.get_mut(start + i) else {
                break;
            };
            let t = i as f64 / RATE;
            let noise = self.random.around(1.0);
            let value = match voice {
                Voice::Kick => {
                    (TAU * (55.0 * t + 1.4 * (1.0 - (-t * 40.0).exp()))).sin() * (-t / 0.09).exp()
                }
                Voice::Snare => (0.6 * noise + 0.5 * (TAU * 190.0 * t).sin()) * (-t / 0.06).exp(),
                Voice::Hat => {
                    let high = noise - last;
                    last = noise;
                    0.5 * high * (-t / 0.02).exp()
                }
                Voice::Key(f) => {
                    let attack = (t / 0.004).min(1.0);
                    let release = ((length - t) / 0.03).min(1.0);
                    attack
                        * release
                        * (1..5)
                            .map(|h| {
                                (TAU * f * f64::from(h) * t).sin() * (-t * f64::from(h) * 1.6).exp()
                                    / f64::from(h)
                            })
                            .sum::<f64>()
                }
                Voice::Pad(f) => {
                    let swell = (t / (length * 0.4))
                        .min(1.0)
                        .min((length - t) / (length * 0.4));
                    swell.max(0.0)
                        * ((TAU * f * t).sin()
                            + (TAU * f * 1.004 * t).sin()
                            + 0.3 * (TAU * f * 2.0 * t).sin())
                        / 2.3
                }
            };
            *out += (value * level) as f32;
        }
    }
    fn frames(&self) -> Vec<[f32; 2]> {
        self.samples.iter().map(|&s| [s, s]).collect()
    }
}

const CHORDS: [[f64; 3]; 4] = [
    [261.6, 329.6, 392.0],
    [220.0, 261.6, 329.6],
    [174.6, 220.0, 261.6],
    [196.0, 246.9, 293.7],
];

/// One bar of 16 sixteenths at `beat` seconds a beat, starting at `at`.
/// `swing` pushes every off eighth late (0.5 straight, 2/3 triplet).
fn bar(mix: &mut Mix, kind: usize, number: usize, at: f64, beat: f64, swing: f64, loose: f64) {
    // As drum machines swing: a pattern of sixteenths swings its sixteenths,
    // any other its eighths.
    let sixteenths = kind == 2;
    let time = |sixteenth: usize, mix: &mut Mix| {
        let beats = if sixteenths {
            let pair = (sixteenth / 2) as f64 * 0.5;
            pair + if sixteenth % 2 == 1 { swing * 0.5 } else { 0.0 }
        } else {
            (sixteenth / 4) as f64 + if sixteenth % 4 == 2 { swing } else { 0.0 }
        };
        at + beats * beat + mix.random.around(loose)
    };
    let chord = CHORDS[number % 4];
    let drum = |mix: &mut Mix, steps: &[usize], voice: Voice, level: f64| {
        for &s in steps {
            let t = time(s, mix);
            let level = level * (1.0 + mix.random.around(0.15));
            mix.play(t, voice, level, 0.3);
        }
    };
    let eighths = [0, 2, 4, 6, 8, 10, 12, 14];
    match kind {
        // Backbeat.
        0 => {
            drum(mix, &[0, 8], Voice::Kick, 0.8);
            drum(mix, &[4, 12], Voice::Snare, 0.5);
            drum(mix, &eighths, Voice::Hat, 0.25);
        }
        // Four on the floor with off-beat hats.
        1 => {
            drum(mix, &[0, 4, 8, 12], Voice::Kick, 0.8);
            drum(mix, &[4, 12], Voice::Snare, 0.3);
            drum(mix, &[2, 6, 10, 14], Voice::Hat, 0.3);
        }
        // Broken beat with sixteenth hats.
        2 => {
            drum(mix, &[0, 7, 10], Voice::Kick, 0.8);
            drum(mix, &[4, 12], Voice::Snare, 0.5);
            let all: Vec<usize> = (0..16).collect();
            drum(mix, &all, Voice::Hat, 0.18);
        }
        // Keys: a chord strummed in a pattern over a bass note.
        3 => {
            for s in [0, 6, 8, 12] {
                let t = time(s, mix);
                for f in chord {
                    mix.play(t, Voice::Key(f), 0.2, beat);
                }
            }
            for s in [0, 8] {
                let t = time(s, mix);
                mix.play(t, Voice::Key(chord[0] / 4.0), 0.5, beat * 1.5);
            }
        }
        // Arpeggio in eighths.
        4 => {
            for (n, s) in eighths.into_iter().enumerate() {
                let t = time(s, mix);
                let f = chord[[0, 1, 2, 1][n % 4]] * if n == 0 { 0.5 } else { 1.0 };
                mix.play(t, Voice::Key(f), if n % 4 == 0 { 0.45 } else { 0.3 }, beat);
            }
        }
        // Block chords on the beat.
        _ => {
            for s in [0, 4, 8, 12] {
                let t = time(s, mix);
                for f in chord {
                    mix.play(t, Voice::Key(f), if s == 0 { 0.3 } else { 0.2 }, beat * 0.9);
                }
            }
        }
    }
}

fn groove(
    kind: usize,
    bpm: f64,
    swing: f64,
    lead: f64,
    loose: f64,
    seconds: f64,
    seed: u64,
) -> Vec<[f32; 2]> {
    let beat = 60.0 / bpm;
    let mut mix = Mix::new(seconds, seed);
    let mut number = 0;
    while lead + number as f64 * 4.0 * beat < seconds {
        bar(
            &mut mix,
            kind,
            number,
            lead + number as f64 * 4.0 * beat,
            beat,
            swing,
            loose,
        );
        number += 1;
    }
    mix.frames()
}

#[derive(Default)]
struct Score {
    right: usize,
    wrong: usize,
    silent: usize,
}
impl Score {
    fn total(&self) -> usize {
        self.right + self.wrong + self.silent
    }
}

#[test]
fn audio_import_tempo_is_right_far_more_often_than_it_is_silent_and_hardly_ever_wrong() {
    let mut steady = Score::default();
    let (mut downbeats, mut downbeats_right) = (0, 0);
    let tempos = [
        60.0, 68.0, 74.0, 82.0, 87.5, 90.0, 96.0, 104.0, 112.0, 120.0, 128.0, 135.0, 140.0, 150.0,
        160.0, 174.0, 180.0,
    ];
    let mut seed = 1;
    for kind in 0..6 {
        for (i, &bpm) in tempos.iter().enumerate() {
            // Every third case swings; lead-ins and timing vary.
            let swing = if (i + kind) % 3 == 0 {
                [0.58, 0.62, 2.0 / 3.0][i % 3]
            } else {
                0.5
            };
            let lead = [0.0, 0.35, 1.2][(i + kind) % 3];
            let loose = [0.0, 0.004, 0.008][(i / 3 + kind) % 3];
            let seconds = [12.0, 24.0, 45.0][(i + 2 * kind) % 3];
            seed += 1;
            let audio = groove(kind, bpm, swing, lead, loose, seconds, seed);
            // Half and double time fold toward the song's tempo.
            let song = bpm * [1.0, 1.1, 0.9][i % 3];
            let got = guess_tempo(&audio, Some(song));
            match got {
                Some(g) if (g.bpm / bpm - 1.0).abs() < 0.005 => {
                    steady.right += 1;
                    downbeats += 1;
                    let off = (g.downbeat_seconds - lead).abs();
                    downbeats_right += usize::from(off < 0.04);
                }
                Some(g) => {
                    steady.wrong += 1;
                    eprintln!(
                        "WRONG kind {kind} {bpm} swing {swing:.2} {seconds}s: {:.2} ({:.2})",
                        g.bpm, g.confidence
                    );
                }
                None => {
                    steady.silent += 1;
                    eprintln!("silent kind {kind} {bpm} swing {swing:.2} {seconds}s");
                }
            }
        }
    }

    let mut unsteady: Vec<(String, Vec<[f32; 2]>)> = Vec::new();
    for seed in 0..12u64 {
        let mut pad = Mix::new(30.0, 100 + seed);
        let mut at = 0.0;
        while at < 28.0 {
            let length = 3.0 + pad.random.next() * 4.0;
            let chord = CHORDS[(pad.random.next() * 4.0) as usize % 4];
            for f in chord {
                pad.play(
                    at,
                    Voice::Pad(f * if seed % 2 == 0 { 1.0 } else { 0.5 }),
                    0.2,
                    length,
                );
            }
            at += length * 0.8;
        }
        unsteady.push((format!("pad {seed}"), pad.frames()));

        // Speech: syllables of uneven length, voiced and hissed, with breaths.
        let mut talk = Mix::new(25.0, 200 + seed);
        let mut at = 0.1;
        while at < 24.0 {
            let length = 0.07 + talk.random.next() * 0.22;
            let f = 100.0 + talk.random.next() * 90.0;
            let level = 0.2 + talk.random.next() * 0.3;
            for h in [1.0, 4.0, 9.0] {
                talk.play(at, Voice::Pad(f * h), level / h.sqrt(), length);
            }
            if talk.random.next() < 0.35 {
                talk.play(at, Voice::Snare, level * 0.4, 0.1);
            }
            at += length * (0.8 + talk.random.next() * 0.7);
            if talk.random.next() < 0.1 {
                at += 0.3 + talk.random.next() * 0.6;
            }
        }
        unsteady.push((format!("speech {seed}"), talk.frames()));

        // Rubato: each beat's length wanders.
        let mut piano = Mix::new(30.0, 300 + seed);
        let base = 60.0 / (64.0 + seed as f64 * 6.0);
        let (mut at, mut n) = (0.2, 0usize);
        while at < 29.0 {
            let chord = CHORDS[(n / 4) % 4];
            let f = chord[n % 3] * if n % 5 == 0 { 2.0 } else { 1.0 };
            piano.play(at, Voice::Key(f), 0.4, base * 2.0);
            if n % 4 == 0 {
                piano.play(at, Voice::Key(chord[0] / 2.0), 0.4, base * 3.0);
            }
            let phrase = 1.0 + 0.22 * (n as f64 * 0.55).sin();
            at += base * phrase * (1.0 + piano.random.around(0.12));
            n += 1;
        }
        unsteady.push((format!("rubato {seed}"), piano.frames()));

        // Hits at random.
        let mut scatter = Mix::new(20.0, 400 + seed);
        let mut at = 0.0;
        while at < 19.0 {
            at += 0.08 + scatter.random.next() * 0.6;
            let voice =
                [Voice::Kick, Voice::Snare, Voice::Hat][(scatter.random.next() * 3.0) as usize % 3];
            scatter.play(at, voice, 0.5, 0.2);
        }
        unsteady.push((format!("scatter {seed}"), scatter.frames()));
    }
    for (i, seconds) in [0.4, 1.0, 2.0, 3.0].into_iter().enumerate() {
        unsteady.push((
            format!("short {seconds}"),
            groove(i % 3, 120.0, 0.5, 0.0, 0.0, seconds, 500),
        ));
    }
    unsteady.push(("silence".into(), vec![[0.0; 2]; 200_000]));
    let mut tone = Mix::new(10.0, 1);
    tone.play(0.0, Voice::Pad(440.0), 0.5, 10.0);
    unsteady.push(("one held tone".into(), tone.frames()));
    let mut false_guesses = 0;
    for (name, audio) in &unsteady {
        if let Some(g) = guess_tempo(audio, Some(120.0)) {
            false_guesses += 1;
            eprintln!("FALSE {name}: {:.2} ({:.2})", g.bpm, g.confidence);
        }
    }

    let n = steady.total();
    eprintln!(
        "steady: {n} cases, right {}, silent {}, wrong {}; downbeat right {downbeats_right}/{downbeats}; \
         no tempo to find: {} cases, guessed {false_guesses}",
        steady.right, steady.silent, steady.wrong, unsteady.len()
    );
    assert!(steady.right * 100 >= n * 85);
    assert!(steady.wrong * 100 <= n * 3);
    assert!(false_guesses * 100 <= unsteady.len() * 5);
    assert!(downbeats_right * 100 >= downbeats * 75);
}

#[test]
#[ignore]
fn audio_import_tempo_hard_cases() {
    let tempos = [
        63.0, 71.0, 85.0, 93.0, 100.0, 108.0, 118.0, 124.0, 132.0, 145.0, 155.0, 170.0,
    ];
    let mut scores: std::collections::BTreeMap<&str, Score> = Default::default();
    for (name, loose, noise, pad, swing) in [
        ("loose 15ms", 0.015, 0.0, 0.0, 0.5),
        ("loose 22ms", 0.022, 0.0, 0.0, 0.5),
        ("noisy", 0.005, 0.06, 0.0, 0.5),
        ("over a loud pad", 0.005, 0.0, 0.25, 0.5),
        ("hard shuffle", 0.005, 0.0, 0.0, 0.70),
        ("no song tempo", 0.005, 0.0, 0.0, 0.5),
    ] {
        for kind in 0..6 {
            for (i, &bpm) in tempos.iter().enumerate() {
                let mut audio = groove(
                    kind,
                    bpm,
                    swing,
                    0.2,
                    loose,
                    30.0,
                    7000 + i as u64 * 13 + kind as u64,
                );
                let mut extra = Mix::new(30.0, 9 + i as u64);
                if pad > 0.0 {
                    for n in 0..8 {
                        for f in CHORDS[n % 4] {
                            extra.play(n as f64 * 3.7, Voice::Pad(f), pad / 3.0, 3.9);
                        }
                    }
                }
                for (j, s) in audio.iter_mut().enumerate() {
                    let add = extra.samples[j] + (extra.random.around(noise)) as f32;
                    s[0] += add;
                    s[1] += add;
                }
                let song = (name != "no song tempo").then_some(bpm);
                let mut want = bpm;
                if song.is_none() {
                    while want < 110.0 / 2f64.sqrt() {
                        want *= 2.0;
                    }
                    while want > 110.0 * 2f64.sqrt() {
                        want /= 2.0;
                    }
                }
                let score = scores.entry(name).or_default();
                match guess_tempo(&audio, song) {
                    Some(g) if (g.bpm / want - 1.0).abs() < 0.005 => score.right += 1,
                    Some(g) => {
                        score.wrong += 1;
                        eprintln!(
                            "WRONG {name} kind {kind} {bpm}: {:.2} ({:.2})",
                            g.bpm, g.confidence
                        );
                    }
                    None => score.silent += 1,
                }
            }
        }
    }
    for (name, s) in &scores {
        eprintln!(
            "{name}: {} cases right {} silent {} wrong {}",
            s.total(),
            s.right,
            s.silent,
            s.wrong
        );
    }
    let mut guessed = [0usize; 3];
    for seed in 0..30u64 {
        // Regular talking: four or five syllables a second, unevenly.
        for (slot, jitter) in [(0, 0.35), (1, 0.18)] {
            let mut talk = Mix::new(25.0, 800 + seed);
            let step = 0.19 + talk.random.next() * 0.08;
            let mut at = 0.1;
            while at < 24.0 {
                let f = 100.0 + talk.random.next() * 90.0;
                let level = 0.2 + talk.random.next() * 0.3;
                for h in [1.0, 4.0, 9.0] {
                    talk.play(at, Voice::Pad(f * h), level / h.sqrt(), step * 0.8);
                }
                if talk.random.next() < 0.35 {
                    talk.play(at, Voice::Snare, level * 0.4, 0.1);
                }
                at += step * (1.0 + talk.random.around(jitter));
                if talk.random.next() < 0.08 {
                    at += 0.3 + talk.random.next() * 0.6;
                }
            }
            if let Some(g) = guess_tempo(&talk.frames(), None) {
                guessed[slot] += 1;
                eprintln!("speech jitter {jitter}: {:.1} ({:.2})", g.bpm, g.confidence);
            }
        }
        // Gentle rubato: a slow swell of a few percent.
        let mut piano = Mix::new(30.0, 900 + seed);
        let base = 60.0 / (60.0 + seed as f64 * 3.0);
        let (mut at, mut n) = (0.2, 0usize);
        while at < 29.0 {
            let chord = CHORDS[(n / 4) % 4];
            piano.play(at, Voice::Key(chord[n % 3]), 0.4, base * 2.0);
            at += base * (1.0 + 0.09 * (n as f64 * 0.4).sin()) * (1.0 + piano.random.around(0.05));
            n += 1;
        }
        if let Some(g) = guess_tempo(&piano.frames(), None) {
            guessed[2] += 1;
            eprintln!("gentle rubato {seed}: {:.1} ({:.2})", g.bpm, g.confidence);
        }
    }
    eprintln!(
        "guessed of 30: speech {} regular speech {} gentle rubato {}",
        guessed[0], guessed[1], guessed[2]
    );
}
