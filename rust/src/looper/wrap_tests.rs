//! What is played around the moment the loop comes round, handled a little
//! later than it was heard, as every host does.
use super::recording_tests::{capture, close, Host};
use super::*;
use crate::loop_format::EDITING_VERSION;

/// How long after it was heard an event is handled, in seconds.
const LATE: f64 = 0.04;
/// 120 beats a minute.
const BEAT: f64 = 0.5;

fn looper(merges: bool) -> Looper {
    Looper::new(Config {
        midi_cycle_takes: !merges,
        ..Config::default()
    })
}
/// An eight-beat song that cycles `lo`..`lo + 4`, recording on track 2 from
/// the top of the cycle.
fn recording(looper: &Looper, lo: f64) -> Host {
    let mut host = Host::new();
    host.load(
        looper,
        serde_json::json!({"version":EDITING_VERSION,"length":8,"layers":[{"track":0,"notes":[{"beat":0,"duration":1,"midi":36,"velocity":0.5}]}]}),
    );
    assert!(host.bool(looper, Command::SetCycle(Some(lo), Some(lo + 4.0))));
    host.run(looper, Command::Arm(1.0));
    host
}
/// Play `keys` (pitch, struck, let go: beats since Record as they were
/// heard), each handled `late` seconds after it was heard.
fn play(host: &mut Host, looper: &Looper, keys: &[(f64, f64, f64)], late: f64) {
    let start = host.time;
    let mut events: Vec<(f64, bool, f64)> = keys
        .iter()
        .flat_map(|&(midi, on, off)| [(on, true, midi), (off, false, midi)])
        .collect();
    events.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (beat, on, midi) in events {
        let heard = start + beat * BEAT;
        host.tick_to(looper, heard + late);
        host.run(looper, capture(on, midi, Some(heard)));
    }
}
/// Each recorded take's notes on track 2, as (pitch, beat, length).
fn recorded(host: &mut Host, looper: &Looper) -> Vec<Vec<(f64, f64, f64)>> {
    let doc = host.document(looper);
    let layers = doc.layers.iter().filter(|l| l.track == 1.0);
    layers
        .map(|l| l.notes.iter().map(|n| (n.midi, n.beat, n.duration)).collect())
        .collect()
}
fn take(
    keys: &[(f64, f64, f64)],
    lo: f64,
    merges: bool,
    set: &[Command],
    stop: f64,
) -> Vec<Vec<(f64, f64, f64)>> {
    let looper = looper(merges);
    let mut host = recording(&looper, lo);
    for command in set {
        host.run(&looper, command.clone());
    }
    host.run(&looper, Command::Record);
    let start = host.time;
    play(&mut host, &looper, keys, LATE);
    host.tick_to(&looper, start + stop * BEAT);
    host.run(&looper, Command::Stop(String::new()));
    recorded(&mut host, &looper)
}
fn same(got: &[Vec<(f64, f64, f64)>], want: &[&[(f64, f64, f64)]]) {
    assert_eq!(got.len(), want.len(), "{got:?}");
    for (got, want) in got.iter().zip(want) {
        assert_eq!(got.len(), want.len(), "{got:?} for {want:?}");
        for (g, w) in got.iter().zip(*want) {
            assert!(g.0 == w.0 && close(g.1, w.1) && close(g.2, w.2), "{got:?} for {want:?}");
        }
    }
}

/// The first key of each case fills the first pass.
const FIRST: (f64, f64, f64) = (60.0, 1.0, 1.5);

#[test]
fn a_key_struck_just_before_the_wrap_is_the_next_takes_downbeat() {
    for lo in [0.0, 4.0] {
        let first = (60.0, lo + 1.0, 0.5);
        // Struck a hair early, let go in the pass or held to its end, whether
        // the key reaches the looper before the wrap (3.9) or after it (3.95).
        for on in [3.9, 3.95] {
            let short = take(&[FIRST, (62.0, on, 5.0)], lo, false, &[], 7.0);
            same(&short, &[&[first], &[(62.0, lo, 1.0)]]);
            // Held over several passes, it is in the one it was struck for.
            let long = take(&[FIRST, (62.0, on, 14.0), (64.0, 14.5, 15.0)], lo, false, &[], 15.5);
            same(&long, &[&[first], &[(62.0, lo, 4.0)], &[(64.0, lo + 2.5, 0.5)]]);
        }
        // Mostly before the wrap: the end of the take it was played in.
        let tail = take(&[FIRST, (62.0, 3.9, 4.03), (64.0, 5.0, 5.5)], lo, false, &[], 7.0);
        same(&tail, &[&[first, (62.0, lo + 3.9, 0.1)], &[(64.0, lo + 1.0, 0.5)]]);
        // A key held into the wrap from well before it stays there.
        let push = take(&[FIRST, (62.0, 3.75, 5.0), (64.0, 5.5, 6.0)], lo, false, &[], 7.0);
        same(&push, &[&[first, (62.0, lo + 3.75, 0.25)], &[(64.0, lo + 1.5, 0.5)]]);
    }
}

