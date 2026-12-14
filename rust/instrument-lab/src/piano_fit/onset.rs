//! When the strings start (M3).
//!
//! The hammer's knock reaches the board at once, through the action and
//! the frame. The string's sound does not: the hammer launches a wave at
//! the strike point, about an eighth of the string from the agraffe, and
//! the board hears the string only when that wave reaches the bridge, the
//! other seven eighths away. With a wave speed of `2 L f0` that is about
//! `0.44 / f0`: 16 ms at A0, 2 ms at A3. The recordings show it: in the
//! bass the first 10 ms or so are the knock alone.
//!
//! So each key's strings (and their body ring) start `delay` after the
//! strike and rise over a raised-cosine `ramp`. Both are fitted per fitted
//! key by synthesis, the knock included: on a grid, the pair whose renders
//! of the key's four layers read the recordings' attack best, as `compare`
//! reads it (the 1 ms envelope over the first 100 ms, dB re its peak, RMS
//! of the difference, and the 10-90 % rise). Laws over the keyboard (the
//! delay in periods of f0, the ramp in log2 seconds) give every other key
//! its own.
//!
//! **The arrival (ATTACK.md).** In the bass that single delay and ramp
//! made the strings switch on: every partial at once, the board's thump at
//! the strike. The recordings arrive in order: a light, bright lead-in (the
//! stiff string's fastest waves and the noise of the strike), the lows
//! swelling, then the body with the fundamental's wave. So up to B2 each
//! key carries an [`note_dsp::resonator_piano::Arrival`]: its modes arrive
//! at their group delays, each rising on its own, and the board's drive is
//! split between the lead-in and the fundamental's arrival. One law for
//! the bass ([`fit_and_set_arrival`]), chosen on how three bands grow from
//! the first sound and on the front
//! ([`crate::piano_study::arrival`]); the bass knock is then retuned to it.
use super::fit::{Role, KEY_RANGE};
use super::law::{Obs, Surface};
use crate::piano_study::analyze::attack;
use crate::piano_study::{onset, Signal, Take};
use note_dsp::resonator_piano::{Key, Tables, Voice};
use std::collections::BTreeMap;
use std::fmt::Write as _;

/// The grids: delay (ms) and ramp (ms).
pub const DELAYS_MS: [f64; 12] = [
    0.0, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 8.0, 10.0, 12.0, 15.0, 18.0,
];
pub const RAMPS_MS: [f64; 11] = [0.5, 1.0, 2.0, 3.0, 5.0, 7.0, 10.0, 14.0, 20.0, 28.0, 40.0];
/// How a rise error weighs against the envelope's: ms per dB.
pub const RISE_MS_PER_DB: f64 = 2.0;

/// One recording's attack: velocity, rise (ms), 1 ms envelope (dB).
#[derive(Clone, Debug)]
pub struct Target {
    pub velocity: f64,
    pub rise: f64,
    pub env: Vec<f64>,
}

pub fn target(take: &Take) -> Result<Target, String> {
    let sig = Signal::read(&take.path)?;
    let (rise, env) = attack(&sig, onset(&sig));
    Ok(Target {
        velocity: take.velocity(),
        rise,
        env,
    })
}

/// How far a render of `key` reads from `targets`: the mean over them of
/// the envelope's RMS dB difference (each floored at -60 dB, as `compare`
/// floors it) plus the rise error over [`RISE_MS_PER_DB`]; and the mean
/// |rise error|, ms.
fn distance(key: &Key, reference_velocity: f32, targets: &[Target]) -> (f64, f64) {
    let tables = Tables::new(reference_velocity, vec![key.clone()]).expect("one key");
    let rate = 48000.0;
    let (mut cost, mut rise) = (0.0, 0.0);
    for t in targets {
        let sig = render(&tables, key.midi, t.velocity, rate);
        let (r, env) = attack(&sig, onset(&sig));
        let d: f64 = env
            .iter()
            .zip(&t.env)
            .map(|(a, b)| (a.max(-60.0) - b.max(-60.0)).powi(2))
            .sum::<f64>()
            / env.len() as f64;
        cost += d.sqrt() + (r - t.rise).abs() / RISE_MS_PER_DB;
        rise += (r - t.rise).abs();
    }
    let n = targets.len().max(1) as f64;
    (cost / n, rise / n)
}

