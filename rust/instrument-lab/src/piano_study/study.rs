//! The whole set: analyse every recording, score a definition against them,
//! and write the tables.
use super::analyze::{analyze, TakeAnalysis};
use super::compare::{compare, Score};
use super::{median, note_name, register, Signal, Take};
use crate::{render_phrase, wav, Definition, Options, Phrase};
use serde_json::{json, Value};
use std::fmt::Write as _;
use std::path::Path;

/// Run `job` over `items` on up to `threads` threads, keeping order.
pub fn parallel<T: Sync, R: Send>(
    items: &[T],
    threads: usize,
    job: impl Fn(&T) -> R + Sync,
) -> Vec<R> {
    let threads = threads.max(1).min(items.len().max(1));
    let next = std::sync::atomic::AtomicUsize::new(0);
    let results: Vec<std::sync::Mutex<Option<R>>> =
        items.iter().map(|_| std::sync::Mutex::new(None)).collect();
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| loop {
                let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                if i >= items.len() {
                    break;
                }
                let r = job(&items[i]);
                *results[i].lock().unwrap() = Some(r);
            });
        }
    });
    results
        .into_iter()
        .map(|m| m.into_inner().unwrap().unwrap())
        .collect()
}

pub fn threads() -> usize {
    std::thread::available_parallelism()
        .map_or(4, |n| n.get())
        .min(8)
}

/// Analyse every take.
pub fn analyze_all(takes: &[Take]) -> Result<Vec<TakeAnalysis>, String> {
    let out = parallel(takes, threads(), |t| -> Result<TakeAnalysis, String> {
        let sig = Signal::read(&t.path)?;
        Ok(analyze(&sig, f64::from(t.midi)))
    });
    out.into_iter().collect()
}

fn n(v: f64, d: usize) -> String {
    if v.is_finite() {
        format!("{v:.d$}")
    } else {
        String::new()
    }
}
fn o(v: Option<f64>, d: usize) -> String {
    v.map_or(String::new(), |v| n(v, d))
}
fn med(v: impl IntoIterator<Item = f64>) -> f64 {
    let v: Vec<f64> = v.into_iter().filter(|x| x.is_finite()).collect();
    median(&v)
}
fn mean(v: impl IntoIterator<Item = f64>) -> f64 {
    let v: Vec<f64> = v.into_iter().filter(|x| x.is_finite()).collect();
    if v.is_empty() {
        f64::NAN
    } else {
        v.iter().sum::<f64>() / v.len() as f64
    }
}

/// Median aftersound T60 over partials 1-6 (two-stage only; infinite
/// aftersounds count as 999 s).
fn after_t60(a: &TakeAnalysis) -> f64 {
    med(a
        .lives
        .iter()
        .take(6)
        .filter_map(|l| l.two_stage)
        .map(|t| t.after_t60().min(999.0)))
}
fn prompt_t60(a: &TakeAnalysis) -> f64 {
    med(a.lives.iter().take(6).map(|l| {
        l.two_stage
            .map(|t| t.prompt_t60())
            .or(l.t60)
            .unwrap_or(f64::NAN)
    }))
}
fn early_t60(a: &TakeAnalysis) -> f64 {
    med(a
        .lives
        .iter()
        .take(6)
        .filter_map(|l| l.early_slope)
        .filter(|s| *s < 0.0)
        .map(|s| -60.0 / s))
}
fn late_t60(a: &TakeAnalysis) -> f64 {
    med(a
        .lives
        .iter()
        .take(6)
        .filter_map(|l| l.late_slope)
        .map(|s| {
            if s < 0.0 {
                (-60.0 / s).min(999.0)
            } else {
                999.0
            }
        }))
}
fn beat_hz(a: &TakeAnalysis) -> f64 {
    med(a.lives.iter().take(12).filter_map(|l| l.beat).map(|b| b.hz))
}
fn beat_depth(a: &TakeAnalysis) -> f64 {
    med(a
        .lives
        .iter()
        .take(12)
        .filter_map(|l| l.beat)
        .map(|b| b.depth_db))
}

