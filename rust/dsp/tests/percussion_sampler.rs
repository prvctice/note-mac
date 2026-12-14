//! Sampled pads (the drum machine's sampler): a percussion voice whose body
//! is a user recording from the sample bank. Tune is the playback rate,
//! decay shortens it, tone filters it, velocity scales it; choke groups and
//! per-pad monophony work across sampled and synthesized pads alike; a
//! recording that is not resident falls back to the kit's pad; the bank
//! holds a recording while a hit reads it and hands it back once none does.
use note_dsp::percussion::{Body, Metal, PadParams, SampleParams, Variation};
use note_dsp::percussion_voice::PercussionProfile;
use note_dsp::piano::{Key, PreparedSample, SampleToken};
use note_dsp::sample::Pcm;
use note_dsp::{Command, InstrumentEngine, Route, VoiceId, VoiceParams};

const RATE: f64 = 48000.0;
const KEY: Key = Key::zone(255);

fn engine() -> Box<InstrumentEngine<8>> {
    let mut e = Box::new(InstrumentEngine::<8>::new(RATE).unwrap());
    e.prepare_percussion_voices().unwrap();
    e.prepare_piano_resources().unwrap();
    e
}
fn token(slot: u16) -> SampleToken {
    SampleToken {
        slot,
        generation: 1,
    }
}
fn sine(hz: f64, seconds: f64, stereo: bool) -> Pcm {
    let n = (seconds * RATE) as usize;
    let left: Vec<f32> = (0..n)
        .map(|i| (0.5 * (2.0 * std::f64::consts::PI * hz * i as f64 / RATE).sin()) as f32)
        .collect();
    let right = stereo.then(|| left.iter().map(|x| -0.5 * x).collect::<Vec<_>>());
    Pcm::new(
        RATE,
        left.into_boxed_slice(),
        right.map(Vec::into_boxed_slice),
    )
    .unwrap()
}
fn install(e: &mut InstrumentEngine<8>, slot: u16, pcm: Pcm) -> SampleToken {
    let token = token(slot);
    e.install_piano_sample(PreparedSample {
        token,
        key: KEY,
        pcm,
    })
    .unwrap();
    token
}
fn hat(decay: f32) -> PadParams {
    PadParams {
        metal: Metal {
            level: 1.0,
            decay,
            ..Metal::OFF
        },
        variation: Variation::NONE,
        ..PadParams::SILENT
    }
}
fn kick() -> PadParams {
    PadParams {
        body: Body {
            level: 1.0,
            hz: 50.0,
            decay: 0.6,
            ..Body::OFF
        },
        variation: Variation::NONE,
        ..PadParams::SILENT
    }
}
fn sampled(token: SampleToken, tune: f32, decay: f32, tone: f32) -> SampleParams {
    SampleParams::from_controls(token, tune, decay, tone, 1.0)
}
fn profile(
    pad: u8,
    choke: u8,
    sound: PadParams,
    sample: Option<SampleParams>,
    velocity: f64,
) -> PercussionProfile {
    PercussionProfile {
        attack: 1e-6,
        level: 1.0,
        release: 30.0,
        velocity,
        pad,
        choke,
        sound: Some(sound),
        sample,
    }
}
fn hit(e: &mut InstrumentEngine<8>, id: u32, at: f64, p: PercussionProfile) {
    e.start_percussion(
        VoiceId(id),
        VoiceParams {
            midi: f64::from(p.pad),
            velocity: p.velocity,
            start_time: at,
            ..Default::default()
        },
        p,
        Route::default(),
    )
    .unwrap();
}
/// Per voice id (up to 8), each voice's left channel.
fn render(e: &mut InstrumentEngine<8>, frames: usize) -> Vec<Vec<f32>> {
    let mut out: Vec<Vec<f32>> = (0..9).map(|_| Vec::with_capacity(frames)).collect();
    for _ in 0..frames {
        let mut frame = [0.0f32; 9];
        e.render_routed_voices(|id, _, _, s| {
            if let Some(VoiceId(i)) = id {
                frame[i as usize] += s[0];
            }
        })
        .unwrap();
        for (o, f) in out.iter_mut().zip(frame) {
            o.push(f);
        }
    }
    out
}
/// Upward zero crossings per second over `s`.
fn frequency(s: &[f32]) -> f64 {
    let ups = s.windows(2).filter(|w| w[0] <= 0.0 && w[1] > 0.0).count();
    ups as f64 * RATE / s.len() as f64
}
fn rms(s: &[f32]) -> f32 {
    (s.iter().map(|x| x * x).sum::<f32>() / s.len().max(1) as f32).sqrt()
}

