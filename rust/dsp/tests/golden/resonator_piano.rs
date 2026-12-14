//! Synthetic resonator-piano tables shared by the golden and no-allocation
//! tests: three keys (bass, middle, treble) with one-, two- and
//! three-mode partials (beating, two-stage), a deterministic spread of
//! levels, decays and detunes, a six-mode body ring, and partials above
//! Nyquist and under the floor that the voice must skip.
#![allow(dead_code)]
pub use note_dsp::resonator_piano::{
    Arrival, BandPan, Damper, Excitation, Image, Key, Knock, KnockMode, Longitudinal,
    LongitudinalMode, Mode, Pan, Partial, PartialPan, Tables, Voice, MAX_PARTIALS,
};

pub fn tables() -> Tables {
    let mut keys = Vec::new();
    for (midi, count) in [(28u8, 90usize), (60, 30), (96, 8)] {
        let f0 = 440.0 * 2f64.powf((f64::from(midi) - 69.0) / 12.0);
        let b = 2.5e-4 * 2f64.powf((f64::from(midi) - 28.0) / 12.0);
        let mut partials = Vec::new();
        for n in 1..=count.min(MAX_PARTIALS) {
            let nf = n as f64;
            let hz = nf * f0 * (1.0 + b * nf * nf).sqrt();
            let level = -12.0 - 9.0 * nf.log2() - if n % 8 == 0 { 15.0 } else { 0.0 };
            let t60 = 12.0 * 2f64.powf(-(f64::from(midi) - 28.0) / 24.0) / (1.0 + nf / 10.0);
            let kind = n % 3;
            let mut modes = [Mode::default(); 3];
            modes[0] = Mode {
                detune_hz: 0.0,
                t60: t60 as f32,
                gain: 0.9,
                phase: 0.0,
            };
            let count = if kind == 0 {
                modes[0].gain = 1.0;
                1
            } else {
                modes[1] = Mode {
                    detune_hz: 0.0,
                    t60: (t60 * 5.0) as f32,
                    gain: 0.1,
                    phase: 0.0,
                };
                if kind == 2 {
                    modes[2] = Mode {
                        detune_hz: 0.3 + 0.07 * nf as f32,
                        t60: (t60 * 5.0) as f32,
                        gain: 0.03,
                        phase: 0.0,
                    };
                    3
                } else {
                    2
                }
            };
            partials.push(Partial {
                hz: hz as f32,
                level_db: if n == 5 { -200.0 } else { level as f32 },
                velocity_db: (20.0 + nf) as f32,
                modes,
                mode_count: count,
            });
        }
        keys.push(Key {
            midi,
            rise_seconds: 0.004 + 0.02 * f32::from(108 - midi) / 87.0,
            string_delay_seconds: 0.0,
            velocity_curve_db: -6.0,
            decay_velocity_oct: -0.5,
            hammer: Default::default(),
            voicing: Vec::new(),
            strip: Vec::new(),
            strip_contact: Vec::new(),
            voicing_contact: Vec::new(),
            excitation: Excitation::default(),
            partials,
            body: (0..6)
                .map(|j| Partial {
                    hz: 60.0 * power(1.41, j),
                    level_db: -40.0 - 2.0 * j as f32,
                    velocity_db: 25.0,
                    modes: [
                        Mode {
                            detune_hz: 0.0,
                            t60: 0.4 + 0.1 * j as f32,
                            gain: 1.0,
                            phase: 0.0,
                        },
                        Mode::default(),
                        Mode::default(),
                    ],
                    mode_count: 1,
                })
                .collect(),
            knock: Knock::default(),
            image: Image::default(),
            longitudinal: Longitudinal::default(),
            arrival: Arrival::default(),
            damper: Default::default(),
        });
    }
    Tables::new(0.5625, keys).unwrap()
}