/// 0.2 s of `midi` at `velocity` after a 20 ms lead-in (enough for the
/// analysis' onset and its first 100 ms), in both channels (the key's
/// image, M4, or mono in both).
fn render(tables: &Tables, midi: u8, velocity: f64, rate: f64) -> Signal {
    let len = (0.2 * rate) as usize;
    let lead = (super::score::LEAD_IN * rate) as usize;
    let mut left = vec![0.0f32; len];
    let mut right = vec![0.0f32; len];
    let mut voice = Voice::new(rate as f32).expect("rate");
    if voice.start(tables, midi, velocity as f32) {
        for (l, r) in left[lead..]
            .chunks_mut(128)
            .zip(right[lead..].chunks_mut(128))
        {
            voice.render_add_stereo(l, r);
        }
    }
    Signal {
        rate,
        left: left.iter().map(|&v| f64::from(v)).collect(),
        right: right.iter().map(|&v| f64::from(v)).collect(),
    }
}

/// A key's fitted onset: delay and ramp (s), and how it reads.
#[derive(Clone, Copy, Debug)]
pub struct KeyOnset {
    pub delay: f64,
    pub ramp: f64,
    pub cost: f64,
    pub rise_err: f64,
}

/// The grid search for one key.
pub fn fit_key(key: &Key, reference_velocity: f32, targets: &[Target]) -> KeyOnset {
    let mut best: Option<KeyOnset> = None;
    let mut k = key.clone();
    for &d in &DELAYS_MS {
        for &r in &RAMPS_MS {
            k.string_delay_seconds = (d / 1000.0) as f32;
            k.rise_seconds = (r / 1000.0) as f32;
            let (cost, rise_err) = distance(&k, reference_velocity, targets);
            if best.is_none_or(|b| cost < b.cost) {
                best = Some(KeyOnset {
                    delay: d / 1000.0,
                    ramp: r / 1000.0,
                    cost,
                    rise_err,
                });
            }
        }
    }
    best.expect("a grid")
}

/// The onset laws: the delay in periods of the key's nominal f0, and log2
/// of the ramp (s), over the fitted keys.
pub struct OnsetLaws {
    pub periods: Surface,
    pub ramp: Surface,
    pub fits: [super::law::Fit; 2],
}

fn f0(midi: u8) -> f64 {
    crate::piano_study::nominal_hz(f64::from(midi))
}

impl OnsetLaws {
    pub fn at(&self, midi: u8) -> (f64, f64) {
        let k = f64::from(midi);
        (
            (self.periods.eval(k, 0.0).max(0.0) / f0(midi)).clamp(0.0, 0.05),
            self.ramp.eval(k, 0.0).exp2().clamp(0.0005, 0.2),
        )
    }
}

pub fn fit_laws(keys: &BTreeMap<u8, KeyOnset>) -> Option<OnsetLaws> {
    let obs = |g: &dyn Fn(u8, &KeyOnset) -> f64| -> Vec<Obs> {
        keys.iter()
            .map(|(&k, o)| Obs {
                key: f64::from(k),
                x: 0.0,
                y: g(k, o),
                w: 1.0,
            })
            .collect()
    };
    let (periods, f1) = Surface::fit(&obs(&|k, o| o.delay * f0(k)), KEY_RANGE, (0.0, 6.6), 7, 1)?;
    let (ramp, f2) = Surface::fit(&obs(&|_, o| o.ramp.log2()), KEY_RANGE, (0.0, 6.6), 7, 1)?;
    Some(OnsetLaws {
        periods,
        ramp,
        fits: [f1, f2],
    })
}

