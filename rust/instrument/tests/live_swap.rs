//! Live swap at note boundaries (`note_instrument::live`): replacing a
//! custom definition mid-phrase leaves its sounding notes bit-identical to a
//! render that never swapped, and its new notes bit-identical to a fresh
//! engine playing only the new definition. Each plan plays on a custom bus of
//! its own, so the old notes keep their burst, instrument scope and bus;
//! the old plan and, once the bus has drained, its burst come back for
//! retirement off the audio thread.
use note_dsp::instrument::{Instrument, BUSES, COUNT, CUSTOM_BUSES};
use note_dsp::{Command, Error, InstrumentEngine, VoiceId, VoiceParams};
use note_instrument::live::{Outcome, Plans, Retired, BUS_QUIET_SECONDS};
use note_instrument::{bundled, Builtins, InstrumentSet, Plan, SetError};
use serde_json::Value;

const RATE: f64 = 48000.0;
const BLOCK: usize = 128;

/// Deterministic host uniforms.
fn uniforms(count: usize, seed: u32) -> Vec<f64> {
    let mut state = seed;
    (0..count)
        .map(|_| {
            state = state.wrapping_mul(1664525).wrapping_add(1013904223);
            f64::from(state >> 8) / 16777216.0
        })
        .collect()
}

/// A bundled definition as a custom one: `id` replaced, then `edit`.
fn custom(base: &str, id: &str, edit: impl FnOnce(&mut Value)) -> String {
    let mut value: Value = serde_json::from_str(bundled(base).unwrap()).unwrap();
    value["id"] = id.into();
    edit(&mut value);
    value.to_string()
}

/// An engine prepared as the app prepares it (all nine built-ins: their
/// tables, banks with the built-in bursts, the Organ).
fn engine() -> InstrumentEngine<24> {
    let builtins = Builtins::compile().unwrap();
    let mut engine = InstrumentEngine::<24>::new(RATE).unwrap();
    let noise = uniforms(builtins.noise_frames(RATE), 7);
    builtins.prepare(&mut engine, &noise, 2).unwrap();
    engine.prepare_routing(2).unwrap();
    engine
}

#[derive(Clone, Copy)]
struct Note {
    midi: f64,
    velocity: f64,
    at: f64,
    hold: f64,
}
fn note(midi: f64, velocity: f64, at: f64, hold: f64) -> Note {
    Note {
        midi,
        velocity,
        at,
        hold,
    }
}

/// When the host installs which plan, by frame.
struct Install {
    frame: u64,
    plan: Box<Plan>,
}