/// The same keys with an attack (M3): a force pulse into twelve body modes
/// of mixed polarity and eight bands of shaped noise, longer and darker in
/// the bass, and the strings starting late, as the hammer's wave reaches
/// the bridge.
pub fn knock_tables() -> Tables {
    let mut keys = tables().keys().to_vec();
    for key in &mut keys {
        let up = f32::from(key.midi - 28) / 68.0;
        // The strings start as the hammer's wave reaches the bridge.
        let f0 = 440.0 * 2f32.powf((f32::from(key.midi) - 69.0) / 12.0);
        key.string_delay_seconds = (0.44 / f0).min(0.02);
        key.rise_seconds = 0.002;
        key.knock = Knock {
            pulse_seconds: 0.004 - 0.003 * up,
            pulse_exponent: 0.45,
            law_modes: Vec::new(),
            law_noise: Vec::new(),
            slope_db: 14.0,
            modes: (0..12)
                .map(|j| KnockMode {
                    hz: 45.0 * power(1.26, j) * (1.0 + 0.013 * (j % 3) as f32),
                    level_db: -28.0 - 1.5 * j as f32,
                    t60: 0.12 + 0.3 * up,
                    polarity: if j % 3 == 1 { -1.0 } else { 1.0 },
                })
                .collect(),
            noise: (0..8)
                .map(|j| KnockMode {
                    hz: 250.0 * power(1.59, j),
                    level_db: -34.0 - 2.0 * j as f32 + 6.0 * up,
                    t60: 0.08 + 0.25 * up,
                    polarity: 1.0,
                })
                .collect(),
        };
    }
    Tables::new(0.5625, keys).unwrap()
}

/// The attack's keys with an image (M4): every partial and ring entry
/// panned (the third partials per mode), the knock's modes and bands per
/// channel with their own noise in part, and the knock reaching the right
/// channel later in the bass and earlier in the treble.
pub fn image_tables() -> Tables {
    let mut keys = knock_tables().keys().to_vec();
    for key in &mut keys {
        let up = f32::from(key.midi - 28) / 68.0;
        let pan = |j: usize, salt: f32| Pan {
            left_db: 2.0 * (1.0 - 2.0 * up) + 0.5 * ((j % 5) as f32 - 2.0),
            left_phase: 0.1 * ((j % 3) as f32 - 1.0),
            right_db: -2.0 * (1.0 - 2.0 * up) - 0.5 * ((j % 4) as f32 - 1.5),
            right_phase: salt * (0.7 * j as f32).sin() * (1.0 + 2.0 * up),
        };
        key.image.partials = key
            .partials
            .iter()
            .enumerate()
            .map(|(j, p)| {
                if j % 3 == 2 {
                    let mut pp = PartialPan {
                        count: p.mode_count,
                        ..Default::default()
                    };
                    for (m, slot) in pp
                        .pans
                        .iter_mut()
                        .enumerate()
                        .take(usize::from(p.mode_count))
                    {
                        *slot = pan(j + 7 * m, 1.3);
                    }
                    pp
                } else {
                    PartialPan::all(pan(j, 1.0))
                }
            })
            .collect();
        key.image.body = (0..key.body.len())
            .map(|j| PartialPan::all(pan(j, 0.2)))
            .collect();
        key.image.knock_modes = (0..key.knock.modes.len()).map(|j| pan(j, 0.0)).collect();
        key.image.knock_noise = (0..key.knock.noise.len())
            .map(|j| BandPan {
                left_db: 1.0 - 0.3 * j as f32,
                right_db: -1.0 + 0.2 * j as f32,
                coherence: 0.9 - 0.1 * j as f32,
            })
            .collect();
        key.image.knock_lag_seconds = 0.0012 - 0.0024 * up;
    }
    Tables::new(0.5625, keys).unwrap()
}