/// Fit every fitted key's onset against its recordings (with each key's
/// knock as baked in `keys`), the laws, and set every key's delay and
/// ramp: fitted keys their own, the rest the laws'. Returns the report.
pub fn fit_and_set(
    keys: &mut [(Key, Role)],
    reference_velocity: f32,
    recordings: &[Take],
) -> Result<String, String> {
    let fitted: Vec<(Key, Vec<&Take>)> = keys
        .iter()
        .filter(|(_, r)| *r == Role::Fitted)
        .map(|(k, _)| {
            (
                k.clone(),
                recordings.iter().filter(|t| t.midi == k.midi).collect(),
            )
        })
        .collect();
    let fits = crate::piano_study::study::parallel(
        &fitted,
        crate::piano_study::study::threads(),
        |(k, takes)| -> Result<(u8, KeyOnset), String> {
            let targets: Vec<Target> = takes.iter().map(|t| target(t)).collect::<Result<_, _>>()?;
            Ok((k.midi, fit_key(k, reference_velocity, &targets)))
        },
    );
    let own: BTreeMap<u8, KeyOnset> = fits.into_iter().collect::<Result<_, _>>()?;
    let laws = fit_laws(&own).ok_or("no onset laws")?;
    for (k, _) in keys.iter_mut() {
        let (d, r) = match own.get(&k.midi) {
            Some(o) => (o.delay, o.ramp),
            None => laws.at(k.midi),
        };
        k.string_delay_seconds = d as f32;
        k.rise_seconds = r as f32;
    }
    let mut md = String::from("## When the strings start (M3)\n\nPer fitted key, the string delay and ramp whose renders (knock included) read the recordings' attack best (1 ms envelope over 100 ms and the 10-90 % rise); laws in key for the delay in periods of f0 and log2 of the ramp.\n\n");
    let _ = writeln!(
        md,
        "| law | fitted RMS | CV RMS |\n|---|---:|---:|\n| delay, periods of f0 | {:.3} | {:.3} |\n| log2 ramp, s | {:.3} | {:.3} |\n",
        laws.fits[0].rms, laws.fits[0].cv_rms, laws.fits[1].rms, laws.fits[1].cv_rms
    );
    md.push_str("| key | delay ms | periods | ramp ms | envelope + rise cost | rise err ms |\n|---|---:|---:|---:|---:|---:|\n");
    for (k, o) in &own {
        let _ = writeln!(
            md,
            "| {} | {:.1} | {:.2} | {:.1} | {:.2} | {:.1} |",
            crate::piano_study::note_name(*k),
            o.delay * 1000.0,
            o.delay * f0(*k),
            o.ramp * 1000.0,
            o.cost,
            o.rise_err
        );
    }
    Ok(md)
}

/// How the front's errors weigh against the envelope's dB: ms per unit
/// (build and band leads) and dB per unit (the lead-in, each band).
pub const FRONT_MS: f64 = 2.0;
pub const LEAD_IN_DB: f64 = 3.0;
/// The lead-in is read no lower than this (dB re the body): under it, a
/// render's silence and a recording's room read alike.
pub const LEAD_IN_FLOOR_DB: f64 = -40.0;

/// One recording's attack, its front and its shape.
#[derive(Clone, Debug)]
pub struct FrontTarget {
    pub attack: Target,
    pub front: crate::piano_study::arrival::Front,
    pub shape: crate::piano_study::arrival::Shape,
}

pub fn front_target(take: &Take) -> Result<FrontTarget, String> {
    let sig = Signal::read(&take.path)?;
    let (rise, env) = attack(&sig, onset(&sig));
    Ok(FrontTarget {
        attack: Target {
            velocity: take.velocity(),
            rise,
            env,
        },
        front: crate::piano_study::arrival::read(&sig),
        shape: crate::piano_study::arrival::shape(&sig),
    })
}

/// The front's cost of a render against a recording: |build| and the mean
/// |band lead| over [`FRONT_MS`], the lead-in's two bands (floored at
/// [`LEAD_IN_FLOOR_DB`]) over [`LEAD_IN_DB`].
pub fn front_cost(
    render: &crate::piano_study::arrival::Front,
    rec: &crate::piano_study::arrival::Front,
) -> f64 {
    let fl = |v: f64| v.max(LEAD_IN_FLOOR_DB);
    let leads: Vec<f64> = render
        .band_lead_ms
        .iter()
        .zip(&rec.band_lead_ms)
        .filter(|(a, b)| a.is_finite() && b.is_finite())
        .map(|(a, b)| (a - b).abs())
        .collect();
    let lead = if leads.is_empty() {
        0.0
    } else {
        leads.iter().sum::<f64>() / leads.len() as f64
    };
    let build = (render.build_ms - rec.build_ms).abs();
    let low = (fl(render.lead_low_db) - fl(rec.lead_low_db)).abs();
    let high = (fl(render.lead_high_db) - fl(rec.lead_high_db)).abs();
    let v = (build + lead) / FRONT_MS + (low + high) / LEAD_IN_DB;
    if v.is_finite() {
        v
    } else {
        0.0
    }
}

/// 0.42 s of `midi` (the front reads 300 ms from 40 ms before the onset).
fn render_long(tables: &Tables, midi: u8, velocity: f64, rate: f64) -> Signal {
    let len = (0.42 * rate) as usize;
    let lead = (super::score::LEAD_IN * rate) as usize;
    let mut left = vec![0.0f32; len];
    let mut right = vec![0.0f32; len];
    let mut voice = Voice::new(rate as f32).expect("rate");
    if voice.start(tables, midi, velocity as f32) {
        for (l, r) in left[lead..]
            .chunks_mut(128)
            .zip(right[lead..].chunks_mut(128))
        {
            voice.render_add_stereo(l, r);
        }
    }
    Signal {
        rate,
        left: left.iter().map(|&v| f64::from(v)).collect(),
        right: right.iter().map(|&v| f64::from(v)).collect(),
    }
}