/// One render: plans installed at their frames, notes admitted 20 ms before
/// their onsets with the slot's then-current generation, released at
/// onset + hold and cleaned after their release tails, `Plans::poll` every
/// block. Returns each bus's output per frame (left channel, then right)
/// and every outcome.
fn render(
    engine: InstrumentEngine<24>,
    installs: Vec<Install>,
    notes: &[(Note, u64)],
    frames: usize,
) -> (Vec<Vec<[f32; 2]>>, Vec<Outcome>) {
    render_with(engine, installs, notes, frames, None)
}
/// [`render`], or with `builtin` the notes start as that built-in instead.
fn render_with(
    mut engine: InstrumentEngine<24>,
    mut installs: Vec<Install>,
    notes: &[(Note, u64)],
    frames: usize,
    builtin: Option<(&Builtins, Instrument)>,
) -> (Vec<Vec<[f32; 2]>>, Vec<Outcome>) {
    let mut plans = Plans::new(RATE);
    let mut outcomes = Vec::new();
    let mut out = vec![vec![[0.0f32; 2]; frames]; BUSES];
    let mut started = vec![false; notes.len()];
    let mut released = vec![false; notes.len()];
    let mut cleaned = vec![false; notes.len()];
    let mut end = vec![f64::INFINITY; notes.len()];
    installs.sort_by_key(|i| i.frame);
    let mut installs = installs.into_iter().peekable();
    for block in 0..frames / BLOCK {
        let frame = (block * BLOCK) as u64;
        while installs.peek().is_some_and(|i| i.frame <= frame) {
            let install = installs.next().unwrap();
            plans.install(&mut engine, install.plan, &mut |o| outcomes.push(o));
        }
        plans.poll(&mut engine, &mut |o| outcomes.push(o));
        let now = engine.current_time();
        let block_end = now + BLOCK as f64 / RATE;
        for (i, (n, generation)) in notes.iter().enumerate() {
            let id = VoiceId(i as u32 + 1);
            if !started[i] && n.at < block_end + 0.02 {
                let params = VoiceParams {
                    midi: n.midi,
                    velocity: n.velocity,
                    start_time: n.at.max(now),
                    ..VoiceParams::default()
                };
                match builtin {
                    Some((builtins, instrument)) => builtins
                        .start(
                            &mut engine,
                            id,
                            instrument,
                            params,
                            note_instrument::builtins::Start::Ready,
                            0,
                        )
                        .unwrap(),
                    None => {
                        let controls = plans.current(0).unwrap().0.compiled().default_controls();
                        plans
                            .start(&mut engine, id, 0, *generation, params, &controls, false, 0)
                            .unwrap()
                    }
                }
                started[i] = true;
            }
            if started[i] && !released[i] && n.at + n.hold < block_end {
                let at = (n.at + n.hold).max(now);
                engine
                    .command(Command::Release { id, at: Some(at) })
                    .unwrap();
                released[i] = true;
                end[i] = at + 1.5;
            }
            if !cleaned[i] && now >= end[i] {
                if engine.state(id).is_some_and(|s| !s.ended) {
                    engine.command(Command::Clean { id }).unwrap();
                }
                cleaned[i] = true;
            }
        }
        for f in 0..BLOCK {
            let index = block * BLOCK + f;
            engine
                .render_routed(|_, bus, sample| {
                    let slot = &mut out[bus][index];
                    slot[0] += sample[0];
                    slot[1] += sample[1];
                })
                .unwrap();
        }
    }
    (out, outcomes)
}

fn bound(outcomes: &[Outcome]) -> Vec<(u64, usize)> {
    outcomes
        .iter()
        .filter_map(|o| match o {
            Outcome::Bound {
                generation, bus, ..
            } => Some((*generation, *bus)),
            _ => None,
        })
        .collect()
}
fn energy(samples: &[[f32; 2]]) -> f64 {
    samples
        .iter()
        .map(|s| f64::from(s[0]).powi(2) + f64::from(s[1]).powi(2))
        .sum()
}