/// The longitudinal motion (BASS.md) on `tables`' bass and middle keys:
/// two resonances on the bass, one on the middle, each channel its own
/// gain.
pub fn with_longitudinal(tables: &Tables) -> Tables {
    let mut keys = tables.keys().to_vec();
    for key in &mut keys {
        key.longitudinal = match key.midi {
            28 => Longitudinal {
                modes: vec![
                    LongitudinalMode {
                        hz: 1450.0,
                        level_db: 34.0,
                        t60: 0.04,
                    },
                    LongitudinalMode {
                        hz: 2300.0,
                        level_db: 28.0,
                        t60: 0.03,
                    },
                ],
                left_db: 0.5,
                right_db: -0.5,
                spread_hz: 90.0,
            },
            60 => Longitudinal {
                modes: vec![LongitudinalMode {
                    hz: 3400.0,
                    level_db: 30.0,
                    t60: 0.02,
                }],
                left_db: -1.0,
                right_db: 1.0,
                spread_hz: 400.0,
            },
            _ => Longitudinal::default(),
        };
    }
    Tables::new(tables.reference_velocity(), keys).unwrap()
}

/// The arrival (ATTACK.md) on `tables`' keys: the bass waits 9 ms for its
/// fundamental and its stiff partials come first, each mode rising over
/// 1.5 ms; the middle 3 ms; the treble none. The board takes a fifth of
/// its drive over the lead-in on the bass (the rest with the fundamental),
/// half on the middle.
pub fn with_arrival(tables: &Tables) -> Tables {
    let mut keys = tables.keys().to_vec();
    for key in &mut keys {
        let (delay, board) = match key.midi {
            28 => (0.009, 0.2),
            60 => (0.003, 0.5),
            _ => continue,
        };
        key.string_delay_seconds = delay;
        key.rise_seconds = 0.0015;
        key.arrival = Arrival {
            f0: key.partials[0].hz,
            b: if key.midi == 28 { 2.0e-4 } else { 4.0e-4 },
            board,
        };
    }
    Tables::new(tables.reference_velocity(), keys).unwrap()
}

/// The same keys with dampers (M5): the bass and middle keys damped (felt
/// rates growing with partial number; the bass buzzing as its felt lands),
/// the treble key above the dampers; every key thumps.
pub fn with_damper(tables: &Tables) -> Tables {
    let mut keys = tables.keys().to_vec();
    for key in &mut keys {
        let damped = key.midi < 90;
        let rate = |n: usize| 4.0 + 2.5 * n as f32;
        key.damper = Damper {
            damped,
            delay_seconds: 0.004,
            landing_seconds: if key.midi == 28 { 0.02 } else { 0.012 },
            partials: if damped {
                (1..=key.partials.len()).map(rate).collect()
            } else {
                Vec::new()
            },
            body: if damped {
                vec![9.0; key.body.len()]
            } else {
                Vec::new()
            },
            buzz: if key.midi == 28 { 0.5 } else { 0.0 },
            thump_db: -18.0,
            thump_pulse_seconds: 0.006,
        };
    }
    Tables::new(tables.reference_velocity(), keys).unwrap()
}

/// The three keys struck, each released at its own time (the bass while
/// its strings still arrive, mid-block), the middle key restruck while its
/// felt lands and released again, the treble stopped after its key up; in
/// blocks of 100 and 37, mono (`stereo` false: [`Voice::render_add`]) or
/// both channels interleaved.
pub fn render_released(tables: &Tables, rate: f32, stereo: bool) -> Vec<f32> {
    let mut voices = [
        Voice::new(rate).unwrap(),
        Voice::new(rate).unwrap(),
        Voice::new(rate).unwrap(),
    ];
    let frames = (rate * 2.0) as usize;
    let mut out = vec![0.0f32; if stereo { 2 * frames } else { frames }];
    let mut left = [0.0f32; 100];
    let mut right = [0.0f32; 100];
    let mut at = 0;
    let mut b = 0;
    while at < frames {
        let len = (if b % 2 == 0 { 100 } else { 37 }).min(frames - at);
        match b {
            0 => {
                voices[0].start(tables, 28, 0.8);
                voices[1].start(tables, 60, 0.6);
                voices[2].start(tables, 96, 0.95);
            }
            3 => voices[0].release(0.2),
            300 => voices[1].release(0.2),
            305 => {
                voices[1].start(tables, 60, 0.45);
            }
            700 => voices[1].release(0.2),
            900 => voices[2].release(0.2),
            1300 => voices[2].stop(),
            _ => {}
        }
        left[..len].fill(0.0);
        right[..len].fill(0.0);
        for v in &mut voices {
            if stereo {
                v.render_add_stereo(&mut left[..len], &mut right[..len]);
            } else {
                v.render_add(&mut left[..len]);
            }
        }
        for i in 0..len {
            if stereo {
                out[2 * (at + i)] = left[i];
                out[2 * (at + i) + 1] = right[i];
            } else {
                out[at + i] = left[i];
            }
        }
        at += len;
        b += 1;
    }
    out
}

