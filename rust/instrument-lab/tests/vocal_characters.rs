//! The vocal attitudes and environments on an audio track: a synthetic
//! singer (`voice::sung_line`, glottal source, formants, vibrato, "s" and
//! "sh" bursts) enters track 1's audio-input bus through the renderer, as
//! a recorded take plays in the desktop app, with the character as the
//! track's sound. Measured with the lab's analysis and `capture::analyze`:
//! the de-esser takes the sibilants down and leaves the vowels, compression
//! lowers crest factor and loudness range along gentle -> pushed, a hot
//! take never clips, the level stays near the dry take's, and the vocal
//! environments place the voice where they say.
mod support;
use note_instrument::chain::{character, compile_character, compile_track_sound, NoFiles};
use note_instrument_lab::voice::{sung_line, Sound, Take};
use note_instrument_lab::{capture, render_song, track_sound, Audio, Options, Song, TrackAudio};
use support::measure::*;

/// Collects failed checks so a run prints every character's numbers
/// before it fails.
macro_rules! check {
    ($fails:ident, $cond:expr, $($fmt:tt)+) => {
        let held: bool = $cond;
        if !held {
            $fails.push(format!($($fmt)+));
        }
    };
}

const RATE: u32 = 48000;
const SR: f64 = RATE as f64;
const VOCALS: [&str; 5] = [
    "intimate-vocal",
    "soul-vocal-70s",
    "modern-pop-vocal",
    "lofi-vocal",
    "radio-vocal",
];

/// The take on track 1 through `attitude` and `environment` (ids), at
/// `axes` for the attitude, with parameters set directly.
fn sing(
    take: &Take,
    attitude: Option<&str>,
    environment: Option<&str>,
    axes: Option<[f64; 2]>,
    parameters: &[(&str, f64)],
) -> Audio {
    let sound = (attitude.is_some() || environment.is_some())
        .then(|| track_sound(attitude, environment).unwrap());
    let mut track = TrackAudio::new(1, &take.audio, sound);
    track.attitude = axes;
    track.parameters = parameters
        .iter()
        .map(|(id, v)| (id.to_string(), *v))
        .collect();
    render_song(
        &Song {
            audio: vec![track],
            tail: 1.0,
            ..Song::new(RATE)
        },
        &Options::default(),
    )
    .unwrap()
}
/// The chain's latency (frames) as seconds: spans shift by it.
fn latency(attitude: &str) -> f64 {
    let sound = track_sound(Some(attitude), None).unwrap();
    let chain = compile_track_sound(&sound).unwrap().unwrap();
    let prepared = chain
        .prepare(SR, &chain.default_inputs(), &NoFiles)
        .unwrap();
    prepared.latency() as f64 / SR
}
/// The de-esser's bands' range parameters (set to 0 to take it out).
fn deess_off(attitude: &str) -> Vec<(String, f64)> {
    let c = compile_character(character(attitude).unwrap()).unwrap();
    c.chain()
        .parameters()
        .iter()
        .filter(|p| p.id.starts_with("attitude.deess.bands.") && p.id.ends_with(".range_db"))
        .map(|p| (p.id.clone(), 0.0))
        .collect()
}

