//! `piano-study`: measure the reference piano and score synthesized notes
//! against it, offline and silently.
//!
//! ```text
//! piano-study analyze --out <dir> [--samples <recordings dir>] [--keys 21,60] [--layers 3,15]
//! piano-study score --definition <id|definition.json> --out <dir> [--label <text>]
//!                   [--samples <dir>] [--keys ...] [--layers ...] [--wav]
//! piano-study score-wavs --dir <renders> --out <dir> [--label <text>] [--samples <dir>] [--keys ...] [--layers ...]
//! piano-study compare --render <render.wav> --reference <recording> --key <midi> [--json <out.json>]
//! piano-study fit --analysis <analysis.json> --out <dir> [--samples <dir>] [--modes <modes.json>] [--character off] [--coupled off] [--attack off] [--levels modes] [--late floor] [--stereo off] [--bass off]
//! piano-study render-tables --tables <tables.json> --out <dir> [--keys ...] [--layers ...]
//! piano-study score-tables --tables <tables.json> --out <dir> [--label <text>] [--wav] [--keys ...] [--layers ...]
//! piano-study listen --tables <tables.json> --out <dir> [--seconds 4] [--keys ...] [--layers ...] [--takes Eb1v3,...]
//! piano-study diagnose --tables <tables.json> --out <dir> [--keys ...] [--layers ...]
//! piano-study cost --tables <tables.json>
//! piano-study bass --tables <tables.json> --analysis <analysis.json> --out <dir> [--radiation off] [--longitudinal off] [--ring on]
//! piano-study arrival-grid --tables <tables.json> [--keys ...] [--boards a,b] [--periods a,b] [--rises a,b]
//! piano-study knock-bands --tables <tables.json> [--keys ...] [--layers ...] [--takes ...]
//! piano-study hear --tables <tables.json> --out <dir> [--keys ...] [--takes ...] [--align xcorr|first|threshold]
//! piano-study damper --tables <tables.json> --out <dir>
//! piano-study release --tables <tables.json> [--keys ...]
//! piano-study release-listen --tables <tables.json> --out <dir>
//! ```
//!
//! `fit` ends with the dampers (M5.md): laws, not fits, since the
//! recordings have no key ups (`--damper off` bakes PARTIALS' tables bit
//! for bit); `damper` gives tables already baked the same dampers.
//! `release` renders each key held 1 s and released, and prints the
//! damped T60s the render shows against the laws, the fall 250-350 ms
//! after the key up (modelled and plain damper) and the thump and buzz.
//! `release-listen` writes the M5 listening set: short phrases with the
//! modelled dampers against the plain damper, for the listening page's
//! preference mode.
//!
//! `fit` ends with the strings' phases (BASS2.md): bass keys without a
//! recording start each partial at a drawn phase, not in step (`--phase
//! off` leaves it out, ATTACK's tables bit for bit). `hear` ranks what a
//! listener would hear differ (`piano_study::hearing`); every scoring
//! command takes `--align threshold|first|xcorr`; `fit --leave-out <keys>`
//! holds fitted keys out as well (the leave-one-key-out renders) and
//! `--hold none` fits every key (an oracle for swaps, never scored).
//! `fit --laws-only` writes the bake straight from the laws (no attack,
//! image, bass, arrival or phase passes: a 20 s look at the partial
//! laws), and `--as-law <keys>` bakes fitted keys as if they had no
//! recording, from laws that saw them (PARTIALS.md). The bass keys
//! without a recording take their own level law (the board's radiation in
//! frequency) and, above partial 40, a decay law in frequency and the
//! share of power a recording shows (PARTIALS.md): `--bass-levels off`
//! bakes BASS2's tables bit for bit, `--bass-share off` leaves the share
//! out.
//!
//! Before it, the arrival (ATTACK.md): in the bass the strings arrive
//! in order (high partials first, the fundamental's wave last) and the
//! board's thump is split between the lead-in and the fundamental's
//! arrival, one law for the bass, the bass knock retuned to it;
//! `--arrival off` leaves it out (BASS's tables bit for bit).
//! `arrival-grid` prints each fitted key's attack cost over the arrival's
//! grids on baked tables; `knock-bands` the analysis' knock octave bands,
//! recording against render.
//!
//! `fit` ends with the bass (BASS.md): the board's low radiation and the
//! strings' longitudinal motion, `--bass off` (or `--radiation off`,
//! `--longitudinal off`) to leave them out; `bass` does that step alone on
//! tables already baked. `diagnose` writes what each take holds besides
//! its transverse partials, recording against render (`diagnose.json`).
//!
//! `analyze` writes `analysis.json`, `takes.csv`, `partials.csv` and
//! `tables.md` (see `note_instrument_lab::piano_study`). `score` renders the
//! definition at each take's key and velocity (layer / 16), held as long as
//! the recording, through the app's engine path, and writes `scores.json`,
//! `scores.csv` and `summary.md` (with `--wav`, the renders too).
//! `score-wavs` scores renders made elsewhere, `<dir>/<take name>.wav`
//! (e.g. `C4v11.wav`), the same way. `compare` scores one render against
//! one recording.
//!
//! `fit` fits the whole-keyboard laws on the fitted keys of an analysis
//! (every fourth sampled key held out, C8 excluded) and writes `laws.json`,
//! `fit.md` (the residuals) and `tables.json` (`note.piano-tables/1`, for
//! the resonator voice). `render-tables` renders every take with the voice
//! as `<dir>/<take>.wav` (what `score-wavs` reads); `score-tables` renders
//! and scores in one go and adds `scorecard.md` (held-out against fitted
//! keys, per register). `listen` writes the blind A/B/X set for
//! `tools/piano-listen/index.html`: level-matched recording and engine
//! WAVs (held-out keys by default) and `manifest.js`.
use note_instrument_lab::piano_fit;
use note_instrument_lab::piano_study::{compare, reference_set, study, Signal, Take};
use note_instrument_lab::{render, Definition, Options};
use std::path::PathBuf;

