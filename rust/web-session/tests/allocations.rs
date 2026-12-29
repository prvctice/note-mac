//! What the session allocates where (the AudioWorklet runs everything on
//! its one thread: messages, `pull`, `service`), measured natively with a
//! counting allocator watched on this test's thread only.
use note_web_session::{prepare, WebSession, BLOCK, CLICK_LOOP, CLICK_METRONOME, SUITE};
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::time::Instant;

struct Counter;
// Watched and counted per thread: the tests run side by side.
thread_local! {
    static WATCH: Cell<bool> = const { Cell::new(false) };
    static ALLOCS: Cell<usize> = const { Cell::new(0) };
}
fn count() {
    if WATCH.try_with(Cell::get).unwrap_or(false) {
        let _ = ALLOCS.try_with(|n| n.set(n.get() + 1));
    }
}
unsafe impl GlobalAlloc for Counter {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        count();
        System.alloc(l)
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        count();
        System.realloc(p, l, n)
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        System.dealloc(p, l)
    }
}
#[global_allocator]
static ALLOCATOR: Counter = Counter;

#[derive(Default, Debug, Clone, Copy)]
struct Tally {
    calls: usize,
    allocating: usize,
    allocs: usize,
    worst_us: f64,
}
fn watch<R>(tally: &mut Tally, f: impl FnOnce() -> R) -> R {
    ALLOCS.with(|n| n.set(0));
    WATCH.with(|w| w.set(true));
    let t = Instant::now();
    let r = f();
    let us = t.elapsed().as_secs_f64() * 1e6;
    WATCH.with(|w| w.set(false));
    let n = ALLOCS.with(Cell::get);
    tally.calls += 1;
    tally.allocs += n;
    tally.allocating += usize::from(n > 0);
    tally.worst_us = tally.worst_us.max(us);
    r
}

