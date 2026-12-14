use super::*;
use serde_json::json;

const KICK: u8 = 0;
const SNARE: u8 = 2;
const CLOSED: u8 = 4;

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}
fn play() -> Playback {
    Playback::new(4.0)
}
fn machine_with(steps: &[(u8, u8)]) -> DrumMachine {
    let mut m = DrumMachine::default();
    for &(voice, step) in steps {
        m.apply(&DrumEdit::Toggle {
            pattern: 0,
            voice,
            step,
        })
        .unwrap();
    }
    m
}

#[test]
fn place_reference_keeps_previous_patterns_and_untouched_bars() {
    let mut machine = machine_with(&[(KICK, 0)]);
    let original = machine.pattern(0);
    let replacement = machine_with(&[(SNARE, 4)]).pattern(0);
    let place = |start_bar| DrumEdit::PlaceReference {
        pattern: replacement.clone(), start_bar, bars: 1, song_bars: 4
    };
    let slot = machine.apply(&place(Some(1))).unwrap().slot.unwrap();
    assert_ne!(slot, 0);
    assert_eq!(machine.pattern(0), original);
    assert_eq!(machine.chain, vec![Some(0), Some(slot), Some(0), Some(0)]);
    let next = machine.apply(&place(None)).unwrap().slot.unwrap();
    assert_ne!(next, slot);
    assert_eq!(machine.chain, vec![Some(0), Some(slot), Some(0), Some(0), Some(next)]);
    machine.apply(&DrumEdit::SetMode { mode: Mode::Pattern }).unwrap();
    let another = machine.apply(&place(Some(2))).unwrap().slot.unwrap();
    assert_eq!(machine.chain, vec![Some(0), Some(slot), Some(another), Some(0), Some(next)]);
    let saved = machine.clone();
    assert!(machine.apply(&place(Some(MAX_CHAIN as u16))).is_none());
    assert_eq!(machine, saved);
}

#[test]
fn first_reference_can_play_and_next_reference_preserves_first() {
    let mut machine = DrumMachine::default();
    let pattern = machine_with(&[(SNARE, 4)]).pattern(0);
    let edit = DrumEdit::PlaceReference { pattern, start_bar: None, bars: 1, song_bars: 0 };
    assert_eq!(machine.apply(&edit).unwrap().slot, Some(0));
    assert!(machine.has_beat());
    assert_eq!(machine.mode, Mode::Pattern);
    assert_eq!(machine.apply(&edit).unwrap().slot, Some(1));
    assert_eq!(machine.selected, 1);
    assert!(machine.pattern(0).lanes[usize::from(SNARE)].step(4).is_some());
}
fn beats(hits: &[Hit], voice: usize) -> Vec<f64> {
    hits.iter()
        .filter(|h| h.voice == voice)
        .map(|h| h.beat)
        .collect()
}
fn set_steps(m: &mut DrumMachine, voice: u8, steps: &[u8], change: StepChange) {
    m.apply(&DrumEdit::SetSteps {
        pattern: 0,
        voice,
        steps: steps.to_vec(),
        change,
    })
    .unwrap();
}

#[test]
fn swing_moves_only_the_off_sixteenths_on_the_mpc_scale() {
    assert!(close(swing_delay(50.0), 0.0));
    assert!(
        (swing_delay(54.0) - 0.08).abs() < 1e-12,
        "54 % is 0.08 of a 16th late"
    );
    assert!((swing_delay(200.0 / 3.0) - 1.0 / 3.0).abs() < 1e-12);
    assert!(close(swing_delay(75.0), 0.5));
    let mut m = machine_with(&[(CLOSED, 0), (CLOSED, 1), (CLOSED, 2), (CLOSED, 3)]);
    m.apply(&DrumEdit::SetPattern {
        pattern: 0,
        change: PatternChange {
            swing: Some(54.0),
            ..Default::default()
        },
    })
    .unwrap();
    let hits = m.hits_between(-1.0, 0.99, &play());
    let at = beats(&hits, CLOSED as usize);
    assert_eq!(at.len(), 4);
    assert!(
        close(at[0], 0.0) && close(at[2], 0.5),
        "on-steps stay: {at:?}"
    );
    assert!(close(at[1], 0.25 + 0.08 * 0.25), "{at:?}");
    assert!(close(at[3], 0.75 + 0.08 * 0.25), "{at:?}");
    // 66.7 %: the off-16th lands on the eighth-note triplet.
    m.apply(&DrumEdit::SetPattern {
        pattern: 0,
        change: PatternChange {
            swing: Some(200.0 / 3.0),
            ..Default::default()
        },
    })
    .unwrap();
    let at = beats(&m.hits_between(-1.0, 0.99, &play()), CLOSED as usize);
    assert!((at[1] - 1.0 / 3.0).abs() < 1e-9, "{at:?}");
    // A voice's own swing overrides the pattern's.
    m.apply(&DrumEdit::SetLane {
        pattern: 0,
        voice: CLOSED,
        change: LaneChange {
            swing: Some(50.0),
            ..Default::default()
        },
    })
    .unwrap();
    let at = beats(&m.hits_between(-1.0, 0.99, &play()), CLOSED as usize);
    assert!(close(at[1], 0.25));
    // Out-of-range swing is clamped.
    m.apply(&DrumEdit::SetPattern {
        pattern: 0,
        change: PatternChange {
            swing: Some(90.0),
            ..Default::default()
        },
    })
    .unwrap();
    assert_eq!(m.pattern(0).swing, 75.0);
}

#[test]
fn polymeter_lanes_loop_on_their_own_length_and_rate() {
    let mut m = machine_with(&[(KICK, 0), (CLOSED, 0), (CLOSED, 1), (SNARE, 0)]);
    m.apply(&DrumEdit::SetLane {
        pattern: 0,
        voice: KICK,
        change: LaneChange {
            length: Some(3),
            ..Default::default()
        },
    })
    .unwrap();
    m.apply(&DrumEdit::SetLane {
        pattern: 0,
        voice: CLOSED,
        change: LaneChange {
            rate: Some(2.0),
            length: Some(4),
            ..Default::default()
        },
    })
    .unwrap();
    m.apply(&DrumEdit::SetLane {
        pattern: 0,
        voice: SNARE,
        change: LaneChange {
            rate: Some(0.5),
            ..Default::default()
        },
    })
    .unwrap();
    let hits = m.hits_between(-1.0, 8.0 - 1e-6, &play());
    // Kick: every 3 sixteenths (0.75 beats), straight through the bar line.
    let kick = beats(&hits, KICK as usize);
    let want: Vec<f64> = (0..11).map(|k| k as f64 * 0.75).collect();
    assert_eq!(kick.len(), want.len(), "{kick:?}");
    assert!(kick.iter().zip(&want).all(|(a, b)| close(*a, *b)));
    // Closed hat at 32nds, 4 long: steps 0 and 1 every half beat.
    let hat = beats(&hits, CLOSED as usize);
    assert!(close(hat[0], 0.0) && close(hat[1], 0.125) && close(hat[2], 0.5));
    // Snare at eighths, 16 long: a lane cycle is 8 beats.
    assert_eq!(beats(&hits, SNARE as usize), vec![0.0]);
    let view = m.view_at(1.6, &play());
    assert_eq!(
        view.steps[KICK as usize],
        Some(0),
        "1.6 beats is the kick's 7th step: 6 % 3"
    );
    assert_eq!(view.steps[CLOSED as usize], Some(0));
    assert_eq!(view.steps[SNARE as usize], Some(3));
    assert_eq!(view.pattern, Some(0));
}

