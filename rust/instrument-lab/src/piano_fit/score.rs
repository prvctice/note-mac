//! Render the resonator voice from tables, score it with `piano-study`'s
//! own comparison, and write the scorecard (held-out against fitted
//! keys, per register), plus the blind A/B/X listening set.
use super::tables;
use crate::piano_study::compare::compare;
use crate::piano_study::study::{parallel, threads, Scored};
use crate::piano_study::{analyze::TakeAnalysis, onset, register, Signal, Take};
use note_dsp::resonator_piano::{Tables, Voice};
use serde_json::json;
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;

/// Silence before the strike, seconds (the comparison reads 20 ms before
/// each onset).
pub const LEAD_IN: f64 = 0.02;
const BLOCK: usize = 128;

/// Render `midi` at `velocity` for `seconds` at 48 kHz: the key's image, or the mono voice in both channels when it has none.
pub fn render(tables: &Tables, midi: u8, velocity: f64, seconds: f64, rate: f64) -> Signal {
    let len = (seconds * rate) as usize;
    let lead = (LEAD_IN * rate) as usize;
    let mut left = vec![0.0f32; len];
    let mut right = vec![0.0f32; len];
    let mut voice = Voice::new(rate as f32).expect("rate");
    if voice.start(tables, midi, velocity as f32) && lead < len {
        for (l, r) in left[lead..]
            .chunks_mut(BLOCK)
            .zip(right[lead..].chunks_mut(BLOCK))
        {
            voice.render_add_stereo(l, r);
            if !voice.is_active() {
                break;
            }
        }
    }
    Signal {
        rate,
        left: left.iter().map(|&v| f64::from(v)).collect(),
        right: right.iter().map(|&v| f64::from(v)).collect(),
    }
}

fn write_wav(path: &Path, sig: &Signal) -> Result<(), String> {
    let l: Vec<f32> = sig.left.iter().map(|&v| v as f32).collect();
    let r: Vec<f32> = sig.right.iter().map(|&v| v as f32).collect();
    std::fs::write(path, crate::wav::encode_f32(sig.rate as u32, &l, &r)).map_err(|e| e.to_string())
}

/// Render every take as `<dir>/<take>.wav` (what `score-wavs` reads).
pub fn render_set(tables: &Tables, takes: &[Take], dir: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let out = parallel(takes, threads(), |t| -> Result<(), String> {
        let reference = Signal::read(&t.path)?;
        let sig = render(
            tables,
            t.midi,
            t.velocity(),
            reference.seconds(),
            reference.rate,
        );
        write_wav(&dir.join(format!("{}.wav", t.name)), &sig)
    });
    out.into_iter().collect()
}