/// Swap `old` for `new` (same id, same slot) at `swap` seconds while early
/// notes ring; compare each bus with its reference render.
fn swap_case(name: &str, old: &str, new: &str) {
    let rate_frames = |t: f64| (t * RATE) as u64 / BLOCK as u64 * BLOCK as u64;
    let swap = rate_frames(0.55);
    let frames = (4.0 * RATE) as usize / BLOCK * BLOCK;
    let early = [
        note(57.0, 0.8, 0.05, 0.9),
        note(64.0, 0.5, 0.21, 0.3),
        note(69.0, 1.0, 0.43, 1.2),
    ];
    let late = [
        note(60.0, 0.7, 0.62, 0.5),
        note(67.0, 0.9, 0.62, 0.8),
        note(72.0, 0.4, 0.95, 0.4),
        note(48.0, 1.0, 1.31, 0.6),
    ];
    let mut set = InstrumentSet::new();
    let first = set.put("lab", old).unwrap();
    let plan_old = || {
        let c = set.custom("lab").unwrap().compiled().clone();
        let noise = uniforms(c.noise_frames(RATE), 11);
        Box::new(Plan::new(0, first.generation, c.clone(), RATE, &noise).unwrap())
    };
    let old_plan = plan_old();
    let old_reference_plan = plan_old();
    let second = set.put("lab", new).unwrap();
    assert!(second.replaced && second.slot == first.slot);
    assert!(second.generation > first.generation);
    let new_noise = uniforms(set.custom("lab").unwrap().compiled().noise_frames(RATE), 13);
    let new_plan = set.plan("lab", RATE, &new_noise).unwrap();
    let new_reference_plan = set.plan("lab", RATE, &new_noise).unwrap();

    let swapped_notes: Vec<_> = early
        .iter()
        .map(|n| (*n, first.generation))
        .chain(late.iter().map(|n| (*n, second.generation)))
        .collect();
    let (swapped, outcomes) = render(
        engine(),
        vec![
            Install {
                frame: 0,
                plan: old_plan,
            },
            Install {
                frame: swap,
                plan: new_plan,
            },
        ],
        &swapped_notes,
        frames,
    );
    let (old_only, old_outcomes) = render(
        engine(),
        vec![Install {
            frame: 0,
            plan: old_reference_plan,
        }],
        &early.map(|n| (n, first.generation)),
        frames,
    );
    let (new_only, new_outcomes) = render(
        engine(),
        vec![Install {
            frame: 0,
            plan: new_reference_plan,
        }],
        &late.map(|n| (n, second.generation)),
        frames,
    );
    let (a, b) = (COUNT, COUNT + 1);
    assert_eq!(
        bound(&outcomes),
        [(first.generation, a), (second.generation, b)]
    );
    assert_eq!(bound(&old_outcomes), [(first.generation, a)]);
    assert_eq!(bound(&new_outcomes), [(second.generation, a)]);
    // Old notes on the old bus, new notes on the new bus, nothing else.
    assert!(
        energy(&swapped[a]) > 1e-3 && energy(&swapped[b]) > 1e-3,
        "{name}"
    );
    for bus in (0..BUSES).filter(|bus| ![a, b].contains(bus)) {
        assert_eq!(energy(&swapped[bus]), 0.0, "{name}: bus {bus}");
    }
    let first_difference =
        |x: &[[f32; 2]], y: &[[f32; 2]]| x.iter().zip(y).position(|(p, q)| p != q);
    assert_eq!(
        first_difference(&swapped[a], &old_only[a]),
        None,
        "{name}: old notes"
    );
    assert_eq!(
        first_difference(&swapped[b], &new_only[a]),
        None,
        "{name}: new notes"
    );
    // The two definitions really sound different from the swap on.
    let (from, to) = (swap as usize, swap as usize + 24000);
    assert_ne!(old_only[a][from..to], new_only[a][from..to], "{name}");
    // The old plan was retired at the swap; the old bus's burst (tine and
    // string families) once its notes had ended and it had drained.
    let retired_plans = outcomes
        .iter()
        .filter(|o| matches!(o, Outcome::Retire(Retired::Plan(p)) if p.generation() == first.generation))
        .count();
    assert_eq!(retired_plans, 1, "{name}");
    let retired_bursts = outcomes
        .iter()
        .filter(|o| matches!(o, Outcome::Retire(Retired::Burst(_))))
        .count();
    let has_burst = set
        .custom("lab")
        .unwrap()
        .compiled()
        .noise_burst()
        .is_some();
    assert_eq!(retired_bursts, usize::from(has_burst), "{name}");
    println!(
        "{name}: old notes bit-identical over {} frames, new notes over {} frames",
        swapped[a].iter().rposition(|s| *s != [0.0; 2]).unwrap() + 1,
        swapped[b].iter().rposition(|s| *s != [0.0; 2]).unwrap() + 1
    );
}

#[test]
fn a_swapped_tine_definition_with_another_burst_and_scope_keeps_old_and_new_notes_exact() {
    let old = custom("rhodes", "lab", |_| {});
    let new = custom("rhodes", "lab", |d| {
        d["voice"]["sources"][3]["burst"]["seconds"] = 0.045.into();
        d["voice"]["sources"][2]["ratio"] = 4.2.into();
        d["instrument"]["modulators"][0]["lfos"][0]["rate"] = 5.1.into();
        d["bus"][0]["value"] = 0.45.into();
    });
    swap_case("tine", &old, &new);
}

#[test]
fn a_swapped_string_definition_with_another_burst_and_scope_keeps_old_and_new_notes_exact() {
    let old = custom("ice", "lab", |_| {});
    let new = custom("ice", "lab", |d| {
        d["voice"]["sources"][5]["burst"]["random"]["seed"] = 31.into();
        d["voice"]["sources"][5]["burst"]["seconds"] = 0.03.into();
        d["instrument"]["modulators"][0]["lfos"][1]["rate"] = 4.4.into();
        d["voice"]["sources"][4]["ratio"] = 2.5.into();
    });
    swap_case("strings", &old, &new);
}

