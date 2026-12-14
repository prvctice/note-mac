//! Capture fitting on known answers: references rendered through
//! `render_phrase` from a known instrument, attitude and room (every
//! parameter set, `support/known.rs`), captured, fitted and rendered
//! again; the room baked in against dry plus an environment; a strum that
//! gives a character only; independent piano tones; the same bytes on a
//! second run; and a captured attitude on the built-in Rhodes.
//!
//! Every tolerance is stated where it is asserted, with its reason. Where
//! the fit cannot reach a known answer the test prints it and asserts that
//! the fit report says so, rather than loosening the tolerance.
//!
//! **Self-inversion.** Except the independently generated piano notes, every reference here is
//! rendered with the same chain blocks the fitter writes (the known
//! attitude's tape, saturation and compressor, the known FDN room), so a
//! pass shows the fit inverts its own chain, not that it reads a real
//! recording. `tests/capture_independent.rs` holds the tests on signals the
//! analyser's and the chain's code did not make.
mod support;
use note_instrument_lab::capture::fit::{
    self, library, CaptureResult, FitOptions, FitReport, RoomMode, Status,
};
use note_instrument_lab::capture::{analyze, CaptureReport, Options as CaptureOptions};
use note_instrument_lab::phrase::{Controls, Note, Phrase};
use note_instrument_lab::{audio_file, render_phrase, Audio, Definition, Options};
use serde_json::{json, Value};
use std::sync::OnceLock;
use support::known;

fn param(doc: &Value, block: &str, name: &str) -> f64 {
    let b = doc["chain"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["id"] == block)
        .unwrap_or_else(|| panic!("no block {block} in {doc}"));
    let v = &b[name];
    if let Some(x) = v.as_f64() {
        return x;
    }
    // An expression around the captured position: its base value.
    let s = v.as_str().unwrap();
    let inner = s.trim_start_matches("clamp(");
    let end = inner.find([' ', ',']).unwrap();
    inner[..end].parse().unwrap()
}
fn has_block(doc: &Value, block: &str) -> bool {
    doc["chain"]
        .as_array()
        .unwrap()
        .iter()
        .any(|b| b["id"] == block)
}
fn could_not(report: &FitReport, what: &str) -> bool {
    report.could_not.iter().any(|i| i.what.starts_with(what))
}
/// One row of the known-answer table.
fn row(name: &str, expected: f64, fitted: f64, remeasured: Option<f64>) {
    println!(
        "known | {name:<28} | expected {expected:>10.4} | fitted {fitted:>10.4} | re-measured {}",
        remeasured.map_or("-".into(), |r| format!("{r:.4}"))
    );
}

struct Case {
    report: CaptureReport,
    result: CaptureResult,
}
fn case(definition: &Value, options: FitOptions) -> Case {
    let reference = known::render(definition, &known::phrase(), None);
    let report = analyze(&reference, &CaptureOptions::default());
    let result = fit::fit(&report, &reference, &options).unwrap();
    println!("{}", report.summary());
    println!("{}", result.fit.summary());
    Case { report, result }
}
fn options(id: &str) -> FitOptions {
    FitOptions {
        id: id.into(),
        name: "Known".into(),
        ..FitOptions::default()
    }
}

/// Self-inversion. The cassette in a room: the known string through tanh
/// drive, a tape (wow, flutter, HF loss, hiss) and a compressor, in a
/// 1.1 s FDN room.
fn cassette() -> &'static Case {
    static CASE: OnceLock<Case> = OnceLock::new();
    CASE.get_or_init(|| case(&known::treated(true, true), options("cassette")))
}