/// How a render of `key` reads against `targets` with the front: the
/// three bands' growth from the first sound (RMS dB,
/// [`crate::piano_study::arrival::shape`]) plus the front's cost
/// ([`front_cost`]), the mean over them; with the mean |rise error| (ms,
/// reported, not fitted: in the bass it picks between near-equal peaks)
/// and the mean front cost.
pub fn front_distance(
    key: &Key,
    reference_velocity: f32,
    targets: &[FrontTarget],
) -> (f64, f64, f64) {
    let tables = Tables::new(reference_velocity, vec![key.clone()]).expect("one key");
    let rate = 48000.0;
    let (mut cost, mut rise, mut front) = (0.0, 0.0, 0.0);
    for t in targets {
        let sig = render_long(&tables, key.midi, t.attack.velocity, rate);
        let (r, _) = attack(&sig, onset(&sig));
        let fc = front_cost(&crate::piano_study::arrival::read(&sig), &t.front);
        let sd = crate::piano_study::arrival::shape_distance(
            &crate::piano_study::arrival::shape(&sig),
            &t.shape,
        );
        cost += if sd.is_finite() { sd } else { 0.0 } + fc;
        rise += (r - t.attack.rise).abs();
        front += fc;
    }
    let n = targets.len().max(1) as f64;
    (cost / n, rise / n, front / n)
}

/// The arrival's laws (ATTACK.md), one for the whole bass: the
/// fundamental's delay is `scale` times the flexible string's wave travel
/// from the hammer to the bridge, `(1 - 1 / R) / (2 f0)` with `R` the
/// strike ratio's law; the board takes `board` of its drive over the
/// lead-in and the rest as the hammer's pulse with the fundamental; every
/// mode rises over `rise` seconds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ArrivalLaw {
    pub scale: f64,
    pub board: f64,
    pub rise: f64,
}

/// The grids the law is chosen on. The scale is held near the flexible
/// string's travel (the prior): the low partials travel at the flexible
/// string's speed and only the strike ratio's law is uncertain; a later
/// fundamental would be a slower wave than the string carries.
pub const ARRIVAL_SCALES: [f64; 5] = [0.8, 0.9, 1.0, 1.1, 1.2];
pub const ARRIVAL_BOARDS: [f64; 6] = [0.0, 0.1, 0.2, 0.35, 0.5, 1.0];
pub const ARRIVAL_RISES_MS: [f64; 7] = [0.5, 1.0, 2.0, 3.0, 5.0, 7.0, 10.0];
/// The arrival plays on keys up to B2 (the bass, where the wave's travel
/// is 3.6-16 ms); above, M3's delay and ramp stay.
pub const ARRIVAL_TOP: u8 = 47;

fn law_grid() -> Vec<ArrivalLaw> {
    let mut g = Vec::new();
    for &scale in &ARRIVAL_SCALES {
        for &board in &ARRIVAL_BOARDS {
            for &r in &ARRIVAL_RISES_MS {
                g.push(ArrivalLaw {
                    scale,
                    board,
                    rise: r / 1000.0,
                });
            }
        }
    }
    g
}

/// Set `key`'s arrival from the law (its strings `f0`, `b`, strike ratio
/// `ratio`).
pub fn apply_arrival(key: &mut Key, law: &ArrivalLaw, f0: f64, b: f64, ratio: f64) {
    let travel = (1.0 - 1.0 / ratio.max(2.0)) / (2.0 * f0.max(1.0));
    key.string_delay_seconds = (law.scale * travel).clamp(0.0, 0.05) as f32;
    key.rise_seconds = law.rise as f32;
    key.arrival = note_dsp::resonator_piano::Arrival {
        f0: f0 as f32,
        b: b as f32,
        board: law.board as f32,
    };
}

/// Rounds of the law's choice and the bass knock's retune, alternated.
pub const ARRIVAL_ROUNDS: usize = 2;
/// Rounds of the knock's retune in each.
pub const RETUNE_ROUNDS: usize = 3;
/// The kernel widths (semitones) a law key's knock correction may take
/// from the fitted bass keys', chosen by leaving each fitted key out.
pub const RETUNE_WIDTHS: [f64; 5] = [2.0, 4.0, 8.0, 16.0, 32.0];