#[test]
fn a_swapped_modal_definition_keeps_old_and_new_notes_exact() {
    let old = custom("glass", "lab", |_| {});
    let new = custom("glass", "lab", |d| {
        d["voice"]["sources"][0]["modes"][1]["ratio"] = 2.7.into();
        d["voice"]["sources"][0]["modes"][0]["decay"] = 1.5.into();
    });
    swap_case("modal", &old, &new);
}

#[test]
fn a_custom_definition_on_its_bus_sounds_like_the_built_in_it_copies() {
    // The custom path (plan, custom bus, bound burst) renders the Rhodes
    // definition exactly as the built-in Rhodes on its own bus, given the
    // same host noise.
    let builtins = Builtins::compile().unwrap();
    let mut set = InstrumentSet::new();
    let put = set
        .put("my-rhodes", &custom("rhodes", "my-rhodes", |_| {}))
        .unwrap();
    let noise = uniforms(builtins.noise_frames(RATE), 7);
    let plan = set.plan("my-rhodes", RATE, &noise).unwrap();
    let notes = [note(57.0, 0.8, 0.05, 0.6), note(64.0, 0.5, 0.21, 0.3)];
    let frames = (2.5 * RATE) as usize / BLOCK * BLOCK;
    let (custom_out, _) = render(
        engine(),
        vec![Install { frame: 0, plan }],
        &notes.map(|n| (n, put.generation)),
        frames,
    );
    let (builtin_out, _) = render_with(
        engine(),
        Vec::new(),
        &notes.map(|n| (n, 0)),
        frames,
        Some((&builtins, Instrument::Rhodes)),
    );
    let out = &builtin_out[Instrument::Rhodes.code() as usize];
    for bus in (0..BUSES).filter(|b| *b != Instrument::Rhodes.code() as usize) {
        assert_eq!(energy(&builtin_out[bus]), 0.0);
    }
    assert!(energy(out) > 1e-3);
    assert!(
        custom_out[COUNT] == *out,
        "custom Rhodes differs from the built-in"
    );
}

#[test]
fn parking_counts_quiet_time_since_the_last_strike_and_preserves_the_remaining_tail() {
    let mut engine = engine();
    let mut plans = Plans::new(RATE);
    let mut set = InstrumentSet::new();
    let put = set.put("pad", &custom("glass", "pad", |_| {})).unwrap();
    plans.install(
        &mut engine,
        set.plan("pad", RATE, &[]).unwrap(),
        &mut |_| {},
    );
    let (plan, bus) = plans.current(0).unwrap();
    let controls = plan.compiled().default_controls();
    plans.set_tail(bus, 100 * BLOCK as u64);
    let block = |engine: &mut InstrumentEngine<24>, plans: &mut Plans| {
        engine
            .process(&mut [0.0; BLOCK], &mut [0.0; BLOCK])
            .unwrap();
        plans.poll(engine, &mut |_| {});
    };
    for id in [VoiceId(1), VoiceId(2)] {
        let params = VoiceParams {
            start_time: engine.current_time(),
            ..VoiceParams::default()
        };
        plans
            .start(
                &mut engine,
                id,
                0,
                put.generation,
                params,
                &controls,
                false,
                0,
            )
            .unwrap();
        block(&mut engine, &mut plans);
        engine
            .render_command(id, note_dsp::RenderCommand::Disconnect)
            .unwrap();
        plans.poll(&mut engine, &mut |_| {});
        // A live selection can sit idle before the next key or a park.
        for _ in 0..40 {
            block(&mut engine, &mut plans);
        }
    }
    plans.remove(0, &mut |_| {});
    for _ in 0..59 {
        block(&mut engine, &mut plans);
    }
    assert_eq!(plans.free_buses(), CUSTOM_BUSES - 1);
    block(&mut engine, &mut plans);
    assert_eq!(plans.free_buses(), CUSTOM_BUSES);
}