#[test]
fn ratchets_flams_and_nudges_place_hits_inside_the_step() {
    let mut m = machine_with(&[(SNARE, 4), (KICK, 8), (CLOSED, 12)]);
    set_steps(
        &mut m,
        SNARE,
        &[4],
        StepChange {
            ratchet: Some(4.0),
            ..Default::default()
        },
    );
    set_steps(
        &mut m,
        KICK,
        &[8],
        StepChange {
            flam: Some(true),
            velocity: Some(0.5),
            ..Default::default()
        },
    );
    set_steps(
        &mut m,
        CLOSED,
        &[12],
        StepChange {
            nudge: Some(-500.0),
            ..Default::default()
        },
    );
    let hits = m.hits_between(-1.0, 4.0, &play());
    let snare = beats(&hits, SNARE as usize);
    assert_eq!(snare.len(), 4);
    for (j, b) in snare.iter().enumerate() {
        assert!(close(*b, 1.0 + j as f64 * 0.0625), "{snare:?}");
    }
    let kick: Vec<_> = hits.iter().filter(|h| h.voice == 0).collect();
    assert_eq!(kick.len(), 2);
    assert!(close(kick[0].beat, 2.0 - FLAM_BEATS) && close(kick[0].velocity, 0.3));
    assert!(close(kick[1].beat, 2.0) && close(kick[1].velocity, 0.5));
    // A nudge is clamped to 23/24 of a step (960 PPQN: 230 of 240 ticks).
    assert_eq!(
        m.pattern(0).lanes[CLOSED as usize].step(12).unwrap().nudge,
        -230
    );
    let hat = beats(&hits, CLOSED as usize);
    assert!(close(hat[0], 3.0 - 0.25 * 230.0 / 240.0), "{hat:?}");
    // Every hit is reported once however the window is cut.
    let pieces: Vec<Hit> = (0..40)
        .flat_map(|i| {
            m.hits_between(
                -1.0 + i as f64 * 0.125,
                -1.0 + (i + 1) as f64 * 0.125,
                &play(),
            )
        })
        .collect();
    assert_eq!(pieces, hits);
}

#[test]
fn accents_locks_mute_and_solo_shape_the_hits() {
    let mut m = machine_with(&[(KICK, 0), (KICK, 4), (SNARE, 4)]);
    m.apply(&DrumEdit::SetAccent {
        pattern: 0,
        step: 4,
        on: true,
    })
    .unwrap();
    m.apply(&DrumEdit::SetLock {
        pattern: 0,
        voice: KICK,
        steps: vec![4],
        param: LockParam::Tune,
        value: Some(-3.0),
    })
    .unwrap();
    m.apply(&DrumEdit::SetVoice {
        voice: KICK,
        change: VoiceChange {
            decay: Some(0.9),
            ..Default::default()
        },
    })
    .unwrap();
    let hits = m.hits_between(-1.0, 3.0, &play());
    let kick: Vec<_> = hits.iter().filter(|h| h.voice == 0).collect();
    assert!(close(kick[0].velocity, DEFAULT_VELOCITY));
    assert!(
        close(kick[1].velocity, 1.0),
        "accent adds 0.25, capped at 1"
    );
    assert_eq!((kick[0].sound.tune, kick[1].sound.tune), (0.0, -3.0));
    assert_eq!(kick[1].sound.decay, 0.9);
    assert_eq!(kick[0].pad, 36);
    // Closed and open hat choke each other by default.
    assert_eq!(m.voices[4].choke, HAT_CHOKE);
    assert_eq!(m.voices[5].choke, HAT_CHOKE);
    m.apply(&DrumEdit::SetVoice {
        voice: SNARE,
        change: VoiceChange {
            solo: Some(true),
            ..Default::default()
        },
    })
    .unwrap();
    let hits = m.hits_between(-1.0, 3.0, &play());
    assert!(hits.iter().all(|h| h.voice == SNARE as usize));
    m.apply(&DrumEdit::SetVoice {
        voice: SNARE,
        change: VoiceChange {
            solo: Some(false),
            mute: Some(true),
            ..Default::default()
        },
    })
    .unwrap();
    let hits = m.hits_between(-1.0, 3.0, &play());
    assert!(hits.iter().all(|h| h.voice == KICK as usize) && hits.len() == 2);
    m.apply(&DrumEdit::ClearLocks {
        pattern: 0,
        voice: None,
        steps: None,
    })
    .unwrap();
    assert!(m.pattern(0).lanes[0].step(4).unwrap().locks.is_empty());
}

#[test]
fn probability_is_deterministic_and_rerolls_every_pass() {
    let mut m = machine_with(&[(CLOSED, 0)]);
    m.apply(&DrumEdit::SetLane {
        pattern: 0,
        voice: CLOSED,
        change: LaneChange {
            length: Some(1),
            ..Default::default()
        },
    })
    .unwrap();
    set_steps(
        &mut m,
        CLOSED,
        &[0],
        StepChange {
            probability: Some(50.0),
            ..Default::default()
        },
    );
    // A one-step lane: every sixteenth is a new pass.
    let first = m.hits_between(-1.0, 100.0, &play());
    let again = m.hits_between(-1.0, 100.0, &play());
    assert_eq!(first, again, "the same pass rolls the same");
    let played = first.len();
    assert!(
        (150..250).contains(&played),
        "about half of 400 passes: {played}"
    );
    // Another seed rolls differently, and so does each loop repeat.
    let mut other = m.clone();
    other.apply(&DrumEdit::SetSeed { seed: 99 }).unwrap();
    assert_ne!(other.hits_between(-1.0, 100.0, &play()), first);
    let looped = |cycle| {
        let mut p = play();
        p.repeat = Some(Repeat {
            lo: 0.0,
            hi: 4.0,
            cycle,
        });
        beats(&m.hits_between(-1.0, 4.0, &p), CLOSED as usize)
    };
    assert_ne!(looped(0), looped(1));
    assert_eq!(looped(1), looped(1));
    // Cycle 1 of a 4-beat repeat is song beats 4–8 played the second time:
    // its passes are 16–31, as if the song had played on.
    let straight: Vec<f64> = beats(&m.hits_between(3.99, 8.0 - 1e-6, &play()), CLOSED as usize)
        .into_iter()
        .map(|b| b - 4.0)
        .collect();
    assert_eq!(looped(1), straight);
}