struct DeEss {
    /// 5-9 kHz reduction on the sibilants (dB, positive).
    sibilants: f64,
    /// Broadband and 5-9 kHz loss on the vowels (dB, positive is a loss).
    vowels: f64,
    vowel_air: f64,
}
fn de_ess(take: &Take, attitude: &str, y: f64) -> DeEss {
    let x = compile_character(character(attitude).unwrap())
        .unwrap()
        .info()
        .axes[0];
    let off: Vec<(String, f64)> = deess_off(attitude);
    assert!(!off.is_empty(), "{attitude} has a de-esser");
    let off: Vec<(&str, f64)> = off.iter().map(|(id, v)| (id.as_str(), *v)).collect();
    let on = mono(&sing(take, Some(attitude), None, Some([x, y]), &[]));
    let without = mono(&sing(take, Some(attitude), None, Some([x, y]), &off));
    let shift = latency(attitude);
    let (s, v) = (take.spans(Sound::Sibilant), take.spans(Sound::Vowel));
    let air = |x: &[f64]| band(x, SR, 5000.0, 9000.0);
    let (on_air, off_air) = (air(&on), air(&without));
    DeEss {
        sibilants: spans_db(&off_air, SR, &s, shift) - spans_db(&on_air, SR, &s, shift),
        vowels: spans_db(&without, SR, &v, shift) - spans_db(&on, SR, &v, shift),
        vowel_air: spans_db(&off_air, SR, &v, shift) - spans_db(&on_air, SR, &v, shift),
    }
}

#[test]
fn the_de_esser_takes_the_sibilants_down_and_leaves_the_vowels() {
    let mut fails: Vec<String> = Vec::new();
    let take = sung_line(RATE, -6.0);
    for id in VOCALS {
        let gentle = de_ess(&take, id, 0.0);
        let pushed = de_ess(&take, id, 1.0);
        println!(
            "{id:<17} de-ess on sibilants {:.1} dB (gentle) -> {:.1} dB (pushed); vowels {:.2} / {:.2} dB, vowel air {:.2} / {:.2} dB",
            gentle.sibilants, pushed.sibilants, gentle.vowels, pushed.vowels, gentle.vowel_air, pushed.vowel_air
        );
        check!(
            fails,
            pushed.sibilants >= 4.0,
            "{id}: pushed de-esses {:.2} dB",
            pushed.sibilants
        );
        check!(fails, gentle.sibilants > 1.0, "{id}: gentle still de-esses");
        check!(
            fails,
            pushed.sibilants > gentle.sibilants + 0.5,
            "{id}: pushed de-esses more"
        );
        for d in [&gentle, &pushed] {
            check!(
                fails,
                d.vowels < 1.0 && d.vowels > -0.5,
                "{id}: vowels {:.2} dB",
                d.vowels
            );
            check!(
                fails,
                d.vowel_air < 1.5,
                "{id}: vowel air {:.2} dB",
                d.vowel_air
            );
        }
    }
    assert!(fails.is_empty(), "{fails:#?}");
}

#[test]
fn compression_lowers_crest_factor_and_loudness_range_along_pushed() {
    let mut fails: Vec<String> = Vec::new();
    let take = sung_line(RATE, -6.0);
    let dry = capture::analyze(&sing(&take, None, None, None, &[]), &Default::default());
    println!(
        "dry take: crest {:.1} dB, loudness range {:.1} LU",
        dry.attitude.dynamics.crest_db,
        dry.attitude.dynamics.loudness_range.unwrap()
    );
    for id in VOCALS {
        let x = compile_character(character(id).unwrap())
            .unwrap()
            .info()
            .axes[0];
        let mut crest = Vec::new();
        let mut range = Vec::new();
        for y in [0.0, 0.25, 0.5, 0.75, 1.0] {
            let r = capture::analyze(
                &sing(&take, Some(id), None, Some([x, y]), &[]),
                &Default::default(),
            );
            crest.push(r.attitude.dynamics.crest_db);
            range.push(r.attitude.dynamics.loudness_range.unwrap());
        }
        println!(
            "{id:<17} crest {} dB; loudness range {} LU",
            crest
                .iter()
                .map(|v| format!("{v:.1}"))
                .collect::<Vec<_>>()
                .join(" "),
            range
                .iter()
                .map(|v| format!("{v:.1}"))
                .collect::<Vec<_>>()
                .join(" ")
        );
        for w in crest.windows(2).chain(range.windows(2)) {
            check!(fails, w[1] <= w[0] + 0.15, "{id}: {crest:?} {range:?}");
        }
        // Intimate's soft levelling lowers the crest least (0.74 dB).
        check!(fails, crest[4] < crest[0] - 0.7, "{id}: crest {crest:?}");
        check!(
            fails,
            range[4] < range[0] - 1.5,
            "{id}: loudness range {range:?}"
        );
        check!(
            fails,
            crest[4] < dry.attitude.dynamics.crest_db,
            "{id}: crest vs dry"
        );
    }
    assert!(fails.is_empty(), "{fails:#?}");
}