#[test]
fn a_sampled_pad_plays_its_recording_and_tune_is_its_rate() {
    for (tune, hz) in [(0.0f32, 200.0), (12.0, 400.0), (-12.0, 100.0), (7.0, 299.66)] {
        let mut e = engine();
        let t = install(&mut e, 1, sine(200.0, 1.0, false));
        hit(&mut e, 1, 0.0, profile(36, 0, kick(), Some(sampled(t, tune, 0.5, 0.5)), 1.0));
        let out = render(&mut e, 24000);
        let measured = frequency(&out[1][2400..21600]);
        assert!((measured - hz).abs() < hz * 0.01, "{tune}: {measured} vs {hz}");
        // The recording's level (0.5 sine, centre pan: 0.5 / sqrt 2 RMS
        // times its own 1 / sqrt 2), not the kit's kick.
        let level = rms(&out[1][2400..21600]);
        assert!((level - 0.25).abs() < 0.01, "{tune}: {level}");
    }
}

/// Both channels of each voice, `frames` long.
fn render_both(e: &mut InstrumentEngine<8>, frames: usize) -> Vec<Vec<[f32; 2]>> {
    let mut out: Vec<Vec<[f32; 2]>> = (0..9).map(|_| Vec::with_capacity(frames)).collect();
    for _ in 0..frames {
        let mut frame = [[0.0f32; 2]; 9];
        e.render_routed_voices(|id, _, _, s| {
            if let Some(VoiceId(i)) = id {
                frame[i as usize][0] += s[0];
                frame[i as usize][1] += s[1];
            }
        })
        .unwrap();
        for (o, f) in out.iter_mut().zip(frame) {
            o.push(f);
        }
    }
    out
}
fn level(pan: f32) -> PadParams {
    PadParams {
        pan,
        ..kick()
    }
}

#[test]
fn a_stereo_recording_stays_stereo_and_unity_is_bit_exact() {
    let mut e = engine();
    let pcm = sine(200.0, 0.5, true);
    let (l, r) = (pcm.channel(0).unwrap().to_vec(), pcm.channel(1).unwrap().to_vec());
    let t = install(&mut e, 1, pcm);
    hit(&mut e, 1, 0.0, profile(36, 0, level(0.0), Some(sampled(t, 0.0, 1.0, 0.5)), 1.0));
    let out = render_both(&mut e, 24000);
    // Centre balance, full velocity and level: the stored samples exactly.
    for i in 0..23000 {
        assert_eq!(out[1][i], [l[i], r[i]], "frame {i}");
    }
}

#[test]
fn a_mono_recording_at_centre_is_the_stored_audio_through_the_pan_law() {
    let mut e = engine();
    let pcm = sine(200.0, 0.5, false);
    let x = pcm.channel(0).unwrap().to_vec();
    let t = install(&mut e, 1, pcm);
    hit(&mut e, 1, 0.0, profile(36, 0, level(0.0), Some(sampled(t, 0.0, 1.0, 0.5)), 1.0));
    let out = render_both(&mut e, 24000);
    let centre = libm::cosf(std::f32::consts::FRAC_PI_4);
    for i in 0..23000 {
        assert_eq!(out[1][i], [x[i] * centre, x[i] * libm::sinf(std::f32::consts::FRAC_PI_4)]);
    }
}