#[test]
fn conditions_follow_the_lanes_passes_fills_and_repeats() {
    let mut m = machine_with(&[(KICK, 0), (SNARE, 0), (CLOSED, 0), (3, 0), (5, 0)]);
    for (voice, condition) in [
        (KICK, Condition::Ratio { a: 1, b: 4 }),
        (SNARE, Condition::NotRatio { a: 2, b: 2 }),
        (CLOSED, Condition::First),
        (3, Condition::NotFirst),
        (5, Condition::Fill),
    ] {
        set_steps(
            &mut m,
            voice,
            &[0],
            StepChange {
                condition: Some(condition),
                ..Default::default()
            },
        );
    }
    // 1-bar pattern: pass n starts at beat 4n.
    let passes = |m: &DrumMachine, p: &Playback, voice: u8| -> Vec<u64> {
        beats(&m.hits_between(-1.0, 40.0 - 1e-6, p), voice as usize)
            .into_iter()
            .map(|b| (b / 4.0) as u64)
            .collect()
    };
    assert_eq!(passes(&m, &play(), KICK), vec![0, 4, 8]);
    assert_eq!(passes(&m, &play(), SNARE), vec![0, 2, 4, 6, 8]);
    assert_eq!(passes(&m, &play(), CLOSED), vec![0]);
    assert_eq!(passes(&m, &play(), 3), (1..10).collect::<Vec<_>>());
    assert!(passes(&m, &play(), 5).is_empty());
    let mut fill = play();
    fill.fill = true;
    assert_eq!(passes(&m, &fill, 5).len(), 10);
    m.apply(&DrumEdit::SetFillEvery { bars: Some(4) }).unwrap();
    assert_eq!(passes(&m, &play(), 5), vec![3, 7]);
    // A one-bar song looping: passes count on through the repeats.
    let cycle = |m: &DrumMachine, cycle: u64, voice: u8| {
        let mut p = play();
        p.repeat = Some(Repeat {
            lo: 0.0,
            hi: 4.0,
            cycle,
        });
        !beats(&m.hits_between(-1.0, 4.0, &p), voice as usize).is_empty()
    };
    let kick: Vec<bool> = (0..8).map(|c| cycle(&m, c, KICK)).collect();
    assert_eq!(kick, [true, false, false, false, true, false, false, false]);
    assert!(
        cycle(&m, 0, CLOSED) && !cycle(&m, 1, CLOSED),
        "First: only the first time round"
    );
    let fills: Vec<bool> = (0..8).map(|c| cycle(&m, c, 5)).collect();
    assert_eq!(
        fills,
        [false, false, false, true, false, false, false, true]
    );
    // An invalid condition is not taken.
    assert!(m
        .apply(&DrumEdit::SetSteps {
            pattern: 0,
            voice: KICK,
            steps: vec![0],
            change: StepChange {
                condition: Some(Condition::Ratio { a: 5, b: 4 }),
                ..Default::default()
            },
        })
        .is_none());
}

#[test]
fn song_mode_plays_the_chain_by_reference_and_make_unique_forks() {
    let mut m = machine_with(&[(KICK, 0), (KICK, 8)]);
    m.apply(&DrumEdit::Toggle {
        pattern: 1,
        voice: SNARE,
        step: 4,
    })
    .unwrap();
    m.apply(&DrumEdit::SetMode { mode: Mode::Song }).unwrap();
    // Bars: A A B (silence) A.
    m.apply(&DrumEdit::SetChain {
        bar: 0,
        bars: 2,
        pattern: Some(0),
    })
    .unwrap();
    m.apply(&DrumEdit::SetChain {
        bar: 2,
        bars: 1,
        pattern: Some(1),
    })
    .unwrap();
    m.apply(&DrumEdit::SetChain {
        bar: 4,
        bars: 1,
        pattern: Some(0),
    })
    .unwrap();
    assert_eq!(m.chain, vec![Some(0), Some(0), Some(1), None, Some(0)]);
    assert_eq!(m.length_beats(4.0), 20.0);
    let hits = m.hits_between(-1.0, 20.0, &play());
    assert_eq!(beats(&hits, 0), vec![0.0, 2.0, 4.0, 6.0, 16.0, 18.0]);
    assert_eq!(beats(&hits, SNARE as usize), vec![9.0]);
    assert_eq!(m.view_at(13.0, &play()).pattern, None);
    // Editing A changes every bar that plays it.
    m.apply(&DrumEdit::Toggle {
        pattern: 0,
        voice: KICK,
        step: 8,
    })
    .unwrap();
    assert_eq!(
        beats(&m.hits_between(-1.0, 20.0, &play()), 0),
        vec![0.0, 4.0, 16.0]
    );
    // Make unique: the last bar gets its own copy; editing it leaves A.
    let made = m.apply(&DrumEdit::MakeUnique { bar: 4 }).unwrap();
    let copy = made.slot.unwrap();
    assert!(copy != 0 && copy != 1);
    assert_eq!(m.chain[4], Some(copy));
    assert_eq!(m.chain[0], Some(0));
    m.apply(&DrumEdit::Toggle {
        pattern: copy,
        voice: KICK,
        step: 12,
    })
    .unwrap();
    assert_eq!(
        beats(&m.hits_between(-1.0, 20.0, &play()), 0),
        vec![0.0, 4.0, 16.0, 19.0]
    );
    // Make unique on the first run forks both of its bars together.
    let made = m
        .apply(&DrumEdit::MakeUnique { bar: 1 })
        .unwrap()
        .slot
        .unwrap();
    assert_eq!(&m.chain[..2], &[Some(made), Some(made)]);
    // Insert and delete bars.
    m.apply(&DrumEdit::InsertBars { bar: 0, bars: 1 }).unwrap();
    assert_eq!(m.chain[0], None);
    m.apply(&DrumEdit::DeleteBars { bar: 0, bars: 1 }).unwrap();
    assert_eq!(m.chain[0], Some(made));
    assert!(
        m.apply(&DrumEdit::MakeUnique { bar: 3 }).is_none(),
        "a silent bar"
    );
}