#[test]
fn a_key_still_down_at_the_stop_is_kept_where_it_mostly_sounds() {
    let stopped = |on: f64, stop: f64| {
        let looper = looper(false);
        let mut host = recording(&looper, 0.0);
        host.run(&looper, Command::Record);
        play(&mut host, &looper, &[FIRST], LATE);
        host.tick_to(&looper, on * BEAT + LATE);
        host.run(&looper, capture(true, 62.0, Some(on * BEAT)));
        host.tick_to(&looper, stop * BEAT);
        host.run(&looper, Command::Stop(String::new()));
        recorded(&mut host, &looper)
    };
    for on in [3.9, 3.95] {
        same(&stopped(on, 6.0), &[&[(60.0, 1.0, 0.5)], &[(62.0, 0.0, 2.0)]]);
        // A pass this short is dropped: the note stays with the take it was
        // struck in.
        same(&stopped(on, 4.2), &[&[(60.0, 1.0, 0.5), (62.0, on, 4.0 - on)]]);
    }
}

#[test]
fn merged_passes_hold_a_key_over_the_wrap_once_from_the_downbeat() {
    for on in [3.9, 3.95] {
        let one = take(&[FIRST, (62.0, on, 5.0), (64.0, 5.5, 6.0)], 0.0, true, &[], 7.0);
        same(&one, &[&[(60.0, 1.0, 0.5), (62.0, 0.0, 1.0), (64.0, 1.5, 0.5)]]);
        let held = take(&[FIRST, (62.0, on, 13.0)], 0.0, true, &[], 14.0);
        same(&held, &[&[(60.0, 1.0, 0.5), (62.0, 0.0, 4.0)]]);
    }
    let tail = take(&[FIRST, (62.0, 3.9, 4.03)], 0.0, true, &[], 7.0);
    same(&tail, &[&[(60.0, 1.0, 0.5), (62.0, 3.9, 0.1)]]);
}

#[test]
fn a_key_struck_just_before_the_wrap_keeps_to_quantize_and_punch() {
    let keys = [FIRST, (62.0, 3.95, 5.0)];
    let grid = take(&keys, 0.0, false, &[Command::Quantize(1.0, 1.0)], 7.0);
    same(&grid, &[&[(60.0, 1.0, 0.5)], &[(62.0, 0.0, 1.0)]]);
    // Punched in from the top: the downbeat is in the range, its early
    // strike is not.
    let top = take(&keys, 0.0, false, &[Command::SetPunch(Some([0.0, 2.0]))], 7.0);
    same(&top, &[&[(60.0, 1.0, 0.5)], &[(62.0, 0.0, 1.0)]]);
    // Punched in later: what was struck inside the range stays there.
    let end = take(
        &[(60.0, 2.5, 3.0), (62.0, 3.95, 5.0)],
        0.0,
        false,
        &[Command::SetPunch(Some([2.0, 4.0]))],
        7.0,
    );
    same(&end, &[&[(60.0, 2.5, 0.5), (62.0, 3.95, 0.05)]]);
}