/// [`render_tables`] in both channels, interleaved (left, right).
pub fn render_stereo(tables: &Tables, rate: f32) -> Vec<f32> {
    let mut voices = [
        Voice::new(rate).unwrap(),
        Voice::new(rate).unwrap(),
        Voice::new(rate).unwrap(),
    ];
    let frames = (rate * 2.0) as usize;
    let mut out = vec![0.0f32; 2 * frames];
    let mut left = [0.0f32; 128];
    let mut right = [0.0f32; 128];
    let mut at = 0;
    let mut b = 0;
    while at < frames {
        let len = 128.min(frames - at);
        if b == 0 {
            voices[0].start(tables, 28, 0.3);
            voices[1].start(tables, 60, 0.6);
            voices[2].start(tables, 96, 0.95);
        }
        if b == 200 {
            voices[1].release(0.2);
        }
        if b == 400 {
            voices[1].start(tables, 60, 0.45);
        }
        left[..len].fill(0.0);
        right[..len].fill(0.0);
        for v in &mut voices {
            v.render_add_stereo(&mut left[..len], &mut right[..len]);
        }
        for i in 0..len {
            out[2 * (at + i)] = left[i];
            out[2 * (at + i) + 1] = right[i];
        }
        at += len;
        b += 1;
    }
    out
}

/// Strike, release and restrike the three keys at three velocities in
/// blocks of 128; returns the summed mono output.
/// `x` to the `n`th by plain multiplication, the same bits in every build
/// (`powi`'s rounding is unspecified: a debug build calls the runtime's
/// square-and-multiply, a release build folds an unrolled loop's constant
/// powers at compile time, and the two differed in the last bit at 1.41^5).
pub fn power(x: f32, n: i32) -> f32 {
    (0..n).fold(1.0, |p, _| p * x)
}

pub fn render(rate: f32) -> Vec<f32> {
    render_tables(&tables(), rate)
}

/// [`render`] of other tables.
pub fn render_tables(tables: &Tables, rate: f32) -> Vec<f32> {
    let mut voices = [
        Voice::new(rate).unwrap(),
        Voice::new(rate).unwrap(),
        Voice::new(rate).unwrap(),
    ];
    let frames = (rate * 2.0) as usize;
    let mut out = vec![0.0f32; frames];
    let mut block = [0.0f32; 128];
    let mut at = 0;
    let mut b = 0;
    while at < frames {
        let len = 128.min(frames - at);
        if b == 0 {
            voices[0].start(tables, 28, 0.3);
            voices[1].start(tables, 60, 0.6);
            voices[2].start(tables, 96, 0.95);
        }
        if b == 200 {
            voices[1].release(0.2);
        }
        if b == 400 {
            voices[1].start(tables, 60, 0.45);
        }
        block[..len].fill(0.0);
        for v in &mut voices {
            v.render_add(&mut block[..len]);
        }
        out[at..at + len].copy_from_slice(&block[..len]);
        at += len;
        b += 1;
    }
    out
}

pub fn fnv(samples: &[f32]) -> u64 {
    let mut hash = 0xcbf29ce484222325u64;
    for s in samples {
        for byte in s.to_bits().to_le_bytes() {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x100000001b3);
        }
    }
    hash
}