#[test]
fn a_run_restarts_its_pattern_and_late_hits_keep_their_time() {
    let mut m = machine_with(&[(KICK, 0)]);
    m.apply(&DrumEdit::SetLane {
        pattern: 0,
        voice: KICK,
        change: LaneChange {
            length: Some(3),
            ..Default::default()
        },
    })
    .unwrap();
    m.apply(&DrumEdit::Toggle {
        pattern: 1,
        voice: KICK,
        step: 0,
    })
    .unwrap();
    m.apply(&DrumEdit::SetMode { mode: Mode::Song }).unwrap();
    m.apply(&DrumEdit::SetChain {
        bar: 0,
        bars: 1,
        pattern: Some(0),
    })
    .unwrap();
    m.apply(&DrumEdit::SetChain {
        bar: 1,
        bars: 1,
        pattern: Some(1),
    })
    .unwrap();
    m.apply(&DrumEdit::SetChain {
        bar: 2,
        bars: 1,
        pattern: Some(0),
    })
    .unwrap();
    let kick = beats(&m.hits_between(-1.0, 12.0, &play()), 0);
    // Bar 0: 0, .75 … 3.75; bar 1: pattern 1 at 4; bar 2 restarts at 8.
    assert_eq!(kick[..6], [0.0, 0.75, 1.5, 2.25, 3.0, 3.75]);
    assert_eq!(kick[6], 4.0);
    assert_eq!(kick[7], 8.0);
    // A late nudge on a run's last step plays where it falls, in the next
    // run's time; that run's own first hit plays too.
    m.apply(&DrumEdit::SetLane {
        pattern: 1,
        voice: KICK,
        change: LaneChange {
            length: Some(16),
            ..Default::default()
        },
    })
    .unwrap();
    m.apply(&DrumEdit::Toggle {
        pattern: 1,
        voice: KICK,
        step: 15,
    })
    .unwrap();
    m.apply(&DrumEdit::SetPattern {
        pattern: 1,
        change: PatternChange {
            swing: Some(75.0),
            ..Default::default()
        },
    })
    .unwrap();
    m.apply(&DrumEdit::SetSteps {
        pattern: 1,
        voice: KICK,
        steps: vec![15],
        change: StepChange {
            nudge: Some(230.0),
            ..Default::default()
        },
    })
    .unwrap();
    let hits = m.hits_between(3.99, 8.5, &play());
    let late: Vec<f64> = hits.iter().filter(|h| h.slot == 1).map(|h| h.beat).collect();
    assert_eq!(late.len(), 2);
    assert!(close(late[1], 7.75 + 0.125 + 230.0 / 240.0 * 0.25), "{late:?}");
    assert!(hits.iter().any(|h| h.slot == 0 && close(h.beat, 8.0)));
    // Each hit is known by its step, sub-hit and pass, not its time.
    let ids: Vec<_> = hits.iter().map(Hit::id).collect();
    assert!(ids.iter().all(|id| ids.iter().filter(|x| *x == id).count() == 1));
}

#[test]
fn a_queued_pattern_takes_over_at_its_bar_line() {
    let mut m = machine_with(&[(KICK, 0), (KICK, 4), (KICK, 8), (KICK, 12)]);
    m.apply(&DrumEdit::Toggle {
        pattern: 17,
        voice: SNARE,
        step: 0,
    })
    .unwrap();
    m.apply(&DrumEdit::Select { pattern: 17 }).unwrap();
    let mut p = play();
    p.switch = Some(Switch {
        from: 0,
        from_anchor: None,
        at: 4.0,
    });
    let hits = m.hits_between(-1.0, 8.0 - 1e-6, &p);
    assert_eq!(beats(&hits, 0), vec![0.0, 1.0, 2.0, 3.0]);
    assert_eq!(beats(&hits, SNARE as usize), vec![4.0]);
    assert_eq!(m.view_at(2.0, &p).queued, Some(17));
    assert_eq!(m.view_at(2.0, &p).pattern, Some(0));
    assert_eq!(m.view_at(5.0, &p).queued, None);
    // Pattern mode's song length: the selected pattern in whole bars.
    m.apply(&DrumEdit::SetPattern {
        pattern: 17,
        change: PatternChange {
            length: Some(20),
            ..Default::default()
        },
    })
    .unwrap();
    assert_eq!(m.length_beats(4.0), 8.0);
    assert_eq!(m.length_beats(3.0), 6.0);
}

#[test]
fn pattern_edits_copy_paste_duplicate_double_and_clear() {
    let mut m = machine_with(&[(KICK, 0), (SNARE, 4), (CLOSED, 2)]);
    m.apply(&DrumEdit::SetAccent {
        pattern: 0,
        step: 4,
        on: true,
    })
    .unwrap();
    // A toggle on and off again leaves nothing behind.
    let before = m.clone();
    m.apply(&DrumEdit::Toggle {
        pattern: 5,
        voice: 1,
        step: 3,
    })
    .unwrap();
    m.apply(&DrumEdit::Toggle {
        pattern: 5,
        voice: 1,
        step: 3,
    })
    .unwrap();
    assert_eq!(m, before);
    // No change, no edit.
    assert!(m
        .apply(&DrumEdit::Paint {
            pattern: 0,
            voice: KICK,
            steps: vec![0],
            on: true,
            velocity: None,
        })
        .is_none());
    assert!(m
        .apply(&DrumEdit::Toggle {
            pattern: 0,
            voice: 12,
            step: 0
        })
        .is_none());
    assert!(m
        .apply(&DrumEdit::Toggle {
            pattern: 128,
            voice: 0,
            step: 0
        })
        .is_none());
    assert!(m
        .apply(&DrumEdit::Toggle {
            pattern: 0,
            voice: 0,
            step: 64
        })
        .is_none());
    // Paint a drag on, then off.
    m.apply(&DrumEdit::Paint {
        pattern: 0,
        voice: CLOSED,
        steps: vec![6, 10, 14],
        on: true,
        velocity: Some(0.4),
    })
    .unwrap();
    assert_eq!(m.pattern(0).lanes[4].steps.len(), 4);
    assert_eq!(m.pattern(0).lanes[4].step(10).unwrap().velocity, 0.4);
    // Copy and paste into another slot.
    let copied = m.pattern(0);
    let pasted = m
        .apply(&DrumEdit::Paste {
            to: 33,
            pattern: copied.clone(),
        })
        .unwrap();
    assert_eq!(pasted.slot, Some(33));
    assert_eq!(m.pattern(33).lanes, copied.lanes);
    // Duplicate into the first free slot.
    let dup = m.apply(&DrumEdit::Duplicate { from: 0, to: None }).unwrap();
    assert_eq!(dup.slot, Some(1));
    assert_eq!(m.pattern(1).accents, vec![4]);
    // Double: 32 steps, the steps and accents repeated.
    m.apply(&DrumEdit::Double { pattern: 1 }).unwrap();
    let doubled = m.pattern(1);
    assert_eq!(doubled.length, 32);
    assert_eq!(doubled.accents, vec![4, 20]);
    let snare: Vec<u8> = doubled.lanes[2].steps.iter().map(|s| s.at).collect();
    assert_eq!(snare, vec![4, 20]);
    m.apply(&DrumEdit::Double { pattern: 1 }).unwrap();
    assert!(
        m.apply(&DrumEdit::Double { pattern: 1 }).is_none(),
        "64 is the most"
    );
    // Clear a voice, then the pattern.
    m.apply(&DrumEdit::ClearVoice {
        pattern: 1,
        voice: CLOSED,
    })
    .unwrap();
    assert!(m.pattern(1).lanes[4].steps.is_empty());
    m.apply(&DrumEdit::ClearPattern { pattern: 1 }).unwrap();
    assert_eq!(m.pattern(1), Pattern::new(1));
    assert!(m.apply(&DrumEdit::ClearPattern { pattern: 1 }).is_none());
    // Kit, accent amount and seed.
    assert!(m
        .apply(&DrumEdit::SetKit {
            kit: "Bad Kit".into()
        })
        .is_none());
    m.apply(&DrumEdit::SetKit {
        kit: "dusty".into(),
    })
    .unwrap();
    assert_eq!(m.kit, "dusty");
    m.apply(&DrumEdit::SetAccentAmount { amount: 3.0 }).unwrap();
    assert_eq!(m.accent, 1.0);
}