/// Write `analysis.json`, `takes.csv`, `partials.csv` and `tables.md`.
pub fn write_analysis(out: &Path, takes: &[Take], all: &[TakeAnalysis]) -> Result<(), String> {
    std::fs::create_dir_all(out).map_err(|e| e.to_string())?;
    let json: Vec<Value> = takes
        .iter()
        .zip(all)
        .map(|(t, a)| {
            let mut v = a.to_json();
            v["name"] = json!(t.name);
            v["layer"] = json!(t.layer);
            v
        })
        .collect();
    std::fs::write(
        out.join("analysis.json"),
        serde_json::to_string(&json).unwrap(),
    )
    .map_err(|e| e.to_string())?;

    let mut csv = String::from(
        "name,midi,note,register,layer,seconds,f0_hz,cents_vs_et,B,partials_found,highest_found,rms_cents,\
peak_dbfs,rms100_dbfs,lufs,rise_ms,centroid_attack_hz,centroid_late_hz,partial_centroid_hz,within40,slope_db_oct,dips,\
p1_t60_s,p1_prompt_t60_s,p1_after_t60_s,prompt_t60_1to6_s,after_t60_1to6_s,two_stage_share,beat_share,beat_hz,beat_depth_db,\
knock_peak_vs_note_db,knock_energy_vs_note_db,knock_ms,knock_centroid_hz,late_floor_vs_note_db,\
balance_db,corr,corr_low,corr_mid,corr_high,corr_late,lag_ms,preroll_dbfs,quietest_dbfs,end_dbfs\n",
    );
    for (t, a) in takes.iter().zip(all) {
        let p1 = a.lives.first();
        let (two, beat, _) = a.shares(12);
        let _ = writeln!(
            csv,
            "{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{}",
            t.name, t.midi, note_name(t.midi), register(t.midi), t.layer, n(a.seconds, 2),
            n(a.series.f0, 3), n(a.series.cents_vs_et, 2), if a.series.b_measured { format!("{:.4e}", a.series.b) } else { String::new() }, a.series.peaks.len(),
            a.series.peaks.iter().map(|p| p.n).max().unwrap_or(0), n(a.series.rms_cents, 2),
            n(a.level.peak_dbfs, 2), n(a.level.rms_100ms_dbfs, 2), o(a.level.lufs, 2), n(a.level.rise_ms, 1),
            n(a.spectrum.centroid_attack_hz, 0), n(a.spectrum.centroid_late_hz, 0), n(a.spectrum.partial_centroid_hz, 0),
            a.spectrum.partials_within_40db, n(a.spectrum.slope_db_per_octave, 2),
            a.spectrum.dips.iter().map(|d| d.to_string()).collect::<Vec<_>>().join(" "),
            o(p1.and_then(|l| l.t60), 2), o(p1.and_then(|l| l.two_stage).map(|t| t.prompt_t60()), 2),
            o(p1.and_then(|l| l.two_stage).map(|t| t.after_t60().min(999.0)), 2),
            n(prompt_t60(a), 2), n(after_t60(a), 2), n(two, 2), n(beat, 2), n(beat_hz(a), 2), n(beat_depth(a), 1),
            n(a.knock.peak_vs_note_db, 1), n(a.knock.energy_vs_note_db, 1), n(a.knock.duration_ms, 0),
            n(a.knock.centroid_hz, 0), n(a.knock.late_floor_vs_note_db, 1),
            n(a.stereo.balance_db, 2), n(a.stereo.correlation, 3), n(a.stereo.correlation_low, 3),
            n(a.stereo.correlation_mid, 3), n(a.stereo.correlation_high, 3), n(a.stereo.correlation_late, 3),
            n(a.stereo.lag_ms, 3), o(a.noise.preroll_dbfs, 1), n(a.noise.quietest_dbfs, 1), n(a.noise.end_dbfs, 1),
        );
    }
    std::fs::write(out.join("takes.csv"), csv).map_err(|e| e.to_string())?;

    let mut pcsv = String::from(
        "name,midi,layer,n,hz,initial_db,peak_s,span_s,t60_s,prompt_t60_s,after_t60_s,knee_s,knee_drop_db,beat_hz,beat_depth_db,wobble_db\n",
    );
    for (t, a) in takes.iter().zip(all) {
        for l in &a.lives {
            let ts = l.two_stage;
            let _ = writeln!(
                pcsv,
                "{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{}",
                t.name,
                t.midi,
                t.layer,
                l.n,
                n(l.hz, 3),
                n(l.initial_db, 2),
                n(l.peak_seconds, 3),
                n(l.span_seconds, 2),
                o(l.t60, 3),
                o(ts.map(|t| t.prompt_t60()), 3),
                o(ts.map(|t| t.after_t60().min(999.0)), 3),
                o(ts.map(|t| t.knee_seconds), 3),
                o(ts.map(|t| t.knee_drop_db), 2),
                o(l.beat.map(|b| b.hz), 3),
                o(l.beat.map(|b| b.depth_db), 2),
                o(l.wobble_db, 2)
            );
        }
    }
    std::fs::write(out.join("partials.csv"), pcsv).map_err(|e| e.to_string())?;
    std::fs::write(out.join("tables.md"), tables(takes, all)).map_err(|e| e.to_string())?;
    Ok(())
}