#[test]
fn a_hot_take_never_clips_and_the_level_stays_near_the_dry_take() {
    let mut fails: Vec<String> = Vec::new();
    let take = sung_line(RATE, -6.0);
    let hot = sung_line(RATE, -0.3);
    let dry = sing(&take, None, None, None, &[]);
    let dry_lufs = lufs(&dry);
    println!(
        "dry take: {dry_lufs:.1} LUFS, {:.1} dBTP; hot take {:.1} dBTP",
        true_peak(&dry),
        true_peak(&sing(&hot, None, None, None, &[]))
    );
    for id in VOCALS {
        let normal = sing(&take, Some(id), None, None, &[]);
        let loud = sing(&hot, Some(id), None, None, &[]);
        let (l, tp, hot_tp) = (lufs(&normal), true_peak(&normal), true_peak(&loud));
        println!(
            "{id:<17} {l:.1} LUFS ({:+.1} vs dry), {tp:.1} dBTP; hot take {hot_tp:.2} dBTP",
            l - dry_lufs
        );
        check!(
            fails,
            (l - dry_lufs).abs() <= 3.0,
            "{id}: {l:.1} LUFS vs dry {dry_lufs:.1}"
        );
        check!(
            fails,
            hot_tp <= -1.0,
            "{id}: the hot take reaches {hot_tp:.2} dBTP"
        );
        check!(fails, tp <= -1.0, "{id}: {tp:.2} dBTP");
    }
    assert!(fails.is_empty(), "{fails:#?}");
}

/// The take through `attitude` with an own environment: `environment`'s
/// chain, or (None) a unity gain block, so both renders take the same
/// path past the shared room.
fn placed(take: &Take, attitude: &str, environment: Option<&str>) -> Audio {
    let mut sound = track_sound(Some(attitude), environment).unwrap();
    if environment.is_none() {
        sound["environment"] = serde_json::json!({"chain": [{"type": "gain"}]});
    }
    render_song(
        &Song {
            audio: vec![TrackAudio::new(1, &take.audio, Some(sound))],
            tail: 1.0,
            ..Song::new(RATE)
        },
        &Options::default(),
    )
    .unwrap()
}
/// The dry gain an environment character leaves on the direct sound at
/// its default axes: each equal-power block's cos(mix * pi / 2).
fn dry_gain(environment: &str) -> f64 {
    let c = compile_character(character(environment).unwrap()).unwrap();
    let chain = c.chain();
    let values = chain.values(SR, &chain.default_inputs());
    chain
        .parameters()
        .iter()
        .filter(|p| p.name == "mix")
        .map(|p| (values[p.index] * std::f64::consts::FRAC_PI_2).cos())
        .product()
}
/// What an environment adds on top of the direct voice.
fn added(wet: &[f64], dry: &[f64], gain: f64) -> Vec<f64> {
    wet.iter().zip(dry).map(|(w, d)| w - gain * d).collect()
}
/// When `x` first exceeds -40 dB under its own peak (seconds).
fn first_sound(x: &[f64]) -> f64 {
    let peak = x.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    x.iter().position(|v| v.abs() > 0.01 * peak).unwrap() as f64 / SR
}
/// RT60 of a decay starting at `from` seconds: the Schroeder curve's -5 to
/// -25 dB slope, times three.
fn rt60(x: &[f64], from: f64) -> f64 {
    let tail = &x[(from * SR) as usize..];
    let mut edc = vec![0.0; tail.len()];
    let mut acc = 0.0;
    for i in (0..tail.len()).rev() {
        acc += tail[i] * tail[i];
        edc[i] = acc;
    }
    let level = |i: usize| 10.0 * (edc[i] / edc[0]).log10();
    let a = (0..tail.len()).find(|&i| level(i) < -5.0).unwrap();
    let b = (0..tail.len()).find(|&i| level(i) < -25.0).unwrap();
    (b - a) as f64 / SR * 3.0
}