#[test]
fn live_hits_record_onto_the_swung_grid() {
    let mut m = machine_with(&[]);
    m.apply(&DrumEdit::SetPattern {
        pattern: 0,
        change: PatternChange {
            swing: Some(60.0),
            ..Default::default()
        },
    })
    .unwrap();
    let p = play();
    // Step 1 sounds at 0.25 + 0.2 × 0.25 = 0.3 with 60 % swing. A hit at
    // 0.31, quantized: step 1, no nudge (it keeps the swing).
    let r = m
        .record_hit(
            SNARE as usize,
            0.31,
            0.9,
            Quantize::Sixteenth,
            1.0,
            false,
            &p,
        )
        .unwrap();
    assert_eq!((r.slot, r.step), (0, 1));
    assert!(close(r.beat, 0.3));
    let step = *m.pattern(0).lanes[2].step(1).unwrap();
    assert_eq!((step.nudge, step.velocity), (0, 0.9));
    // Half strength: half way from 0.31 to 0.3, the rest kept as nudge.
    let r = m
        .record_hit(
            KICK as usize,
            0.31,
            0.7,
            Quantize::Sixteenth,
            0.5,
            false,
            &p,
        )
        .unwrap();
    assert_eq!(r.step, 1);
    let nudge = m.pattern(0).lanes[0].step(1).unwrap().nudge;
    assert_eq!(nudge, (0.005 / 0.25 * 240.0f64).round() as i16);
    // Unquantized: the whole offset is the nudge.
    m.record_hit(CLOSED as usize, 1.03, 0.5, Quantize::Off, 1.0, false, &p)
        .unwrap();
    assert_eq!(m.pattern(0).lanes[4].step(4).unwrap().nudge, 29);
    // 32nds: a hit near the middle of two steps keeps a half-step nudge.
    let r = m
        .record_hit(3, 2.14, 0.5, Quantize::ThirtySecond, 1.0, false, &p)
        .unwrap();
    assert_eq!(r.step, 8);
    assert!(close(r.beat, (2.0 + 2.3) / 2.0), "{}", r.beat);
    // Triplets: a hit near 1/6 beat lands on the triplet.
    let r = m
        .record_hit(5, 3.17, 0.5, Quantize::Triplet, 1.0, false, &p)
        .unwrap();
    assert!(
        (r.beat - (3.0 + 1.0 / 6.0)).abs() < 0.25 / 240.0,
        "{}",
        r.beat
    );
    // A hit just before the downbeat of the next lane cycle wraps to step 0.
    let r = m
        .record_hit(1, 3.99, 0.5, Quantize::Sixteenth, 1.0, false, &p)
        .unwrap();
    assert_eq!(r.step, 0);
    assert!(close(r.beat, 4.0));
    // Erase removes the step there.
    m.record_hit(
        SNARE as usize,
        0.29,
        0.5,
        Quantize::Sixteenth,
        1.0,
        true,
        &p,
    )
    .unwrap();
    assert!(m.pattern(0).lanes[2].step(1).is_none());
    assert!(m
        .record_hit(
            SNARE as usize,
            0.29,
            0.5,
            Quantize::Sixteenth,
            1.0,
            true,
            &p
        )
        .is_none());
}