fn usage() -> ! {
    eprintln!(
        "usage: piano-study analyze --out <dir> [--samples <dir>] [--keys a,b] [--layers a,b]\n       \
         piano-study score --definition <id|file.json> --out <dir> [--label <text>] [--samples <dir>] [--keys a,b] [--layers a,b] [--wav]\n       \
         piano-study score-wavs --dir <renders> --out <dir> [--label <text>] [--samples <dir>] [--keys a,b] [--layers a,b]\n       \
         piano-study compare --render <wav> --reference <file> --key <midi> [--json <out.json>]\n       \
         piano-study fit --analysis <analysis.json> --out <dir> [--modes <modes.json>] [--character off] [--coupled off] [--attack off] [--levels modes] [--late floor] [--stereo off]\n         piano-study modes --analysis <analysis.json> --out <dir> [--keys a,b] [--layers a,b]\n       \
         piano-study render-tables --tables <tables.json> --out <dir> [--keys a,b] [--layers a,b]\n       \
         piano-study score-tables --tables <tables.json> --out <dir> [--label <text>] [--wav] [--keys a,b] [--layers a,b]\n       \
         piano-study listen --tables <tables.json> --out <dir> [--seconds 4] [--keys a,b] [--layers a,b]\n       \
         piano-study cost --tables <tables.json>\n       \
         piano-study bass --tables <tables.json> --analysis <analysis.json> --out <dir> [--radiation off] [--longitudinal off] [--ring on]\n       \
         piano-study diagnose --tables <tables.json> --out <dir> [--keys a,b] [--layers a,b]\n       \
         piano-study arrival-grid --tables <tables.json> [--keys a,b] [--boards a,b] [--periods a,b] [--rises a,b]\n       \
         piano-study knock-bands --tables <tables.json> [--keys a,b] [--layers a,b] [--takes Eb1v15,...]\n       \
         piano-study hear --tables <tables.json> --out <dir> [--keys a,b] [--takes ...] [--align xcorr]\n       \
         piano-study damper --tables <tables.json> --out <dir>\n       \
         piano-study release --tables <tables.json> [--keys a,b]\n       \
         piano-study release-listen --tables <tables.json> --out <dir>\n       \
         (fit also takes --bass off, --arrival off, --leave-out 24,30, --hold none, --phase off, --borrowed off, --laws-only, --as-law 24,30, --bass-levels off, --bass-share off, --damper off; every scoring command --align threshold|first|xcorr)"
    );
    std::process::exit(2)
}