fn tables(takes: &[Take], all: &[TakeAnalysis]) -> String {
    let mut s = String::new();
    let mut keys: Vec<u8> = takes.iter().map(|t| t.midi).collect();
    keys.dedup();
    let layers: Vec<u8> = {
        let mut l: Vec<u8> = takes.iter().map(|t| t.layer).collect();
        l.sort();
        l.dedup();
        l
    };
    let of = |midi: u8| -> Vec<(&Take, &TakeAnalysis)> {
        takes
            .iter()
            .zip(all)
            .filter(|(t, _)| t.midi == midi)
            .collect()
    };

    s.push_str("## Per key (medians over the velocity layers)\n\n");
    s.push_str("Tuning and B from the series fit; T60s from the partial envelopes: P1 one-line over its readable span; partials 1-6: early (first second), late (from 2 s; 999 = no fall), prompt (two-stage prompt, else one-line), aftersound (two-stage only); shares over partials 1-12 with a decay reading.\n\n");
    s.push_str("| key | f0 cents vs ET | B (in brackets: not measured, under 5 strong partials) | partials found (v15) | rms fit cents | P1 T60 s | early T60 1-6 s | late T60 1-6 s | prompt T60 1-6 s | after T60 1-6 s | two-stage share | beat share | beat Hz | beat depth dB |\n|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|\n");
    for &k in &keys {
        let v = of(k);
        let loud = v.iter().max_by_key(|(t, _)| t.layer).map(|x| x.1);
        let _ = writeln!(
            s,
            "| {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} |",
            note_name(k),
            n(med(v.iter().map(|x| x.1.series.cents_vs_et)), 1),
            {
                let b = med(v
                    .iter()
                    .filter(|x| x.1.series.b_measured)
                    .map(|x| x.1.series.b));
                if b.is_finite() {
                    format!("{b:.2e}")
                } else {
                    format!("({:.1e})", med(v.iter().map(|x| x.1.series.b)))
                }
            },
            loud.map_or(0, |a| a.series.peaks.len()),
            n(med(v.iter().map(|x| x.1.series.rms_cents)), 2),
            n(
                med(v
                    .iter()
                    .map(|x| x.1.lives.first().and_then(|l| l.t60).unwrap_or(f64::NAN))),
                1
            ),
            n(med(v.iter().map(|x| early_t60(x.1))), 1),
            n(med(v.iter().map(|x| late_t60(x.1))), 1),
            n(med(v.iter().map(|x| prompt_t60(x.1))), 1),
            n(med(v.iter().map(|x| after_t60(x.1))), 1),
            n(mean(v.iter().map(|x| x.1.shares(12).0)), 2),
            n(mean(v.iter().map(|x| x.1.shares(12).1)), 2),
            n(med(v.iter().map(|x| beat_hz(x.1))), 2),
            n(med(v.iter().map(|x| beat_depth(x.1))), 1),
        );
    }

    s.push_str("\n## Decay by register and partial (medians over keys and layers)\n\n");
    s.push_str("One-line T60 over the readable span; prompt and aftersound T60 over the partials read as two-stage (aftersound capped at 999 s = no measurable fall); shares over partials with a decay reading.\n\n");
    s.push_str("| register | partials | one-line T60 s | early T60 s | late T60 s | two-stage share | prompt T60 s | after T60 s | knee s | knee drop dB | beat share | beat Hz | beat depth dB | wobble p-p dB |\n|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|\n");
    for reg in ["bass", "middle", "treble"] {
        for &(label, lo, hi) in &[
            ("1", 1usize, 1usize),
            ("2-4", 2, 4),
            ("5-8", 5, 8),
            ("9-16", 9, 16),
            ("17-40", 17, 40),
        ] {
            let lives: Vec<&super::partials::Life> = takes
                .iter()
                .zip(all)
                .filter(|(t, _)| register(t.midi) == reg)
                .flat_map(|(_, a)| {
                    a.lives
                        .iter()
                        .filter(|l| l.n >= lo && l.n <= hi && l.slope.is_some())
                })
                .collect();
            if lives.len() < 4 {
                continue;
            }
            let two: Vec<_> = lives.iter().filter_map(|l| l.two_stage).collect();
            let beats: Vec<_> = lives.iter().filter_map(|l| l.beat).collect();
            let _ = writeln!(
                s,
                "| {reg} | {label} ({}) | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} |",
                lives.len(),
                n(med(lives.iter().filter_map(|l| l.t60).map(|t| t.min(999.0))), 1),
                n(med(lives.iter().filter_map(|l| l.early_slope).filter(|s| *s < 0.0).map(|s| -60.0 / s)), 2),
                n(med(lives.iter().filter_map(|l| l.late_slope).map(|s| if s < 0.0 { (-60.0 / s).min(999.0) } else { 999.0 })), 1),
                n(two.len() as f64 / lives.len() as f64, 2),
                n(med(two.iter().map(|t| t.prompt_t60())), 2),
                n(med(two.iter().map(|t| t.after_t60().min(999.0))), 1),
                n(med(two.iter().map(|t| t.knee_seconds)), 2),
                n(med(two.iter().map(|t| t.knee_drop_db)), 1),
                n(beats.len() as f64 / lives.len() as f64, 2),
                n(med(beats.iter().map(|b| b.hz)), 2),
                n(med(beats.iter().map(|b| b.depth_db)), 1),
                n(med(lives.iter().filter_map(|l| l.wobble_db)), 1),
            );
        }
    }
    s.push_str("\n## Velocity by register (means over the register's keys)\n\n");
    s.push_str("Levels relative to the same key's layer 15. Attack centroid over 0-50 ms; partial centroid from the partials' initial levels; slope of initial partial level against log2 frequency.\n\n");
    s.push_str("| register | layer | level 0-100 ms dB re v15 | LUFS re v15 | attack centroid Hz | partial centroid / f0 | partials within 40 dB | slope dB/oct | rise ms | knock energy re note dB | knock peak re note dB | knock ms (-20 dB) | knock ms (-10 dB) | knock centroid Hz |\n|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|\n");
    for reg in ["bass", "middle", "treble"] {
        for &l in &layers {
            let rows: Vec<(&Take, &TakeAnalysis, &TakeAnalysis)> = takes
                .iter()
                .zip(all)
                .filter(|(t, _)| register(t.midi) == reg && t.layer == l)
                .filter_map(|(t, a)| {
                    let top = takes
                        .iter()
                        .zip(all)
                        .find(|(u, _)| u.midi == t.midi && u.layer == 15)?;
                    Some((t, a, top.1))
                })
                .collect();
            if rows.is_empty() {
                continue;
            }
            let _ =
                writeln!(
                    s,
                    "| {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} |",
                    reg,
                    l,
                    n(
                        mean(
                            rows.iter()
                                .map(|r| r.1.level.rms_100ms_dbfs - r.2.level.rms_100ms_dbfs)
                        ),
                        1
                    ),
                    n(
                        mean(rows.iter().map(|r| r.1.level.lufs.unwrap_or(f64::NAN)
                            - r.2.level.lufs.unwrap_or(f64::NAN))),
                        1
                    ),
                    n(
                        mean(rows.iter().map(|r| r.1.spectrum.centroid_attack_hz)),
                        0
                    ),
                    n(
                        mean(
                            rows.iter()
                                .map(|r| r.1.spectrum.partial_centroid_hz / r.1.series.f0)
                        ),
                        2
                    ),
                    n(
                        mean(
                            rows.iter()
                                .map(|r| r.1.spectrum.partials_within_40db as f64)
                        ),
                        1
                    ),
                    n(
                        mean(rows.iter().map(|r| r.1.spectrum.slope_db_per_octave)),
                        1
                    ),
                    n(mean(rows.iter().map(|r| r.1.level.rise_ms)), 1),
                    n(mean(rows.iter().map(|r| r.1.knock.energy_vs_note_db)), 1),
                    n(mean(rows.iter().map(|r| r.1.knock.peak_vs_note_db)), 1),
                    n(med(rows.iter().map(|r| r.1.knock.duration_ms)), 0),
                    n(med(rows.iter().map(|r| r.1.knock.duration_10db_ms)), 0),
                    n(med(rows.iter().map(|r| r.1.knock.centroid_hz)), 0),
                );
        }
    }

    s.push_str("\n## Velocity and the partials (initial level, layer 15 minus layer 3, dB; mean over the register)\n\n");
    let groups: [(&str, usize, usize); 6] = [
        ("1", 1, 1),
        ("2-4", 2, 4),
        ("5-8", 5, 8),
        ("9-16", 9, 16),
        ("17-24", 17, 24),
        ("25-40", 25, 40),
    ];
    s.push_str("| register |");
    for g in &groups {
        let _ = write!(s, " n {} |", g.0);
    }
    s.push_str("\n|---|");
    for _ in &groups {
        s.push_str("---:|");
    }
    s.push('\n');
    for reg in ["bass", "middle", "treble"] {
        let _ = write!(s, "| {reg} |");
        for &(_, lo, hi) in &groups {
            let mut d = Vec::new();
            for &k in keys.iter().filter(|&&k| register(k) == reg) {
                let v = of(k);
                let (Some(a3), Some(a15)) = (
                    v.iter().find(|x| x.0.layer == 3),
                    v.iter().find(|x| x.0.layer == 15),
                ) else {
                    continue;
                };
                for idx in (lo - 1)..hi {
                    if let (Some(x), Some(y)) = (a3.1.lives.get(idx), a15.1.lives.get(idx)) {
                        if x.initial_db > -120.0 && y.initial_db > -120.0 {
                            d.push(y.initial_db - x.initial_db);
                        }
                    }
                }
            }
            let _ = write!(s, " {} |", n(mean(d), 1));
        }
        s.push('\n');
    }

    s.push_str("\n## Strike-position dips (partials 10 dB or more under their neighbours), per key over all layers\n\n| key | dips (count over layers) |\n|---|---|\n");
    for &k in &keys {
        let mut counts: std::collections::BTreeMap<usize, usize> = Default::default();
        for (_, a) in of(k) {
            for &d in &a.spectrum.dips {
                *counts.entry(d).or_default() += 1;
            }
        }
        let txt: Vec<String> = counts.iter().map(|(d, c)| format!("{d}({c})")).collect();
        let _ = writeln!(s, "| {} | {} |", note_name(k), txt.join(" "));
    }

    s.push_str("\n## Stereo per key (medians over layers, 0-1 s; lag: positive = right later)\n\n| key | balance L-R dB | correlation | < 300 Hz | 0.3-2 kHz | > 2 kHz | 1-3 s | knock lag ms | knock corr at lag |\n|---|---:|---:|---:|---:|---:|---:|---:|---:|\n");
    for &k in &keys {
        let v = of(k);
        let _ = writeln!(
            s,
            "| {} | {} | {} | {} | {} | {} | {} | {} | {} |",
            note_name(k),
            n(med(v.iter().map(|x| x.1.stereo.balance_db)), 1),
            n(med(v.iter().map(|x| x.1.stereo.correlation)), 2),
            n(med(v.iter().map(|x| x.1.stereo.correlation_low)), 2),
            n(med(v.iter().map(|x| x.1.stereo.correlation_mid)), 2),
            n(med(v.iter().map(|x| x.1.stereo.correlation_high)), 2),
            n(med(v.iter().map(|x| x.1.stereo.correlation_late)), 2),
            n(med(v.iter().map(|x| x.1.knock.lag_ms)), 2),
            n(med(v.iter().map(|x| x.1.knock.lag_correlation)), 2),
        );
    }

    s.push_str("\n## Noise and residual floor by register\n\n| register | pre-roll ms (median) | pre-roll dBFS (median) | first 3 ms dBFS (median) | quietest 100 ms dBFS (median) | residual 1-2 s re note peak dB (median) |\n|---|---:|---:|---:|---:|---:|\n");
    for reg in ["bass", "middle", "treble"] {
        let rows: Vec<&TakeAnalysis> = takes
            .iter()
            .zip(all)
            .filter(|(t, _)| register(t.midi) == reg)
            .map(|x| x.1)
            .collect();
        let _ = writeln!(
            s,
            "| {} | {} | {} | {} | {} | {} |",
            reg,
            n(med(rows.iter().map(|a| a.noise.preroll_ms)), 1),
            n(med(rows.iter().filter_map(|a| a.noise.preroll_dbfs)), 1),
            n(med(rows.iter().filter_map(|a| a.noise.first_3ms_dbfs)), 1),
            n(med(rows.iter().map(|a| a.noise.quietest_dbfs)), 1),
            n(med(rows.iter().map(|a| a.knock.late_floor_vs_note_db)), 1),
        );
    }

    s.push_str("\n## Knock octave bands, layer 15 (dBFS, corrected for the subtraction), per key\n\n| key | 31.5 | 63 | 125 | 250 | 500 | 1k | 2k | 4k | 8k | 16k |\n|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|\n");
    for &k in &keys {
        if let Some((_, a)) = of(k).into_iter().find(|x| x.0.layer == 15) {
            let cells: Vec<String> = a.knock.bands_db.iter().map(|v| n(*v, 0)).collect();
            let _ = writeln!(s, "| {} | {} |", note_name(k), cells.join(" | "));
        }
    }
    s
}