/// Fit the arrival's law on the fitted bass keys against their recordings,
/// and retune the bass's knock to it; set both on every key up to
/// [`ARRIVAL_TOP`], fitted and law keys alike. Keys above keep their M3
/// onset and knock. Returns the report and the law (`laws.json`).
///
/// The law is the grid point whose renders read best summed over the
/// fitted bass keys (the envelope and the front, [`front_distance`]), with
/// leave-one-key-out; one key's own optimum is mostly noise (the readings
/// step between near-equal choices). The knock (M3) was calibrated with
/// every board mode struck at the strike, where the analysis' knock window
/// (from 5 ms before the onset) weighs it least; struck mostly with the
/// fundamental it reads hotter. So the bass knock is read again (the
/// analysis' octave bands, fitted takes) and each fitted key's modes and
/// bands move by the recording-minus-render difference in their octave
/// (0.7 of it, at most 6 dB a round), law keys by the fitted keys'
/// differences under a Gaussian kernel in key, its width chosen by
/// leaving each fitted key out. Law and retune alternate.
pub fn fit_and_set_arrival(
    keys: &mut [(Key, Role)],
    reference_velocity: f32,
    recordings: &[Take],
    strings: &(dyn Fn(u8) -> (f64, f64) + Sync),
    ratio: &(dyn Fn(u8) -> f64 + Sync),
) -> Result<(String, serde_json::Value), String> {
    let fitted: Vec<(u8, Vec<&Take>)> = keys
        .iter()
        .filter(|(k, r)| *r == Role::Fitted && k.midi <= ARRIVAL_TOP)
        .map(|(k, _)| {
            (
                k.midi,
                recordings.iter().filter(|t| t.midi == k.midi).collect(),
            )
        })
        .collect();
    let targets: Vec<(u8, Vec<FrontTarget>)> = {
        let t = crate::piano_study::study::parallel(
            &fitted,
            crate::piano_study::study::threads(),
            |(m, takes)| -> Result<(u8, Vec<FrontTarget>), String> {
                Ok((
                    *m,
                    takes
                        .iter()
                        .map(|t| front_target(t))
                        .collect::<Result<_, _>>()?,
                ))
            },
        );
        t.into_iter().collect::<Result<_, _>>()?
    };
    let key_of = |keys: &[(Key, Role)], m: u8| -> Key {
        keys.iter()
            .find(|(k, _)| k.midi == m)
            .expect("key")
            .0
            .clone()
    };
    // M3's onset, as baked, for the report.
    let m3: Vec<f64> = targets
        .iter()
        .map(|(m, t)| front_distance(&key_of(keys, *m), reference_velocity, t).0)
        .collect();
    let takes: Vec<&Take> = fitted.iter().flat_map(|(_, t)| t.iter().copied()).collect();
    let refs = crate::piano_study::study::parallel(
        &takes,
        crate::piano_study::study::threads(),
        |t| -> Result<Vec<f64>, String> {
            let sig = Signal::read(&t.path)?;
            Ok(
                crate::piano_study::analyze::analyze(&sig, f64::from(t.midi))
                    .knock
                    .bands_db,
            )
        },
    );
    let refs: Vec<Vec<f64>> = refs.into_iter().collect::<Result<_, _>>()?;
    let mut md = format!("## How the strings arrive (ATTACK)\n\nThe bass (A0-B2): each string mode arrives at its group delay's share of the fundamental's delay (high partials first), the body ring with the fundamental; the board's modes take `board` of their drive over the lead-in (one raised cosine from the strike to the fundamental's arrival) and the rest as the hammer's pulse with the fundamental; the knock's noise bands start at the strike; every mode rises over `rise`. The fundamental's delay is `scale` times the wave's travel from the hammer to the bridge, `(1 - 1 / R) / (2 f0)` (R the strike ratio's law). One law for the bass, chosen on a grid ({} points) by the summed cost over the fitted bass keys' renders (the three bands' 1 ms envelopes over 70 ms from the first sound, dB RMS, plus the front: build and band leads at {FRONT_MS} ms per unit, the lead-in's two bands at {LEAD_IN_DB} dB per unit), then the bass knock retuned to it; {ARRIVAL_ROUNDS} rounds. Above B2, M3's delay, ramp and knock. Run last, on the tables as baked (knock, image, bass).\n\n", law_grid().len());
    let mut json = serde_json::Value::Null;
    for round in 0..ARRIVAL_ROUNDS {
        let (law, section, j) = choose_law(keys, reference_velocity, &targets, &m3, strings, ratio);
        for (k, _) in keys.iter_mut() {
            if k.midi <= ARRIVAL_TOP {
                let (f0, b) = strings(k.midi);
                let r = ratio(k.midi);
                apply_arrival(k, &law, f0, b, r);
            }
        }
        let line = retune_knock(keys, reference_velocity, &takes, &refs)?;
        let _ = writeln!(
            md,
            "### Round {}\n\n{section}\nThe bass knock retuned: {line}\n",
            round + 1
        );
        json = j;
    }
    Ok((md, json))
}