#[test]
fn pan_is_a_balance_for_stereo_and_keeps_a_hard_left_file_left() {
    let left_only = || {
        let n = 24000;
        let left: Vec<f32> = (0..n).map(|i| (i as f32 * 0.03).sin() * 0.5).collect();
        Pcm::new(RATE, left.into_boxed_slice(), Some(vec![0.0; n].into_boxed_slice())).unwrap()
    };
    for (pan, expect_l, expect_r) in [(0.0f32, 1.0f32, 0.0f32), (-1.0, 1.0, 0.0), (0.5, 0.7071, 0.0)] {
        let mut e = engine();
        let t = install(&mut e, 1, left_only());
        hit(&mut e, 1, 0.0, profile(36, 0, level(pan), Some(sampled(t, 0.0, 1.0, 0.5)), 1.0));
        let out = render_both(&mut e, 12000);
        let l = rms(&out[1].iter().map(|f| f[0]).collect::<Vec<_>>());
        let r = rms(&out[1].iter().map(|f| f[1]).collect::<Vec<_>>());
        assert!((l / (0.5 / 2f32.sqrt()) - expect_l).abs() < 0.01, "{pan}: {l}");
        assert!(r <= expect_r + 1e-6, "{pan}: the right stays silent: {r}");
    }
    // Hard right silences the left of a stereo file; its right stays whole.
    let mut e = engine();
    let t = install(&mut e, 1, sine(200.0, 0.5, true));
    hit(&mut e, 1, 0.0, profile(36, 0, level(1.0), Some(sampled(t, 0.0, 1.0, 0.5)), 1.0));
    let out = render_both(&mut e, 12000);
    assert!(out[1].iter().all(|f| f[0].abs() < 1e-7));
    let r = rms(&out[1][..11000].iter().map(|f| f[1]).collect::<Vec<_>>());
    assert!((r - 0.25 / 2f32.sqrt()).abs() < 0.003, "{r}");
}

/// How far down everything but the tone is (dB): the output's best-fit
/// sine at `hz` removed, the rest's RMS against the tone's.
fn spurious_db(s: &[f32], hz: f64) -> f64 {
    let w = |i: usize| std::f64::consts::TAU * hz * i as f64 / RATE;
    // Least squares on sin and cos (the window need not hold whole cycles).
    let (mut ss, mut cc, mut sc, mut xs, mut xc) = (0.0, 0.0, 0.0, 0.0, 0.0);
    for (i, x) in s.iter().enumerate() {
        let (si, ci, x) = (w(i).sin(), w(i).cos(), f64::from(*x));
        ss += si * si;
        cc += ci * ci;
        sc += si * ci;
        xs += x * si;
        xc += x * ci;
    }
    let det = ss * cc - sc * sc;
    let a = (xs * cc - xc * sc) / det;
    let b = (xc * ss - xs * sc) / det;
    let n = s.len() as f64;
    let tone = (a * a + b * b).sqrt() / 2f64.sqrt();
    let rest = (s
        .iter()
        .enumerate()
        .map(|(i, x)| (f64::from(*x) - a * w(i).sin() - b * w(i).cos()).powi(2))
        .sum::<f64>()
        / n)
        .sqrt();
    20.0 * (rest / tone).log10()
}

#[test]
fn pitched_up_samples_stay_clean_and_never_alias() {
    let tuned = |hz: f64, tune: f32, drive: f32| {
        let mut e = engine();
        let t = install(&mut e, 1, sine(hz, 1.0, false));
        let pad = PadParams { drive, ..kick() };
        hit(&mut e, 1, 0.0, profile(36, 0, pad, Some(sampled(t, tune, 1.0, 0.5)), 1.0));
        render(&mut e, 12000)[1].clone()
    };
    // A 1 kHz recording an octave and two octaves up: only the tone.
    let up12 = spurious_db(&tuned(1000.0, 12.0, 0.0)[1000..9000], 2000.0);
    let up24 = spurious_db(&tuned(1000.0, 24.0, 0.0)[1000..5000], 4000.0);
    let down12 = spurious_db(&tuned(1000.0, -12.0, 0.0)[1000..11000], 500.0);
    let odd = spurious_db(&tuned(1000.0, 7.0, 0.0)[1000..7000], 1000.0 * 2f64.powf(7.0 / 12.0));
    println!("spurious: +12 {up12:.1} dB, +24 {up24:.1} dB, -12 {down12:.1} dB, +7 {odd:.1} dB");
    assert!(up12 < -90.0, "+12: {up12}");
    assert!(up24 < -90.0, "+24: {up24}");
    assert!(down12 < -90.0 && odd < -90.0, "{down12} {odd}");
    // 15 kHz an octave up is 30 kHz, past Nyquist: filtered out, not folded
    // back to 18 kHz.
    let folded = tuned(15000.0, 12.0, 0.0);
    let level = rms(&folded[1000..9000]) / (0.5 / 2f32.sqrt());
    println!("15 kHz +12: {:.1} dB", 20.0 * level.log10());
    assert!(level < 1e-4, "{level}");
    // Driven (oversampled) it is filtered as well.
    let driven = tuned(15000.0, 12.0, 0.3);
    assert!(rms(&driven[1000..9000]) < 2e-3 * 0.5);
}