#[test]
fn plans_wait_for_a_drained_bus_and_refuse_stale_or_removed_slots() {
    let mut engine = engine();
    let mut set = InstrumentSet::new();
    let source = custom("glass", "pad", |_| {});
    let controls = note_instrument::compile(&source)
        .unwrap()
        .default_controls();
    let mut outcomes = Vec::new();
    let mut plans = Plans::new(RATE);
    // Each install plays one long note, so every custom bus stays busy.
    let mut generations = Vec::new();
    for i in 0..=CUSTOM_BUSES {
        let put = set.put("pad", &source).unwrap();
        let plan = set.plan("pad", RATE, &[]).unwrap();
        plans.install(&mut engine, plan, &mut |o| outcomes.push(o));
        generations.push(put.generation);
        if i < CUSTOM_BUSES {
            let params = VoiceParams {
                start_time: engine.current_time() + 0.001,
                ..VoiceParams::default()
            };
            plans
                .start(
                    &mut engine,
                    VoiceId(i as u32 + 1),
                    0,
                    put.generation,
                    params,
                    &controls,
                    false,
                    0,
                )
                .unwrap();
            // The previous generation's notes are refused now.
            if i > 0 {
                assert_eq!(
                    plans.start(
                        &mut engine,
                        VoiceId(99),
                        0,
                        generations[i - 1],
                        params,
                        &controls,
                        false,
                        0
                    ),
                    Err(Error::NotPrepared)
                );
            }
        }
        let (mut l, mut r) = ([0.0f32; BLOCK], [0.0f32; BLOCK]);
        engine.process(&mut l, &mut r).unwrap();
    }
    let last = *generations.last().unwrap();
    assert!(matches!(
        outcomes.last(),
        Some(Outcome::Pending { generation, .. }) if *generation == last
    ));
    assert_eq!(plans.pending(0), Some(last));
    assert_eq!(plans.free_buses(), 0);
    // The current (still the previous) plan keeps starting notes.
    let current = plans.current(0).unwrap().0.generation();
    assert_eq!(current, generations[CUSTOM_BUSES - 1]);
    // Release the oldest note; once its bus drains the waiting plan binds.
    engine.command(Command::Stop { id: VoiceId(1) }).unwrap();
    let mut bound_at = None;
    for block in 0..2000 {
        plans.poll(&mut engine, &mut |o| outcomes.push(o));
        if plans.current(0).unwrap().0.generation() == last {
            bound_at = Some(block);
            break;
        }
        let (mut l, mut r) = ([0.0f32; BLOCK], [0.0f32; BLOCK]);
        engine.process(&mut l, &mut r).unwrap();
    }
    let bound_at = bound_at.expect("the waiting plan binds once a bus drains") as f64;
    assert!(bound_at * BLOCK as f64 / RATE >= BUS_QUIET_SECONDS);
    assert_eq!(plans.current(0).unwrap().1, COUNT);
    // Remove: sounding notes finish, new notes are refused.
    plans.remove(0, &mut |o| outcomes.push(o));
    assert!(plans.current(0).is_none());
    let params = VoiceParams {
        start_time: engine.current_time() + 0.001,
        ..VoiceParams::default()
    };
    assert_eq!(
        plans.start(
            &mut engine,
            VoiceId(98),
            0,
            last,
            params,
            &controls,
            false,
            0
        ),
        Err(Error::NotPrepared)
    );
    // Every plan but the removed one's was handed back once.
    let retired = outcomes
        .iter()
        .filter(|o| matches!(o, Outcome::Retire(Retired::Plan(_))))
        .count();
    assert_eq!(retired, CUSTOM_BUSES + 1);
    // A plan for another rate is refused and handed back.
    let other = Box::new(
        Plan::new(
            1,
            999,
            set.custom("pad").unwrap().compiled().clone(),
            44100.0,
            &[],
        )
        .unwrap(),
    );
    let before = outcomes.len();
    plans.install(&mut engine, other, &mut |o| outcomes.push(o));
    assert!(matches!(
        outcomes[before],
        Outcome::Refused {
            error: Error::InvalidSampleRate,
            ..
        }
    ));
    assert!(matches!(
        outcomes[before + 1],
        Outcome::Retire(Retired::Plan(_))
    ));
}