/// The arrival's law on `keys` as they are: the grid's costs, the choice,
/// leave-one-key-out, and the report.
fn choose_law(
    keys: &[(Key, Role)],
    reference_velocity: f32,
    targets: &[(u8, Vec<FrontTarget>)],
    m3: &[f64],
    strings: &(dyn Fn(u8) -> (f64, f64) + Sync),
    ratio: &(dyn Fn(u8) -> f64 + Sync),
) -> (ArrivalLaw, String, serde_json::Value) {
    let grid = law_grid();
    let bass: Vec<(Key, &Vec<FrontTarget>)> = targets
        .iter()
        .map(|(m, t)| {
            (
                keys.iter()
                    .find(|(k, _)| k.midi == *m)
                    .expect("key")
                    .0
                    .clone(),
                t,
            )
        })
        .collect();
    let jobs: Vec<(usize, usize)> = (0..bass.len())
        .flat_map(|k| (0..grid.len()).map(move |g| (k, g)))
        .collect();
    let costs = crate::piano_study::study::parallel(
        &jobs,
        crate::piano_study::study::threads(),
        |&(k, g)| {
            let (key, targets) = &bass[k];
            let mut key = key.clone();
            let (f0, b) = strings(key.midi);
            let r = ratio(key.midi);
            apply_arrival(&mut key, &grid[g], f0, b, r);
            front_distance(&key, reference_velocity, targets)
        },
    );
    // cost[k][g]
    let mut cost = vec![vec![(0.0, 0.0, 0.0); grid.len()]; bass.len()];
    for (&(k, g), c) in jobs.iter().zip(costs) {
        cost[k][g] = c;
    }
    let best_of = |skip: Option<usize>| -> usize {
        (0..grid.len())
            .min_by(|&a, &b| {
                let sum = |g: usize| {
                    (0..bass.len())
                        .filter(|&k| Some(k) != skip)
                        .map(|k| cost[k][g].0)
                        .sum::<f64>()
                };
                sum(a).total_cmp(&sum(b))
            })
            .unwrap_or(0)
    };
    let chosen = best_of(None);
    let law = grid[chosen];
    let mut md = String::new();
    let _ = writeln!(
        md,
        "Chosen: scale {:.2}, board {:.2}, rise {:.1} ms.\n",
        law.scale,
        law.board,
        law.rise * 1000.0
    );
    // The landscape: the mean cost over the keys, at each value of one
    // parameter, the others at their best.
    let n_keys = bass.len().max(1) as f64;
    let mean = |g: usize| (0..bass.len()).map(|k| cost[k][g].0).sum::<f64>() / n_keys;
    let profile = |name: &str, values: &[f64], of: &dyn Fn(&ArrivalLaw) -> f64, unit: f64| {
        let cells: Vec<String> = values
            .iter()
            .map(|&v| {
                let best = (0..grid.len())
                    .filter(|&g| (of(&grid[g]) - v).abs() < 1e-9)
                    .map(mean)
                    .fold(f64::INFINITY, f64::min);
                format!("{:.4}: {best:.2}", v * unit)
            })
            .collect();
        format!("- {name}: {}\n", cells.join(", "))
    };
    md.push_str("Mean cost over the fitted bass keys at each value, the others at their best:\n\n");
    md.push_str(&profile("scale", &ARRIVAL_SCALES, &|l| l.scale, 1.0));
    md.push_str(&profile(
        "board share over the lead-in",
        &ARRIVAL_BOARDS,
        &|l| l.board,
        1.0,
    ));
    let rises_s: Vec<f64> = ARRIVAL_RISES_MS.iter().map(|r| r / 1000.0).collect();
    md.push_str(&profile("rise ms", &rises_s, &|l| l.rise, 1000.0));
    md.push('\n');
    md.push_str("| key | delay ms (law) | cost, law | cost, leave this key out | own best: scale / board / rise ms | own best cost | cost, M3 onset | front cost, law |\n|---|---:|---:|---:|---|---:|---:|---:|\n");
    let (mut fit_sum, mut cv_sum, mut own_sum) = (0.0, 0.0, 0.0);
    for (k, (key, _)) in bass.iter().enumerate() {
        let cv = best_of(Some(k));
        let own = (0..grid.len())
            .min_by(|&a, &b| cost[k][a].0.total_cmp(&cost[k][b].0))
            .unwrap_or(0);
        let m3_cost = m3[k];
        let (f0, _) = strings(key.midi);
        let travel = (1.0 - 1.0 / ratio(key.midi).max(2.0)) / (2.0 * f0);
        fit_sum += cost[k][chosen].0;
        cv_sum += cost[k][cv].0;
        own_sum += cost[k][own].0;
        let _ = writeln!(
            md,
            "| {} | {:.1} | {:.2} | {:.2} | {:.1} / {:.2} / {:.1} | {:.2} | {:.2} | {:.2} |",
            crate::piano_study::note_name(key.midi),
            law.scale * travel * 1000.0,
            cost[k][chosen].0,
            cost[k][cv].0,
            grid[own].scale,
            grid[own].board,
            grid[own].rise * 1000.0,
            cost[k][own].0,
            m3_cost,
            cost[k][chosen].2
        );
    }
    let n = bass.len().max(1) as f64;
    let _ = writeln!(
        md,
        "\nMean cost: the law {:.2}, leave-one-key-out {:.2}, each key's own best {:.2}.\n",
        fit_sum / n,
        cv_sum / n,
        own_sum / n
    );
    let json = serde_json::json!({
        "scale": law.scale, "board": law.board, "rise_s": law.rise, "top_midi": ARRIVAL_TOP,
        "mean_cost": fit_sum / n, "cv_cost": cv_sum / n, "own_cost": own_sum / n,
    });
    (law, md, json)
}