#[test]
fn the_sample_ends_where_the_recording_ends_and_decay_shortens_it() {
    let full = {
        let mut e = engine();
        let t = install(&mut e, 1, sine(200.0, 1.0, false));
        hit(&mut e, 1, 0.0, profile(36, 0, kick(), Some(sampled(t, 0.0, 1.0, 0.5)), 1.0));
        let out = render(&mut e, 72000);
        let state = e.state(VoiceId(1));
        assert!(state.is_none_or(|s| s.source_ended || s.ended), "{state:?}");
        out
    };
    // Sounding to its end (1 s), then nothing.
    assert!(rms(&full[1][43000..47000]) > 0.2);
    // (The cut's last few hundredths decay through the DC blocker.)
    let after = full[1][48200..].iter().fold(0.0f32, |m, x| m.max(x.abs()));
    assert!(after < 0.02, "{after}");
    assert!(rms(&full[1][49000..]) < 1e-3);
    // Decay 0.5 is as recorded too.
    let half = {
        let mut e = engine();
        let t = install(&mut e, 1, sine(200.0, 1.0, false));
        hit(&mut e, 1, 0.0, profile(36, 0, kick(), Some(sampled(t, 0.0, 0.5, 0.5)), 1.0));
        render(&mut e, 72000)
    };
    assert_eq!(full[1], half[1]);
    // Decay 0.2: held for 2^-3 of it (0.125 s), then gone within its fall.
    let short = {
        let mut e = engine();
        let t = install(&mut e, 1, sine(200.0, 1.0, false));
        hit(&mut e, 1, 0.0, profile(36, 0, kick(), Some(sampled(t, 0.0, 0.2, 0.5)), 1.0));
        render(&mut e, 72000)
    };
    assert!(rms(&short[1][4800..5800]) > 0.2, "held at first");
    assert!(rms(&short[1][14400..19200]) < 0.002, "gone by 0.3 s");
    assert!(rms(&short[1][14400..19200]) < rms(&full[1][14400..19200]) * 0.01);
}

#[test]
fn tone_filters_and_velocity_scales_the_sample() {
    let level = |tone: f32, velocity: f64, hz: f64| {
        let mut e = engine();
        let t = install(&mut e, 1, sine(hz, 0.5, false));
        hit(&mut e, 1, 0.0, profile(36, 0, kick(), Some(sampled(t, 0.0, 1.0, tone)), velocity));
        let out = render(&mut e, 12000);
        rms(&out[1][2400..9600])
    };
    let flat = level(0.5, 1.0, 5000.0);
    assert!(level(0.0, 1.0, 5000.0) < flat * 0.05, "dark tone cuts 5 kHz");
    assert!(level(1.0, 1.0, 100.0) < level(0.5, 1.0, 100.0) * 0.05, "bright cuts 100 Hz");
    // Velocity scales the level as the curve says (here 1: linear).
    let soft = level(0.5, 0.5, 200.0);
    let hard = level(0.5, 1.0, 200.0);
    assert!((soft / hard - 0.5).abs() < 0.01, "{soft} {hard}");
}