fn list(arg: Option<&String>) -> Option<Vec<u8>> {
    arg.map(|s| s.split(',').filter_map(|x| x.trim().parse().ok()).collect())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        usage();
    }
    let get = |flag: &str| {
        args.iter()
            .position(|a| a == flag)
            .and_then(|i| args.get(i + 1))
    };
    let has = |flag: &str| args.iter().any(|a| a == flag);
    // `--align threshold|first|xcorr`: how renders line up with their
    // recordings in every comparison (BASS2.md; threshold by default, so
    // the earlier scorecards reproduce).
    if let Some(a) = get("--align") {
        match compare::Align::parse(a) {
            Some(a) => compare::set_align(a),
            None => usage(),
        }
    }
    let samples = get("--samples")
        .map(PathBuf::from)
        .unwrap_or_else(render::default_samples);
    let filter = |takes: Vec<Take>| -> Vec<Take> {
        let keys = list(get("--keys"));
        let layers = list(get("--layers"));
        // `--takes Eb1v3,Eb4v15`: these takes only.
        let names: Option<Vec<String>> =
            get("--takes").map(|s| s.split(',').map(|x| x.trim().to_owned()).collect());
        takes
            .into_iter()
            .filter(|t| keys.as_ref().is_none_or(|k| k.contains(&t.midi)))
            .filter(|t| layers.as_ref().is_none_or(|l| l.contains(&t.layer)))
            .filter(|t| names.as_ref().is_none_or(|n| n.contains(&t.name)))
            .collect()
    };
    let result: Result<(), String> = (|| match args[0].as_str() {
        "analyze" => {
            let out = PathBuf::from(get("--out").unwrap_or_else(|| usage()));
            let takes = filter(reference_set(&samples)?);
            let started = std::time::Instant::now();
            let all = study::analyze_all(&takes)?;
            study::write_analysis(&out, &takes, &all)?;
            eprintln!(
                "analyzed {} takes in {:.1} s -> {}",
                takes.len(),
                started.elapsed().as_secs_f64(),
                out.display()
            );
            Ok(())
        }
        "score" => {
            let out = PathBuf::from(get("--out").unwrap_or_else(|| usage()));
            let def = Definition::from_arg(get("--definition").unwrap_or_else(|| usage()))?;
            let label = get("--label")
                .cloned()
                .unwrap_or_else(|| get("--definition").unwrap().clone());
            let takes = filter(reference_set(&samples)?);
            let started = std::time::Instant::now();
            let refs = study::analyze_all(&takes)?;
            let options = Options {
                samples: samples.clone(),
                folder: get("--definition")
                    .and_then(|d| PathBuf::from(d).parent().map(|p| p.to_path_buf())),
            };
            let wavs = has("--wav").then(|| out.join("renders"));
            let scored = study::score_set(&def, &takes, &refs, &options, wavs.as_deref())?;
            study::write_scores(&out, &label, &scored)?;
            eprintln!(
                "scored {} takes in {:.1} s -> {}",
                scored.len(),
                started.elapsed().as_secs_f64(),
                out.display()
            );
            print!(
                "{}",
                std::fs::read_to_string(out.join("summary.md")).unwrap_or_default()
            );
            Ok(())
        }
        "score-wavs" => {
            let out = PathBuf::from(get("--out").unwrap_or_else(|| usage()));
            let dir = PathBuf::from(get("--dir").unwrap_or_else(|| usage()));
            let label = get("--label")
                .cloned()
                .unwrap_or_else(|| dir.display().to_string());
            let takes = filter(reference_set(&samples)?);
            let refs = study::analyze_all(&takes)?;
            let scored = study::score_wavs(&dir, &takes, &refs)?;
            study::write_scores(&out, &label, &scored)?;
            print!(
                "{}",
                std::fs::read_to_string(out.join("summary.md")).unwrap_or_default()
            );
            Ok(())
        }
        "compare" => {
            let render = Signal::read(&PathBuf::from(get("--render").unwrap_or_else(|| usage())))?;
            let reference = Signal::read(&PathBuf::from(
                get("--reference").unwrap_or_else(|| usage()),
            ))?;
            let key: f64 = get("--key")
                .and_then(|k| k.parse().ok())
                .unwrap_or_else(|| usage());
            let (score, _, _) = compare::compare(&render, &reference, key, None);
            let text = serde_json::to_string_pretty(&score.to_json()).unwrap();
            match get("--json") {
                Some(p) => std::fs::write(p, text).map_err(|e| e.to_string())?,
                None => println!("{text}"),
            }
            Ok(())
        }
        "fit" => {
            let out = PathBuf::from(get("--out").unwrap_or_else(|| usage()));
            let analysis = PathBuf::from(get("--analysis").unwrap_or_else(|| usage()));
            let takes = piano_fit::measure::read_analysis(&analysis)?;
            let started = std::time::Instant::now();
            let recordings = reference_set(&samples)?;
            std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
            // The unison modes of every take: read, or fitted and written.
            let modes = match get("--modes") {
                Some(p) => {
                    let text = std::fs::read_to_string(p).map_err(|e| format!("{p}: {e}"))?;
                    let v: serde_json::Value =
                        serde_json::from_str(&text).map_err(|e| format!("{p}: {e}"))?;
                    v.as_array()
                        .ok_or("modes.json is not a list")?
                        .iter()
                        .map(|t| {
                            piano_fit::modes::TakeModes::from_json(t)
                                .ok_or("bad take in modes.json")
                        })
                        .collect::<Result<Vec<_>, _>>()?
                }
                None => {
                    let pairs: Vec<(&Take, &piano_fit::measure::TakeData)> = recordings
                        .iter()
                        .filter_map(|t| takes.iter().find(|d| d.name == t.name).map(|d| (t, d)))
                        .collect();
                    let fits = study::parallel(&pairs, study::threads(), |(t, d)| {
                        piano_fit::modes::fit_take(t, d)
                    });
                    let fits: Vec<piano_fit::modes::TakeModes> =
                        fits.into_iter().collect::<Result<_, _>>()?;
                    let json: Vec<serde_json::Value> = fits.iter().map(|f| f.to_json()).collect();
                    std::fs::write(
                        out.join("modes.json"),
                        serde_json::to_string(&json).unwrap(),
                    )
                    .map_err(|e| e.to_string())?;
                    // Bake from what was written, so a later `--modes`
                    // run gives the same tables bit for bit.
                    json.iter()
                        .map(|t| {
                            piano_fit::modes::TakeModes::from_json(t)
                                .ok_or("bad take in modes.json")
                        })
                        .collect::<Result<Vec<_>, _>>()?
                }
            };
            let attack = get("--attack").is_none_or(|a| a != "off");
            // Partial levels stay the analyser's; `--levels modes` takes
            // them from the mode fits (knock-free), which M3 tried and
            // dropped (docs/piano/M3.md).
            let knock_free = attack && get("--levels").is_some_and(|l| l == "modes");
            // `--late floor`: late decays read above the recordings' floor.
            let late_floor = get("--late").is_some_and(|l| l == "floor");
            // `--leave-out 24,30`: fitted keys held out as well (the
            // leave-one-key-out renders, BASS2.md).
            if let Some(keys) = list(get("--leave-out")) {
                piano_fit::fit::set_leave_out(&keys);
            }
            // `--bass-levels off`: no bass law-key level law (PARTIALS.md),
            // BASS2's tables bit for bit.
            if get("--bass-levels").is_some_and(|b| b == "off") {
                piano_fit::fit::set_bass_levels(false);
            }
            // `--bass-share off`: the bass law keys' partials above the
            // tracked ones all at the law (PARTIALS.md).
            if get("--bass-share").is_some_and(|b| b == "off") {
                piano_fit::levels::SHARE.store(false, std::sync::atomic::Ordering::Relaxed);
            }
            // `--as-law 24,30`: bake these fitted keys as keys without a
            // recording, from laws that saw them (PARTIALS.md's in-sample
            // law floor; a diagnostic, never scored as fitted).
            if let Some(keys) = list(get("--as-law")) {
                piano_fit::fit::set_as_law(&keys);
            }
            // `--hold none`: an oracle that fits the held-out keys too.
            if get("--hold").is_some_and(|h| h == "none") {
                piano_fit::fit::set_holding(false);
            }
            let result = piano_fit::fit::fit(&takes, &recordings, &modes, knock_free, late_floor)?;
            let options = piano_fit::fit::Options {
                character: get("--character").is_none_or(|c| c != "off"),
                coupled: get("--coupled").is_none_or(|c| c != "off"),
                ring_build: attack,
                // BASS2: `--borrowed off` leaves the bass law keys' borrowed
                // unisons timed by their strongest mode alone (ATTACK's).
                calibrate_borrowed_top: if get("--borrowed").is_some_and(|b| b == "off") {
                    0
                } else {
                    piano_fit::phase::PHASE_TOP
                },
            };
            let mut keys = piano_fit::fit::bake(&result, options);
            // `--laws-only`: the bake straight from the laws, before the
            // attack, image, bass, arrival and phase passes (a quick look
            // at the partial laws alone; PARTIALS.md's harness).
            if has("--laws-only") {
                let tables = piano_fit::tables::to_json(
                    "laws only",
                    piano_fit::fit::REFERENCE_VELOCITY,
                    &keys,
                    serde_json::json!({ "laws": result.json["split"].clone() }),
                );
                std::fs::write(
                    out.join("tables.json"),
                    serde_json::to_string(&tables).unwrap(),
                )
                .map_err(|e| e.to_string())?;
                std::fs::write(out.join("fit.md"), &result.report).map_err(|e| e.to_string())?;
                std::fs::write(
                    out.join("laws.json"),
                    serde_json::to_string_pretty(&result.json).unwrap(),
                )
                .map_err(|e| e.to_string())?;
                eprintln!(
                    "laws baked in {:.1} s -> {}",
                    started.elapsed().as_secs_f64(),
                    out.display()
                );
                return Ok(());
            }
            let mut knock_report = String::new();
            // The spaced pair's image (M4): its laws first, then baked into
            // every pass, so the knock and the strings' onset are fitted
            // against the voice as it will play, in both channels.
            // `--stereo off` bakes M3's mono tables bit for bit.
            let stereo = get("--stereo").is_none_or(|s| s != "off");
            let image_fit = if stereo {
                let knocks = piano_fit::image::read_knocks(&analysis)?;
                Some(piano_fit::image::fit(&result, &modes, &knocks)?)
            } else {
                None
            };
            let vref = piano_fit::fit::REFERENCE_VELOCITY as f32;
            let bake_image =
                |keys: &mut [(note_dsp::resonator_piano::Key, piano_fit::fit::Role)]| {
                    if let Some(im) = &image_fit {
                        piano_fit::image::bake(keys, im, &result, options.character, vref);
                    }
                };
            // Experiments (M4): bake the image only after the attack passes,
            // and fit the strings' onset once more at the end.
            let in_passes = get("--image-passes").is_some_and(|v| v == "all");
            let final_onset = stereo && get("--final-onset").is_some_and(|v| v == "on");
            let bake_in_pass =
                |keys: &mut [(note_dsp::resonator_piano::Key, piano_fit::fit::Role)]| {
                    if in_passes {
                        bake_image(keys);
                    }
                };
            if attack {
                // The knock is measured against the strings as baked, and
                // the strings' onset against the recordings with the knock
                // in; each moves the other. Knock, onset, knock, onset,
                // knock: the last knock is measured against the onset the
                // tables keep.
                let mut onset_report = String::new();
                for pass in 0..3 {
                    let pre = note_dsp::resonator_piano::Tables::new(
                        vref,
                        keys.iter()
                            .map(|(k, _)| {
                                let mut k = k.clone();
                                k.knock = Default::default();
                                k.image.knock_modes.clear();
                                k.image.knock_noise.clear();
                                k.image.knock_lag_seconds = 0.0;
                                k
                            })
                            .collect(),
                    )
                    .map_err(|e| format!("tables refused: {e}"))?;
                    let mut kf = piano_fit::knock::fit(&result, &takes, &recordings, &pre)?;
                    let baked = study::parallel(&keys, study::threads(), |(k, _)| {
                        piano_fit::knock::bake_key(k.midi, &kf.key(k.midi))
                    });
                    for ((k, _), knock) in keys.iter_mut().zip(baked) {
                        k.knock = knock;
                    }
                    bake_in_pass(&mut keys);
                    if pass == 2 {
                        let line = piano_fit::knock::refine(
                            &mut kf,
                            &mut keys,
                            vref,
                            &recordings,
                            3,
                            &bake_in_pass,
                        )?;
                        kf.report.push_str(&format!(
                            "\nRefined on the analysis' own knock reading (fitted takes, octave bands within 40 dB of the strongest, recording minus render): {line}\n"
                        ));
                        bake_in_pass(&mut keys);
                    }
                    knock_report = kf.report;
                    if pass < 2 {
                        onset_report = piano_fit::onset::fit_and_set(&mut keys, vref, &recordings)?;
                    }
                    eprintln!("attack pass {} done", pass + 1);
                }
                if !in_passes {
                    bake_image(&mut keys);
                }
                if final_onset {
                    onset_report = piano_fit::onset::fit_and_set(&mut keys, vref, &recordings)?;
                    eprintln!("final onset done");
                }
                knock_report.push('\n');
                knock_report.push_str(&onset_report);
            } else {
                bake_image(&mut keys);
            }
            let mut laws_json = result.json.clone();
            if let Some(im) = &image_fit {
                knock_report.push_str(&im.report);
                laws_json["image"] = im.json.clone();
            }
            // The bass (BASS.md): the board's low radiation, then the
            // strings' longitudinal motion, on the tables as baked.
            // `--bass off` bakes M4's tables bit for bit.
            let bass_on = get("--bass").is_none_or(|b| b != "off");
            let bass = piano_fit::bass::Options {
                radiation: bass_on && get("--radiation").is_none_or(|b| b != "off"),
                longitudinal: bass_on && get("--longitudinal").is_none_or(|b| b != "off"),
                ring: bass_on && get("--ring").is_some_and(|b| b == "on"),
            };
            if bass.radiation || bass.longitudinal {
                let bf = piano_fit::bass::fit_and_bake(&mut keys, vref, &takes, &recordings, bass)?;
                knock_report.push_str(&bf.report);
                laws_json["bass"] = bf.json;
                eprintln!("bass done");
            }
            // How the strings arrive (ATTACK.md), last: in the bass the
            // dispersive arrival and the board's late thump replace M3's
            // delay and ramp, on the tables as baked (their knock); every
            // other key is untouched. `--arrival off` bakes BASS's tables
            // bit for bit.
            let arrival = attack && get("--arrival").is_none_or(|a| a != "off");
            if arrival {
                let strings = |m: u8| piano_fit::fit::strings_f0_b(&result, m);
                let ratio = |m: u8| piano_fit::fit::strike_ratio_law(&result, m);
                let (report, json) = piano_fit::onset::fit_and_set_arrival(
                    &mut keys,
                    vref,
                    &recordings,
                    &strings,
                    &ratio,
                )?;
                knock_report.push('\n');
                knock_report.push_str(&report);
                laws_json["arrival"] = json;
                eprintln!("arrival done");
            }
            // The strings' starting phases (BASS2.md): bass keys without a
            // recording take a uniformly drawn turn per partial in place
            // of the image laws' phase-locked start. `--phase off` bakes
            // ATTACK's tables bit for bit.
            if get("--phase").is_none_or(|p| p != "off") {
                let moved = piano_fit::phase::apply(&mut keys);
                knock_report.push_str(&piano_fit::phase::report(&modes, &result.roles));
                laws_json["phase"] =
                    serde_json::json!({ "top": piano_fit::phase::PHASE_TOP, "keys": moved });
                eprintln!("phase done");
            }
            // The dampers (M5), last: laws, not fits (the recordings have no
            // key ups). `--damper off` bakes PARTIALS' tables bit for bit.
            let dampers = get("--damper").is_none_or(|d| d != "off");
            if dampers {
                // Set by level on the keys as the file will hold them (their
                // numbers rounded as written), so `damper` on the written
                // tables gives the same dampers.
                let written = piano_fit::tables::to_json(
                    "",
                    piano_fit::fit::REFERENCE_VELOCITY,
                    &keys,
                    serde_json::json!({}),
                );
                let (read, _) = piano_fit::tables::from_json(&written)?;
                for ((k, _), r) in keys.iter_mut().zip(read.keys()) {
                    *k = r.clone();
                }
                let (report, json) = piano_fit::damper::apply(&mut keys, vref);
                knock_report.push_str(&report);
                laws_json["damper"] = json;
                eprintln!("damper done");
            }
            let name = match (options.character, attack, stereo) {
                (true, true, true) => "Salamander-fitted grand (M4)",
                (false, true, true) => "Salamander-fitted grand (M4, no character)",
                (true, false, true) => "Salamander-fitted grand (M4 without the attack)",
                (false, false, true) => {
                    "Salamander-fitted grand (M4 without the attack or character)"
                }
                (true, true, false) => "Salamander-fitted grand (M3)",
                (false, true, false) => "Salamander-fitted grand (M3, no character)",
                (true, false, false) => "Salamander-fitted grand (M3 without the attack)",
                (false, false, false) => {
                    "Salamander-fitted grand (M3 without the attack or character)"
                }
            };
            let name = if bass.radiation || bass.longitudinal {
                name.replace("(M4", "(BASS").replace("(M3", "(BASS on M3")
            } else {
                name.to_owned()
            };
            let name = if arrival {
                name.replace("(BASS", "(ATTACK")
            } else {
                name
            };
            let name = if dampers {
                name.replace("(ATTACK", "(M5")
            } else {
                name
            };
            let tables = piano_fit::tables::to_json(
                &name,
                piano_fit::fit::REFERENCE_VELOCITY,
                &keys,
                serde_json::json!({ "analysis": analysis.display().to_string(), "laws": result.json["split"].clone() }),
            );
            piano_fit::tables::from_json(&tables)?;
            std::fs::write(
                out.join("tables.json"),
                serde_json::to_string(&tables).unwrap(),
            )
            .map_err(|e| e.to_string())?;
            std::fs::write(
                out.join("laws.json"),
                serde_json::to_string_pretty(&laws_json).unwrap(),
            )
            .map_err(|e| e.to_string())?;
            let modes: usize = keys
                .iter()
                .map(|(k, _)| {
                    k.partials
                        .iter()
                        .map(|p| usize::from(p.mode_count))
                        .sum::<usize>()
                })
                .sum();
            let most = keys
                .iter()
                .map(|(k, _)| {
                    k.partials
                        .iter()
                        .map(|p| usize::from(p.mode_count))
                        .sum::<usize>()
                })
                .max()
                .unwrap_or(0);
            let report = format!(
                "{}\n{knock_report}\n## Tables\n\n{} keys, {} modes in all, at most {} on one key.\n",
                result.report,
                keys.len(),
                modes,
                most
            );
            std::fs::write(out.join("fit.md"), &report).map_err(|e| e.to_string())?;
            eprintln!(
                "fitted in {:.1} s -> {}",
                started.elapsed().as_secs_f64(),
                out.display()
            );
            print!("{report}");
            Ok(())
        }
        "render-tables" => {
            let out = PathBuf::from(get("--out").unwrap_or_else(|| usage()));
            let (tables, _) = piano_fit::score::read_tables(&PathBuf::from(
                get("--tables").unwrap_or_else(|| usage()),
            ))?;
            let takes = filter(reference_set(&samples)?);
            piano_fit::score::render_set(&tables, &takes, &out)?;
            eprintln!("rendered {} takes -> {}", takes.len(), out.display());
            Ok(())
        }
        "hear" => {
            // BASS2.md: what a listener would hear differ, per take, window
            // and band group (`hear.csv`), the render lined up by
            // `--align` (xcorr unless given).
            if get("--align").is_none() {
                compare::set_align(compare::Align::Xcorr);
            }
            let out = PathBuf::from(get("--out").unwrap_or_else(|| usage()));
            let path = PathBuf::from(get("--tables").unwrap_or_else(|| usage()));
            let (tables, roles) = piano_fit::score::read_tables(&path)?;
            let takes = filter(reference_set(&samples)?);
            std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
            let rows = study::parallel(&takes, study::threads(), |t| -> Result<String, String> {
                let reference = Signal::read(&t.path)?;
                let sig = piano_fit::score::render(
                    &tables,
                    t.midi,
                    t.velocity(),
                    reference.seconds(),
                    reference.rate,
                );
                let (or, ox, gain) = compare::line_up(&sig, &reference);
                if has("--dump") {
                    return Ok(format!(
                        "{}\n{}",
                        t.name,
                        note_instrument_lab::piano_study::hearing::dump(
                            &sig,
                            &reference,
                            or,
                            ox,
                            gain,
                            get("--before").and_then(|v| v.parse().ok()).unwrap_or(10),
                            get("--count").and_then(|v| v.parse().ok()).unwrap_or(120),
                        )
                    ));
                }
                let h =
                    note_instrument_lab::piano_study::hearing::hear(&sig, &reference, or, ox, gain);
                let role = roles.get(&t.midi).cloned().unwrap_or_default();
                // Signed partial readings, by partial group (1-4, 5-10,
                // 11-20): level (render level-matched minus recording, dB),
                // early and late T60 (log2 render over recording), medians.
                let ra = note_instrument_lab::piano_study::analyze::analyze_at(
                    &sig,
                    f64::from(t.midi),
                    or,
                    None,
                );
                let xa = note_instrument_lab::piano_study::analyze::analyze(
                    &reference,
                    f64::from(t.midi),
                );
                let g = 20.0 * gain.log10();
                let t60 = |s: Option<f64>| s.filter(|v| *v < 0.0).map(|v| -60.0 / v);
                let mut ptxt = String::new();
                for (lo, hi) in [(1usize, 4usize), (5, 10), (11, 20)] {
                    let (mut lv, mut ev, mut lt) = (Vec::new(), Vec::new(), Vec::new());
                    for n in lo..=hi {
                        if let (Some(a), Some(b)) = (ra.lives.get(n - 1), xa.lives.get(n - 1)) {
                            if a.initial_db > -150.0 && b.initial_db > -150.0 {
                                lv.push(a.initial_db + g - b.initial_db);
                            }
                            if let (Some(p), Some(q)) = (t60(a.early_slope), t60(b.early_slope)) {
                                ev.push((p / q).log2());
                            }
                            if let (Some(p), Some(q)) = (t60(a.late_slope), t60(b.late_slope)) {
                                lt.push((p.min(999.0) / q.min(999.0)).log2());
                            }
                        }
                    }
                    let med = |v: &[f64]| {
                        if v.is_empty() {
                            f64::NAN
                        } else {
                            note_instrument_lab::piano_study::median(v)
                        }
                    };
                    ptxt.push_str(&format!(",{:.2},{:.3},{:.3}", med(&lv), med(&ev), med(&lt)));
                }
                let mut s = String::new();
                for (w, wn) in note_instrument_lab::piano_study::hearing::WINDOWS
                    .iter()
                    .enumerate()
                {
                    for (g, gn) in note_instrument_lab::piano_study::hearing::GROUP_NAMES
                        .iter()
                        .enumerate()
                    {
                        s.push_str(&format!(
                            "{},{},{},{role},{wn},{gn},{:.5},{:.5},{:.5},{:.4},{:.4},{},{},{}\n",
                            t.name,
                            t.midi,
                            t.layer,
                            h.abs[w][g],
                            h.signed[w][g],
                            h.reference[w][g],
                            h.buzz.0,
                            h.buzz.1,
                            h.rise
                                .0
                                .iter()
                                .map(|v| format!("{v:.0}"))
                                .collect::<Vec<_>>()
                                .join(" "),
                            h.rise
                                .1
                                .iter()
                                .map(|v| format!("{v:.0}"))
                                .collect::<Vec<_>>()
                                .join(" "),
                            h.slide_ms
                        ));
                        if w == 0 && g == 0 {
                            // The partial readings ride on the first row.
                            s.pop();
                            s.push_str(&ptxt);
                            s.push('\n');
                        } else {
                            s.pop();
                            s.push_str(",,,,,,,,,\n");
                        }
                    }
                }
                Ok(s)
            });
            if has("--dump") {
                for r in rows {
                    print!("{}", r?);
                }
                return Ok(());
            }
            let mut csv = String::from("name,midi,layer,role,window,group,abs_sone,signed_sone,ref_sone,buzz_render,buzz_ref,rise_render_ms,rise_ref_ms,slide_ms,level_1_4_db,early_1_4_log2,late_1_4_log2,level_5_10_db,early_5_10_log2,late_5_10_log2,level_11_20_db,early_11_20_log2,late_11_20_log2\n");
            for r in rows {
                csv.push_str(&r?);
            }
            std::fs::write(out.join("hear.csv"), csv).map_err(|e| e.to_string())?;
            eprintln!("heard {} takes -> {}", takes.len(), out.display());
            Ok(())
        }
        "score-tables" => {
            let out = PathBuf::from(get("--out").unwrap_or_else(|| usage()));
            let path = PathBuf::from(get("--tables").unwrap_or_else(|| usage()));
            let (tables, roles) = piano_fit::score::read_tables(&path)?;
            let label = get("--label")
                .cloned()
                .unwrap_or_else(|| "resonator piano".into());
            let takes = filter(reference_set(&samples)?);
            let started = std::time::Instant::now();
            let refs = study::analyze_all(&takes)?;
            let wavs = has("--wav").then(|| out.join("renders"));
            let scored = piano_fit::score::score_set(&tables, &takes, &refs, wavs.as_deref())?;
            study::write_scores(&out, &label, &scored)?;
            let mut card = piano_fit::score::scorecard(&label, &scored, &roles);
            // M4's table follows M3's, which reads as it did.
            card.push_str(&piano_fit::score::image_card(&scored, &roles));
            // BASS's table follows M4's.
            card.push_str(&piano_fit::score::bass_card(&scored, &roles));
            std::fs::write(out.join("bass.csv"), piano_fit::score::bass_csv(&scored))
                .map_err(|e| e.to_string())?;
            // ATTACK's table follows BASS's.
            card.push_str(&piano_fit::score::attack_card(&scored, &roles));
            std::fs::write(
                out.join("attack.csv"),
                piano_fit::score::attack_csv(&scored),
            )
            .map_err(|e| e.to_string())?;
            std::fs::write(out.join("scorecard.md"), &card).map_err(|e| e.to_string())?;
            std::fs::write(
                out.join("partials.csv"),
                piano_fit::score::partials_csv(&scored, &refs, &roles),
            )
            .map_err(|e| e.to_string())?;
            eprintln!(
                "scored {} takes in {:.1} s -> {}",
                scored.len(),
                started.elapsed().as_secs_f64(),
                out.display()
            );
            print!("{card}");
            Ok(())
        }
        "knock-bands" => {
            // The analysis' knock octave bands, recording and render, per
            // take (ATTACK.md's diagnosis).
            let (tables, _) = piano_fit::score::read_tables(&PathBuf::from(
                get("--tables").unwrap_or_else(|| usage()),
            ))?;
            let takes = filter(reference_set(&samples)?);
            let rows = study::parallel(&takes, study::threads(), |t| -> Result<String, String> {
                let rec = Signal::read(&t.path)?;
                let ren = piano_fit::score::render(
                    &tables,
                    t.midi,
                    t.velocity(),
                    rec.seconds().min(4.0),
                    rec.rate,
                );
                let a = note_instrument_lab::piano_study::analyze::analyze(&rec, f64::from(t.midi))
                    .knock;
                let b = note_instrument_lab::piano_study::analyze::analyze(&ren, f64::from(t.midi))
                    .knock;
                let row = |k: &note_instrument_lab::piano_study::residual::Knock| {
                    k.bands_db
                        .iter()
                        .map(|v| format!("{v:6.1}"))
                        .collect::<Vec<_>>()
                        .join(" ")
                };
                Ok(format!(
                    "{:7} rec {} | vs note {:.1} centroid {:.0}\n{:7} ren {} | vs note {:.1} centroid {:.0}\n",
                    t.name, row(&a), a.energy_vs_note_db, a.centroid_hz, "", row(&b), b.energy_vs_note_db, b.centroid_hz
                ))
            });
            println!("octave bands 31.25 Hz - 16 kHz, dB");
            for r in rows {
                print!("{}", r?);
            }
            Ok(())
        }
        "arrival-grid" => {
            // ATTACK.md: each fitted key's front cost over the arrival's
            // grids, on tables as baked (their knock), for the doc.
            let (tables, roles) = piano_fit::score::read_tables(&PathBuf::from(
                get("--tables").unwrap_or_else(|| usage()),
            ))?;
            let recordings = filter(reference_set(&samples)?);
            let boards: Vec<f32> = get("--boards")
                .map(|s| s.split(',').filter_map(|x| x.parse().ok()).collect())
                .unwrap_or_else(|| vec![0.0, 0.25, 0.5, 0.75, 1.0]);
            let periods: Vec<f64> = get("--periods")
                .map(|s| s.split(',').filter_map(|x| x.parse().ok()).collect())
                .unwrap_or_else(|| {
                    vec![
                        0.0, 0.2, 0.3, 0.35, 0.4, 0.45, 0.5, 0.55, 0.6, 0.7, 0.8, 1.0,
                    ]
                });
            let rises: Vec<f64> = get("--rises")
                .map(|s| s.split(',').filter_map(|x| x.parse().ok()).collect())
                .unwrap_or_else(|| vec![0.5, 1.0, 2.0, 3.0, 5.0, 7.0, 10.0]);
            let keys: Vec<u8> = recordings
                .iter()
                .map(|t| t.midi)
                .filter(|m| roles.get(m).map(String::as_str) == Some("fitted"))
                .collect::<std::collections::BTreeSet<_>>()
                .into_iter()
                .collect();
            let rows = study::parallel(&keys, study::threads(), |&m| -> Result<String, String> {
                let takes: Vec<&Take> = recordings.iter().filter(|t| t.midi == m).collect();
                let targets: Vec<piano_fit::onset::FrontTarget> = takes
                    .iter()
                    .map(|t| piano_fit::onset::front_target(t))
                    .collect::<Result<_, _>>()?;
                let key = tables.key(m).ok_or("no key")?.clone();
                let f0 = if key.arrival.is_empty() {
                    note_instrument_lab::piano_study::nominal_hz(f64::from(m))
                } else {
                    f64::from(key.arrival.f0)
                };
                let mut out = String::new();
                for &b in &boards {
                    let mut k = key.clone();
                    if k.arrival.is_empty() {
                        k.arrival.f0 = f0 as f32;
                        k.arrival.b = 1e-4;
                    }
                    k.arrival.board = b;
                    let mut curve = Vec::new();
                    let mut best = (f64::INFINITY, 0.0, 0.0, 0.0);
                    for &c in &periods {
                        let mut cbest = (f64::INFINITY, 0.0, 0.0);
                        for &r in &rises {
                            k.string_delay_seconds = ((c / f0).min(0.05)) as f32;
                            k.rise_seconds = (r / 1000.0) as f32;
                            let (cost, _, front) = piano_fit::onset::front_distance(
                                &k,
                                piano_fit::fit::REFERENCE_VELOCITY as f32,
                                &targets,
                            );
                            if cost < cbest.0 {
                                cbest = (cost, r, front);
                            }
                        }
                        curve.push(format!("{:.2}", cbest.0));
                        if cbest.0 < best.0 {
                            best = (cbest.0, c, cbest.1, cbest.2);
                        }
                    }
                    out.push_str(&format!(
                        "| {} | {b} | {:.2} | {} | {:.2} | {:.2} | {} |\n",
                        note_instrument_lab::piano_study::note_name(m),
                        best.1,
                        best.2,
                        best.0,
                        best.3,
                        curve.join(" ")
                    ));
                }
                Ok(out)
            });
            println!("| key | board | best periods | rise ms | cost | front | cost by periods {periods:?} |\n|---|---:|---:|---:|---:|---:|---|");
            for r in rows {
                print!("{}", r?);
            }
            Ok(())
        }
        // M5: give baked tables their dampers (the same pass `fit` ends
        // with), measure the key up, and write its listening set.
        "damper" => {
            let input = PathBuf::from(get("--tables").unwrap_or_else(|| usage()));
            let out = PathBuf::from(get("--out").unwrap_or_else(|| usage()));
            let text = std::fs::read_to_string(&input).map_err(|e| e.to_string())?;
            let mut json: serde_json::Value =
                serde_json::from_str(&text).map_err(|e| e.to_string())?;
            let (tables, _) = piano_fit::tables::from_json(&json)?;
            // Roles stay as written (a LOKO file's "loko" too): the dampers
            // are set into each key's entry and nothing else moves.
            let mut keys: Vec<(note_dsp::resonator_piano::Key, piano_fit::fit::Role)> = tables
                .keys()
                .iter()
                .map(|k| (k.clone(), piano_fit::fit::Role::Unrecorded))
                .collect();
            let (report, laws) = piano_fit::damper::apply(&mut keys, tables.reference_velocity());
            let entries = json["keys"].as_array_mut().ok_or("no keys")?;
            for entry in entries.iter_mut() {
                let midi = entry["midi"].as_u64().ok_or("a key without midi")? as u8;
                let (k, _) = keys
                    .iter()
                    .find(|(k, _)| k.midi == midi)
                    .ok_or("lost a key")?;
                if !k.damper.is_empty() {
                    entry["damper"] = piano_fit::tables::damper_json(&k.damper);
                }
            }
            let name = json["name"]
                .as_str()
                .unwrap_or("")
                .replace("(ATTACK", "(M5");
            json["name"] = serde_json::json!(name);
            json["source"]["damper"] = laws;
            piano_fit::tables::from_json(&json)?;
            std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
            std::fs::write(
                out.join("tables.json"),
                serde_json::to_string(&json).unwrap(),
            )
            .map_err(|e| e.to_string())?;
            std::fs::write(out.join("damper.md"), &report).map_err(|e| e.to_string())?;
            println!("{report}");
            Ok(())
        }
        "release" => {
            let (tables, _) = piano_fit::score::read_tables(&PathBuf::from(
                get("--tables").unwrap_or_else(|| usage()),
            ))?;
            let keys = list(get("--keys")).unwrap_or_else(|| {
                vec![
                    21, 24, 30, 33, 36, 42, 45, 48, 54, 60, 66, 72, 78, 84, 88, 89, 90, 96, 102,
                    108,
                ]
            });
            println!("{}", piano_fit::release::scorecard(&tables, &keys));
            Ok(())
        }
        "release-listen" => {
            let (tables, _) = piano_fit::score::read_tables(&PathBuf::from(
                get("--tables").unwrap_or_else(|| usage()),
            ))?;
            let out = PathBuf::from(get("--out").unwrap_or_else(|| usage()));
            let n = piano_fit::release::listening_set(&tables, &out)?;
            println!("{n} phrase pairs in {}", out.display());
            Ok(())
        }
        "cost" => {
            let (tables, _) = piano_fit::score::read_tables(&PathBuf::from(
                get("--tables").unwrap_or_else(|| usage()),
            ))?;
            let costs = piano_fit::score::cost(&tables, 7);
            println!("| key | modes | ns per voice-sample, first 100 ms | over 2 s | 200 ms after a key up at 100 ms |\n|---|---:|---:|---:|---:|");
            for c in &costs {
                println!(
                    "| {} | {} | {:.1} | {:.1} | {:.1} |",
                    note_instrument_lab::piano_study::note_name(c.midi),
                    c.modes,
                    c.ns_onset,
                    c.ns_2s,
                    c.ns_release
                );
            }
            for reg in ["bass", "middle", "treble"] {
                let r: Vec<&piano_fit::score::Cost> = costs
                    .iter()
                    .filter(|c| note_instrument_lab::piano_study::register(c.midi) == reg)
                    .collect();
                let mean = |f: &dyn Fn(&piano_fit::score::Cost) -> f64| {
                    r.iter().map(|c| f(c)).sum::<f64>() / r.len() as f64
                };
                let max = |f: &dyn Fn(&piano_fit::score::Cost) -> f64| {
                    r.iter().map(|c| f(c)).fold(0.0, f64::max)
                };
                println!(
                    "{reg}: modes mean {:.0} max {:.0}; ns/sample first 100 ms mean {:.1} max {:.1}; over 2 s mean {:.1} max {:.1}; after a key up mean {:.1} max {:.1}",
                    mean(&|c| c.modes as f64), max(&|c| c.modes as f64), mean(&|c| c.ns_onset), max(&|c| c.ns_onset), mean(&|c| c.ns_2s), max(&|c| c.ns_2s), mean(&|c| c.ns_release), max(&|c| c.ns_release)
                );
            }
            Ok(())
        }
        "modes" => {
            let out = PathBuf::from(get("--out").unwrap_or_else(|| usage()));
            let analysis = PathBuf::from(get("--analysis").unwrap_or_else(|| usage()));
            let data = piano_fit::measure::read_analysis(&analysis)?;
            let takes = filter(reference_set(&samples)?);
            let started = std::time::Instant::now();
            let pairs: Vec<(&Take, &piano_fit::measure::TakeData)> = takes
                .iter()
                .filter_map(|t| data.iter().find(|d| d.name == t.name).map(|d| (t, d)))
                .collect();
            let fits = study::parallel(&pairs, study::threads(), |(t, d)| {
                piano_fit::modes::fit_take(t, d)
            });
            let fits: Vec<piano_fit::modes::TakeModes> =
                fits.into_iter().collect::<Result<_, _>>()?;
            std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
            let json: Vec<serde_json::Value> = fits.iter().map(|f| f.to_json()).collect();
            std::fs::write(
                out.join("modes.json"),
                serde_json::to_string(&json).unwrap(),
            )
            .map_err(|e| e.to_string())?;
            // How the modes read against the recordings, by register.
            for reg in ["bass", "middle", "treble", "all"] {
                let (mut e, mut l, mut lv) = (Vec::new(), Vec::new(), Vec::new());
                let (mut ts, mut bt, mut paired) = ([0usize; 2], [0usize; 2], 0usize);
                for (f, (_, d)) in fits.iter().zip(&pairs) {
                    if reg != "all" && note_instrument_lab::piano_study::register(f.midi) != reg {
                        continue;
                    }
                    for c in piano_fit::modes::check(f, d) {
                        let t = |s: Option<f64>| s.filter(|v| *v < 0.0).map(|v| -60.0 / v);
                        if let (Some(a), Some(b)) = (t(c.early.0), t(c.early.1)) {
                            e.push((a / b).log2().abs());
                        }
                        if let (Some(a), Some(b)) = (t(c.late.0), t(c.late.1)) {
                            l.push((a.min(999.0) / b.min(999.0)).log2().abs());
                        }
                        if c.level.1 > -105.0 {
                            lv.push((c.level.0 - c.level.1).powi(2));
                        }
                        if c.read.0 && c.read.1 {
                            paired += 1;
                            ts[0] += usize::from(c.two_stage.0);
                            ts[1] += usize::from(c.two_stage.1);
                            bt[0] += usize::from(c.beat.0);
                            bt[1] += usize::from(c.beat.1);
                        }
                    }
                }
                let med = |v: &mut Vec<f64>| {
                    if v.is_empty() {
                        f64::NAN
                    } else {
                        note_instrument_lab::piano_study::median(v)
                    }
                };
                let p = paired.max(1) as f64;
                eprintln!(
                    "{reg}: early {:.2} oct, late {:.2} oct (median); level {:.1} dB RMS; two-stage {:.2} / {:.2}; beat {:.2} / {:.2} (modes / recording, {paired} partials)",
                    med(&mut e), med(&mut l), (lv.iter().sum::<f64>() / lv.len().max(1) as f64).sqrt(),
                    ts[0] as f64 / p, ts[1] as f64 / p, bt[0] as f64 / p, bt[1] as f64 / p
                );
            }
            eprintln!(
                "fitted the modes of {} takes in {:.1} s -> {}",
                fits.len(),
                started.elapsed().as_secs_f64(),
                out.display()
            );
            Ok(())
        }
        "bass" => {
            // BASS.md on tables already baked: what `fit` does last, alone
            // (the same tables as a full fit from the same input).
            let out = PathBuf::from(get("--out").unwrap_or_else(|| usage()));
            let path = PathBuf::from(get("--tables").unwrap_or_else(|| usage()));
            let analysis = PathBuf::from(get("--analysis").unwrap_or_else(|| usage()));
            let takes = piano_fit::measure::read_analysis(&analysis)?;
            let recordings = reference_set(&samples)?;
            let text = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
            let v: serde_json::Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
            let (tables, roles) = piano_fit::tables::from_json(&v)?;
            let role = |name: &str| match name {
                "fitted" => piano_fit::fit::Role::Fitted,
                "held-out" => piano_fit::fit::Role::HeldOut,
                "excluded" => piano_fit::fit::Role::Excluded,
                _ => piano_fit::fit::Role::Unrecorded,
            };
            let mut keys: Vec<(note_dsp::resonator_piano::Key, piano_fit::fit::Role)> = tables
                .keys()
                .iter()
                .map(|k| {
                    let r = roles
                        .iter()
                        .find(|(m, _)| *m == k.midi)
                        .map_or("law", |(_, r)| r.as_str());
                    (k.clone(), role(r))
                })
                .collect();
            let options = piano_fit::bass::Options {
                radiation: get("--radiation").is_none_or(|b| b != "off"),
                longitudinal: get("--longitudinal").is_none_or(|b| b != "off"),
                ring: get("--ring").is_some_and(|b| b == "on"),
            };
            let vref = tables.reference_velocity();
            let bf = piano_fit::bass::fit_and_bake(&mut keys, vref, &takes, &recordings, options)?;
            let name = v["name"]
                .as_str()
                .unwrap_or("Salamander-fitted grand")
                .replace("(M4", "(BASS");
            let t = piano_fit::tables::to_json(&name, f64::from(vref), &keys, v["source"].clone());
            piano_fit::tables::from_json(&t)?;
            std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
            std::fs::write(out.join("tables.json"), serde_json::to_string(&t).unwrap())
                .map_err(|e| e.to_string())?;
            std::fs::write(out.join("bass.md"), &bf.report).map_err(|e| e.to_string())?;
            std::fs::write(
                out.join("bass.json"),
                serde_json::to_string_pretty(&bf.json).unwrap(),
            )
            .map_err(|e| e.to_string())?;
            print!("{}", bf.report);
            Ok(())
        }
        "diagnose" => {
            // BASS.md: what each take holds besides its transverse
            // partials, recording against render.
            let out = PathBuf::from(get("--out").unwrap_or_else(|| usage()));
            let (tables, _) = piano_fit::score::read_tables(&PathBuf::from(
                get("--tables").unwrap_or_else(|| usage()),
            ))?;
            let takes = filter(reference_set(&samples)?);
            let rows = study::parallel(
                &takes,
                study::threads(),
                |t| -> Result<serde_json::Value, String> {
                    use note_instrument_lab::piano_study::{analyze, bass};
                    let rec = Signal::read(&t.path)?;
                    let ren = piano_fit::score::render(
                        &tables,
                        t.midi,
                        t.velocity(),
                        rec.seconds().min(4.0),
                        rec.rate,
                    );
                    let a = analyze::analyze(&rec, f64::from(t.midi));
                    let f0 = a.series.f0;
                    let rec_hz: Vec<f64> = (1..400)
                        .map(|n| a.series.measured_hz(n))
                        .take_while(|&f| f < 20000.0)
                        .collect();
                    let key = tables.key(t.midi).ok_or("no key")?;
                    let mut ren_hz = Vec::new();
                    for p in &key.partials {
                        for m in &p.modes[..usize::from(p.mode_count)] {
                            ren_hz.push(f64::from(p.hz + m.detune_hz));
                        }
                    }
                    let top = key
                        .partials
                        .iter()
                        .map(|p| f64::from(p.hz))
                        .fold(0.0, f64::max);
                    let rec = rec.slice(0, (4.0 * rec.rate) as usize);
                    Ok(serde_json::json!({
                        "take": t.name, "midi": t.midi, "layer": t.layer,
                        "f0": f0, "b": a.series.b, "top_hz": top,
                        "rec_peaks": a.series.peaks.iter().map(|p| serde_json::json!([p.n, p.hz, p.db, p.used])).collect::<Vec<_>>(),
                        "table": key.partials.iter().map(|p| serde_json::json!([p.hz, p.level_db])).collect::<Vec<_>>(),
                        "recording": bass::readings(&rec, &rec_hz, &rec_hz[..rec_hz.len().min(60)], top, f0),
                        "render": bass::readings(&ren, &ren_hz, &key.partials.iter().take(60).map(|p| f64::from(p.hz)).collect::<Vec<_>>(), top, f0),
                    }))
                },
            );
            let rows: Vec<serde_json::Value> = rows.into_iter().collect::<Result<_, _>>()?;
            std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
            std::fs::write(
                out.join("diagnose.json"),
                serde_json::to_string(&rows).unwrap(),
            )
            .map_err(|e| e.to_string())?;
            eprintln!("diagnosed {} takes -> {}", rows.len(), out.display());
            Ok(())
        }
        "listen" => {
            let out = PathBuf::from(get("--out").unwrap_or_else(|| usage()));
            let (tables, roles) = piano_fit::score::read_tables(&PathBuf::from(
                get("--tables").unwrap_or_else(|| usage()),
            ))?;
            let seconds: f64 = get("--seconds").and_then(|s| s.parse().ok()).unwrap_or(4.0);
            let mut takes = filter(reference_set(&samples)?);
            if get("--keys").is_none() && get("--takes").is_none() {
                takes.retain(|t| roles.get(&t.midi).map(String::as_str) == Some("held-out"));
            }
            let n = piano_fit::score::listening_set(&tables, &takes, &out, seconds)?;
            eprintln!("{n} pairs -> {}", out.display());
            let abs = std::fs::canonicalize(&out).unwrap_or(out.clone());
            eprintln!(
                "open tools/piano-listen/index.html?set=file://{} (it plays only when you press a button)",
                abs.display().to_string().replace(' ', "%20")
            );
            Ok(())
        }
        _ => usage(),
    })();
    if let Err(e) = result {
        eprintln!("piano-study: {e}");
        std::process::exit(1);
    }
}