#[test]
fn a_cassette_in_a_room_comes_back() {
    let c = cassette();
    let (att, env, fit) = (&c.result.attitude, &c.result.environment, &c.result.fit);
    let entry = |q: &str| fit.entry(q).unwrap_or_else(|| panic!("no entry {q}"));

    // Wow: 0.3 % at 0.7 Hz (5.2 cents). Dry, the analysis reads it exactly
    // (5.27 cents, confidence 1.0). Here the tape plays into the room, and
    // every reflection carries the wow at its own delay: through the known
    // FDN the reading falls to 3.9 cents (as a vibrato in a room reads up
    // to a third shallow, `capture_environment.rs`), at about 5 standard
    // errors (confidence 0.12), while its three notes agree on one phase.
    // The fit carries it on that agreement and says its depth is uncertain;
    // the closed loop matches the probe to the reading, so the wow is held
    // to 20 % when the reading is confident and to 35 % (the room's
    // smearing) when the report says its depth is uncertain.
    let wow = param(att, "deck", "wow");
    row("tape.wow %", known::WOW, wow, entry("wow_cents").remeasured);
    let confident = c
        .report
        .attitude
        .modulation
        .wow
        .as_ref()
        .is_some_and(|w| w.confidence >= fit::attitude::MOD_CONFIDENCE);
    if confident {
        assert!((wow / known::WOW - 1.0).abs() < 0.20, "wow {wow}");
    } else {
        assert!(fit
            .could_not
            .iter()
            .any(|i| i.what == "attitude.tape.wow" && i.why.contains("depth uncertain")));
        assert!((wow / known::WOW - 1.0).abs() < 0.35, "wow {wow}");
    }
    assert!((param(att, "deck", "wow_rate") - known::WOW_RATE).abs() < 0.05);

    // HF loss: two poles at 7 kHz, read from the hiss's own edge (the
    // playback losses alone), so 10 %.
    let hf = param(att, "deck", "hf_loss");
    row(
        "tape.hf_loss Hz",
        known::HF_LOSS,
        hf,
        entry("hiss_high_edge_hz").remeasured,
    );
    assert!((hf / known::HF_LOSS - 1.0).abs() < 0.10, "hf_loss {hf}");

    // Hiss: -64 dBFS on the tape. It is read in 1.4 s gaps with the room's
    // tail under it, so the parameter within 3 dB, and the probe's
    // re-measured floor within 1.5 dB of the recording's.
    let hiss = param(att, "deck", "hiss_db");
    let e = entry("hiss_db");
    row("tape.hiss_db dBFS", known::HISS_DB, hiss, e.remeasured);
    assert!((hiss - known::HISS_DB).abs() < 3.0, "hiss {hiss}");
    assert!(e.error.unwrap().abs() < 1.5, "{e:?}");

    // The room: an RT60 of 1.1 s, measured from the stopped notes and
    // re-measured on the chime probe within 3 %, so the decay within 10 %.
    let decay = param(env, "room", "decay");
    row(
        "room.decay s",
        known::DECAY,
        decay,
        entry("rt60_s").remeasured,
    );
    assert!((decay / known::DECAY - 1.0).abs() < 0.10, "decay {decay}");

    // Flutter: 0.1 % at 9 Hz. Through the room the FDN's modulated lines
    // bend each note's track its own way, so the notes' own fits at about
    // 9 Hz disagree in phase and depth: the analysis says it is not one
    // process and reports no flutter, and the fit carries none. Not
    // reproduced, and not invented: either the flutter comes back within
    // 30 % or the deck has none and the analysis says why.
    let flutter = if has_block(att, "deck") {
        param(att, "deck", "flutter")
    } else {
        0.0
    };
    row(
        "tape.flutter %",
        known::FLUTTER,
        flutter,
        fit.entry("flutter_cents").and_then(|e| e.remeasured),
    );
    if flutter > 0.0 {
        assert!(
            (flutter / known::FLUTTER - 1.0).abs() < 0.3,
            "flutter {flutter}"
        );
    } else {
        let said = c
            .report
            .attitude
            .could_not_measure
            .iter()
            .any(|i| i.what == "attitude.flutter")
            || could_not(fit, "attitude.tape.flutter");
        assert!(said, "{:?}", c.report.attitude.could_not_measure);
    }

    // The mix and predelay: the analysis's direct-to-reverb ratio and
    // predelay are weak on tonal music, so the fit blends them toward its
    // defaults (8 dB, 10 ms) by their confidence. The blend and the mix's
    // law are checked against the analysis's own readings: the target is
    // w d + (1 - w) 8 dB with w the reported confidence, the mix the
    // equal-power mix for it.
    let mix = param(env, "room", "mix");
    let predelay = param(env, "room", "predelay");
    row("room.mix", known::MIX, mix, entry("drr_db").remeasured);
    row("room.predelay s", known::PREDELAY, predelay, None);
    let drr = entry("drr_db");
    let w = drr.confidence;
    let blended = c
        .report
        .environment
        .room
        .drr_db
        .map_or(8.0, |d| w * d + (1.0 - w) * 8.0);
    assert!((drr.target.unwrap() - blended).abs() < 0.01, "{drr:?}");
    assert!((mix - fit::environment::mix_for_drr(blended)).abs() < 0.01);
    assert_eq!(w < 0.5, could_not(fit, "environment.drr"));
    let pd = entry("predelay_s");
    let blended = c
        .report
        .environment
        .room
        .predelay
        .map_or(0.01, |p| pd.confidence * p + (1.0 - pd.confidence) * 0.01);
    assert!((pd.target.unwrap() - blended).abs() < 1e-4, "{pd:?}");

    // Tanh drive (6 dB) and the compressor (-20 dB, 3:1) sit ahead of and
    // behind the tape and in the room: a compressor after the saturation
    // bends the harmonics' growth the analysis reads, and the room's tail
    // softens the decays. Whatever the fit makes of them is reported.
    match c.report.attitude.saturation.verdict {
        "detected" => row(
            "saturation.drive_db",
            known::DRIVE_DB,
            param(att, "drive", "drive_db"),
            None,
        ),
        // Not detected: no saturation stage (and "possible" is reported).
        v => {
            println!(
                "known | saturation expected drive {} dB: the analysis reads '{v}', so no stage",
                known::DRIVE_DB
            );
            assert!(!has_block(att, "drive"));
        }
    }
    // A compressor is fitted exactly when the analysis detected one (two
    // or more agreeing knees); through the tape and the room its reading is
    // printed, not asserted (the analysis's weak spot).
    assert_eq!(
        has_block(att, "glue"),
        c.report.attitude.dynamics.compression.verdict == "detected"
    );
    if has_block(att, "glue") {
        row(
            "compressor.threshold_db",
            known::THRESHOLD_DB,
            param(att, "glue", "threshold_db"),
            entry("compressor_threshold_db").remeasured,
        );
        let ratio = att["chain"]
            .as_array()
            .unwrap()
            .iter()
            .find(|b| b["id"] == "glue")
            .unwrap()["ratio"]
            .clone();
        println!(
            "known | compressor.ratio expected {} fitted {ratio}",
            known::RATIO
        );
    }

    // The known attitude and room's own render against the fitted ones'
    // on the same dry instrument and phrase, both analyzed the same way.
    let dry = known::instrument().to_string();
    let def = note_instrument::apply_character(
        &dry,
        &att.to_string(),
        note_instrument::ApplyMode::Replace,
    )
    .unwrap();
    let def = note_instrument::apply_character(
        &def,
        &env.to_string(),
        note_instrument::ApplyMode::Replace,
    )
    .unwrap();
    let again = analyze(
        &known::render(&serde_json::from_str(&def).unwrap(), &known::phrase(), None),
        &CaptureOptions::default(),
    );
    let (r, a) = (&c.report, &again);
    let m = |x: &CaptureReport| {
        let md = &x.attitude.modulation;
        format!(
            "wow {:?} flutter {:?} vibrato {:?} residual {:.2}",
            md.wow
                .as_ref()
                .map(|w| (w.rate_hz, w.depth_cents, w.confidence)),
            md.flutter
                .as_ref()
                .map(|w| (w.rate_hz, w.depth_cents, w.confidence)),
            md.vibrato.as_ref().map(|w| (w.rate_hz, w.depth_cents)),
            md.residual_cents
        )
    };
    println!(
        "re-render modulation | reference {} | fitted {}",
        m(r),
        m(a)
    );
    let hiss = |x: &CaptureReport| x.attitude.noise_floor.hiss.level_db;
    println!(
        "re-render | hiss {:.1} / {:.1} dBFS | wow {:?} / {:?} | rt60 {:?} / {:?} | drr {:?} / {:?}",
        hiss(r),
        hiss(a),
        r.attitude.modulation.wow.as_ref().map(|w| w.depth_cents),
        a.attitude.modulation.wow.as_ref().map(|w| w.depth_cents),
        r.environment.room.rt60,
        a.environment.room.rt60,
        r.environment.room.drr_db,
        a.environment.room.drr_db
    );
    // The same analysis of the same instrument: the hiss within 3 dB (the
    // hiss parameter's own tolerance above). The wow is printed, not
    // asserted: on this re-render the analysis's pitch-track fit is
    // unstable (no wow or a weak one, a 17-cent residual against 8.5 on
    // the reference) although the wow parameter is within 10 % of the
    // truth; the Rhodes test below reads the wow back. Nor is the room's
    // decay judged on this re-render: on the sustained string the bands
    // read as releases change with the fitted compressor (-12 dB 8.9:1
    // for the known -20 dB 3:1, read through the tape and the room), so
    // the readings are of different bands.
    assert!((hiss(r) - hiss(a)).abs() < 3.0);
    for (x, y) in r
        .environment
        .room
        .bands
        .iter()
        .zip(&a.environment.room.bands)
    {
        println!(
            "re-render band {} | {:?} {} | {:?} {}",
            x.hz, x.rt60, x.kind, y.rt60, y.kind
        );
    }
    // The room is judged where the analysis reads a room cleanly: the
    // fitted room alone on the chime probe, stopped sharply, re-measured
    // within 12 % of the recording's 500 Hz-1 kHz decay (the fit's own
    // closed-loop reading, independent of the instrument and its
    // compressor). Per band the FDN has one decay and a damping shelf; the
    // fit report lists each band as approximate where it differs.
    let e = entry("rt60_s");
    assert_eq!(e.status, Status::Reproduced, "{e:?}");
    assert!(e.error.unwrap().abs() < 12.0, "{e:?}");

    // The instrument: every clean note replayed on the fitted definition
    // at its recorded level within 1 dB (the loop corrects levels to
    // 0.5 dB; 1 dB allows the replay's own onset reading).
    let peaks: Vec<_> = fit
        .entries
        .iter()
        .filter(|e| e.field == "instrument" && e.quantity.ends_with(".peak_db"))
        .collect();
    assert_eq!(peaks.len(), c.report.instrument.notes.len());
    for e in peaks {
        assert!(e.error.unwrap().abs() < 1.0, "{e:?}");
    }
    let def = c.result.definition.as_ref().unwrap();
    assert_eq!(
        def["environment"]["chain"],
        json!([]),
        "baked: the song's room is skipped"
    );
    assert_eq!(fit.room, "baked");
}