#[test]
fn a_synthesized_closed_hat_chokes_a_sampled_open_hat_and_the_reverse() {
    let onset = (0.05 * RATE) as usize;
    let fade = (0.005 * RATE) as usize;
    // A sampled open hat, choked by the kit's closed hat.
    let mut e = engine();
    let t = install(&mut e, 1, sine(3000.0, 1.0, false));
    hit(&mut e, 1, 0.0, profile(46, 1, hat(0.8), Some(sampled(t, 0.0, 1.0, 0.5)), 1.0));
    hit(&mut e, 2, 0.05, profile(42, 1, hat(0.05), None, 1.0));
    let out = render(&mut e, 9600);
    assert!(out[1][onset - 1].abs() > 0.0);
    assert!(out[1][onset + fade..].iter().all(|s| *s == 0.0));
    assert!(out[2][onset..onset + fade].iter().any(|s| s.abs() > 0.0));
    // The kit's open hat, choked by a sampled closed hat.
    let mut e = engine();
    let t = install(&mut e, 1, sine(3000.0, 0.2, false));
    hit(&mut e, 1, 0.0, profile(46, 1, hat(0.8), None, 1.0));
    hit(&mut e, 2, 0.05, profile(42, 1, hat(0.05), Some(sampled(t, 0.0, 1.0, 0.5)), 1.0));
    let out = render(&mut e, 9600);
    assert!(out[1][onset - 1].abs() > 0.0);
    assert!(out[1][onset + fade..].iter().all(|s| *s == 0.0));
    assert!(rms(&out[2][onset + fade..onset + 4 * fade]) > 0.1);
}

#[test]
fn a_sampled_pad_is_monophonic() {
    let mut e = engine();
    let t = install(&mut e, 1, sine(200.0, 1.0, false));
    let p = profile(36, 0, kick(), Some(sampled(t, 0.0, 1.0, 0.5)), 1.0);
    hit(&mut e, 1, 0.0, p);
    hit(&mut e, 2, 0.1, p);
    let out = render(&mut e, 12000);
    let onset = (0.1 * RATE) as usize;
    assert!(out[1][onset - 1].abs() > 0.0);
    assert!(out[1][onset + 240..].iter().all(|s| *s == 0.0));
    assert!(rms(&out[2][onset + 240..]) > 0.2);
}

#[test]
fn a_recording_that_is_not_resident_plays_the_kits_pad() {
    let synth = {
        let mut e = engine();
        hit(&mut e, 1, 0.0, profile(36, 0, kick(), None, 0.9));
        render(&mut e, 9600)
    };
    // Never installed.
    let mut e = engine();
    hit(&mut e, 1, 0.0, profile(36, 0, kick(), Some(sampled(token(9), 0.0, 1.0, 0.5)), 0.9));
    assert_eq!(render(&mut e, 9600)[1], synth[1]);
    // Retired before the hit: a new hit cannot start on it.
    let mut e = engine();
    let t = install(&mut e, 1, sine(200.0, 0.5, false));
    e.retire_piano_sample(t).unwrap();
    hit(&mut e, 1, 0.0, profile(36, 0, kick(), Some(sampled(t, 0.0, 1.0, 0.5)), 0.9));
    assert_eq!(render(&mut e, 9600)[1], synth[1]);
}

#[test]
fn a_retired_recording_comes_back_only_once_no_hit_reads_it() {
    let mut e = engine();
    let t = install(&mut e, 1, sine(200.0, 0.5, false));
    hit(&mut e, 1, 0.0, profile(36, 0, kick(), Some(sampled(t, 0.0, 1.0, 0.5)), 1.0));
    render(&mut e, 2400);
    e.retire_piano_sample(t).unwrap();
    assert!(e.take_retired_piano_sample().is_none(), "a hit still reads it");
    // It keeps sounding from the retired recording.
    let out = render(&mut e, 4800);
    assert!(rms(&out[1]) > 0.2);
    render(&mut e, 24000);
    e.command(Command::Clean { id: VoiceId(1) }).unwrap();
    let back = e.take_retired_piano_sample().expect("handed back");
    assert_eq!(back.token, t);
}

#[test]
fn renders_of_a_sampled_pad_repeat_bit_for_bit() {
    let run = || {
        let mut e = engine();
        let t = install(&mut e, 1, sine(220.0, 0.3, true));
        hit(&mut e, 1, 0.0, profile(38, 0, kick(), Some(sampled(t, 3.0, 0.3, 0.2)), 0.7));
        hit(&mut e, 2, 0.1, profile(38, 0, kick(), Some(sampled(t, -5.0, 0.8, 0.9)), 0.4));
        render(&mut e, 24000)
    };
    assert_eq!(run(), run());
}