/// Retune the bass knock (up to [`ARRIVAL_TOP`]) to the arrival as set:
/// [`RETUNE_ROUNDS`] rounds; `refs` are `takes`' recorded knock bands.
/// Returns a line for the report.
fn retune_knock(
    keys: &mut [(Key, Role)],
    reference_velocity: f32,
    takes: &[&Take],
    refs: &[Vec<f64>],
) -> Result<String, String> {
    let octaves = crate::piano_study::octave_centres();
    let mut line = String::new();
    for round in 0..RETUNE_ROUNDS {
        let tables = Tables::new(
            reference_velocity,
            keys.iter().map(|(k, _)| k.clone()).collect(),
        )
        .map_err(|e| format!("tables refused: {e}"))?;
        let read = crate::piano_study::study::parallel(
            takes,
            crate::piano_study::study::threads(),
            |t| -> Result<Vec<f64>, String> {
                let rec = Signal::read(&t.path)?;
                let ren = super::score::render(
                    &tables,
                    t.midi,
                    t.velocity(),
                    rec.seconds().min(4.0),
                    rec.rate,
                );
                Ok(
                    crate::piano_study::analyze::analyze(&ren, f64::from(t.midi))
                        .knock
                        .bands_db,
                )
            },
        );
        let mut by: BTreeMap<u8, Vec<Vec<f64>>> = BTreeMap::new();
        let mut total = Vec::new();
        for ((t, ren), rec) in takes.iter().zip(read).zip(refs) {
            let ren = ren?;
            let top = rec.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
            let d: Vec<f64> = ren
                .iter()
                .zip(rec)
                .map(|(a, b)| if *b >= top - 40.0 { b - a } else { f64::NAN })
                .collect();
            total.extend(d.iter().filter(|v| v.is_finite()).map(|v| v * v));
            by.entry(t.midi).or_default().push(d);
        }
        // Each fitted key's step per octave.
        let steps: BTreeMap<u8, Vec<f64>> = by
            .iter()
            .map(|(&m, ds)| {
                let s = (0..octaves.len())
                    .map(|o| {
                        let v: Vec<f64> =
                            ds.iter().map(|d| d[o]).filter(|v| v.is_finite()).collect();
                        if v.is_empty() {
                            f64::NAN
                        } else {
                            (0.7 * v.iter().sum::<f64>() / v.len() as f64).clamp(-6.0, 6.0)
                        }
                    })
                    .collect();
                (m, s)
            })
            .collect();
        let kernel = |m: u8, o: usize, width: f64, skip: Option<u8>| -> f64 {
            let (mut num, mut den) = (0.0, 0.0);
            for (&k, s) in &steps {
                if Some(k) == skip || !s[o].is_finite() {
                    continue;
                }
                let x = (f64::from(m) - f64::from(k)) / width;
                let w = (-0.5 * x * x).exp();
                num += w * s[o];
                den += w;
            }
            if den > 0.0 {
                num / den
            } else {
                0.0
            }
        };
        // The kernel's width by leaving each fitted key out.
        let (width, cv) = RETUNE_WIDTHS
            .iter()
            .map(|&w| {
                let mut e = Vec::new();
                for (&k, s) in &steps {
                    for (o, v) in s.iter().enumerate() {
                        if v.is_finite() {
                            e.push((kernel(k, o, w, Some(k)) - v).powi(2));
                        }
                    }
                }
                (w, (e.iter().sum::<f64>() / e.len().max(1) as f64).sqrt())
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .unwrap_or((8.0, f64::NAN));
        for (k, _) in keys.iter_mut() {
            if k.midi > ARRIVAL_TOP {
                continue;
            }
            let step: Vec<f64> = match steps.get(&k.midi) {
                Some(s) => s
                    .iter()
                    .map(|v| if v.is_finite() { *v } else { 0.0 })
                    .collect(),
                None => (0..octaves.len())
                    .map(|o| kernel(k.midi, o, width, None))
                    .collect(),
            };
            for m in k.knock.modes.iter_mut().chain(k.knock.noise.iter_mut()) {
                if let Some(o) = octaves
                    .iter()
                    .position(|&c| (f64::from(m.hz) / c).log2().abs() <= 0.5 + 1e-9)
                {
                    m.level_db = (f64::from(m.level_db) + step[o]).min(40.0) as f32;
                }
            }
        }
        let _ = write!(
            line,
            "round {}: {:.2} dB RMS (kernel {width} semitones, leave-one-key-out {cv:.2} dB); ",
            round + 1,
            (total.iter().sum::<f64>() / total.len().max(1) as f64).sqrt()
        );
    }
    Ok(line)
}

#[cfg(test)]
mod tests {
    use super::*;
    use note_dsp::resonator_piano::{Knock, KnockMode, Mode, Partial};

    #[test]
    fn the_grid_finds_a_known_delay_and_ramp() {
        let mut modes = [Mode::default(); 3];
        modes[0] = Mode {
            detune_hz: 0.0,
            t60: 3.0,
            gain: 1.0,
            phase: 0.0,
        };
        let partials = (1..=6)
            .map(|n| Partial {
                hz: 110.0 * n as f32,
                level_db: -12.0 - 4.0 * n as f32,
                velocity_db: 20.0,
                modes,
                mode_count: 1,
            })
            .collect();
        let mut key = Key {
            midi: 45,
            rise_seconds: 0.003,
            string_delay_seconds: 0.006,
            velocity_curve_db: 0.0,
            decay_velocity_oct: 0.0,
            hammer: Default::default(),
            voicing: Vec::new(),
            strip: Vec::new(),
            strip_contact: Vec::new(),
            voicing_contact: Vec::new(),
            excitation: Default::default(),
            partials,
            body: Vec::new(),
            knock: Knock {
                pulse_seconds: 0.002,
                pulse_exponent: 0.4,
                law_modes: Vec::new(),
                law_noise: Vec::new(),
                slope_db: 10.0,
                modes: vec![KnockMode {
                    hz: 160.0,
                    level_db: -30.0,
                    t60: 0.1,
                    polarity: 1.0,
                }],
                noise: Vec::new(),
            },
            image: Default::default(),
            longitudinal: Default::default(),
            arrival: Default::default(),
            damper: Default::default(),
        };
        let tables = Tables::new(0.5625, vec![key.clone()]).unwrap();
        let targets: Vec<Target> = [0.25, 0.75]
            .iter()
            .map(|&v| {
                let sig = render(&tables, 45, v, 48000.0);
                let (rise, env) = attack(&sig, onset(&sig));
                Target {
                    velocity: v,
                    rise,
                    env,
                }
            })
            .collect();
        key.string_delay_seconds = 0.0;
        key.rise_seconds = 0.02;
        let fit = fit_key(&key, 0.5625, &targets);
        assert!((fit.delay - 0.006).abs() < 1e-9, "{fit:?}");
        assert!((fit.ramp - 0.003).abs() < 1e-9, "{fit:?}");
        assert!(fit.cost < 1e-6 && fit.rise_err < 1e-9, "{fit:?}");
    }
}