#[test]
fn a_saved_machine_round_trips_and_bad_values_are_dropped() {
    let mut m = machine_with(&[(KICK, 0), (SNARE, 4)]);
    set_steps(
        &mut m,
        SNARE,
        &[4],
        StepChange {
            probability: Some(40.0),
            ratchet: Some(3.0),
            nudge: Some(-12.0),
            condition: Some(Condition::NotRatio { a: 1, b: 3 }),
            flam: Some(true),
            velocity: Some(0.33),
        },
    );
    m.apply(&DrumEdit::SetLock {
        pattern: 0,
        voice: SNARE,
        steps: vec![4],
        param: LockParam::Pan,
        value: Some(-0.5),
    })
    .unwrap();
    m.apply(&DrumEdit::SetLane {
        pattern: 0,
        voice: SNARE,
        change: LaneChange {
            length: Some(12),
            rate: Some(1.5),
            swing: Some(58.0),
        },
    })
    .unwrap();
    m.apply(&DrumEdit::SetMode { mode: Mode::Song }).unwrap();
    m.apply(&DrumEdit::SetChain {
        bar: 1,
        bars: 2,
        pattern: Some(0),
    })
    .unwrap();
    m.apply(&DrumEdit::SetFillEvery { bars: Some(8) }).unwrap();
    let value = serde_json::to_value(&m).unwrap();
    assert_eq!(value["chain"], json!([null, 0, 0]));
    assert_eq!(value["fillEvery"], json!(8));
    let step = &value["patterns"][0]["lanes"][2]["steps"][0];
    assert_eq!(
        step["condition"],
        json!({"kind": "notRatio", "a": 1, "b": 3})
    );
    assert_eq!(step["locks"], json!({"pan": -0.5}));
    // A plain step stores only where it is and how hard.
    assert_eq!(
        value["patterns"][0]["lanes"][0]["steps"][0],
        json!({"at": 0, "velocity": 0.8})
    );
    assert_eq!(DrumMachine::read(&value), Some(m.clone()));
    let back: DrumMachine = serde_json::from_value(value.clone()).unwrap();
    assert_eq!(back, m);
    // Bad values fall back or drop; the machine still opens.
    let bad = json!({
        "kit": "../../etc",
        "mode": "jam",
        "selected": 400,
        "seed": -1,
        "accent": 9,
        "fillEvery": 1,
        "voices": [{"level": 4, "pan": -0.25, "tune": "x", "choke": 99, "mute": true}, 7],
        "patterns": [
            {"slot": 3, "length": 99, "swing": 20, "accents": [1, 1, 70, -2, 0.5],
             "lanes": [{"length": 0, "rate": 3, "swing": 80, "steps": [
                {"at": 2, "velocity": 2, "probability": 101, "ratchet": 9, "nudge": 999,
                 "condition": {"kind": "ratio", "a": 3, "b": 2}, "locks": {"tune": 99, "level": 0.5}},
                {"at": 2, "velocity": 0.1},
                {"at": 64},
                {"velocity": 0.5},
                "nope"
             ]}]},
            {"slot": 3, "length": 4},
            {"slot": 900},
            {"length": 8},
            null
        ],
        "chain": [1, null, 200, "x", 2.5, 3, null, null]
    });
    let read = DrumMachine::read(&bad).unwrap();
    assert_eq!(read.kit, DEFAULT_KIT);
    assert_eq!(read.mode, Mode::Pattern);
    assert_eq!(
        (read.selected, read.seed, read.accent),
        (0, DEFAULT_SEED, DEFAULT_ACCENT)
    );
    assert_eq!(read.fill_every, None);
    assert_eq!(read.voices.len(), VOICES);
    assert_eq!(
        (
            read.voices[0].level,
            read.voices[0].pan,
            read.voices[0].tune
        ),
        (0.8, -0.25, 0.0)
    );
    assert!(read.voices[0].mute);
    assert_eq!(read.voices[0].choke, 0);
    assert_eq!(read.voices[1], Voice::new(1));
    assert_eq!(
        read.voices[4].choke, HAT_CHOKE,
        "a missing voice keeps its default choke"
    );
    assert_eq!(
        read.patterns.len(),
        1,
        "one slot 3 (the first), nothing else valid"
    );
    let p = &read.patterns[0];
    assert_eq!((p.slot, p.length, p.swing), (3, 16, 50.0));
    assert_eq!(p.accents, vec![1]);
    let lane = &p.lanes[0];
    assert_eq!((lane.length, lane.rate, lane.swing), (None, None, None));
    assert_eq!(
        lane.steps.len(),
        1,
        "duplicates, bad indexes and non-objects dropped"
    );
    let s = lane.steps[0];
    assert_eq!(
        (s.at, s.velocity, s.probability, s.ratchet, s.nudge),
        (2, 0.8, 100, 1, 0)
    );
    assert_eq!(s.condition, Condition::Always);
    assert_eq!(
        s.locks,
        Locks {
            level: Some(0.5),
            ..Locks::default()
        }
    );
    assert_eq!(read.chain, vec![Some(1), None, None, None, None, Some(3)]);
    assert_eq!(DrumMachine::read(&json!([1, 2])), None);
    assert_eq!(DrumMachine::read(&json!({})), Some(DrumMachine::default()));
}

#[test]
fn edits_arrive_as_tagged_json() {
    let edit: DrumEdit = serde_json::from_value(json!({
        "kind": "paint", "pattern": 2, "voice": 4, "steps": [0, 2, 4], "on": true
    }))
    .unwrap();
    assert_eq!(
        edit,
        DrumEdit::Paint {
            pattern: 2,
            voice: 4,
            steps: vec![0, 2, 4],
            on: true,
            velocity: None
        }
    );
    let edit: DrumEdit = serde_json::from_value(json!({
        "kind": "recordHit", "pad": 38, "velocity": 0.7
    }))
    .unwrap();
    assert_eq!(
        edit,
        DrumEdit::RecordHit {
            pad: 38,
            velocity: 0.7,
            quantize: Quantize::Sixteenth,
            strength: 1.0,
            erase: false
        }
    );
    let edit: DrumEdit = serde_json::from_value(json!({
        "kind": "setSteps", "pattern": 0, "voice": 1, "steps": [3],
        "change": {"condition": {"kind": "fill"}, "ratchet": 2}
    }))
    .unwrap();
    assert!(
        matches!(edit, DrumEdit::SetSteps { change: StepChange { ratchet: Some(r), condition: Some(Condition::Fill), .. }, .. } if r == 2.0)
    );
    assert_eq!(voice_for_pad(42), Some(4));
    assert_eq!(voice_for_pad(60), None);
}

/// The edits in `tests/drums/edit-parity.json`, applied in order, leave the
/// machines it lists; `tests/drums-model.mjs` runs the same list through
/// drum-model.ts. `NOTE_WRITE_DRUM_PARITY=1` rewrites the expectations.
#[test]
fn edits_match_the_shared_parity_list() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../tests/drums/edit-parity.json");
    let mut fixture: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let write = std::env::var_os("NOTE_WRITE_DRUM_PARITY").is_some();
    let mut m = DrumMachine::default();
    for case in fixture["cases"].as_array_mut().unwrap() {
        let edit: DrumEdit = serde_json::from_value(case["edit"].clone()).unwrap();
        let got = m
            .apply(&edit)
            .map(|_| serde_json::to_value(&m).unwrap())
            .unwrap_or(Value::Null);
        if write {
            case["expect"] = got;
        } else {
            assert_eq!(got, case["expect"], "{}", case["edit"]);
        }
    }
    if write {
        std::fs::write(path, serde_json::to_string_pretty(&fixture).unwrap() + "\n").unwrap();
    }
}