#[test]
fn the_set_refuses_built_ins_bad_ids_mismatches_tonewheels_and_a_full_set() {
    let mut set = InstrumentSet::new();
    let glass = custom("glass", "glass", |_| {});
    assert_eq!(
        set.put("glass", &glass),
        Err(SetError::Builtin("glass".into()))
    );
    assert_eq!(
        set.remove("rhodes"),
        Err(SetError::Builtin("rhodes".into()))
    );
    for bad in ["", "Pad", "9pad", "pad!", &"a".repeat(65)] {
        assert_eq!(
            set.put(bad, &glass),
            Err(SetError::InvalidId(bad.into())),
            "{bad}"
        );
    }
    assert_eq!(
        set.put("pad", &glass),
        Err(SetError::IdMismatch {
            id: "pad".into(),
            definition: "glass".into()
        })
    );
    assert!(matches!(
        set.put("pad", "{\"format\": \"note.instrument/1\"}"),
        Err(SetError::Definition(_))
    ));
    let organ = custom("organ", "my-organ", |_| {});
    let refused = set.put("my-organ", &organ).unwrap_err();
    assert!(matches!(refused, SetError::Unsupported { .. }));
    println!("{refused}");
    for i in 0..note_instrument::live::SLOTS {
        let id = format!("pad-{i}");
        let put = set.put(&id, &custom("glass", &id, |_| {})).unwrap();
        assert_eq!((put.slot, put.replaced), (Some(i), false));
    }
    assert_eq!(
        set.put("one-more", &custom("glass", "one-more", |_| {})),
        Err(SetError::Full)
    );
    // Removing frees the slot for the next definition.
    assert_eq!(set.remove("pad-3").map(|(slot, _)| slot), Ok(Some(3)));
    assert_eq!(set.remove("pad-3"), Err(SetError::Unknown("pad-3".into())));
    assert_eq!(
        set.put("one-more", &custom("glass", "one-more", |_| {}))
            .unwrap()
            .slot,
        Some(3)
    );
    assert!(set.get("rhodes").unwrap().builtin());
    assert_eq!(set.get("one-more").unwrap().id(), "one-more");
    assert_eq!(set.entries().count(), 9 + note_instrument::live::SLOTS);
    // A refused put changed nothing.
    assert_eq!(set.custom("pad-0").unwrap().generation(), 1);
}

#[test]
fn staging_changes_nothing_until_commit_and_a_stale_stage_is_refused() {
    let mut set = InstrumentSet::new();
    let first = set.put("pad", &custom("glass", "pad", |_| {})).unwrap();
    let before = |set: &InstrumentSet| {
        set.entries()
            .map(|e| (e.id().to_owned(), e.source().to_owned()))
            .collect::<Vec<_>>()
    };
    let snapshot = before(&set);
    let replacement = custom("glass", "pad", |d| d["name"] = "Pad two".into());
    let staged = set.stage("pad", &replacement).unwrap();
    assert_eq!(staged.put().slot, first.slot);
    assert_eq!(staged.put().generation, first.generation + 1);
    assert!(staged.put().replaced);
    assert_eq!(staged.custom().source(), replacement);
    staged.plan(RATE, &[]).unwrap();
    // Dropping a staged definition (a failed publication) leaves the set
    // exactly as it was.
    drop(staged);
    assert_eq!(before(&set), snapshot);
    assert_eq!(set.custom("pad").unwrap().generation(), first.generation);
    let new = set.stage("lead", &custom("glass", "lead", |_| {})).unwrap();
    assert_eq!(new.put().slot, Some(1));
    assert_eq!(before(&set), snapshot);
    // A commit lands it; a stage taken before another change is refused.
    let stale = set.stage("pad", &replacement).unwrap();
    assert_eq!(set.commit(new).unwrap().slot, Some(1));
    assert_eq!(set.commit(stale), Err(SetError::Stale("pad".into())));
    assert_eq!(set.custom("pad").unwrap().generation(), first.generation);
    // Removal is looked up first, then made.
    assert_eq!(set.removal("lead"), Ok((Some(1), first.generation + 1)));
    assert!(set.custom("lead").is_some());
    assert_eq!(set.remove("lead"), Ok((Some(1), first.generation + 1)));
    assert_eq!(set.removal("lead"), Err(SetError::Unknown("lead".into())));
}

struct Waiting {
    slot: usize,
    generation: u64,
}