#[test]
fn a_wheel_and_a_knob_moving_throughout_are_in_every_take() {
    for lo in [0.0, 4.0] {
        let looper = looper(false);
        let mut host = recording(&looper, lo);
        host.run(&looper, Command::Record);
        let start = host.time;
        // Three passes, a movement every 20 ms, a note in each.
        for i in 0..300 {
            let heard = start + f64::from(i) * 0.02;
            host.tick_to(&looper, heard + LATE);
            let bend = 8192 + 20 * (1 + i as u16);
            looper.capture_wheel(heard, host.tempo, bend - 20, bend, None);
            let value = f64::from(i % 97) / 97.0;
            assert!(looper.capture_move(heard, host.tempo, 1, "note-organ", "k1", 0.5, value));
            if i % 100 == 50 || i % 100 == 60 {
                host.run(&looper, capture(i % 100 == 50, 60.0, Some(heard)));
            }
        }
        host.run(&looper, Command::Stop(String::new()));
        let doc = host.document(&looper);
        let takes: Vec<_> = doc.layers.iter().filter(|l| l.track == 1.0).collect();
        assert_eq!(takes.len(), 3);
        for take in takes {
            let wheel: Vec<f64> = take.wheels.iter().map(|p| p.beat).collect();
            let knob: Vec<f64> = take.moves[0].points.iter().map(|p| p[0]).collect();
            for beats in [wheel, knob] {
                assert!(beats.windows(2).all(|w| w[0] <= w[1]), "{beats:?}");
                assert!(beats.iter().all(|b| (lo..=lo + 4.0).contains(b)), "{beats:?}");
                for part in 0..16 {
                    let at = lo + f64::from(part) * 0.25;
                    let inside = beats.iter().filter(|&&b| b >= at && b < at + 0.25).count();
                    // The last 40 ms of a pass are handled in the next.
                    assert!(inside >= 3, "{inside} points from beat {at}: {beats:?}");
                }
            }
        }
    }
}

/// Keys struck and let go at any moment over several passes, handled late:
/// each is kept once, where the pass it belongs to has it, and none is longer
/// than its pass.
#[test]
fn any_keys_over_the_wrap_are_kept_once_and_inside_their_pass() {
    let mut seed = 0x9e37_79b9_7f4a_7c15u64;
    let mut dice = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 11) as f64 / (1u64 << 53) as f64
    };
    for song in 0..300 {
        let lo = if dice() < 0.5 { 0.0 } else { 4.0 };
        let merges = dice() < 0.5;
        let quantized = dice() < 0.3;
        let late = dice() * LATE;
        let keys: Vec<(f64, f64, f64)> = (0..12)
            .map(|k| {
                let near = dice() < 0.5;
                let on = if near {
                    4.0 * (1.0 + (dice() * 3.0).floor()) + (dice() - 0.5) * 0.3
                } else {
                    dice() * 15.0
                };
                let length = if dice() < 0.2 { dice() * 9.0 } else { 0.03 + dice() * 0.5 };
                (48.0 + f64::from(k), on, (on + length).min(17.0))
            })
            .collect();
        let looper = looper(merges);
        let mut host = recording(&looper, lo);
        if quantized {
            host.run(&looper, Command::Quantize(1.0, 0.5));
        }
        host.run(&looper, Command::Record);
        play(&mut host, &looper, &keys, late);
        host.tick_to(&looper, 18.0 * BEAT);
        host.run(&looper, Command::Stop(String::new()));
        let kept: Vec<_> = recorded(&mut host, &looper).concat();
        let what = format!("song {song} (lo {lo}, merges {merges}, late {late}): {keys:?}\n{kept:?}");
        assert_eq!(kept.len(), keys.len(), "{what}");
        for &(midi, on, off) in &keys {
            let wrap = 4.0 * ((on / 4.0).floor() + 1.0);
            // Struck a hair before the wrap, or handled after it.
            let early = wrap - on < EARLY || on + late / BEAT >= wrap;
            let (beat, length) = if off <= wrap {
                // Let go before the wrap and handled after it, the pass has
                // already ended the note there.
                let ended = !early && off + late / BEAT >= wrap;
                (lo + on - (wrap - 4.0), if ended { wrap - on } else { off - on })
            } else if early && off - wrap > wrap - on {
                let ended = off + late / BEAT >= wrap + 4.0;
                (lo, if ended { 4.0 } else { off - wrap })
            } else {
                (lo + on - (wrap - 4.0), wrap - on)
            };
            let note = kept.iter().find(|n| n.0 == midi).expect(&what);
            assert!((note.2 - length.max(0.02)).abs() < 1e-6, "{midi}: {what}");
            assert!(note.2 <= 4.0 + 1e-9, "{midi}: {what}");
            if !quantized {
                assert!((note.1 - beat).abs() < 1e-6, "{midi}: {what}");
            }
        }
    }
}