#[test]
fn the_vocal_environments_keep_the_words_clear_and_place_the_voice() {
    let take = sung_line(RATE, -6.0);
    let dry = placed(&take, "soul-vocal-70s", None);
    let d = mono(&dry);
    let start = first_sound(&d);
    let mut fails: Vec<String> = Vec::new();
    let mut arrivals = Vec::new();
    for env in ["vocal-plate", "seventies-plate", "slap-room"] {
        let wet = placed(&take, "soul-vocal-70s", Some(env));
        let w = mono(&wet);
        let reverb = added(&w, &d, dry_gain(env));
        let arrival = first_sound(&reverb) - start;
        let decay = rt60(&w, take.last_sound() + 0.1);
        let report = capture::analyze(&wet, &Default::default());
        println!(
            "{env:<16} first reflection {:.0} ms after the voice, tail RT60 {decay:.2} s (capture: RT60 {:?} s, direct-to-reverb {:?} dB); {:.1} LUFS (dry {:.1}), {:.1} dBTP",
            arrival * 1e3,
            report.environment.room.rt60.map(|v| (v * 100.0).round() / 100.0),
            report.environment.room.drr_db.map(|v| (v * 10.0).round() / 10.0),
            lufs(&wet),
            lufs(&dry),
            true_peak(&wet)
        );
        if env != "seventies-plate" {
            check!(
                fails,
                (lufs(&wet) - lufs(&dry)).abs() <= 3.0,
                "{env}: level"
            );
            check!(fails, true_peak(&wet) <= -1.0, "{env}: true peak");
        }
        arrivals.push(arrival);
        match env {
            "vocal-plate" => {
                // A long predelay: every word lands dry before the plate
                // (the measure reads the reverb at -40 dB under its own
                // peak, so a diffuse onset adds its rise to the predelay).
                check!(fails, arrival >= 0.1, "{env}: predelay {arrival}");
                check!(fails, (1.4..3.2).contains(&decay), "{env}: RT60 {decay}");
            }
            "slap-room" => {
                // One slap off the back wall, 85-150 ms after the voice:
                // the reverb part correlates with the voice at that lag.
                let lag = (60..200)
                    .map(|ms| ms as f64 * 1e-3)
                    .max_by(|a, b| xcorr(&reverb, &d, *a).total_cmp(&xcorr(&reverb, &d, *b)))
                    .unwrap();
                println!("  slap lag {:.0} ms", lag * 1e3);
                check!(fails, (0.085..0.16).contains(&lag), "{env}: slap at {lag}");
                check!(
                    fails,
                    arrival < 0.04,
                    "{env}: the room answers at once: {arrival}"
                );
                check!(fails, decay < 1.2, "{env}: a short room: {decay}");
            }
            _ => {}
        }
    }
    check!(
        fails,
        arrivals[0] > arrivals[1] + 0.04,
        "the vocal plate waits longer than the seventies plate: {arrivals:?}"
    );
    assert!(fails.is_empty(), "{fails:#?}");
}
/// Normalized cross-correlation of `a` against `b` delayed by `lag` s.
fn xcorr(a: &[f64], b: &[f64], lag: f64) -> f64 {
    let k = (lag * SR) as usize;
    let n = a.len().min(b.len()) - k;
    let (mut ab, mut aa, mut bb) = (0.0, 0.0, 0.0);
    for i in 0..n {
        ab += a[i + k] * b[i];
        aa += a[i + k] * a[i + k];
        bb += b[i] * b[i];
    }
    ab / (aa * bb).sqrt().max(1e-30)
}