/// Two notes of one plan, each with its own control values, rendered on
/// the plan's bus (left channel).
fn two_notes(source: &str, first: &str, second: &str) -> Vec<f32> {
    let compiled = note_instrument::compile(source).unwrap();
    let controls = |tone: &str| {
        let mut c = compiled.default_controls();
        if !tone.is_empty() {
            compiled.apply_variation(&mut c, tone).unwrap();
        }
        c
    };
    let mut set = InstrumentSet::new();
    set.put("toned", source).unwrap();
    let mut engine = engine();
    let mut plans = Plans::new(RATE);
    let mut outcomes = Vec::new();
    plans.install(
        &mut engine,
        set.plan("toned", RATE, &[]).unwrap(),
        &mut |o| outcomes.push(o),
    );
    let (generation, bus) = bound(&outcomes)[0];
    let frames = (2.0 * RATE) as usize / BLOCK * BLOCK;
    let mut out = vec![0.0f32; frames];
    let notes = [(0.05, first), (1.0, second)];
    for block in 0..frames / BLOCK {
        for (n, (at, tone)) in notes.into_iter().enumerate() {
            if block == (at * RATE) as usize / BLOCK {
                let id = VoiceId(n as u32 + 1);
                let params = VoiceParams {
                    midi: 64.0,
                    velocity: 0.9,
                    start_time: at,
                    ..VoiceParams::default()
                };
                plans
                    .start(
                        &mut engine,
                        id,
                        0,
                        generation,
                        params,
                        &controls(tone),
                        false,
                        0,
                    )
                    .unwrap();
                engine
                    .command(Command::Release {
                        id,
                        at: Some(at + 0.3),
                    })
                    .unwrap();
            }
        }
        for f in 0..BLOCK {
            engine
                .render_routed(|_, b, sample| {
                    if b == bus {
                        out[block * BLOCK + f] += sample[0];
                    }
                })
                .unwrap();
        }
    }
    out
}

#[test]
fn each_note_plays_with_its_own_control_values_without_republishing() {
    // A macro on the voice lowpass, picked per note by variation.
    let source = custom("glass", "toned", |d| {
        d["macros"] = serde_json::json!([
            {"name": "tone", "label": "Tone", "min": 0, "max": 1, "default": 0.5}
        ]);
        d["variations"] = serde_json::json!([
            {"name": "dark", "label": "Dark", "macros": {"tone": 0.05}},
            {"name": "bright", "label": "Bright", "macros": {"tone": 1.0}}
        ]);
        d["voice"]["chain"][0]["cutoff"] = serde_json::json!(
            "min(clamp(hz * (12 + 18 * v) * b * lerp(0.25, 2, tone), 500, 16000), 0.45 * sr)"
        );
    });
    let split = (1.0 * RATE) as usize / BLOCK * BLOCK;
    let dark_bright = two_notes(&source, "dark", "bright");
    let dark_dark = two_notes(&source, "dark", "dark");
    let bright_bright = two_notes(&source, "bright", "bright");
    // The first note is the same; the second follows its own values, one
    // plan throughout.
    assert!(dark_bright[..split] == dark_dark[..split]);
    assert!(dark_bright[split..] == bright_bright[split..]);
    let differs: f64 = dark_bright[split..]
        .iter()
        .zip(&dark_dark[split..])
        .map(|(a, b)| f64::from(a - b).powi(2))
        .sum();
    assert!(
        differs > 1e-3,
        "the control values reach the voice: {differs}"
    );
}