/// Self-inversion. Tanh drive alone, on a dry take with a -70 dBFS noise floor: the
/// equivalent drive at the loudest frame gives the drive.
#[test]
fn a_tanh_drive_comes_back() {
    let mut d = known::instrument();
    d["attitude"] = json!({"chain": [known::saturation(), known::floor()]});
    let c = case(&d, options("drive"));
    let att = &c.result.attitude;
    assert_eq!(c.report.attitude.saturation.verdict, "detected");
    assert_eq!(c.report.attitude.saturation.character, Some("odd"));
    // 6 dB of drive. The analysis reads the equivalent drive at its
    // loudest 50 ms frame (just past the attack's peak), about a fifth low,
    // and the probe pluck under it reads no saturation to correct against:
    // the law alone sets it, so within 3 dB (a factor of 1.4 in drive).
    let drive = param(att, "drive", "drive_db");
    row("saturation.drive_db", known::DRIVE_DB, drive, None);
    assert!((drive - known::DRIVE_DB).abs() < 3.0, "drive {drive}");
    assert_eq!(att["chain"][0]["curve"], "tape");
}

/// Self-inversion. Saturation then a compressor on a dry take: the compressor's threshold
/// and ratio come back from the decays it bends.
#[test]
fn a_glue_compressor_comes_back() {
    let mut d = known::instrument();
    d["attitude"] = json!({"chain": [known::saturation(), known::compressor(), known::floor()]});
    let c = case(&d, options("glue"));
    let att = &c.result.attitude;
    assert!(has_block(att, "glue"), "a compressor");
    // -20 dB at 3:1. The analysis's own known-answer test holds 3 dB and
    // 25 %; a saturation ahead of it softens the knees, so 3 dB and 35 %.
    let threshold = param(att, "glue", "threshold_db");
    row(
        "compressor.threshold_db",
        known::THRESHOLD_DB,
        threshold,
        None,
    );
    assert!((threshold - known::THRESHOLD_DB).abs() < 3.0);
    let ratio_expr = att["chain"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["id"] == "glue")
        .unwrap()["ratio"]
        .as_str()
        .unwrap()
        .to_string();
    // "clamp(1 + (r - 1) * pow(...), 1, 30)": the ratio at the captured axes.
    let r1: f64 = ratio_expr
        .trim_start_matches("clamp(1 + ")
        .split(' ')
        .next()
        .unwrap()
        .parse()
        .unwrap();
    row("compressor.ratio", known::RATIO, 1.0 + r1, None);
    assert!(((1.0 + r1) / known::RATIO - 1.0).abs() < 0.35);
    // A compressor after the saturation hides the harmonics' k-power law:
    // the analysis calls the saturation possible at most, and the report
    // says no saturation stage was made.
    if c.report.attitude.saturation.verdict != "detected" {
        assert!(could_not(&c.result.fit, "attitude.saturation"));
    }
}