/// Per instrument: a live phrase with moves, 128-frame steps (the
/// worklet's), every operation tallied.
fn measure(id: &str) -> [(&'static str, Tally); 5] {
    let mut s = WebSession::new(48000, 0, 9).unwrap();
    let index = SUITE.iter().position(|(x, _)| *x == id).unwrap();
    prepare(&mut s, index).unwrap();
    let (mut pull, mut service, mut notes, mut moves, mut square) = Default::default();
    for block in 0..1500usize {
        // a note every 12 blocks, held 30; controls every 7; square every 50.
        if block % 12 == 0 {
            let key = 48.0 + (block / 12 % 24) as f64;
            watch(&mut notes, || s.play(0, key, 0.7)).ok();
        }
        if block % 12 == 6 && block >= 30 {
            let key = 48.0 + ((block - 30) / 12 % 24) as f64;
            watch(&mut notes, || s.release(0, key)).unwrap();
        }
        if block % 7 == 0 {
            let v = (block % 100) as f64 / 100.0;
            watch(&mut moves, || s.set_control(0, block % 5, v)).ok();
        }
        if block % 50 == 25 {
            let v = (block % 300) as f64 / 300.0;
            watch(&mut square, || s.square(0, v, 1.0 - v)).unwrap();
        }
        assert_eq!(watch(&mut pull, || s.pull(BLOCK / 2)), 0);
        watch(&mut service, || s.service()).unwrap();
    }
    [
        ("pull", pull),
        ("service", service),
        ("play/release", notes),
        ("pad/knobs", moves),
        ("square", square),
    ]
}

#[test]
fn where_the_session_allocates() {
    let mut worst_service = 0;
    for (id, _) in SUITE {
        let tallies = measure(id);
        let line: Vec<String> = tallies
            .iter()
            .map(|(name, t)| {
                format!(
                    "{name} {}/{} calls allocate ({} allocs), worst {:.0} us",
                    t.allocating, t.calls, t.allocs, t.worst_us
                )
            })
            .collect();
        println!("{id}: {}", line.join("; "));
        assert_eq!(tallies[0].1.allocs, 0, "{id}: pull allocates");
        assert_eq!(tallies[2].1.allocs, 0, "{id}: play or release allocates");
        worst_service = worst_service.max(tallies[1].1.allocating);
    }
    println!("service allocating calls (worst instrument): {worst_service}");
}

#[test]
fn six_parts_doubling_the_player_allocate_nothing_even_at_the_cap() {
    let mut s = WebSession::new(48000, 0, 9).unwrap();
    prepare(&mut s, 0).unwrap();
    for track in 1..6 {
        s.select(track, 0).unwrap();
    }
    let mut notes = Tally::default();
    watch(&mut notes, || {
        for key in [48.0, 52.0, 55.0, 59.0] {
            s.play(0, key, 0.7).unwrap();
        }
        for track in 0..6 {
            for key in [48.0, 52.0, 55.0, 59.0, 62.0] {
                s.song_on(track, key, 0.6, None).unwrap();
            }
        }
        for track in 0..6 {
            for key in [48.0, 52.0, 55.0, 59.0, 62.0] {
                s.song_off(track, key, None).unwrap();
            }
        }
        s.release_all(0).unwrap();
    });
    assert_eq!(notes.allocs, 0);
}

/// The click lane (the metronome's and the song's clicks, as the page's
/// control sends them in batches: clicks ahead, cancels from now): sending
/// a click, cancelling and the reports' collection allocate nothing; a
/// pull with clicks sounding allocates nothing; nor does a service that has
/// only clicks to collect.
#[test]
fn clicks_and_their_batches_allocate_nothing() {
    let mut s = WebSession::new(48000, 0, 9).unwrap();
    prepare(&mut s, 0).unwrap();
    // Let the session's own ahead-of-time work finish while it is quiet.
    for _ in 0..400 {
        assert_eq!(s.pull(BLOCK), 0);
        s.service().unwrap();
    }
    let (mut clicks, mut cancels, mut pull, mut service) = Default::default();
    let mut most = 0;
    for block in 0..3000usize {
        let now = s.now();
        if block % 9 == 0 {
            // A batch: two clicks ahead (the metronome's and the song's).
            let call = s.frame();
            watch(&mut clicks, || {
                s.click(now + 0.05, block % 36 == 0, CLICK_METRONOME, call)
                    .unwrap();
                s.click(now + 0.08, false, CLICK_LOOP, call).unwrap();
            });
        }
        if block % 250 == 125 {
            watch(&mut cancels, || {
                s.cancel_clicks(Some(CLICK_METRONOME), Some(now)).unwrap()
            });
        }
        if block % 700 == 350 {
            watch(&mut cancels, || s.cancel_clicks(None, None).unwrap());
        }
        // A click that arrives after its moment (decided two quanta ago
        // for then) is skipped, not sent.
        if block == 1000 {
            let call = s.frame() - 2 * BLOCK as u64;
            let at = call as f64 / 48000.0;
            watch(&mut clicks, || {
                s.click(at, false, CLICK_METRONOME, call).unwrap()
            });
        }
        assert_eq!(watch(&mut pull, || s.pull(BLOCK)), 0);
        watch(&mut service, || s.service()).unwrap();
        most = most.max(s.clicks_pending());
    }
    println!(
        "clicks {}/{} calls allocate, cancels {}/{}, pull {}/{}, service {}/{} (worst {:.0} us); at most {most} clicks pending",
        clicks.allocating, clicks.calls, cancels.allocating, cancels.calls, pull.allocating, pull.calls,
        service.allocating, service.calls, service.worst_us
    );
    assert!(most >= 2, "clicks were pending ({most})");
    assert_eq!(s.late_clicks(), 1);
    assert_eq!(clicks.allocs, 0, "sending clicks allocates");
    assert_eq!(cancels.allocs, 0, "cancelling clicks allocates");
    assert_eq!(pull.allocs, 0, "a pull with clicks allocates");
    assert_eq!(
        service.allocs, 0,
        "collecting the clicks' reports allocates"
    );
    // Every click retired: the leases are free again.
    for _ in 0..200 {
        assert_eq!(s.pull(BLOCK), 0);
        s.service().unwrap();
    }
    assert_eq!(s.clicks_pending(), 0);
}

/// A song's notes (as the page's control sends them: note-ons and key-ups
/// ahead of their moment, a cancel at a stop or a locate), on four tracks
/// at once, with the player playing chords on the armed track over them
/// (the pedal down and up, retriggers, past the bus's 32-voice cap), then
/// the armed track on a mono instrument (the Bass: legato takeovers and
/// slides): what each call allocates. Nothing: the note bus, the transport
/// queue, the voice session and the session's own bookkeeping keep their
/// storage (docs/web/WEB-SPEED.md). A page's batch is these same calls,
/// applied together in one quantum, as here.
#[test]
fn a_songs_scheduled_notes_and_cancels() {
    let mut s = WebSession::new(48000, 0, 9).unwrap();
    prepare(&mut s, 0).unwrap();
    for (t, i) in [(1, 1), (2, 2), (3, 6)] {
        s.select(t, i).unwrap();
    }
    for _ in 0..400 {
        assert_eq!(s.pull(BLOCK), 0);
        s.service().unwrap();
    }
    let (mut ons, mut offs, mut cancels, mut keys, mut pull, mut service) = Default::default();
    let (mut most, mut voices, mut refused) = (0, 0, 0);
    let bass = SUITE.iter().position(|(x, _)| *x == "note-bass").unwrap();
    for block in 0..9000usize {
        let now = s.now();
        if block == 4500 {
            // The armed track plays a mono instrument from here (an
            // instrument change: ordinary work, not counted).
            s.release_all(0).unwrap();
            s.select(0, bass).unwrap();
        }
        if block % 3 == 0 {
            // Two notes every three quanta, across the four tracks.
            for k in 0..2 {
                let track = (block / 3 + k) % 4;
                let key = 40.0 + ((block / 3 * 7 + k * 5) % 36) as f64;
                let when = now + 0.1;
                watch(&mut ons, || s.song_on(track, key, 0.7, Some(when)).unwrap());
                watch(&mut offs, || s.song_off(track, key, Some(when + 0.4)).unwrap());
            }
        }
        if block % 400 == 399 {
            watch(&mut cancels, || s.song_cancel(now).unwrap());
        }
        // The player: a four-note chord every 20 quanta, let go 12 later;
        // the pedal down for 150 quanta of every 250 (held keys pile up
        // past the cap; struck again under the pedal, they retrigger).
        if block % 20 == 0 {
            for k in 0..4 {
                let key = 55.0 + ((block / 20 * 3 + k * 4) % 19) as f64;
                if watch(&mut keys, || s.play(0, key, 0.8)).is_err() {
                    refused += 1;
                }
            }
        }
        if block % 20 == 12 {
            for k in 0..4 {
                let key = 55.0 + ((block / 20 * 3 + k * 4) % 19) as f64;
                watch(&mut keys, || s.release(0, key)).unwrap();
            }
        }
        if block % 250 == 50 {
            watch(&mut keys, || s.pedal(0, true)).unwrap();
        }
        if block % 250 == 200 {
            watch(&mut keys, || s.pedal(0, false)).unwrap();
        }
        assert_eq!(watch(&mut pull, || s.pull(BLOCK)), 0);
        watch(&mut service, || s.service()).unwrap();
        most = most.max(s.song_pending());
        s.refresh_state();
        voices = voices.max(s.state[1] as usize);
    }
    let line = |n: &str, t: Tally| {
        format!(
            "{n} {}/{} calls allocate ({:.1} allocs per call), worst {:.0} us",
            t.allocating,
            t.calls,
            t.allocs as f64 / t.calls.max(1) as f64,
            t.worst_us
        )
    };
    println!(
        "{}; {}; {}; {}; {}; {}; at most {most} queued, {voices} voices; {refused} keys refused",
        line("note-on", ons),
        line("key-up", offs),
        line("cancel", cancels),
        line("player keys and pedal", keys),
        line("pull", pull),
        line("service", service)
    );
    assert!(most >= 4, "notes were queued ({most})");
    assert!(voices >= 40, "the song and the player sounded together ({voices})");
    assert_eq!(ons.allocs, 0, "a song note-on allocates");
    assert_eq!(offs.allocs, 0, "a song key-up allocates");
    assert_eq!(cancels.allocs, 0, "a cancel allocates");
    assert_eq!(keys.allocs, 0, "the player's keys or pedal allocate");
    assert_eq!(pull.allocs, 0, "a pull with song notes allocates");
    assert_eq!(service.allocs, 0, "a service allocates");
}

#[test]
fn drum_hits_pads_and_their_cancels_allocate_nothing() {
    // A song's notes on two tracks and a dense groove over them: the
    // pattern's hits built ahead (twelve pads, the hats in one choke group,
    // ratchet-like bursts past the drum voices' cap), live pads, cancels,
    // a pass's hits taken by the page. Then a kit change (ordinary work:
    // the kit compiles), measured apart.
    let mut s = WebSession::new(48000, 0, 9).unwrap();
    prepare(&mut s, 0).unwrap();
    s.select(1, 2).unwrap();
    s.ready_drum_pads().unwrap();
    s.set_drums(Some("note-kit-basement"), -3.0, 0.2, 0.2, 0.0).unwrap();
    for _ in 0..400 {
        assert_eq!(s.pull(BLOCK), 0);
        s.service().unwrap();
    }
    assert_eq!(s.drum_kit(), Some("note-kit-basement"));
    let pads: [u8; 12] = [36, 37, 38, 39, 42, 46, 41, 45, 48, 49, 51, 56];
    let sound = |n: usize| note_web_session::HitSound {
        level: 0.5 + (n % 5) as f64 * 0.1,
        pan: (n % 3) as f64 * 0.3 - 0.3,
        tune: (n % 7) as f64 - 3.0,
        decay: 0.3 + (n % 4) as f64 * 0.15,
        tone: 0.5,
        drive: (n % 2) as f64 * 0.2,
        choke: if n % 12 == 4 || n % 12 == 5 { 1 } else { 0 },
        sample: None,
    };
    let (mut hits, mut live, mut cancels, mut notes, mut pull, mut service, mut taken) = Default::default();
    let (mut most, mut held) = (0, 0);
    for block in 0..9000usize {
        let now = s.now();
        if block % 6 == 0 {
            // Every pad's hit ahead, and every 60 quanta a burst of 24 on
            // the hats (past the drum voices' cap).
            let burst = if block % 60 == 0 { 24 } else { 12 };
            for k in 0..burst {
                let n = block / 6 * 5 + k;
                let voice = if burst == 24 { 4 + k % 2 } else { n % 12 };
                let when = now + 0.08 + k as f64 * 0.001;
                watch(&mut hits, || s.hit(voice, pads[voice], 0.8, when, (n % 16) as u8, &sound(voice)).unwrap());
            }
        }
        if block % 37 == 0 {
            let voice = block / 37 % 12;
            watch(&mut live, || s.pad_hit(voice, pads[voice], 0.9, None, &sound(voice)).unwrap());
        }
        if block % 4 == 0 {
            let track = block / 4 % 2;
            let key = 48.0 + (block / 4 % 24) as f64;
            watch(&mut notes, || s.song_on(track, key, 0.7, Some(now + 0.1)).unwrap());
            watch(&mut notes, || s.song_off(track, key, Some(now + 0.4)).unwrap());
        }
        if block % 500 == 499 {
            watch(&mut cancels, || s.song_cancel(now).unwrap());
        }
        assert_eq!(watch(&mut pull, || s.pull(BLOCK)), 0);
        watch(&mut service, || s.service()).unwrap();
        // The processor posts the hits seen, then clears them.
        watch(&mut taken, || {
            let n = s.hits().len();
            s.clear_hits();
            n
        });
        most = most.max(s.drum_voices().1);
        held = held.max(s.song_pending());
    }
    let (refused, _) = s.drum_voices();
    let line = |n: &str, t: Tally| {
        format!(
            "{n} {}/{} calls allocate ({:.1} allocs per call), worst {:.0} us",
            t.allocating,
            t.calls,
            t.allocs as f64 / t.calls.max(1) as f64,
            t.worst_us
        )
    };
    // A kit change: the kit compiles and its plan is made (ordinary work).
    let mut switch = Tally::default();
    watch(&mut switch, || s.set_drums(Some("note-kit-tight"), -3.0, 0.2, 0.2, 0.0).unwrap());
    for _ in 0..40 {
        assert_eq!(s.pull(BLOCK), 0);
        s.service().unwrap();
    }
    assert_eq!(s.drum_kit(), Some("note-kit-tight"));
    let mut back = Tally::default();
    watch(&mut back, || s.set_drums(Some("note-kit-basement"), -3.0, 0.2, 0.2, 0.0).unwrap());
    println!(
        "{}; {}; {}; {}; {}; {}; {}; at most {most} drum voices, {held} queued, {refused} hits refused, {} seen; kit change: {}; and back: {}",
        line("pattern hit", hits),
        line("live pad", live),
        line("cancel", cancels),
        line("song notes", notes),
        line("pull", pull),
        line("service", service),
        line("hits taken", taken),
        s.hits_seen(),
        line("set_drums", switch),
        line("set_drums", back)
    );
    assert!(most >= 10, "drum voices sounded together ({most})");
    assert!(refused > 0, "the cap refused some");
    assert_eq!(hits.allocs, 0, "a pattern's hit allocates");
    assert_eq!(live.allocs, 0, "a live pad allocates");
    assert_eq!(cancels.allocs, 0, "a cancel allocates");
    assert_eq!(notes.allocs, 0, "the song's notes allocate");
    assert_eq!(pull.allocs, 0, "a pull with drums allocates");
    assert_eq!(service.allocs, 0, "a service allocates");
    assert_eq!(taken.allocs, 0, "taking the hits allocates");
}

/// The Mixer (docs/web/WEB-MIXER.md): a strip's control (every key on every
/// strip, the master's too), every strip at once (tracks moved), the
/// drums' strip (its fader and pan on the song's kit), the display's
/// spectrum switched between strips, and the meters read into the state
/// the processor posts, over a song on four tracks and a groove: nothing
/// allocates, nor do the pull and the service that render and meter them.
#[test]
fn mixer_strips_meters_and_spectrum_allocate_nothing() {
    let mut s = WebSession::new(48000, 0, 9).unwrap();
    prepare(&mut s, 0).unwrap();
    for (t, i) in [(1, 1), (2, 2), (3, 7)] {
        s.select(t, i).unwrap();
    }
    s.ready_drum_pads().unwrap();
    s.set_drums(Some("note-kit-basement"), 0.0, 0.0, 0.2, 0.0).unwrap();
    for _ in 0..400 {
        assert_eq!(s.pull(BLOCK), 0);
        s.service().unwrap();
    }
    let sound = note_web_session::HitSound {
        level: 0.8,
        pan: 0.0,
        tune: 0.0,
        decay: 0.4,
        tone: 0.5,
        drive: 0.0,
        choke: 0,
        sample: None,
    };
    let master = note_web_session::TRACKS as usize;
    let (mut strip, mut strips, mut drums, mut spectrum, mut state, mut pull, mut service, mut other) =
        <(Tally, Tally, Tally, Tally, Tally, Tally, Tally, Tally)>::default();
    let mut spectra = 0;
    for block in 0..6000usize {
        let now = s.now();
        // The song and the groove, as in the tests above.
        watch(&mut other, || {
            if block % 4 == 0 {
                let track = block / 4 % 4;
                let key = 40.0 + (block / 4 % 24) as f64;
                s.song_on(track, key, 0.7, Some(now + 0.1)).unwrap();
                s.song_off(track, key, Some(now + 0.5)).unwrap();
            }
            if block % 6 == 0 {
                s.hit(block / 6 % 12, 36 + (block / 6 % 12) as u8, 0.8, now + 0.08, 0, &sound).unwrap();
            }
        });
        if block % 3 == 0 {
            // A knob or fader moved: every strip, every key it has.
            let n = block / 3;
            let at = n % (master + 1);
            let key = if at == master { [0, 2, 3, 4][n / 5 % 4] } else { n / 5 % 5 };
            let value = if key == 1 { (n % 21) as f64 / 10.0 - 1.0 } else { (n % 25) as f64 - 18.0 };
            watch(&mut strip, || s.set_strip(at, key, value).unwrap());
        }
        if block % 50 == 0 {
            // One mute moving across all tracks and the drums, then off.
            let bit = block / 50 % (master + 2);
            let mask = if bit <= master { 1 << bit } else { 0 };
            watch(&mut strip, || s.set_mute_gates(mask, block % 100 == 0).unwrap());
        }
        if block % 50 == 25 {
            watch(&mut strips, || {
                for i in 0..=master {
                    let pan = (i < master).then_some(0.1 * i as f64);
                    s.stage_strip(i, -(i as f64), pan, [1.0, -1.0, 0.5], (pan.map(|_| 0.3), true), 80.0).unwrap();
                }
                s.send_strips().unwrap();
            });
        }
        if block % 20 == 10 {
            let level = -((block / 20 % 12) as f64);
            watch(&mut drums, || s.set_drums(Some("note-kit-basement"), level, 0.3, 0.2, 0.0).unwrap());
        }
        if block % 200 == 100 {
            let to = [Some(0), Some(master), None, Some(2)][block / 200 % 4];
            watch(&mut spectrum, || s.set_spectrum(to));
        }
        assert_eq!(watch(&mut pull, || s.pull(BLOCK)), 0);
        watch(&mut service, || s.service()).unwrap();
        if block % 16 == 0 {
            watch(&mut state, || s.refresh_state());
            spectra += usize::from(s.state[note_web_session::STATE_SPECTRUM] >= 0.0);
        }
    }
    let line = |n: &str, t: Tally| format!("{n} {}/{} calls allocate, worst {:.0} us", t.allocating, t.calls, t.worst_us);
    println!(
        "{}; {}; {}; {}; {}; {}; {}; spectrum reported in {spectra} states; drums meter {:?}",
        line("strip", strip),
        line("strips", strips),
        line("drums strip", drums),
        line("spectrum", spectrum),
        line("state", state),
        line("pull", pull),
        line("service", service),
        s.meter_frame().map(|m| m.drums),
    );
    assert!(spectra > 100, "the spectrum was reported ({spectra})");
    assert!(s.meter_frame().is_some_and(|m| m.drums.peak.is_finite()), "the drums were metered");
    assert_eq!(strip.allocs, 0, "a strip control allocates");
    assert_eq!(strips.allocs, 0, "every strip at once allocates");
    assert_eq!(drums.allocs, 0, "the drums' strip allocates");
    assert_eq!(spectrum.allocs, 0, "choosing the spectrum's strip allocates");
    assert_eq!(state.allocs, 0, "reading the meters allocates");
    assert_eq!(pull.allocs, 0, "a pull with the Mixer allocates");
    assert_eq!(service.allocs, 0, "a service allocates");
    assert_eq!(other.allocs, 0, "the song and the groove allocate");
}