#[test]
fn removing_a_slot_whose_plan_only_waits_acknowledges_the_removal() {
    let mut engine = engine();
    let mut set = InstrumentSet::new();
    let mut plans = Plans::new(RATE);
    let mut outcomes = Vec::new();
    let held = VoiceParams {
        start_time: 0.001,
        ..VoiceParams::default()
    };
    // Slot 0 is replaced while each version holds a note, so every custom
    // bus ends up sounding (one bound, the rest draining).
    for i in 0..CUSTOM_BUSES {
        let source = custom("glass", "busy", |_| {});
        let put = set.put("busy", &source).unwrap();
        plans.install(
            &mut engine,
            set.plan("busy", RATE, &[]).unwrap(),
            &mut |o| outcomes.push(o),
        );
        let controls = set.custom("busy").unwrap().compiled().default_controls();
        plans
            .start(
                &mut engine,
                VoiceId(i as u32 + 1),
                0,
                put.generation,
                held,
                &controls,
                false,
                0,
            )
            .unwrap();
    }
    assert_eq!(plans.free_buses(), 0);
    let waiting = set.put("waits", &custom("glass", "waits", |_| {})).unwrap();
    let waiting = (waiting.slot.unwrap(), waiting.generation);
    let waiting = Waiting { slot: waiting.0, generation: waiting.1 };
    plans.install(
        &mut engine,
        set.plan("waits", RATE, &[]).unwrap(),
        &mut |o| outcomes.push(o),
    );
    assert_eq!(plans.pending(waiting.slot), Some(waiting.generation));
    assert!(plans.current(waiting.slot).is_none());
    let before = outcomes.len();
    plans.remove(waiting.slot, &mut |o| outcomes.push(o));
    assert!(matches!(
        outcomes[before],
        Outcome::Removed { slot, generation } if slot == waiting.slot && generation == waiting.generation
    ));
    assert!(matches!(
        outcomes[before + 1],
        Outcome::Retire(Retired::Plan(_))
    ));
    assert_eq!(outcomes.len(), before + 2);
    assert_eq!(plans.pending(waiting.slot), None);
    // A slot with a bound plan and a waiting one acknowledges both.
    let replacement = set.put("busy", &custom("glass", "busy", |_| {})).unwrap();
    plans.install(
        &mut engine,
        set.plan("busy", RATE, &[]).unwrap(),
        &mut |o| outcomes.push(o),
    );
    assert_eq!(plans.pending(0), Some(replacement.generation));
    let before = outcomes.len();
    plans.remove(0, &mut |o| outcomes.push(o));
    let removed: Vec<u64> = outcomes[before..]
        .iter()
        .filter_map(|o| match o {
            Outcome::Removed { generation, .. } => Some(*generation),
            _ => None,
        })
        .collect();
    assert_eq!(removed, [replacement.generation, waiting.generation - 1]);
    assert!(outcomes.len() - before <= note_instrument::live::INSTALL_OUTCOMES);
}

/// The set holds any number of definitions; only loaded ones hold a slot.
/// Parking gives the slot back, loading takes a free one at a new
/// generation, and a parked definition has no plan.
#[test]
fn any_number_of_definitions_park_and_load_by_slot() {
    let mut set = InstrumentSet::new();
    let count = 3 * note_instrument::live::SLOTS + 4;
    for i in 0..count {
        let id = format!("own-{i}");
        let staged = set.stage_parked(&id, &custom("glass", &id, |_| {})).unwrap();
        assert_eq!(staged.put().slot, None);
        set.commit(staged).unwrap();
    }
    assert_eq!(set.entries().count(), 9 + count);
    assert_eq!(set.loaded_count(), 0);
    assert_eq!(set.plan("own-0", RATE, &[]).unwrap_err(), SetError::Parked("own-0".into()));
    // Load up to every slot, then the next is refused until one parks.
    for i in 0..note_instrument::live::SLOTS {
        let staged = set.stage_load(&format!("own-{i}")).unwrap();
        assert_eq!(staged.put().slot, Some(i));
        set.commit(staged).unwrap();
    }
    assert_eq!(set.stage_load("own-39").unwrap_err(), SetError::Full);
    let generation = set.custom("own-5").unwrap().generation();
    assert_eq!(set.park("own-5"), Ok(Some((5, generation))));
    assert_eq!(set.park("own-5"), Ok(None), "already parked");
    let staged = set.stage_load("own-39").unwrap();
    assert_eq!(staged.put().slot, Some(5));
    assert!(staged.put().generation > generation);
    set.commit(staged).unwrap();
    set.plan("own-39", RATE, &[]).unwrap();
    // A parked replacement stays parked; a loaded one keeps its slot.
    let staged = set.stage_parked("own-5", &custom("glass", "own-5", |d| d["name"] = "Five".into())).unwrap();
    assert_eq!(staged.put().slot, None);
    set.commit(staged).unwrap();
    let staged = set.stage_parked("own-39", &custom("glass", "own-39", |d| d["name"] = "Forty".into())).unwrap();
    assert_eq!(staged.put().slot, Some(5));
    // Removing a parked one has no slot to free.
    assert_eq!(set.remove("own-6").unwrap().0, Some(6));
    assert_eq!(set.remove(&format!("own-{}", count - 2)).unwrap().0, None);
}