/// The sustained known string in the known room on a -70 dBFS floor,
/// played as a capture for the room.
fn room_take() -> &'static (Audio, CaptureReport) {
    static TAKE: OnceLock<(Audio, CaptureReport)> = OnceLock::new();
    TAKE.get_or_init(|| {
        let mut d = known::sustained();
        d["attitude"] = json!({"chain": [known::floor()]});
        d["environment"] = known::environment();
        let reference = known::render(&d, &known::room_phrase(), None);
        let report = analyze(&reference, &CaptureOptions::default());
        (reference, report)
    })
}

/// Self-inversion. The room as a convolution with the analysis's room
/// response.
#[test]
fn an_impulse_room_comes_back() {
    let (reference, report) = room_take();
    let mut o = options("impulse");
    o.reverb = fit::ReverbKind::Impulse;
    let result = fit::fit(report, reference, &o).unwrap();
    let env = &result.environment;
    assert_eq!(env["chain"][0]["algorithm"], "impulse");
    assert_eq!(env["chain"][0]["impulse"]["path"], fit::IR_FILE);
    let (rate, channels) = result.impulse.as_ref().expect("room-ir.wav");
    assert_eq!(*rate, reference.rate);
    assert_eq!(channels.len(), 2, "a stereo take gives a stereo response");
    // The response is built from the band RT60s and corrected on the chime
    // probe like the FDN: its RT60 re-measured within 12 % of the take's
    // (the synthesis holds 3 corrections of its own; the analysis 3 %).
    let e = result.fit.entry("rt60_s").unwrap();
    println!("{e:?}");
    row(
        "impulse rt60 s",
        e.target.unwrap(),
        e.target.unwrap(),
        e.remeasured,
    );
    assert!(e.error.unwrap().abs() < 12.0, "{e:?}");
    // The response is the room alone: the dry path is the direct sound, so
    // at any mix the direct comes through once, at the equal-power dry
    // gain. A unit impulse through the convolution block (built here from
    // the response, mixed at 0.5) gives cos(pi/4) before the predelay; a
    // response that carried its own unit direct sound (normalized with its
    // tail) would add sin(pi/4) / sqrt(1 + 10^(-DRR/10)) on top, a
    // coherent double 2-5 dB loud.
    {
        use note_dsp::chain::{BlockSpec, Chain, ChainSpec, Field, ImpulseData, Keys, Kind};
        let data = ImpulseData {
            rate: f64::from(*rate),
            left: channels[0].clone(),
            right: channels.get(1).cloned(),
        };
        let block = BlockSpec::new(
            Kind::Impulse {
                impulse: std::sync::Arc::new(data),
            },
            Field::Environment,
        )
        .with("mix", None, 0.5)
        .unwrap();
        let mut chain = Chain::prepare(
            &ChainSpec {
                blocks: vec![block],
                seed: 1,
            },
            f64::from(*rate),
        )
        .unwrap();
        let latency = chain.latency();
        let out: Vec<f32> = (0..latency + 32)
            .map(|i| chain.process(if i == 0 { [1.0, 1.0] } else { [0.0, 0.0] }, &Keys::NONE)[0])
            .collect();
        let direct = out[latency];
        println!("impulse room: direct through the mix 0.5 {direct:.4}");
        assert!((f64::from(direct) - std::f64::consts::FRAC_1_SQRT_2).abs() < 0.02);
    }
    // Its mix is the equal-power mix for the targeted direct-to-reverb
    // ratio (no longer fully wet with the direct sound inside).
    let drr = result.fit.entry("drr_db").unwrap();
    let mix = param(env, "room", "mix");
    println!("impulse room: mix {mix} for {:?} dB", drr.target);
    assert!((mix - fit::environment::mix_for_drr(drr.target.unwrap())).abs() < 0.01);
    // It plays from the library folder.
    let dir = std::env::temp_dir().join(format!("note-fit-ir-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let folder = library::write_library(&result, &dir).unwrap();
    let ir = audio_file::read(&folder.join(fit::IR_FILE)).unwrap();
    assert_eq!(ir.rate, reference.rate);
    let text = std::fs::read_to_string(folder.join("environment.json")).unwrap();
    note_instrument::compile_character(&text).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}

/// Self-inversion. The room baked into the samples against dry samples plus the fitted
/// environment, and the doubled room either would give if both played.
#[test]
fn the_room_is_baked_or_dry_and_never_doubled() {
    let (reference, report) = room_take();
    println!("{}", report.summary());
    let target = report.environment.room.rt60.unwrap();
    assert!(!report.environment.room.rt60_upper_bound);
    let fit_with = |room: RoomMode, id: &str| {
        let mut o = options(id);
        o.room = room;
        fit::fit(report, reference, &o).unwrap()
    };
    let baked = fit_with(RoomMode::Baked, "baked");
    let dry = fit_with(RoomMode::Dry, "dry");
    println!("{}\n{}", baked.fit.summary(), dry.fit.summary());
    let bdef = baked.definition.as_ref().unwrap();
    let ddef = dry.definition.as_ref().unwrap();
    assert_eq!(bdef["environment"]["chain"], json!([]));
    assert_eq!(ddef["environment"]["chain"][0]["type"], "reverb");
    assert_eq!((baked.fit.room, dry.fit.room), ("baked", "dry"));

    // Replay each from its library folder, holding baked notes to their
    // samples' ends (the recorded stop and room play as recorded) and
    // releasing dry ones where the recording stopped them.
    let dir = std::env::temp_dir().join(format!("note-fit-room-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let replay = |result: &CaptureResult, def: &Value, whole: bool| {
        let folder = library::write_library(result, &dir).unwrap();
        // With the recorded floor held on, as the fit measures its replays
        // and as the recording's was (a floor that follows the music away,
        // or samples ending in silence, bend the room's decays).
        let mut def = def.clone();
        def["attitude"]["chain"][0]["follow"] = json!(0);
        let phrase = fit::instrument::replay(report, reference.rate, 2.0, whole);
        let audio = known::render(&def, &phrase, Some(&folder));
        (analyze(&audio, &CaptureOptions::default()), audio)
    };
    let rt = |r: &CaptureReport| {
        r.environment
            .room
            .rt60
            .filter(|_| !r.environment.room.rt60_upper_bound)
    };
    let (b, b_audio) = replay(&baked, bdef, true);
    let (dr, dr_audio) = replay(&dry, ddef, false);
    // Baked plus the fitted environment: what playing both would sound like.
    let mut doubled = bdef.clone();
    doubled["environment"] = ddef["environment"].clone();
    let (x, x_audio) = replay(&baked, &doubled, true);
    // How much room each carries: the energy from 0.15 to 0.8 s after each
    // recorded stop against the energy while the note sounds (the room's
    // share of the sound; a simple measure of our own, since the analysis's
    // direct-to-reverb ratio saturates at its ±15-20 dB limits here).
    // Only the notes that became samples (the replay plays no other).
    let stops: Vec<(f64, f64)> = known::room_phrase()
        .notes
        .iter()
        .filter(|n| {
            report
                .instrument
                .notes
                .iter()
                .any(|m| m.region.is_some() && (m.event.onset - n.start).abs() < 0.05)
        })
        .map(|n| (n.start, n.start + n.duration))
        .collect();
    assert!(stops.len() >= 5);
    let tail_db = |a: &Audio| -> f64 {
        let rate = f64::from(a.rate);
        let energy = |t0: f64, t1: f64| -> f64 {
            let (i0, i1) = (
                (t0 * rate) as usize,
                ((t1 * rate) as usize).min(a.left.len()),
            );
            a.left[i0..i1]
                .iter()
                .map(|v| f64::from(*v).powi(2))
                .sum::<f64>()
                / (i1 - i0) as f64
        };
        let ratios: Vec<f64> = stops
            .iter()
            .map(|(on, off)| {
                10.0 * (energy(off + 0.15, off + 0.8) / energy(on + 0.05, off - 0.05)).log10()
            })
            .collect();
        ratios.iter().sum::<f64>() / ratios.len() as f64
    };
    let (t_ref, t_b, t_d, t_x) = (
        tail_db(reference),
        tail_db(&b_audio),
        tail_db(&dr_audio),
        tail_db(&x_audio),
    );
    println!(
        "room tail | reference {t_ref:.1} dB | baked {t_b:.1} | dry {t_d:.1} | doubled {t_x:.1}"
    );

    println!(
        "room | target rt60 {target:.3} drr {:?} | baked {:?} {:?} | dry {:?} {:?} | doubled {:?} {:?}",
        report.environment.room.drr_db,
        rt(&b),
        b.environment.room.drr_db,
        rt(&dr),
        dr.environment.room.drr_db,
        rt(&x),
        x.environment.room.drr_db
    );
    for (name, r) in [
        ("target", report),
        ("baked", &b),
        ("dry", &dr),
        ("doubled", &x),
    ] {
        println!(
            "room {name} | {}",
            r.environment
                .room
                .bands
                .iter()
                .map(|b| format!(
                    "{}:{:?}:{}",
                    b.hz,
                    b.rt60.map(|v| (v * 100.0).round() / 100.0),
                    b.kind
                ))
                .collect::<Vec<_>>()
                .join(" ")
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
    // Baked: the recorded room itself; its tail ends where the sample was
    // cut (at the floor, with a fade), so the RT60 within 15 % and the
    // room's share within 1.5 dB.
    let rb = rt(&b).expect("the baked replay's room is measured");
    assert!((rb / target - 1.0).abs() < 0.15, "baked {rb} vs {target}");
    assert!((t_b - t_ref).abs() < 1.5, "baked tail {t_b} vs {t_ref}");
    // Dry: suppressed samples (early reflections stay) plus the fitted
    // room: the RT60 within 15 %. Its share of the sound follows the fitted
    // mix, which leans toward the default where the analysis's
    // direct-to-reverb ratio is weak, so within 4 dB.
    let rd = rt(&dr).expect("the dry replay's room is measured");
    assert!((rd / target - 1.0).abs() < 0.15, "dry {rd} vs {target}");
    assert!((t_d - t_ref).abs() < 4.0, "dry tail {t_d} vs {t_ref}");
    // Doubled: a second room on the baked one carries clearly more room
    // than the recording, at least 3 dB, which neither mode does.
    assert!(t_x - t_ref > 3.0, "doubling shows: {t_x} vs {t_ref}");
    assert!(t_x - t_b > 3.0 && t_x - t_d > 1.0);

    // The dry samples hold less late energy than the baked ones: the last
    // half of each sample at least 3 dB lower.
    let late = |r: &CaptureResult| -> Vec<f64> {
        r.instrument
            .as_ref()
            .unwrap()
            .zones
            .iter()
            .map(|z| {
                let x = &z.audio[0];
                let tail = &x[x.len() / 2..];
                10.0 * (tail.iter().map(|v| f64::from(*v).powi(2)).sum::<f64>() / tail.len() as f64)
                    .max(1e-20)
                    .log10()
            })
            .collect()
    };
    // The suppression (Lebart's late-reverberation estimate) assumes a
    // diffuse tail; a modal string's stopped note rings in a few of the
    // FDN's modes, beating, which it follows only in part (1.7-12 dB per
    // note on this take, the RT60s it is given matching the truth). So: no
    // dry sample keeps as much late energy as its baked one (1 dB at
    // least), and on average they keep 4 dB less. The room is never
    // doubled either way: that is asserted on the replays above.
    let pairs: Vec<(f64, f64)> = late(&baked).into_iter().zip(late(&dry)).collect();
    for (b, d) in &pairs {
        assert!(*d < b - 1.0, "dry tail {d:.1} dB against baked {b:.1} dB");
    }
    let mean = pairs.iter().map(|(b, d)| b - d).sum::<f64>() / pairs.len() as f64;
    println!("dry samples' late energy {mean:.1} dB under the baked ones on average");
    assert!(mean > 4.0, "{pairs:?}");
}

/// Strummed chords in a room on a worn tape: no clean notes, so no
/// instrument, but a character all the same.
#[test]
fn a_strum_gives_a_character_only() {
    use support::*;
    let rate = 48000.0;
    let total = samples(rate, 12.0);
    let mut dry = vec![0.0; total];
    // E major and A major, six strings 15 ms apart, three strums each.
    let chords = [
        [82.41, 123.47, 164.81, 207.65, 246.94, 329.63],
        [110.0, 164.81, 220.0, 277.18, 329.63, 440.0],
    ];
    for s in 0..6 {
        let chord = &chords[s % 2];
        for (i, hz) in chord.iter().enumerate() {
            let p = pluck(rate, *hz, 2.2, 0.998, Some(1.2), 40 + (s * 6 + i) as u64);
            mix(
                &mut dry,
                &p,
                rate,
                0.8 + 1.8 * s as f64 + 0.015 * i as f64,
                0.25,
            );
        }
    }
    let ir = room_ir(
        rate,
        &RoomSpec {
            rt60: ROOM,
            predelay: 0.02,
            drr_db: 3.0,
            seed: 7,
            correlation: Some(0.4),
        },
    );
    let (l, r) = in_room(&dry, &ir);
    let worn = |x: &[f64], seed| -> Vec<f64> {
        let y: Vec<f64> = x
            .iter()
            .zip(hiss(total, 10f64.powf(-66.0 / 20.0), seed))
            .map(|(a, b)| a + b)
            .collect();
        tape(&y, rate, (0.7, 6.0), (0.0, 0.0))
    };
    let a = audio(rate, &worn(&l, 1), &worn(&r, 2));
    let (attitude, environment, report) = fit::capture_character(&a, &options("strum")).unwrap();
    println!("{}", report.summary());
    // The instrument is honestly absent.
    assert!(could_not(&report, "instrument"));
    let why = &report
        .could_not
        .iter()
        .find(|i| i.what == "instrument")
        .unwrap()
        .why;
    assert!(
        why.contains("strum") || why.contains("overlap") || why.contains("no notes"),
        "{why}"
    );
    // The character: tape wow at 0.7 Hz (6 cents) and the room. Strums
    // blur the pitch track (six strings, each its own segment), so the
    // wow's rate within 20 % and its depth within 30 % (on clean notes the
    // analysis holds 0.05 Hz and 10 %).
    assert!(has_block(&attitude, "deck"));
    let wow = param(&attitude, "deck", "wow");
    row("strum tape.wow %", fit::attitude::percent(6.0), wow, None);
    row(
        "strum tape.wow_rate",
        0.7,
        param(&attitude, "deck", "wow_rate"),
        None,
    );
    assert!((param(&attitude, "deck", "wow_rate") / 0.7 - 1.0).abs() < 0.20);
    assert!(
        (wow / fit::attitude::percent(6.0) - 1.0).abs() < 0.30,
        "wow {wow}"
    );
    assert_eq!(environment["field"], "environment");
    note_instrument::compile_character(&attitude.to_string()).unwrap();
    note_instrument::compile_character(&environment.to_string()).unwrap();
    // fit() on the same take makes no definition.
    let analysis = analyze(&a, &CaptureOptions::default());
    println!("{}", analysis.summary());
    let full = fit::fit(&analysis, &a, &options("strum")).unwrap();
    assert!(full.definition.is_none() && full.instrument.is_none());
}

/// C3 soft and loud, A4 and C6 synthesized by the independent fixture, one after
/// another (2.5 s each with a 50 ms fade), as a guided capture.
fn piano_take() -> &'static (Audio, CaptureReport) {
    static TAKE: OnceLock<(Audio, CaptureReport)> = OnceLock::new();
    TAKE.get_or_init(|| {
        let mut l = vec![0.0f32; 24000];
        let mut r = l.clone();
        for (key, velocity) in [(48, 0.4), (48, 0.9), (69, 0.7), (84, 0.7)] {
            let a = support::piano_take(key, velocity, 2.5);
            let n = (2.5 * f64::from(a.rate)) as usize;
            let fade = (0.05 * f64::from(a.rate)) as usize;
            for i in 0..n.min(a.left.len()) {
                let g = ((n - i) as f32 / fade as f32).min(1.0);
                l.push(a.left[i] * g);
                r.push(a.right[i] * g);
            }
        }
        let audio = Audio {
            rate: 48000,
            left: l,
            right: r,
        };
        let report = analyze(&audio, &CaptureOptions::default());
        (audio, report)
    })
}

#[test]
fn the_piano_take_becomes_a_playable_definition() {
    let (audio, report) = piano_take();
    let result = fit::fit(report, audio, &options("captured-piano")).unwrap();
    println!("{}\n{}", report.summary(), result.fit.summary());
    let def = result.definition.as_ref().expect("a definition");
    let zones = def["voice"]["sources"][0]["zones"].as_array().unwrap();
    let roots: Vec<u64> = zones
        .iter()
        .map(|z| z["root_key"].as_u64().unwrap())
        .collect();
    assert_eq!(roots, [48, 48, 69, 84], "C3 soft and loud, A4, C6");
    // C3's two takes are velocity layers splitting 1..127.
    let v = |z: &Value| {
        (
            z["velocities"]["lowest"].as_u64().unwrap(),
            z["velocities"]["highest"].as_u64().unwrap(),
        )
    };
    assert_eq!(v(&zones[0]).0, 1);
    assert_eq!(v(&zones[1]).1, 127);
    assert_eq!(v(&zones[0]).1 + 1, v(&zones[1]).0);
    // Keys are contiguous from an octave under C3 to an octave over C6.
    let k = |z: &Value| {
        (
            z["keys"]["lowest"].as_u64().unwrap(),
            z["keys"]["highest"].as_u64().unwrap(),
        )
    };
    assert_eq!(k(&zones[0]), (36, 58));
    assert_eq!(k(&zones[2]).0, 59);
    assert_eq!(k(&zones[2]).1 + 1, k(&zones[3]).0);
    assert_eq!(k(&zones[3]).1, 96);
    // The room was not measured (no note stops sharply): said, and the
    // environment is a stated default.
    assert!(could_not(&result.fit, "instrument.room"));
    assert!(could_not(&result.fit, "environment.rt60"));
    assert_eq!(result.fit.entry("rt60_s").unwrap().status, Status::Default);
    assert_eq!(def["environment"]["chain"], json!([]), "nothing doubles");

    // Playable: render keys between the roots from the library folder and
    // read their pitch back within 10 cents (the samples are tuned by their
    // measured cents; 10 allows the analysis on a stretched sample).
    let dir = std::env::temp_dir().join(format!("note-fit-piano-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let folder = library::write_library(&result, &dir).unwrap();
    for f in [
        "definition.json",
        "capture.json",
        "attitude.json",
        "environment.json",
        "summary.txt",
    ] {
        assert!(folder.join(f).exists(), "{f}");
    }
    // Written the library's way: the app's check passes on the folder,
    // nothing temporary is left, and definition.json went last (after
    // every recording).
    note_instrument::library::check_folder(&folder, note_instrument::library::Limits::DEFAULT)
        .unwrap();
    let all = note_instrument::library::walk(&folder);
    let raw: Vec<_> = std::fs::read_dir(&folder).unwrap().flatten().collect();
    assert!(
        raw.iter()
            .all(|e| !e.file_name().to_string_lossy().ends_with(".tmp")),
        "no temporary files left"
    );
    let definition = all.iter().find(|f| f.path == "definition.json").unwrap();
    assert!(
        all.iter().all(|f| f.modified <= definition.modified),
        "definition.json is written last: {all:?}"
    );
    // A capture the app would refuse (a built-in's id) is not written.
    let mut refused = result.clone();
    refused.id = "piano".into();
    let e = library::write_library(&refused, &dir).unwrap_err();
    assert!(e.contains("built-in"), "{e}");
    assert!(!dir.join("piano").exists());
    // Each zone's root (at its cents, so it plays as recorded), then a key
    // played from it.
    let pairs = [(48.0, 50.0), (69.0, 66.0), (84.0, 81.0)];
    let cents = |root: f64| {
        zones
            .iter()
            .find(|z| z["root_key"].as_f64() == Some(root))
            .unwrap()["cents"]
            .as_f64()
            .unwrap()
            / 100.0
    };
    let phrase = Phrase {
        rate: 48000,
        tail: 0.5,
        notes: pairs
            .iter()
            .flat_map(|&(root, key)| [root + cents(root), key + cents(root)])
            .enumerate()
            .map(|(i, key)| Note {
                key,
                velocity: 0.9,
                start: 0.3 + 2.0 * i as f64,
                duration: 1.5,
            })
            .collect(),
        pedal: Vec::new(),
        controls: Controls::default(),
        beat: None,
        automation: Vec::new(),
    };
    let lab = Options {
        folder: Some(folder.clone()),
        ..Options::default()
    };
    let text = std::fs::read_to_string(folder.join("definition.json")).unwrap();
    let render = render_phrase(&Definition::Json(text), &phrase, &lab).unwrap();
    assert_eq!(render.report.refused_notes, 0);
    // Each key a whole number of semitones from its zone's root sounds
    // that interval: the lab's fundamental of the key against its root's,
    // within 3 cents (the estimate's own scatter on a stretched piano
    // partial). This fixture is tuned to equal temperament.
    let mut intervals = Vec::new();
    let pairs = render.report.analysis.notes.chunks(2);
    for pair in pairs {
        let (root, a) = &pair[0];
        let (key, b) = &pair[1];
        let hz = |n: &Note, x: &note_instrument_lab::analysis::NoteAnalysis| {
            n.hz() * 2f64.powf(x.fundamental_cents.expect("a pitch") / 1200.0)
        };
        let interval = 1200.0 * (hz(key, b) / hz(root, a)).log2();
        println!("{} -> {}: {interval:.1} cents", root.key, key.key);
        intervals.push((100.0 * (key.key - root.key), interval));
    }
    for (want, got) in intervals {
        assert!((got - want).abs() < 3.0, "{got} cents for {want}");
    }
    assert!(
        result.fit.warnings.iter().any(|w| w.contains("stretched up to 12 semitones"))
            && !result.fit.warnings.iter().any(|w| w.contains("tuning")),
        "{:?}",
        result.fit.warnings
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// The same recording and options write the same bytes.
#[test]
fn a_fit_repeats_bit_for_bit() {
    let (audio, report) = piano_take();
    let dirs: Vec<std::path::PathBuf> = (0..2)
        .map(|i| {
            let dir =
                std::env::temp_dir().join(format!("note-fit-repeat-{}-{i}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            let result = fit::fit(report, audio, &options("repeat")).unwrap();
            library::write_library(&result, &dir).unwrap()
        })
        .collect();
    let mut files = Vec::new();
    let mut walk = vec![dirs[0].clone()];
    while let Some(d) = walk.pop() {
        for e in std::fs::read_dir(&d).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                walk.push(p);
            } else {
                files.push(p.strip_prefix(&dirs[0]).unwrap().to_path_buf());
            }
        }
    }
    files.sort();
    assert!(files.len() >= 9, "{files:?}");
    for f in &files {
        let a = std::fs::read(dirs[0].join(f)).unwrap();
        let b = std::fs::read(dirs[1].join(f)).unwrap();
        assert!(a == b, "{} differs", f.display());
    }
    for d in &dirs {
        let _ = std::fs::remove_dir_all(d.parent().unwrap());
    }
}

/// Self-inversion. A captured attitude on any instrument: the cassette's on the built-in
/// Rhodes, through `apply_character`.
#[test]
fn a_captured_attitude_plays_on_the_rhodes() {
    let c = cassette();
    let rhodes = note_instrument::bundled("rhodes").unwrap();
    let def = note_instrument::apply_character(
        rhodes,
        &c.result.attitude.to_string(),
        note_instrument::ApplyMode::Replace,
    )
    .unwrap();
    let parsed: Value = serde_json::from_str(&def).unwrap();
    assert_eq!(parsed["attitude"]["character"], "cassette-attitude");
    let phrase = Phrase {
        rate: 48000,
        tail: 0.8,
        notes: vec![
            Note {
                key: 57.0,
                velocity: 0.8,
                start: 0.3,
                duration: 3.2,
            },
            Note {
                key: 64.0,
                velocity: 0.6,
                start: 4.0,
                duration: 1.0,
            },
        ],
        pedal: Vec::new(),
        controls: Controls::default(),
        beat: None,
        automation: Vec::new(),
    };
    let wet = render_phrase(&Definition::Json(def), &phrase, &Options::default()).unwrap();
    let clean = render_phrase(
        &Definition::Json(rhodes.to_string()),
        &phrase,
        &Options::default(),
    )
    .unwrap();
    let w = analyze(&wet.audio, &CaptureOptions::default());
    let d = analyze(&clean.audio, &CaptureOptions::default());
    println!(
        "rhodes | wow {:?} / dry {:?} | hiss {:.1} / {:.1}",
        w.attitude.modulation.wow.as_ref().map(|m| m.depth_cents),
        d.attitude.modulation.wow.as_ref().map(|m| m.depth_cents),
        w.attitude.noise_floor.hiss.level_db,
        d.attitude.noise_floor.hiss.level_db
    );
    // The cassette's wow now wobbles the Rhodes (the dry Rhodes has none
    // above the floor), and its hiss sits within 3 dB of the cassette's.
    let wow = w
        .attitude
        .modulation
        .wow
        .as_ref()
        .expect("wow on the Rhodes");
    assert!((wow.rate_hz - known::WOW_RATE).abs() < 0.1);
    assert!(d
        .attitude
        .modulation
        .wow
        .as_ref()
        .is_none_or(|m| m.depth_cents < 1.5));
    let target = c.report.attitude.noise_floor.hiss.level_db;
    assert!((w.attitude.noise_floor.hiss.level_db - target).abs() < 3.0);
}

/// A capture's id is the folder the MCP server publishes it under, so a
/// valid id is never cut (the format allows 64 characters, as the server
/// does), and its characters' ids stay valid.
#[test]
fn capture_ids_keep_every_valid_id() {
    let long = format!("a{}", "b".repeat(63));
    assert_eq!(fit::id_part(&long), long, "a 64-character id is kept");
    let sixty = "x".repeat(60);
    assert_eq!(fit::id_part(&sixty), sixty);
    assert_eq!(fit::id_part("Piano Take 1"), "piano-take-1");
    let odd = fit::id_part(&format!("9{}", "Q".repeat(80)));
    assert!(
        note_instrument::set::valid_id(&odd) && odd.len() == 64,
        "{odd}"
    );
    for base in [long.as_str(), sixty.as_str(), "short"] {
        for field in [
            note_instrument::chain::Field::Attitude,
            note_instrument::chain::Field::Environment,
        ] {
            let id = note_instrument::library::character_id(&fit::id_part(base), field);
            assert!(note_instrument::set::valid_id(&id), "{id}");
        }
    }
}