/// One scored take.
pub struct Scored {
    pub take: Take,
    pub score: Score,
    pub render: TakeAnalysis,
}

/// Render `definition` at every take's key and velocity (held as long as
/// the recording) and score it against the recording.
pub fn score_set(
    definition: &Definition,
    takes: &[Take],
    references: &[TakeAnalysis],
    options: &Options,
    wavs: Option<&Path>,
) -> Result<Vec<Scored>, String> {
    if let Some(dir) = wavs {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let pairs: Vec<(&Take, &TakeAnalysis)> = takes.iter().zip(references).collect();
    let out = parallel(&pairs, threads(), |(t, xa)| -> Result<Scored, String> {
        let reference = Signal::read(&t.path)?;
        let mut phrase = Phrase::single(f64::from(t.midi), t.velocity(), reference.seconds());
        phrase.tail = 0.5;
        let rendered = render_phrase(definition, &phrase, options)?;
        let sig = Signal::from_audio(&rendered.audio);
        if let Some(dir) = wavs {
            let path = dir.join(format!("{}.wav", t.name));
            std::fs::write(
                &path,
                wav::encode_f32(
                    rendered.audio.rate,
                    &rendered.audio.left,
                    &rendered.audio.right,
                ),
            )
            .map_err(|e| e.to_string())?;
        }
        let (score, ra, _) = compare(&sig, &reference, f64::from(t.midi), Some(xa));
        Ok(Scored {
            take: (*t).clone(),
            score,
            render: ra,
        })
    });
    out.into_iter().collect()
}

/// Score renders made elsewhere (another build, another engine): for every
/// take with a `<dir>/<name>.wav`, compare it with the recording.
pub fn score_wavs(
    dir: &Path,
    takes: &[Take],
    references: &[TakeAnalysis],
) -> Result<Vec<Scored>, String> {
    let pairs: Vec<(&Take, &TakeAnalysis)> = takes
        .iter()
        .zip(references)
        .filter(|(t, _)| dir.join(format!("{}.wav", t.name)).exists())
        .collect();
    let out = parallel(&pairs, threads(), |(t, xa)| -> Result<Scored, String> {
        let reference = Signal::read(&t.path)?;
        let sig = Signal::read(&dir.join(format!("{}.wav", t.name)))?;
        let (score, ra, _) = compare(&sig, &reference, f64::from(t.midi), Some(xa));
        Ok(Scored {
            take: (*t).clone(),
            score,
            render: ra,
        })
    });
    out.into_iter().collect()
}

/// Headline means of a scored set, as (metric, value) rows.
pub fn headline(scored: &[Scored]) -> Vec<(&'static str, f64)> {
    let m = |g: &dyn Fn(&Score) -> f64| mean(scored.iter().map(|x| g(&x.score)));
    let ma = |g: &dyn Fn(&Score) -> f64| mean(scored.iter().map(|x| g(&x.score).abs()));
    vec![
        (
            "loudness error, mean (signed: a fixed gain) dB",
            m(&|s| s.loudness_db.unwrap_or(f64::NAN)),
        ),
        ("loudness error, spread (SD across takes: the shape) dB", {
            let v: Vec<f64> = scored.iter().filter_map(|x| x.score.loudness_db).collect();
            let mu = mean(v.iter().copied());
            (v.iter().map(|x| (x - mu).powi(2)).sum::<f64>() / v.len().max(1) as f64).sqrt()
        }),
        (
            "MR-STFT spectral convergence, attack",
            m(&|s| s.mrstft_sc_attack),
        ),
        (
            "MR-STFT log-magnitude dB, attack",
            m(&|s| s.mrstft_lm_attack_db),
        ),
        ("MR-STFT spectral convergence, 0-6 s", m(&|s| s.mrstft_sc)),
        ("MR-STFT log-magnitude dB, 0-6 s", m(&|s| s.mrstft_lm_db)),
        ("band distance 0-50 ms dB", m(&|s| s.band_attack_db)),
        ("band distance 50-500 ms dB", m(&|s| s.band_early_db)),
        ("band distance 0.5-3 s dB", m(&|s| s.band_late_db)),
        (
            "band distance above the recording's floor 0-50 ms dB",
            m(&|s| s.band_attack_floor_db),
        ),
        (
            "band distance above the recording's floor 50-500 ms dB",
            m(&|s| s.band_early_floor_db),
        ),
        (
            "band distance above the recording's floor 0.5-3 s dB",
            m(&|s| s.band_late_floor_db),
        ),
        ("f0 |cents|", ma(&|s| s.f0_cents)),
        ("B |log2 ratio|", ma(&|s| s.b_log2)),
        (
            "partial frequency |cents| (1-16, median)",
            m(&|s| s.partial_cents),
        ),
        ("partial level RMS dB (1-16)", m(&|s| s.partial_level_db)),
        (
            "partial shape RMS dB (1-16, mean removed)",
            m(&|s| s.partial_shape_db),
        ),
        (
            "early decay |log2 T60 ratio| (1-8, first second, median)",
            m(&|s| s.decay_early_log2),
        ),
        (
            "late decay |log2 T60 ratio| (1-8, from 2 s, median)",
            m(&|s| s.decay_late_log2),
        ),
        ("two-stage share, render", m(&|s| s.two_stage_share.0)),
        ("two-stage share, recording", m(&|s| s.two_stage_share.1)),
        ("beat share, render", m(&|s| s.beat_share.0)),
        ("beat share, recording", m(&|s| s.beat_share.1)),
        (
            "two-stage share, paired partials, render",
            m(&|s| s.two_stage_paired.0),
        ),
        (
            "two-stage share, paired partials, recording",
            m(&|s| s.two_stage_paired.1),
        ),
        (
            "beat share, paired partials, render",
            m(&|s| s.beat_paired.0),
        ),
        (
            "beat share, paired partials, recording",
            m(&|s| s.beat_paired.1),
        ),
        ("rise time |ms| error", ma(&|s| s.rise_ms.0 - s.rise_ms.1)),
        ("attack envelope RMS dB (0-100 ms)", m(&|s| s.attack_env_db)),
        (
            "knock energy re note |dB| error",
            ma(&|s| s.knock_vs_note_db.0 - s.knock_vs_note_db.1),
        ),
        ("knock duration |log2|", ma(&|s| s.knock_duration_log2)),
        ("knock shape RMS dB", m(&|s| s.knock_shape_db)),
        (
            "stereo correlation |error|",
            ma(&|s| s.correlation.0 - s.correlation.1),
        ),
        (
            "stereo balance |dB| error",
            ma(&|s| s.balance_db.0 - s.balance_db.1),
        ),
    ]
}

/// Write `scores.json`, `scores.csv` and `summary.md` for a scored set.
pub fn write_scores(out: &Path, label: &str, scored: &[Scored]) -> Result<(), String> {
    std::fs::create_dir_all(out).map_err(|e| e.to_string())?;
    let json: Vec<Value> = scored
        .iter()
        .map(|x| json!({ "name": x.take.name, "midi": x.take.midi, "layer": x.take.layer, "score": x.score.to_json() }))
        .collect();
    std::fs::write(
        out.join("scores.json"),
        serde_json::to_string_pretty(&json).unwrap(),
    )
    .map_err(|e| e.to_string())?;
    let mut csv = String::from("name,midi,layer,loudness_db,sc_attack,lm_attack_db,sc,lm_db,band_attack_db,band_early_db,band_late_db,f0_cents,b_log2,partial_cents,partial_level_db,partial_shape_db,decay_early_log2,decay_late_log2,rise_render_ms,rise_ref_ms,attack_env_db,knock_render_db,knock_ref_db,knock_duration_log2,knock_shape_db,corr_render,corr_ref,balance_render_db,balance_ref_db,band_attack_floor_db,band_early_floor_db,band_late_floor_db,decay_late_floor_log2,knock_dur10_render_ms,knock_dur10_ref_ms,knock_centroid_render_hz,knock_centroid_ref_hz\n");
    for x in scored {
        let s = &x.score;
        let _ = writeln!(
            csv,
            "{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{}",
            x.take.name, x.take.midi, x.take.layer, o(s.loudness_db, 2), n(s.mrstft_sc_attack, 4), n(s.mrstft_lm_attack_db, 2),
            n(s.mrstft_sc, 4), n(s.mrstft_lm_db, 2), n(s.band_attack_db, 2), n(s.band_early_db, 2), n(s.band_late_db, 2),
            n(s.f0_cents, 2), n(s.b_log2, 3), n(s.partial_cents, 2), n(s.partial_level_db, 2), n(s.partial_shape_db, 2),
            n(s.decay_early_log2, 3), n(s.decay_late_log2, 3), n(s.rise_ms.0, 1), n(s.rise_ms.1, 1), n(s.attack_env_db, 2), n(s.knock_vs_note_db.0, 1),
            n(s.knock_vs_note_db.1, 1), n(s.knock_duration_log2, 2), n(s.knock_shape_db, 2), n(s.correlation.0, 3),
            n(s.correlation.1, 3), n(s.balance_db.0, 2), n(s.balance_db.1, 2),
            n(s.band_attack_floor_db, 2), n(s.band_early_floor_db, 2), n(s.band_late_floor_db, 2),
            n(s.decay_late_floor_log2, 3), n(s.knock_duration_10db_ms.0, 1), n(s.knock_duration_10db_ms.1, 1),
            n(s.knock_centroid_hz.0, 0), n(s.knock_centroid_hz.1, 0)
        );
    }
    std::fs::write(out.join("scores.csv"), csv).map_err(|e| e.to_string())?;
    let mut md = format!(
        "# {label}: {} takes\n\n| metric | mean |\n|---|---:|\n",
        scored.len()
    );
    for (k, v) in headline(scored) {
        let _ = writeln!(md, "| {k} | {} |", n(v, 3));
    }
    md.push_str("\n## By register\n\n| register | SC attack | LM attack dB | SC 0-6 s | LM 0-6 s dB | band 0-50 ms | band 50-500 ms | band 0.5-3 s | B log2 | partial shape dB | early decay log2 | late decay log2 | knock re note err dB |\n|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|\n");
    for reg in ["bass", "middle", "treble"] {
        let r: Vec<&Scored> = scored
            .iter()
            .filter(|x| register(x.take.midi) == reg)
            .collect();
        if r.is_empty() {
            continue;
        }
        let m = |g: &dyn Fn(&Score) -> f64| n(mean(r.iter().map(|x| g(&x.score))), 3);
        let _ = writeln!(
            md,
            "| {reg} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} |",
            m(&|s| s.mrstft_sc_attack),
            m(&|s| s.mrstft_lm_attack_db),
            m(&|s| s.mrstft_sc),
            m(&|s| s.mrstft_lm_db),
            m(&|s| s.band_attack_db),
            m(&|s| s.band_early_db),
            m(&|s| s.band_late_db),
            m(&|s| s.b_log2.abs()),
            m(&|s| s.partial_shape_db),
            m(&|s| s.decay_early_log2),
            m(&|s| s.decay_late_log2),
            m(&|s| (s.knock_vs_note_db.0 - s.knock_vs_note_db.1).abs())
        );
    }
    std::fs::write(out.join("summary.md"), md).map_err(|e| e.to_string())?;
    Ok(())
}