#[test]
fn a_lane_is_written_whole_and_a_pattern_named() {
    let mut m = DrumMachine::default();
    let edit: DrumEdit = serde_json::from_value(json!({
        "kind": "setLaneSteps", "pattern": 1, "voice": 2, "length": 6, "rate": 2,
        "steps": [{"at": 5, "velocity": 0.4}, {"at": 0, "velocity": 0.9, "nudge": 12}]
    }))
    .unwrap();
    m.apply(&edit).unwrap();
    let lane = &m.pattern(1).lanes[2];
    assert_eq!((lane.length, lane.rate), (Some(6), Some(2.0)));
    assert_eq!(lane.steps.iter().map(|s| s.at).collect::<Vec<_>>(), [0, 5]);
    assert_eq!(lane.steps[0].nudge, 12);
    // Refused whole: a bad rate leaves the steps as they were.
    let bad = DrumEdit::SetLaneSteps {
        pattern: 1,
        voice: 2,
        steps: vec![],
        length: None,
        rate: Some(3.0),
        swing: None,
    };
    assert_eq!(m.apply(&bad), None);
    assert_eq!(m.pattern(1).lanes[2].steps.len(), 2);
    // Names: sanitized, at most 24 characters, saved and read back.
    assert_eq!(sanitize_name("  Fill\n in "), Some("Fill in".into()));
    assert_eq!(sanitize_name("\t \u{7}"), None);
    assert_eq!(sanitize_name(&"é".repeat(30)).unwrap().chars().count(), MAX_NAME);
    m.apply(&DrumEdit::SetName {
        pattern: 1,
        name: Some(" Fill ".into()),
    })
    .unwrap();
    let value = serde_json::to_value(&m).unwrap();
    assert_eq!(value["patterns"][0]["name"], json!("Fill"));
    assert_eq!(DrumMachine::read(&value), Some(m.clone()));
    let mut stored = value.clone();
    stored["patterns"][0]["name"] = json!("\u{0}Bad\u{1b}name that is far too long to keep");
    assert_eq!(
        DrumMachine::read(&stored).unwrap().pattern(1).name.as_deref(),
        Some("Bad name that is far too")
    );
    assert!(m
        .apply(&DrumEdit::SetName {
            pattern: 1,
            name: None
        })
        .is_some());
    assert_eq!(m.pattern(1).name, None);
}

/// Swing is a groove on the song's sixteenths, in absolute time: at 1× the
/// odd steps move (MPC); at other rates a step moves where the swung
/// sixteenth grid puts it: an off-sixteenth moves by the full swing, an
/// eighth line never moves, and steps between keep their order.
#[test]
fn swing_moves_off_sixteenths_in_absolute_time_at_every_rate() {
    let at_rate = |rate: f64| {
        let mut m = DrumMachine::default();
        for step in 0..4 {
            m.apply(&DrumEdit::Toggle {
                pattern: 0,
                voice: CLOSED,
                step,
            })
            .unwrap();
        }
        // (1× is the default: no change.)
        let _ = m.apply(&DrumEdit::SetLane {
            pattern: 0,
            voice: CLOSED,
            change: LaneChange {
                rate: Some(rate),
                ..Default::default()
            },
        });
        m.apply(&DrumEdit::SetPattern {
            pattern: 0,
            change: PatternChange {
                swing: Some(75.0),
                ..Default::default()
            },
        })
        .unwrap();
        beats(&m.hits_between(-1.0, 1.99, &play()), CLOSED as usize)
    };
    let all_close = |a: Vec<f64>, b: &[f64]| a.len() == b.len() && a.iter().zip(b).all(|(x, y)| close(*x, *y));
    // 1×: every other step, half a sixteenth late at 75 % (as before).
    let one = at_rate(1.0);
    assert!(all_close(one.clone(), &[0.0, 0.375, 0.5, 0.875]), "{one:?}");
    // ½× (eighths): every step is on an eighth line: none moves.
    let half = at_rate(0.5);
    assert!(all_close(half.clone(), &[0.0, 0.5, 1.0, 1.5]), "{half:?}");
    // 2× (32nds): the off-sixteenth (step 2) moves the full swing; the
    // 32nds between follow the swung grid, in order.
    let double = at_rate(2.0);
    assert!(all_close(double.clone(), &[0.0, 0.1875, 0.375, 0.4375]), "{double:?}");
    // 1.5× (sixteenth triplets): steps on the beat stay, the rest bend
    // with the grid, in order.
    let triplet = at_rate(1.5);
    assert!(close(triplet[0], 0.0) && triplet.windows(2).all(|w| w[0] < w[1]), "{triplet:?}");
    assert!(close(triplet[3], 0.5 + 0.0), "a beat's half is an eighth line: {triplet:?}");
}

/// The views and grid hits in `tests/drums/view-parity.json`: a pattern
/// switched while playing is anchored at the switch and counts its passes
/// from there; a chain run counts from its first bar. `tests/drums-model.mjs`
/// checks drum-model.ts `viewAt` and `gridHits` against the same list.
#[test]
fn views_and_hits_match_the_shared_parity_list() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../tests/drums/view-parity.json");
    let fixture: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let opt = |v: &Value| v.as_f64();
    for machine in fixture["machines"].as_array().unwrap() {
        let mut m = DrumMachine::default();
        for edit in machine["edits"].as_array().unwrap() {
            let edit: DrumEdit = serde_json::from_value(edit.clone()).unwrap();
            m.apply(&edit).unwrap_or_else(|| panic!("{edit:?} changed nothing"));
        }
        for case in machine["cases"].as_array().unwrap() {
            let name = case["name"].as_str().unwrap();
            let p = &case["play"];
            let mut play = Playback::new(p["bar"].as_f64().unwrap());
            play.anchor = opt(&p["anchor"]);
            play.switch = p["switch"].as_object().map(|s| Switch {
                from: s["from"].as_u64().unwrap() as u16,
                from_anchor: opt(&s["fromAnchor"]),
                at: s["at"].as_f64().unwrap(),
            });
            for v in case["views"].as_array().unwrap() {
                let view = m.view_at(v["beat"].as_f64().unwrap(), &play);
                let got = json!({"pattern": view.pattern, "queued": view.queued, "steps": view.steps});
                assert_eq!(got, v["expect"], "{name}: view at {}", v["beat"]);
            }
            for w in case["hits"].as_array().unwrap() {
                let hits = m.hits_between(w["from"].as_f64().unwrap(), w["to"].as_f64().unwrap(), &play);
                let got: Vec<Value> = hits
                    .iter()
                    .map(|h| json!([h.beat, h.voice, h.slot, h.step, h.pass]))
                    .collect();
                let want: Vec<Value> = w["expect"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|h| {
                        let h = h.as_array().unwrap();
                        json!([h[0].as_f64().unwrap(), h[1], h[2], h[3], h[4]])
                    })
                    .collect();
                assert_eq!(got, want, "{name}: hits in ({}, {}]", w["from"], w["to"]);
            }
        }
    }
}

fn sample(n: u8, name: &str) -> PadSample {
    PadSample::new(&format!("{:02x}", n).repeat(32), name).unwrap()
}