/// Tune changes pitch and length, never the level: a sine sample's peak
/// is the same from two octaves down to two up (the voice alone).
#[test]
fn tune_keeps_the_peak_level() {
    let n = 48000;
    let left: Vec<f32> = (0..n)
        .map(|i| (0.5 * (std::f64::consts::TAU * 400.0 * i as f64 / RATE).sin()) as f32)
        .collect();
    let mut peaks = vec![];
    for tune in [-24.0f32, -12.0, -7.0, 0.0, 5.0, 12.0, 24.0] {
        let mut e = engine();
        let t = install(&mut e, 1, Pcm::new(RATE, left.clone().into_boxed_slice(), None).unwrap());
        hit(&mut e, 1, 0.0, profile(36, 0, kick(), Some(sampled(t, tune, 1.0, 0.5)), 1.0));
        let out = render(&mut e, 9000);
        let peak = out[1][480..9000].iter().fold(0.0f32, |m, x| m.max(x.abs()));
        peaks.push((tune, 20.0 * (peak / 0.5).log10()));
    }
    println!("peak by tune (dB re the recording): {peaks:?}");
    let reference = peaks[3].1;
    for (tune, db) in &peaks {
        assert!((db - reference).abs() < 0.5, "{tune}: {db} vs {reference}");
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn parallel_drum_row_keeps_scheduled_chokes_and_stereo_sample_frames_exact() {
    use note_dsp::track_render::TrackBlockCache;

    // The kit's real backing destination. Same-pad retriggers, choke groups,
    // onset ties, out-of-order admissions and a cancelled upcoming hat.
    let make_engine = || {
        let mut engine = engine();
        let destination = note_dsp::instrument::INPUT_BUSES;
        engine.prepare_routing(destination + 1).unwrap();
        let recording = install(&mut engine, 1, sine(331.0, 0.05, true));
        let onsets = [0, 19, 22, 48, 48, 71, 51, 98];
        let pads = [46, 36, 38, 42, 46, 38, 51, 42];
        for (i, (&onset, &pad)) in onsets.iter().zip(&pads).enumerate() {
            let source = if i % 2 == 0 {
                Some(sampled(recording, 0.25, 0.8, 0.37))
            } else {
                None
            };
            let choke = u8::from(pad == 42 || pad == 46);
            engine
                .start_percussion(
                    VoiceId(i as u32 + 1),
                    VoiceParams {
                        midi: f64::from(pad),
                        velocity: 0.87,
                        start_time: f64::from(onset) / RATE,
                        ..Default::default()
                    },
                    profile(pad, choke, hat(0.4), source, 0.87),
                    Route {
                        destination,
                        bus: 0,
                    },
                )
                .unwrap();
        }
        engine.command(Command::Stop { id: VoiceId(8) }).unwrap();
        engine
    };

    let mut serial = make_engine();
    let mut parallel = make_engine();
    let mut cache = TrackBlockCache::<8, 256>::new();
    let mut jobs = 0;
    for frames in [128, 173, 191, 31, 256, 192] {
        let groups = parallel.prepare_track_block(&mut cache, frames, |work| {
            jobs += work.len();
            for job in work.iter_mut().rev() {
                job.render();
            }
        });
        for _ in 0..frames {
            let mut expected = Vec::new();
            serial
                .render_routed_voices(|id, track, bus, pair| {
                    expected.push((id, track, bus, pair.map(f32::to_bits)));
                })
                .unwrap();
            let mut actual = Vec::new();
            let collect = |id, track, bus, pair: [f32; 2]| {
                actual.push((id, track, bus, pair.map(f32::to_bits)));
            };
            if groups > 0 {
                parallel
                    .render_cached_routed_voices(&cache, collect)
                    .unwrap();
            } else {
                parallel.render_routed_voices(collect).unwrap();
            }
            assert_eq!(
                actual,
                expected,
                "routed samples at frame {}",
                serial.frame()
            );
        }
        for i in 1..=8 {
            let expected = serial.state(VoiceId(i)).unwrap();
            let actual = parallel.state(VoiceId(i)).unwrap();
            assert_eq!(
                (actual.ended, actual.source_ended),
                (expected.ended, expected.source_ended)
            );
        }
    }
    assert!(jobs >= 2, "the kit alone produced independent render jobs");
}