/// Render and score every take in-process.
pub fn score_set(
    tables: &Tables,
    takes: &[Take],
    refs: &[TakeAnalysis],
    wavs: Option<&Path>,
) -> Result<Vec<Scored>, String> {
    if let Some(d) = wavs {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    let pairs: Vec<(&Take, &TakeAnalysis)> = takes.iter().zip(refs).collect();
    let out = parallel(&pairs, threads(), |(t, xa)| -> Result<Scored, String> {
        let reference = Signal::read(&t.path)?;
        let sig = render(
            tables,
            t.midi,
            t.velocity(),
            reference.seconds(),
            reference.rate,
        );
        if let Some(d) = wavs {
            write_wav(&d.join(format!("{}.wav", t.name)), &sig)?;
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

fn mean(v: impl Iterator<Item = f64>) -> f64 {
    let (mut s, mut n) = (0.0, 0.0);
    for x in v.filter(|x| x.is_finite()) {
        s += x;
        n += 1.0;
    }
    if n > 0.0 {
        s / n
    } else {
        f64::NAN
    }
}

/// The base metrics of a group of scored takes.
pub struct Card {
    pub takes: usize,
    pub f0_cents: f64,
    pub f0_within_1: (usize, usize),
    pub b_log2: f64,
    pub b_within_10: (usize, usize),
    pub early: f64,
    pub late: f64,
    pub two_stage: (f64, f64),
    pub two_stage_err: f64,
    pub two_stage_own: (f64, f64),
    pub beat: (f64, f64),
    pub beat_err: f64,
    pub beat_own: (f64, f64),
    pub band_attack: f64,
    pub band_early: f64,
    pub band_late: f64,
    pub floor_attack: f64,
    pub floor_early: f64,
    pub floor_late: f64,
    pub partial_level: f64,
    pub partial_shape: f64,
    pub rise_err: f64,
    pub loudness_spread: f64,
    pub sc: f64,
    pub lm: f64,
    /// The knock's metrics (columns beside the base ones).
    pub late_floor: f64,
    pub knock_level_err: f64,
    pub knock_level: (f64, f64),
    pub knock_shape: f64,
    pub knock_dur10: (f64, f64),
    pub knock_centroid: (f64, f64),
    /// The image's metrics, in their own table: balance and correlation (0-1 s,
    /// broadband) errors; the image's correlation and balance errors
    /// (windows by bands) and weighted correlation (render, rec); the
    /// knock's lag error and lags, its correlation at lag and its balance.
    pub balance_err: f64,
    pub balance: (f64, f64),
    pub correlation_err: f64,
    pub correlation: (f64, f64),
    pub image_corr_err: f64,
    pub image_balance_err: f64,
    pub image_corr: (f64, f64),
    pub knock_lag_err: f64,
    pub knock_lag: (f64, f64),
    pub knock_lag_corr: (f64, f64),
    pub knock_balance_err: f64,
}

pub fn card(group: &[&Scored]) -> Card {
    let s = |g: &dyn Fn(&Scored) -> f64| mean(group.iter().map(|x| g(x)));
    let b: Vec<f64> = group
        .iter()
        .map(|x| x.score.b_log2)
        .filter(|v| v.is_finite())
        .collect();
    let f0: Vec<f64> = group
        .iter()
        .map(|x| x.score.f0_cents)
        .filter(|v| v.is_finite())
        .collect();
    let loud: Vec<f64> = group.iter().filter_map(|x| x.score.loudness_db).collect();
    let mu = mean(loud.iter().copied());
    Card {
        takes: group.len(),
        f0_cents: mean(f0.iter().map(|v| v.abs())),
        f0_within_1: (f0.iter().filter(|v| v.abs() < 1.0).count(), f0.len()),
        b_log2: mean(b.iter().map(|v| v.abs())),
        b_within_10: (
            b.iter().filter(|v| (v.exp2() - 1.0).abs() <= 0.10).count(),
            b.len(),
        ),
        early: s(&|x| x.score.decay_early_log2),
        late: s(&|x| x.score.decay_late_log2),
        two_stage: (
            s(&|x| x.score.two_stage_paired.0),
            s(&|x| x.score.two_stage_paired.1),
        ),
        two_stage_err: s(&|x| (x.score.two_stage_paired.0 - x.score.two_stage_paired.1).abs()),
        two_stage_own: (
            s(&|x| x.score.two_stage_share.0),
            s(&|x| x.score.two_stage_share.1),
        ),
        beat: (s(&|x| x.score.beat_paired.0), s(&|x| x.score.beat_paired.1)),
        beat_err: s(&|x| (x.score.beat_paired.0 - x.score.beat_paired.1).abs()),
        beat_own: (s(&|x| x.score.beat_share.0), s(&|x| x.score.beat_share.1)),
        band_attack: s(&|x| x.score.band_attack_db),
        band_early: s(&|x| x.score.band_early_db),
        band_late: s(&|x| x.score.band_late_db),
        floor_attack: s(&|x| x.score.band_attack_floor_db),
        floor_early: s(&|x| x.score.band_early_floor_db),
        floor_late: s(&|x| x.score.band_late_floor_db),
        partial_level: s(&|x| x.score.partial_level_db),
        partial_shape: s(&|x| x.score.partial_shape_db),
        rise_err: s(&|x| (x.score.rise_ms.0 - x.score.rise_ms.1).abs()),
        loudness_spread: if loud.len() > 1 {
            (loud.iter().map(|v| (v - mu).powi(2)).sum::<f64>() / loud.len() as f64).sqrt()
        } else {
            f64::NAN
        },
        sc: s(&|x| x.score.mrstft_sc),
        lm: s(&|x| x.score.mrstft_lm_db),
        late_floor: s(&|x| x.score.decay_late_floor_log2),
        knock_level_err: s(&|x| (x.score.knock_vs_note_db.0 - x.score.knock_vs_note_db.1).abs()),
        knock_level: (
            s(&|x| x.score.knock_vs_note_db.0),
            s(&|x| x.score.knock_vs_note_db.1),
        ),
        knock_shape: s(&|x| x.score.knock_shape_db),
        knock_dur10: (
            s(&|x| x.score.knock_duration_10db_ms.0),
            s(&|x| x.score.knock_duration_10db_ms.1),
        ),
        knock_centroid: (
            s(&|x| x.score.knock_centroid_hz.0),
            s(&|x| x.score.knock_centroid_hz.1),
        ),
        balance_err: s(&|x| (x.score.balance_db.0 - x.score.balance_db.1).abs()),
        balance: (s(&|x| x.score.balance_db.0), s(&|x| x.score.balance_db.1)),
        correlation_err: s(&|x| (x.score.correlation.0 - x.score.correlation.1).abs()),
        correlation: (s(&|x| x.score.correlation.0), s(&|x| x.score.correlation.1)),
        image_corr_err: s(&|x| x.score.image_correlation_error),
        image_balance_err: s(&|x| x.score.image_balance_error_db),
        image_corr: (
            s(&|x| x.score.image_correlation.0),
            s(&|x| x.score.image_correlation.1),
        ),
        knock_lag_err: s(&|x| (x.score.knock_lag_ms.0 - x.score.knock_lag_ms.1).abs()),
        knock_lag: (
            s(&|x| x.score.knock_lag_ms.0),
            s(&|x| x.score.knock_lag_ms.1),
        ),
        knock_lag_corr: (
            s(&|x| x.score.knock_lag_correlation.0),
            s(&|x| x.score.knock_lag_correlation.1),
        ),
        knock_balance_err: s(&|x| (x.score.knock_balance_db.0 - x.score.knock_balance_db.1).abs()),
    }
}

/// The scorecard's image table: the image, per (role, register).
pub fn image_card(scored: &[Scored], roles: &BTreeMap<u8, String>) -> String {
    let mut md = String::from("\n## M4: the image\n\nTargets (held-out keys): correlation error < 0.15; balance error < 1 dB. The correlation error is the image's: zero-lag correlation per time window (0-50 ms, 50-500 ms, 0.5-3 s) and octave band, mean |render - rec| over the bands within 40 dB of the recording's strongest, weighted by the recording's power, averaged over the windows. The balance error is the left-minus-right level over 0-1 s (broadband). Beside them: the 0-1 s broadband correlation; the image's balance error by window and band; the knock per channel: its lag over +-3 ms (positive: right later), its correlation there, and its left-minus-right level.\n\n");
    md.push_str("| keys | register | takes | correlation err (image) | image correlation, render / rec | balance err dB (0-1 s) | balance dB, render / rec | correlation err (0-1 s broadband) | correlation, render / rec | image balance err dB | knock lag err ms | knock lag ms, render / rec | knock corr at lag, render / rec | knock balance err dB |\n|---|---|---:|---:|---|---:|---|---:|---|---:|---:|---|---|---:|\n");
    for role in ["held-out", "loko", "fitted", "excluded"] {
        for reg in ["bass", "middle", "treble", "all"] {
            let group: Vec<&Scored> = scored
                .iter()
                .filter(|x| roles.get(&x.take.midi).map(String::as_str) == Some(role))
                .filter(|x| reg == "all" || register(x.take.midi) == reg)
                .collect();
            if group.is_empty() {
                continue;
            }
            let c = card(&group);
            let _ = writeln!(
                md,
                "| {role} | {reg} | {} | {:.3} | {:.2} / {:.2} | {:.2} | {:.1} / {:.1} | {:.3} | {:.2} / {:.2} | {:.2} | {:.2} | {:.2} / {:.2} | {:.2} / {:.2} | {:.2} |",
                c.takes, c.image_corr_err, c.image_corr.0, c.image_corr.1, c.balance_err, c.balance.0, c.balance.1,
                c.correlation_err, c.correlation.0, c.correlation.1, c.image_balance_err, c.knock_lag_err,
                c.knock_lag.0, c.knock_lag.1, c.knock_lag_corr.0, c.knock_lag_corr.1, c.knock_balance_err
            );
        }
    }
    md
}

/// The bass table (after the image's): the longitudinal motion's phantoms and the
/// low end, per (role, register).
pub fn bass_card(scored: &[Scored], roles: &BTreeMap<u8, String>) -> String {
    let mut md = String::from("\n## BASS: the phantoms and the low end\n\nOver 50-550 ms from the onset (a Blackman-Harris window, the transverse partials masked): the peaks off the partials above 300 Hz (the longitudinal motion's phantoms), their power re the window's total (floored at -80 dB), mean |render - rec| dB, and their power-weighted center; the steady level of the partials under 100 Hz, render (level-matched) minus recording, mean and mean |error|; the energy off the partials in the 31.5 and 63 Hz octave bands, the same. Loud is layer 15, soft layer 3.\n\n");
    md.push_str("| keys | register | takes | phantom err dB | phantoms dB re note, render / rec | loud: render / rec | soft: render / rec | phantom center Hz, render / rec | low partials dB, mean (abs) | low ring dB, mean (abs) |\n|---|---|---:|---:|---|---|---|---|---|---|\n");
    let mean_of = |v: Vec<f64>| -> f64 {
        let v: Vec<f64> = v.into_iter().filter(|x| x.is_finite()).collect();
        if v.is_empty() {
            f64::NAN
        } else {
            v.iter().sum::<f64>() / v.len() as f64
        }
    };
    for role in ["held-out", "loko", "fitted", "excluded"] {
        for reg in ["bass", "middle", "treble", "all"] {
            let group: Vec<&Scored> = scored
                .iter()
                .filter(|x| roles.get(&x.take.midi).map(String::as_str) == Some(role))
                .filter(|x| reg == "all" || register(x.take.midi) == reg)
                .collect();
            if group.is_empty() {
                continue;
            }
            let m = |f: &dyn Fn(&Scored) -> f64| mean_of(group.iter().map(|x| f(x)).collect());
            let layer = |l: u8, f: &dyn Fn(&Scored) -> f64| {
                mean_of(
                    group
                        .iter()
                        .filter(|x| x.take.layer == l)
                        .map(|x| f(x))
                        .collect(),
                )
            };
            let geo = |f: &dyn Fn(&Scored) -> f64| m(&|x| f(x).log2()).exp2();
            let _ = writeln!(
                md,
                "| {role} | {reg} | {} | {:.1} | {:.1} / {:.1} | {:.1} / {:.1} | {:.1} / {:.1} | {:.0} / {:.0} | {:+.1} ({:.1}) | {:+.1} ({:.1}) |",
                group.len(),
                m(&|x| (x.score.phantom_db.0 - x.score.phantom_db.1).abs()),
                m(&|x| x.score.phantom_db.0),
                m(&|x| x.score.phantom_db.1),
                layer(15, &|x| x.score.phantom_db.0),
                layer(15, &|x| x.score.phantom_db.1),
                layer(3, &|x| x.score.phantom_db.0),
                layer(3, &|x| x.score.phantom_db.1),
                geo(&|x| x.score.phantom_hz.0),
                geo(&|x| x.score.phantom_hz.1),
                m(&|x| x.score.low_partial_db),
                m(&|x| x.score.low_partial_db.abs()),
                m(&|x| x.score.low_ring_db),
                m(&|x| x.score.low_ring_db.abs()),
            );
        }
    }
    md
}

/// The bass columns per take: `bass.csv`.
pub fn bass_csv(scored: &[Scored]) -> String {
    let mut csv = String::from("name,midi,layer,phantom_render_db,phantom_ref_db,phantom_render_hz,phantom_ref_hz,low_partial_db,low_ring_db\n");
    for x in scored {
        let s = &x.score;
        let _ = writeln!(
            csv,
            "{},{},{},{:.1},{:.1},{:.0},{:.0},{:.1},{:.1}",
            x.take.name,
            x.take.midi,
            x.take.layer,
            s.phantom_db.0,
            s.phantom_db.1,
            s.phantom_hz.0,
            s.phantom_hz.1,
            s.low_partial_db,
            s.low_ring_db
        );
    }
    csv
}

/// The arrival table (after the bass one): how the note arrives, per (role,
/// register). See [`crate::piano_study::arrival`].
pub fn attack_card(scored: &[Scored], roles: &BTreeMap<u8, String>) -> String {
    let mut md = String::from("\n## ATTACK: how the note arrives\n\nOn both channels' mean power, from 40 ms before the onset: main is the first 1 ms frame at -10 dB re the loudest over 300 ms; build is main minus the first frame at -30 dB (ms); the band leads are when the 1, 2, 4 and 8 kHz octaves first reach 6 dB under their own loudest (main -25..+40 ms, 2.7 ms Hann frames every 0.5 ms), minus main, ms (negative: ahead of the body), and their error is the mean |render - rec| over the four; the lead-in is the 7 ms before main against the 8 ms from main, under 500 Hz and over 2 kHz, dB; the crest is peak over RMS at 40 Hz-6 kHz, main +20..+120 ms, dB; the shape is how three bands (under 500 Hz, 500 Hz-2 kHz, over 2 kHz) grow from the first sound (the first frame at -30 dB), 1 ms envelopes over 70 ms from 5 ms before it, dB re the take's loudest, floored at -50, RMS render - rec. Errors are mean |render - rec|.\n\n");
    md.push_str("| keys | register | takes | build ms, render / rec (err) | band leads ms 1/2/4/8 kHz, render | rec | band lead err ms | lead-in under 500 Hz dB, render / rec (err) | lead-in over 2 kHz dB, render / rec (err) | crest dB, render / rec (err) | shape from the first sound, dB |\n|---|---|---:|---|---|---|---:|---|---|---|---:|\n");
    let mean_of = |v: Vec<f64>| -> f64 {
        let v: Vec<f64> = v.into_iter().filter(|x| x.is_finite()).collect();
        if v.is_empty() {
            f64::NAN
        } else {
            v.iter().sum::<f64>() / v.len() as f64
        }
    };
    for role in ["held-out", "loko", "fitted", "excluded"] {
        for reg in ["bass", "middle", "treble", "all"] {
            let group: Vec<&Scored> = scored
                .iter()
                .filter(|x| roles.get(&x.take.midi).map(String::as_str) == Some(role))
                .filter(|x| reg == "all" || register(x.take.midi) == reg)
                .collect();
            if group.is_empty() {
                continue;
            }
            let m = |f: &dyn Fn(&Scored) -> f64| mean_of(group.iter().map(|x| f(x)).collect());
            let err = |x: &Scored| {
                crate::piano_study::arrival::errors(&x.score.front.0, &x.score.front.1)
            };
            let leads = |side: usize| {
                (0..4)
                    .map(|j| {
                        format!(
                            "{:.1}",
                            m(&|x: &Scored| if side == 0 {
                                x.score.front.0.band_lead_ms[j]
                            } else {
                                x.score.front.1.band_lead_ms[j]
                            })
                        )
                    })
                    .collect::<Vec<_>>()
                    .join(" / ")
            };
            let _ = writeln!(
                md,
                "| {role} | {reg} | {} | {:.1} / {:.1} ({:.1}) | {} | {} | {:.1} | {:.1} / {:.1} ({:.1}) | {:.1} / {:.1} ({:.1}) | {:.1} / {:.1} ({:.1}) | {:.2} |",
                group.len(),
                m(&|x| x.score.front.0.build_ms),
                m(&|x| x.score.front.1.build_ms),
                m(&|x| err(x).0),
                leads(0),
                leads(1),
                m(&|x| err(x).1),
                m(&|x| x.score.front.0.lead_low_db),
                m(&|x| x.score.front.1.lead_low_db),
                m(&|x| err(x).2),
                m(&|x| x.score.front.0.lead_high_db),
                m(&|x| x.score.front.1.lead_high_db),
                m(&|x| err(x).3),
                m(&|x| x.score.front.0.crest_db),
                m(&|x| x.score.front.1.crest_db),
                m(&|x| (x.score.front.0.crest_db - x.score.front.1.crest_db).abs()),
                m(&|x| x.score.shape_db),
            );
        }
    }
    md
}

/// The arrival columns per take: `attack.csv`.
pub fn attack_csv(scored: &[Scored]) -> String {
    let mut csv = String::from("name,midi,layer,build_render_ms,build_ref_ms,lead1k_render_ms,lead2k_render_ms,lead4k_render_ms,lead8k_render_ms,lead1k_ref_ms,lead2k_ref_ms,lead4k_ref_ms,lead8k_ref_ms,leadin_low_render_db,leadin_low_ref_db,leadin_high_render_db,leadin_high_ref_db,crest_render_db,crest_ref_db,shape_db\n");
    for x in scored {
        let (a, b) = (&x.score.front.0, &x.score.front.1);
        let _ = writeln!(
            csv,
            "{},{},{},{:.0},{:.0},{:.1},{:.1},{:.1},{:.1},{:.1},{:.1},{:.1},{:.1},{:.1},{:.1},{:.1},{:.1},{:.2},{:.2},{:.2}",
            x.take.name,
            x.take.midi,
            x.take.layer,
            a.build_ms,
            b.build_ms,
            a.band_lead_ms[0],
            a.band_lead_ms[1],
            a.band_lead_ms[2],
            a.band_lead_ms[3],
            b.band_lead_ms[0],
            b.band_lead_ms[1],
            b.band_lead_ms[2],
            b.band_lead_ms[3],
            a.lead_low_db,
            b.lead_low_db,
            a.lead_high_db,
            b.lead_high_db,
            a.crest_db,
            b.crest_db,
            x.score.shape_db
        );
    }
    csv
}

/// The scorecard: one row per (role, register) and per role overall.
pub fn scorecard(label: &str, scored: &[Scored], roles: &BTreeMap<u8, String>) -> String {
    let mut md = format!("# {label}: scorecard ({} takes)\n\n", scored.len());
    md.push_str("Targets (held-out keys). M1: pitch < 1 cent (revised in M2: within the piano's own key-to-key scatter on held-out keys, < 1 cent on fitted keys); B within 10 %; decay error < 0.3 oct; two-stage and beat shares within 0.1 of the recording; band distance 50-500 ms and 0.5-3 s < 4 dB. M2: partial level error < 3 dB; loudness spread < 1 dB; band distance < 3 dB everywhere after 50 ms. M3: rise error < 3 ms; knock level and shape < 2 dB; band distance 0-50 ms < 3 dB.\n\nM3 columns (last six): the late decay read above the recording's floor (the recording's partial 20 dB over its own floor, the render over the same span); the knock's energy against the note over 100 ms, render / rec (mean |error|); its shape (octave bands, mean removed); its time to fall 10 dB and its centroid, render / rec.\n\n");
    md.push_str("| keys | register | takes | pitch abs cents (< 1 cent) | B abs log2 (within 10 %) | early decay oct | late decay oct | two-stage share, paired: render / rec (mean abs err); own | beat share, paired: render / rec (mean abs err); own | band 0-50 / 50-500 / 500-3000 ms dB | above the recording's floor, same | partial level dB | partial shape dB | rise err ms | loudness spread dB | MR-STFT SC / LM dB | late decay above floor oct | knock level dB, render / rec (err) | knock shape dB | knock -10 dB ms, render / rec | knock centroid Hz, render / rec |\n|---|---|---:|---|---|---:|---:|---|---|---|---|---:|---:|---:|---:|---|---:|---|---:|---|---|\n");
    for role in ["held-out", "loko", "fitted", "excluded"] {
        for reg in ["bass", "middle", "treble", "all"] {
            let group: Vec<&Scored> = scored
                .iter()
                .filter(|x| roles.get(&x.take.midi).map(String::as_str) == Some(role))
                .filter(|x| reg == "all" || register(x.take.midi) == reg)
                .collect();
            if group.is_empty() {
                continue;
            }
            let c = card(&group);
            let _ = writeln!(
                md,
                "| {role} | {reg} | {} | {:.2} ({}/{}) | {:.3} ({}/{}) | {:.2} | {:.2} | {:.2} / {:.2} ({:.2}); {:.2} / {:.2} | {:.2} / {:.2} ({:.2}); {:.2} / {:.2} | {:.1} / {:.1} / {:.1} | {:.1} / {:.1} / {:.1} | {:.1} | {:.1} | {:.1} | {:.1} | {:.3} / {:.1} | {:.2} | {:.1} / {:.1} ({:.1}) | {:.1} | {:.0} / {:.0} | {:.0} / {:.0} |",
                c.takes, c.f0_cents, c.f0_within_1.0, c.f0_within_1.1, c.b_log2, c.b_within_10.0, c.b_within_10.1,
                c.early, c.late, c.two_stage.0, c.two_stage.1, c.two_stage_err, c.two_stage_own.0, c.two_stage_own.1,
                c.beat.0, c.beat.1, c.beat_err, c.beat_own.0, c.beat_own.1,
                c.band_attack, c.band_early, c.band_late, c.floor_attack, c.floor_early, c.floor_late, c.partial_level, c.partial_shape, c.rise_err, c.loudness_spread, c.sc, c.lm,
                c.late_floor, c.knock_level.0, c.knock_level.1, c.knock_level_err, c.knock_shape, c.knock_dur10.0, c.knock_dur10.1, c.knock_centroid.0, c.knock_centroid.1
            );
        }
    }
    md
}

/// Per take and partial (1-12), the recording's and the render's readings,
/// side by side: `partials.csv`.
pub fn partials_csv(
    scored: &[Scored],
    refs: &[TakeAnalysis],
    roles: &BTreeMap<u8, String>,
) -> String {
    let mut csv = String::from("take,role,n,rec_db,ren_db,rec_early_t60,ren_early_t60,rec_late_t60,ren_late_t60,rec_two_stage,ren_two_stage,rec_knee_s,ren_knee_s,rec_beat_hz,ren_beat_hz,rec_beat_db,ren_beat_db\n");
    let t60 = |s: Option<f64>| {
        s.filter(|v| *v < 0.0)
            .map_or(String::new(), |v| format!("{:.2}", -60.0 / v))
    };
    for (x, xa) in scored.iter().zip(refs) {
        let gain = x.score.gain_applied_db;
        for n in 0..12 {
            let (Some(a), Some(b)) = (xa.lives.get(n), x.render.lives.get(n)) else {
                continue;
            };
            let _ = writeln!(
                csv,
                "{},{},{},{:.1},{:.1},{},{},{},{},{},{},{},{},{},{},{},{}",
                x.take.name,
                roles.get(&x.take.midi).map_or("", String::as_str),
                n + 1,
                a.initial_db,
                b.initial_db + gain,
                t60(a.early_slope),
                t60(b.early_slope),
                t60(a.late_slope),
                t60(b.late_slope),
                u8::from(a.two_stage.is_some()),
                u8::from(b.two_stage.is_some()),
                a.two_stage
                    .map_or(String::new(), |t| format!("{:.2}", t.knee_seconds)),
                b.two_stage
                    .map_or(String::new(), |t| format!("{:.2}", t.knee_seconds)),
                a.beat.map_or(String::new(), |t| format!("{:.2}", t.hz)),
                b.beat.map_or(String::new(), |t| format!("{:.2}", t.hz)),
                a.beat
                    .map_or(String::new(), |t| format!("{:.1}", t.depth_db)),
                b.beat
                    .map_or(String::new(), |t| format!("{:.1}", t.depth_db)),
            );
        }
    }
    csv
}

/// The roles written in the tables, by key.
pub fn roles_of(list: &[(u8, String)]) -> BTreeMap<u8, String> {
    list.iter().cloned().collect()
}

/// Write the blind A/B/X set: for each chosen take, the recording and the
/// render, from 20 ms before the onset, `seconds` long with a 0.3 s fade,
/// the render level-matched to the recording over the first second
/// (equal power), as 32-bit float WAVs, and `manifest.js` (sets
/// `window.PIANO_LISTEN`) for `tools/piano-listen/index.html`.
pub fn listening_set(
    tables: &Tables,
    takes: &[Take],
    out: &Path,
    seconds: f64,
) -> Result<usize, String> {
    let audio = out.join("audio");
    std::fs::create_dir_all(&audio).map_err(|e| e.to_string())?;
    let items = parallel(takes, threads(), |t| -> Result<serde_json::Value, String> {
        let rec = Signal::read(&t.path)?;
        let ren = render(tables, t.midi, t.velocity(), rec.seconds(), rec.rate);
        let rate = rec.rate;
        let cut = |s: &Signal| -> Signal {
            let o = onset(s);
            let from = o.saturating_sub((0.02 * rate) as usize);
            let mut c = s.slice(from, from + (seconds * rate) as usize);
            let fade = (0.3 * rate) as usize;
            let len = c.len();
            for i in 0..fade.min(len) {
                let g = i as f64 / fade as f64;
                c.left[len - 1 - i] *= g;
                c.right[len - 1 - i] *= g;
            }
            c
        };
        let a = cut(&rec);
        let mut b = cut(&ren);
        let sec = (rate as usize).min(a.len()).min(b.len());
        let gain = (a.power(0, sec) / b.power(0, sec).max(1e-30)).sqrt();
        b = b.scaled(gain);
        // Neither may clip: scale both down together if needed.
        let peak = a
            .left
            .iter()
            .chain(&a.right)
            .chain(&b.left)
            .chain(&b.right)
            .fold(0.0f64, |m, v| m.max(v.abs()));
        let trim = if peak > 0.98 { 0.98 / peak } else { 1.0 };
        let (a, b) = (a.scaled(trim), b.scaled(trim));
        write_wav(&audio.join(format!("{}-recording.wav", t.name)), &a)?;
        write_wav(&audio.join(format!("{}-engine.wav", t.name)), &b)?;
        Ok(json!({
            "id": t.name, "key": crate::piano_study::note_name(t.midi), "midi": t.midi, "layer": t.layer,
            "register": register(t.midi),
            "dynamic": match t.layer { 0..=5 => "soft", 6..=12 => "medium", _ => "loud" },
            "recording": format!("audio/{}-recording.wav", t.name),
            "engine": format!("audio/{}-engine.wav", t.name),
            "engine_gain_db": crate::piano_study::r(20.0 * gain.log10(), 2),
        }))
    });
    let items: Vec<serde_json::Value> = items.into_iter().collect::<Result<_, _>>()?;
    let manifest = json!({
        "format": "note.piano-listen/1",
        "seconds": seconds,
        "items": items,
    });
    std::fs::write(
        out.join("manifest.js"),
        format!(
            "window.PIANO_LISTEN = {};\n",
            serde_json::to_string_pretty(&manifest).unwrap()
        ),
    )
    .map_err(|e| e.to_string())?;
    Ok(items.len())
}

/// What one voice costs, per key: modes at the strike, and nanoseconds per
/// voice-sample over the first 100 ms (all modes live) and over 2 s
/// (modes culled as they fall under the floor), best of `rounds`, in
/// 128-frame blocks at 48 kHz, `velocity` 0.6875, both channels (a key
/// without an image costs what the mono voice did, plus a copy).
pub struct Cost {
    pub midi: u8,
    pub modes: usize,
    pub ns_onset: f64,
    pub ns_2s: f64,
    /// Over the 200 ms after a key up 100 ms into the note (the
    /// strings landing under the felt, the strike's knock still ringing
    /// and the thump on top).
    pub ns_release: f64,
}

pub fn cost(tables: &Tables, rounds: usize) -> Vec<Cost> {
    let rate = 48000.0f32;
    let mut out = Vec::new();
    let mut block = [0.0f32; 128];
    let mut other = [0.0f32; 128];
    let mut sink = 0.0f32;
    for key in tables.keys() {
        let mut best_on = f64::INFINITY;
        let mut best_all = f64::INFINITY;
        let mut best_up = f64::INFINITY;
        for _ in 0..rounds {
            let mut v = Voice::new(rate).unwrap();
            v.start(tables, key.midi, 0.6875);
            let blocks_on = (0.1 * 48000.0 / 128.0) as usize;
            let blocks_all = (2.0 * 48000.0 / 128.0) as usize;
            let t0 = std::time::Instant::now();
            let mut on = 0.0;
            for b in 0..blocks_all {
                block.fill(0.0);
                other.fill(0.0);
                // Both channels, as the voice plays.
                v.render_add_stereo(&mut block, &mut other);
                sink += block[0] + other[0];
                if b + 1 == blocks_on {
                    on = t0.elapsed().as_secs_f64();
                }
            }
            let all = t0.elapsed().as_secs_f64();
            best_on = best_on.min(on / (blocks_on * 128) as f64 * 1e9);
            best_all = best_all.min(all / (blocks_all * 128) as f64 * 1e9);
            // A staccato note: the key up 100 ms in, timed over the next
            // 200 ms.
            let mut v = Voice::new(rate).unwrap();
            v.start(tables, key.midi, 0.6875);
            for _ in 0..blocks_on {
                block.fill(0.0);
                other.fill(0.0);
                v.render_add_stereo(&mut block, &mut other);
            }
            let t0 = std::time::Instant::now();
            v.release(0.2);
            let blocks_up = 2 * blocks_on;
            for _ in 0..blocks_up {
                block.fill(0.0);
                other.fill(0.0);
                v.render_add_stereo(&mut block, &mut other);
                sink += block[0] + other[0];
            }
            let up = t0.elapsed().as_secs_f64();
            best_up = best_up.min(up / (blocks_up * 128) as f64 * 1e9);
        }
        out.push(Cost {
            midi: key.midi,
            modes: tables.mode_count(key.midi),
            ns_onset: best_on,
            ns_2s: best_all,
            ns_release: best_up,
        });
    }
    std::hint::black_box(sink);
    out
}

/// Read tables from a path (a convenience for the binary).
pub fn read_tables(path: &Path) -> Result<(Tables, BTreeMap<u8, String>), String> {
    let (t, roles) = tables::read(path)?;
    Ok((t, roles_of(&roles)))
}