#[test]
fn a_voice_plays_a_user_sample_by_hash_and_clearing_it_returns_to_the_kit() {
    let mut m = machine_with(&[(0, 0), (4, 2)]);
    assert!(!m.uses_samples());
    let kick = sample(0xab, "Kick 01.wav");
    m.apply(&DrumEdit::SetSample {
        voice: 0,
        sample: Some(kick.clone()),
    })
    .unwrap();
    // The same recording on another voice shares its entry.
    m.apply(&DrumEdit::SetSample {
        voice: 2,
        sample: Some(kick.clone()),
    })
    .unwrap();
    assert!(m.uses_samples());
    assert_eq!(m.samples, vec![kick.clone()]);
    assert_eq!(m.voice_sample(0), Some(&kick));
    assert_eq!(m.voice_sample(2), Some(&kick));
    // The hits carry the sample's key; others none.
    let hits = m.hits_between(-1.0, 4.0, &play());
    assert!(hits
        .iter()
        .filter(|h| h.voice == 0)
        .all(|h| h.sound.sample == Some(kick.key())));
    assert!(hits.iter().filter(|h| h.voice == 4).all(|h| h.sound.sample.is_none()));
    assert_eq!(kick.key(), 0xabab_abab_abab_abab);
    // A bad hash or an empty name is refused.
    assert!(m
        .apply(&DrumEdit::SetSample {
            voice: 1,
            sample: Some(PadSample {
                hash: "nope".into(),
                name: "x".into()
            }),
        })
        .is_none());
    // Clearing goes back to the kit's voice; the unused entry goes.
    m.apply(&DrumEdit::SetSample {
        voice: 0,
        sample: None,
    })
    .unwrap();
    assert_eq!(m.voices[0].sample, None);
    m.apply(&DrumEdit::SetSample {
        voice: 2,
        sample: None,
    })
    .unwrap();
    assert!(m.samples.is_empty() && !m.uses_samples());
    assert_eq!(m, machine_with(&[(0, 0), (4, 2)]));
}

#[test]
fn the_sample_table_round_trips_and_is_read_leniently() {
    let mut m = machine_with(&[(0, 0)]);
    let (a, b) = (sample(1, "Snare.aif"), sample(2, "  Open\nhat  .wav"));
    assert_eq!(b.name, "Open hat .wav");
    m.apply(&DrumEdit::SetSample {
        voice: 5,
        sample: Some(b.clone()),
    })
    .unwrap();
    m.apply(&DrumEdit::SetSample {
        voice: 2,
        sample: Some(a.clone()),
    })
    .unwrap();
    // Voice order: the snare (voice 2) first.
    assert_eq!(m.samples, vec![a.clone(), b.clone()]);
    let value = serde_json::to_value(&m).unwrap();
    assert_eq!(value["voices"][2]["sample"], 0);
    assert_eq!(value["voices"][5]["sample"], 1);
    assert!(value["voices"][0].get("sample").is_none());
    assert_eq!(DrumMachine::read(&value).unwrap(), m);
    // A broken entry leaves its voice on the kit; a bad index too.
    let mut broken = value.clone();
    broken["samples"][1]["hash"] = json!("zz");
    broken["voices"][3]["sample"] = json!(7);
    let read = DrumMachine::read(&broken).unwrap();
    assert_eq!(read.voice_sample(2), Some(&a));
    assert_eq!(read.voice_sample(5), None);
    assert_eq!(read.voices[3].sample, None);
    assert_eq!(read.samples, vec![a]);
    // Without samples nothing is written for them.
    let plain = serde_json::to_value(machine_with(&[(0, 0)])).unwrap();
    assert!(plain.get("samples").is_none());
    assert!(plain["voices"][0].get("sample").is_none());
}

#[test]
fn a_kit_sound_saves_and_loads_whole_and_keeps_the_mix() {
    let mut m = machine_with(&[(0, 0)]);
    m.apply(&DrumEdit::SetVoice {
        voice: 1,
        change: VoiceChange {
            tune: Some(-3.0),
            decay: Some(0.2),
            mute: Some(true),
            ..Default::default()
        },
    })
    .unwrap();
    m.apply(&DrumEdit::SetSample {
        voice: 0,
        sample: Some(sample(9, "Boom.flac")),
    })
    .unwrap();
    m.apply(&DrumEdit::SetKit {
        kit: "note-kit-tight".into(),
    })
    .unwrap();
    let sound = m.kit_sound();
    assert_eq!(sound.kit, "note-kit-tight");
    assert_eq!(sound.hashes().count(), 1);
    let stored = serde_json::to_value(&sound).unwrap();
    assert_eq!(KitSound::read(&stored).unwrap(), sound);
    // Another song loads it: its sound, not its mix.
    let mut other = machine_with(&[(4, 4)]);
    other
        .apply(&DrumEdit::SetVoice {
            voice: 3,
            change: VoiceChange {
                solo: Some(true),
                ..Default::default()
            },
        })
        .unwrap();
    other.apply(&DrumEdit::LoadKit { sound: sound.clone(), id: None }).unwrap();
    assert_eq!(other.kit, "note-kit-tight");
    assert_eq!(other.voices[1].tune, -3.0);
    assert!(!other.voices[1].mute, "mute is the song's");
    assert!(other.voices[3].solo, "solo is the song's");
    assert_eq!(other.voice_sample(0), m.voice_sample(0));
    assert_eq!(other.kit_sound(), sound);
    // Loading it again changes nothing (not an undo step).
    assert!(other.apply(&DrumEdit::LoadKit { sound, id: None }).is_none());
    // A stored kit with a bad voice and an unknown stock kit still loads.
    let mut odd = stored.clone();
    odd["kit"] = json!("Not A Kit");
    odd["voices"][4]["level"] = json!("loud");
    let read = KitSound::read(&odd).unwrap();
    assert_eq!(read.kit, DEFAULT_KIT);
    assert_eq!(read.voices[4].level, Voice::new(4).level);
}

#[test]
fn step_locks_shape_a_sampled_voices_hits() {
    let mut m = machine_with(&[(0, 0), (0, 4)]);
    let kick = sample(0x5a, "Kick.wav");
    m.apply(&DrumEdit::SetSample {
        voice: 0,
        sample: Some(kick.clone()),
    })
    .unwrap();
    m.apply(&DrumEdit::SetLock {
        pattern: 0,
        voice: 0,
        steps: vec![4],
        param: LockParam::Tune,
        value: Some(-7.0),
    })
    .unwrap();
    m.apply(&DrumEdit::SetLock {
        pattern: 0,
        voice: 0,
        steps: vec![4],
        param: LockParam::Decay,
        value: Some(0.1),
    })
    .unwrap();
    let hits: Vec<Hit> = m
        .hits_between(-1.0, 2.0, &play())
        .into_iter()
        .filter(|h| h.voice == 0)
        .collect();
    assert_eq!(hits.len(), 2);
    assert!(hits.iter().all(|h| h.sound.sample == Some(kick.key())));
    assert_eq!((hits[0].sound.tune, hits[0].sound.decay), (0.0, 0.5));
    assert_eq!((hits[1].sound.tune, hits[1].sound.decay), (-7.0, 0.1));
}
