//! What a dense song costs the audio callback (night-4): a song through
//! the app's path (the looper playing, the desktop renderer), every
//! callback timed against its real-time budget. Nothing is played.
//!
//! `callback_cost strings-bass [seconds]`: two tracks, Strings in six-note
//! chords held a bar and overlapping the next (three players to a note at
//! rest), over a Bass line in eighths, at 100 bpm, looped.
//! `callback_cost piano <definition.json> <score> [seconds]`: the stock
//! Piano (or the given definition) playing a `piano_live` score
//! (`<at s> <key> <layer> <held s>`) as live keys, e.g. the owner's Nov 7
//! song at full Pedal.
//!
//! `callback_cost pianos <tracks 1-6> <stock|library> [seconds]`: dense
//! piano chords (six notes on every beat, held almost to the next, a
//! different voicing each bar, every track its own register) on 1 to 4
//! tracks at 100 bpm, looped: `stock`, every track on the stock Piano;
//! `library`, each track on its own library piano (the stock Piano's
//! definition under its own id, as the owner's assistant starts one).
//! `PATTERN=ballad`: instead a two-hand ballad at 80 bpm, pedal changed
//! every bar (about twelve new notes a bar); `PATTERN=repeated`: fast
//! repeated six-note chords in eighths at 140 bpm without the pedal. See
//! the patterns' notes in `pianos`.
//!
//! `callback_cost pianos 1 solo:<suite id>`: the same patterns on one
//! track of any stock instrument (e.g. `solo:note-organ`).
//!
//! `callback_cost band [seconds]`: four tracks of non-piano stock
//! instruments and the drums (see `band`); `RACKS` applies.
//!
//! Added for docs/engine/PERFORMANCE.md (scripts/bench-engine.mjs drives
//! them): `callback_cost chords <suite id> [seconds]` (one instrument, the
//! player's chords growing by `RAMP`), `callback_cost drums [seconds]` (the
//! drums alone; with `RAMP_DRUMS=1` more and more of the kit),
//! `callback_cost idle [seconds]` (nothing playing), `callback_cost keys
//! [suite ids]` (key to first sample inside the engine). `pianos` also takes
//! `DRUMS=1` and `RACKS`. Any song takes the player on top (`CHORD=1`,
//! `RAMP`, see `Player`), `SKIP=<s>` (past the start-up window first) and
//! `JSON=1` (the figures as one JSON line, late callbacks and each ramp
//! segment included).
//!
//! `RT=1`: the measuring thread runs under macOS's time-constraint policy
//! (`THREAD_TIME_CONSTRAINT_POLICY`, as CoreAudio's IO threads do: period
//! the callback's budget, computation three quarters of it, constraint the
//! whole period, preemptible), so a preempted normal-priority thread is not
//! read as a slow callback.
//!
//! `PACED=1`: as the app runs it: the renderer on a thread of its own,
//! called once per callback period on schedule (with `RT=1`, under the
//! time-constraint policy, set on that thread), timing only the callback;
//! the host on the main thread, pumped about every millisecond (the keys
//! and the looper go through it as the app's control thread sends them).
//! Without it, callbacks run back to back on one thread with the host's
//! work between them (a time-constraint thread so loaded is throttled).
//!
//! `WORKGROUP=1` (with `PACED=1`): the callback thread also joins an audio
//! work interval and starts and finishes it every callback with the
//! callback's deadline, as CoreAudio's IO thread (where the app renders)
//! does in its device's workgroup. Without it the scheduler does not know
//! the thread's deadline and may run it on an efficiency core or at a low
//! clock, which reads several times slower than the app (see
//! docs/piano/BUDGET.md). Use `PACED=1 RT=1 WORKGROUP=1` for the
//! figure that stands for the app.
//!
//! `RACKS=typical`: Phased seventies on track 1 and Master: tape glue on
//! the master; `RACKS=full`: every strip (four tracks, each playing, the
//! drums playing a pattern, the master) with eight units (phaser, tape,
//! compressor, plate, chorus, delay, flanger, spring: 72 units each, 432
//! in all, under the session's ceiling).
//!
//! `RACKS=max`: the session's budget spent on the dearest units: every
//! strip (four tracks, drums, master) given an equal share of the
//! session's ceiling (480 / 6 = 80 units, at most eight units each),
//! filled greedily with the most expensive menu units that still fit.
//!
//! `RACKS=each:<type>`: one unit of that type on every strip (six), to
//! weigh one type's real cost against its cost units.
//!
//! `FRAMES=<n>`: callbacks of n frames (default the renderer's BLOCK), e.g.
//! 128 or 512, as a device might ask. Shares are of n frames' real time.
//!
//! `TRACK_WORKERS=0`: render serially for comparison with the desktop track workers.
//! The JSON report counts parallel blocks and track jobs completed by helpers.
//!
//! `HASH=1` (unpaced runs): the host's noise seeded and every output
//! sample's bits hashed (`output hash ...`), so two builds can be compared
//! bit for bit on any of these songs (docs/engine/BUDGET.md).
//!
//! `METERS=1`: the Mixer's meters on; `SPECTRUM=<strip>`: and its live spectrum of that strip (0 a track, 6 the
//! master), to weigh the analyser against the meters alone.
//!
//! Prints the budget (frames per callback over the rate), the worst
//! callback, the 99.9th and 99th percentiles and the mean, each in ms and
//! as a share of the budget, and the most voices and leases in use.
use note_native_audio::control::{Choice, Host};
use note_native_audio::note_instrument;
use note_native_audio::render::{Renderer, BLOCK};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Instant;

const RATE: u32 = 48000;

/// Frames per callback: `FRAMES`, or the renderer's block.
fn frames() -> usize {
    std::env::var("FRAMES").ok().and_then(|v| v.parse().ok()).unwrap_or(BLOCK)
}

#[cfg(target_os = "macos")]
mod realtime {
    #[repr(C)]
    struct Timebase {
        numer: u32,
        denom: u32,
    }
    extern "C" {
        fn mach_thread_self() -> u32;
        fn mach_timebase_info(info: *mut Timebase) -> i32;
        fn thread_policy_set(thread: u32, flavor: u32, info: *mut u32, count: u32) -> i32;
    }
    const THREAD_TIME_CONSTRAINT_POLICY: u32 = 2;
    /// The calling thread on the time-constraint policy for a callback of
    /// `period` seconds; the kernel's answer (0 is success).
    pub fn time_constraint(period: f64) -> i32 {
        let mut tb = Timebase { numer: 0, denom: 0 };
        unsafe { mach_timebase_info(&mut tb) };
        let ticks = |s: f64| (s * 1e9 * f64::from(tb.denom) / f64::from(tb.numer)) as u32;
        let mut policy = [ticks(period), ticks(0.75 * period), ticks(period), 1u32];
        unsafe { thread_policy_set(mach_thread_self(), THREAD_TIME_CONSTRAINT_POLICY, policy.as_mut_ptr(), 4) }
    }

    /// An audio work interval (`WORKGROUP=1`): what CoreAudio's IO thread is
    /// in. The HAL's IO thread belongs to its device's workgroup and starts
    /// and finishes an interval every cycle with the cycle's deadline, which
    /// is how the scheduler learns to run it on a performance core at a
    /// clock that meets the deadline. A thread with only the time-constraint
    /// policy is not in one, and on Apple silicon it can be run on an
    /// efficiency core or a performance core at a low clock: its callbacks
    /// then read several times slower than the app's. `AudioWorkIntervalCreate`
    /// (macOS 14) makes such an interval for a thread not tied to a device.
    pub struct Interval {
        wg: *mut core::ffi::c_void,
        token: Box<[u32; 10]>,
        ticks_per_s: f64,
    }
    #[link(name = "AudioToolbox", kind = "framework")]
    extern "C" {
        fn AudioWorkIntervalCreate(
            name: *const core::ffi::c_char,
            clock: u32,
            attr: *mut core::ffi::c_void,
        ) -> *mut core::ffi::c_void;
    }
    extern "C" {
        fn os_workgroup_join(wg: *mut core::ffi::c_void, token: *mut u32) -> i32;
        fn os_workgroup_leave(wg: *mut core::ffi::c_void, token: *mut u32);
        fn os_release(object: *mut core::ffi::c_void);
        fn os_workgroup_interval_start(
            wg: *mut core::ffi::c_void,
            start: u64,
            deadline: u64,
            data: *mut core::ffi::c_void,
        ) -> i32;
        fn os_workgroup_interval_finish(wg: *mut core::ffi::c_void, data: *mut core::ffi::c_void) -> i32;
        fn mach_absolute_time() -> u64;
    }
    /// `OS_CLOCK_MACH_ABSOLUTE_TIME`.
    const MACH_ABSOLUTE_TIME: u32 = 32;
    impl Interval {
        /// The calling thread joined to a new audio work interval, or the
        /// failing call's answer.
        pub fn join() -> Result<Self, i32> {
            let wg = unsafe { AudioWorkIntervalCreate(c"note callback cost".as_ptr(), MACH_ABSOLUTE_TIME, core::ptr::null_mut()) };
            if wg.is_null() {
                return Err(-1);
            }
            // The 64-bit SDK token is a 32-bit signature and 36 opaque bytes.
            let mut token = Box::new([0u32; 10]);
            let answer = unsafe { os_workgroup_join(wg, token.as_mut_ptr()) };
            if answer != 0 {
                unsafe { os_release(wg) };
                return Err(answer);
            }
            let mut tb = Timebase { numer: 0, denom: 0 };
            unsafe { mach_timebase_info(&mut tb) };
            Ok(Self { wg, token, ticks_per_s: 1e9 * f64::from(tb.denom) / f64::from(tb.numer) })
        }
        pub fn track_workgroup(&self) -> Option<note_native_audio::render::AudioWorkgroup> {
            // SAFETY: the interval owns its original reference until Drop.
            unsafe { note_native_audio::render::AudioWorkgroup::from_borrowed(self.wg) }
        }
        /// A cycle starts now and must finish within `period` seconds.
        pub fn start(&self, period: f64) {
            let now = unsafe { mach_absolute_time() };
            let deadline = now + (period * self.ticks_per_s) as u64;
            unsafe { os_workgroup_interval_start(self.wg, now, deadline, core::ptr::null_mut()) };
        }
        pub fn finish(&self) {
            unsafe { os_workgroup_interval_finish(self.wg, core::ptr::null_mut()) };
        }
    }
    impl Drop for Interval {
        fn drop(&mut self) {
            unsafe {
                os_workgroup_leave(self.wg, self.token.as_mut_ptr());
                os_release(self.wg);
            }
        }
    }
}

/// The ramp's segment now playing (see `Player`): 0 before the ramp starts,
/// then 1, 2, ... Each callback is filed under the segment current when it
/// started.
static SEGMENT: AtomicUsize = AtomicUsize::new(0);
/// Callbacks over their deadline in each segment (the early stop reads it).
static LATE: [AtomicUsize; 64] = [const { AtomicUsize::new(0) }; 64];
/// Set when the ramp has broken up twice in a row: the run ends there.
static STOP: AtomicBool = AtomicBool::new(false);
/// A segment "breaks up" when this many of its callbacks miss their
/// deadline (one stray late callback is forgiven).
const BREAK: usize = 2;

struct Meter {
    /// `HASH=1`: the FNV-1a hash of every output sample's bits (unpaced
    /// runs only: a render to compare between builds, bit for bit).
    hash: u64,
    times: Vec<f64>,
    /// Each callback's ramp segment (`SEGMENT` when it started).
    segs: Vec<u16>,
    most_voices: u64,
    most_leases: u64,
    /// The most voices sounding in each ramp segment.
    seg_voices: Vec<u64>,
    /// What each ramp segment played (`Player`), for the report.
    seg_keys: Vec<usize>,
    /// Starts that reached the renderer after their frame (paced runs).
    late_starts: u64,
    allocated_voices: u64,
    refused_starts: u64,
    stopped_release_tails: u64,
    track_render_stats: (u64, u64),
    mix_render_stats: (u64, u64),
}
impl Meter {
    fn new() -> Self {
        Meter { hash: 0xcbf2_9ce4_8422_2325, times: Vec::new(), segs: Vec::new(), most_voices: 0, most_leases: 0, seg_voices: vec![0; 64], seg_keys: Vec::new(), late_starts: 0, allocated_voices: 0, refused_starts: 0, stopped_release_tails: 0, track_render_stats: (0, 0), mix_render_stats: (0, 0) }
    }
    fn voices(&mut self, host: &Host) {
        let c = host.cleanup();
        assert!(host.port.shared.fault().is_none(), "renderer fault during measurement");
        self.allocated_voices = c["allocatedVoices"].as_u64().unwrap();
        self.refused_starts = c["refusedVoiceStarts"].as_u64().unwrap();
        self.stopped_release_tails = c["stoppedReleaseTails"].as_u64().unwrap();
        let voices = c["renderVoices"].as_u64().unwrap_or(0);
        self.most_voices = self.most_voices.max(voices);
        self.most_leases = self.most_leases.max(c["leases"].as_u64().unwrap_or(0));
        let seg = SEGMENT.load(Ordering::Relaxed).min(63);
        self.seg_voices[seg] = self.seg_voices[seg].max(voices);
    }
    fn block(&mut self, host: &mut Host, renderer: &mut Renderer) {
        let mut out = vec![0.0f32; frames() * 2];
        let seg = SEGMENT.load(Ordering::Relaxed);
        let t = Instant::now();
        renderer.output(&mut out, 2, true);
        let elapsed = t.elapsed().as_secs_f64();
        self.times.push(elapsed);
        self.segs.push(seg as u16);
        if elapsed > frames() as f64 / f64::from(RATE) {
            LATE[seg.min(63)].fetch_add(1, Ordering::Relaxed);
        }
        self.track_render_stats = renderer.track_render_stats();
        self.mix_render_stats = renderer.mix_render_stats();
        assert!(out.iter().all(|v| v.is_finite()));
        for v in &out {
            for b in v.to_bits().to_le_bytes() {
                self.hash = (self.hash ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
            }
        }
        let now = host.now();
        host.pump(now).unwrap();
        self.voices(host);
    }
    /// `SKIP=<s>`: render s seconds back to back before measuring (past the
    /// start-up window, where every fresh bus chain still settles), then
    /// forget those callbacks' times.
    fn skip(&mut self, host: &mut Host, renderer: &mut Renderer) {
        let skip: f64 = std::env::var("SKIP").ok().and_then(|v| v.parse().ok()).unwrap_or(0.0);
        let end = host.now() + skip;
        while host.now() < end {
            self.block(host, renderer);
        }
        self.times.clear();
        self.segs.clear();
    }
    fn report(mut self, label: &str) {
        if std::env::var("HASH").is_ok_and(|v| v == "1") {
            println!("output hash {:016x}", self.hash);
        }
        let budget = frames() as f64 / f64::from(RATE);
        // Each ramp segment's callbacks, all of them (the ramp starts after
        // the first second).
        let mut segments = Vec::new();
        for (i, keys) in self.seg_keys.iter().enumerate() {
            let seg = (i + 1) as u16;
            let mut s: Vec<f64> = self.times.iter().zip(&self.segs).filter(|(_, g)| **g == seg).map(|(t, _)| *t).collect();
            if s.is_empty() {
                continue;
            }
            s.sort_by(|a, b| a.partial_cmp(b).unwrap());
            let at = |p: f64| s[((s.len() - 1) as f64 * p).round() as usize];
            let late = s.iter().filter(|t| **t > budget).count();
            let share = |x: f64| 100.0 * x / budget;
            println!(
                "segment {}: {keys} played, most voices {}; {} callbacks, {late} late; median {:.1} %, 99 % {:.1} %, 99.9 % {:.1} %, worst {:.1} %",
                i + 1, self.seg_voices[i + 1], s.len(), share(at(0.5)), share(at(0.99)), share(at(0.999)), share(*s.last().unwrap())
            );
            segments.push(serde_json::json!({"segment": i + 1, "played": keys, "voices": self.seg_voices[i + 1], "callbacks": s.len(), "late": late,
                "median": share(at(0.5)), "p99": share(at(0.99)), "p999": share(at(0.999)), "worst": share(*s.last().unwrap())}));
        }
        // The first second warms caches and builds plans: not the steady state.
        let skip = (f64::from(RATE) / frames() as f64) as usize;
        let mut t: Vec<f64> = self.times.split_off(skip.min(self.times.len()));
        t.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let pct = |p: f64| t[((t.len() - 1) as f64 * p).round() as usize];
        let mean = t.iter().sum::<f64>() / t.len() as f64;
        let late = t.iter().filter(|x| **x > budget).count();
        // `JSON=1`: the same figures as one line of JSON (shares in % of the
        // callback's budget), for scripts/bench-engine.mjs.
        if std::env::var("JSON").is_ok_and(|v| v == "1") {
            let share = |x: f64| 100.0 * x / budget;
            let seconds = t.len() as f64 * budget;
            println!(
                "json {}",
                serde_json::json!({"label": label, "frames": frames(), "rate": RATE, "budget_ms": budget * 1e3, "callbacks": t.len(), "seconds": seconds,
                    "worst": share(*t.last().unwrap()), "p999": share(pct(0.999)), "p99": share(pct(0.99)), "median": share(pct(0.5)), "mean": share(mean),
                    "mean_ms": mean * 1e3, "late": late, "late_per_minute": late as f64 * 60.0 / seconds, "voices": self.most_voices, "leases": self.most_leases,
                    "allocated_voices": self.allocated_voices, "refused_starts": self.refused_starts,
                    "stopped_release_tails": self.stopped_release_tails,
                    "parallel_blocks": self.track_render_stats.0, "helper_track_jobs": self.track_render_stats.1,
                    "parallel_mix_blocks": self.mix_render_stats.0, "helper_mix_jobs": self.mix_render_stats.1,
                    "stopped_early": STOP.load(Ordering::Relaxed), "late_starts": self.late_starts, "segments": segments})
            );
        }
        let ms = |s: f64| format!("{:.3} ms ({:.1} %)", s * 1e3, 100.0 * s / budget);
        println!(
            "{label}: budget {:.3} ms per callback of {} frames; worst {}, 99.9 % {}, 99 % {}, median {}, mean {}; {} callbacks; most voices {}, leases {}",
            budget * 1e3,
            frames(),
            ms(*t.last().unwrap()),
            ms(pct(0.999)),
            ms(pct(0.99)),
            ms(pct(0.5)),
            ms(mean),
            t.len(),
            self.most_voices,
            self.most_leases
        );
    }
}

/// Run for `seconds` as the app does (see `PACED`): the renderer moved to a
/// paced thread, `tick` called on the main thread with the host about every
/// millisecond. Returns the meter with the callbacks' times.
fn paced(
    renderer: Renderer,
    host: &mut Host,
    seconds: f64,
    mut tick: impl FnMut(&mut Host),
) -> Meter {
    let period = frames() as f64 / f64::from(RATE);
    let count = (seconds / period) as usize;
    let rt = std::env::var("RT").is_ok_and(|v| v == "1");
    let render = std::thread::Builder::new()
        .name("callback".into())
        .spawn(move || {
            let mut renderer = renderer;
            #[cfg(target_os = "macos")]
            if rt {
                let answer = realtime::time_constraint(period);
                println!("callback thread time-constraint policy: kernel answer {answer} (0: set)");
            }
            #[cfg(target_os = "macos")]
            let interval = std::env::var("WORKGROUP").is_ok_and(|v| v == "1").then(|| {
                let joined = realtime::Interval::join();
                println!("callback thread audio work interval: {}", if joined.is_ok() { "joined" } else { "refused" });
                joined.ok()
            }).flatten();
            #[cfg(target_os = "macos")]
            if let Some(interval) = &interval {
                let joined = renderer.set_track_workgroup(interval.track_workgroup());
                println!("track workers in the callback audio workgroup: {joined}");
            }
            let mut times = Vec::with_capacity(count);
            let mut segs = Vec::with_capacity(count);
            let mut out = vec![0.0f32; frames() * 2];
            let start = Instant::now();
            for k in 0..count {
                if STOP.load(Ordering::Relaxed) {
                    break;
                }
                let due = start + std::time::Duration::from_secs_f64(k as f64 * period);
                let now = Instant::now();
                if due > now {
                    std::thread::sleep(due - now);
                }
                #[cfg(target_os = "macos")]
                if let Some(i) = &interval {
                    i.start(period);
                }
                let seg = SEGMENT.load(Ordering::Relaxed);
                let t = Instant::now();
                renderer.output(&mut out, 2, true);
                let elapsed = t.elapsed().as_secs_f64();
                times.push(elapsed);
                segs.push(seg as u16);
                if elapsed > period {
                    LATE[seg.min(63)].fetch_add(1, Ordering::Relaxed);
                }
                #[cfg(target_os = "macos")]
                if let Some(i) = &interval {
                    i.finish();
                }
                assert!(out.iter().all(|v| v.is_finite()));
            }
            (times, segs, renderer)
        })
        .unwrap();
    let mut m = Meter::new();
    // `LIVE_LEAD=1`: the callback size published as the app's device does,
    // so the player's keys keep the app's live lead (`control::live_lead`)
    // instead of an offline render's 12 ms.
    if std::env::var("LIVE_LEAD").is_ok_and(|v| v == "1") {
        host.port.shared.callback_frames.store(frames() as u32, Ordering::Relaxed);
    }
    while !render.is_finished() {
        tick(host);
        let now = host.now();
        host.pump(now).unwrap();
        m.voices(host);
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    let (times, segs, renderer) = render.join().unwrap();
    host.pump(host.now()).unwrap();
    m.voices(host);
    m.track_render_stats = renderer.track_render_stats();
    m.mix_render_stats = renderer.mix_render_stats();
    m.segs = segs;
    m.late_starts = host.port.shared.late_starts.load(Ordering::Acquire);
    println!("late starts {} (live lead {:.2} ms)", m.late_starts, host.live_lead() * 1e3);
    // DUMP=<path>: every callback's time (s), one per line, in order.
    if let Ok(path) = std::env::var("DUMP") {
        let text: String = times.iter().map(|t| format!("{t}\n")).collect();
        std::fs::write(path, text).unwrap();
    }
    m.times = times;
    m
}
fn paced_mode() -> bool {
    std::env::var("PACED").is_ok_and(|v| v == "1")
}

/// The player's heavy pedal chord (`CHORD=1`): C3 E3 G3 B3 D4 E4 G4 B4.
const CHORD_KEYS: [u8; 8] = [48, 52, 55, 59, 62, 64, 67, 71];

/// What the player does on top of any song (docs/engine/PERFORMANCE.md):
///
/// `CHORD=1`: the pedal down and an eight-key chord (`CHORD_KEYS`) held on
/// the armed track, struck again every 2 s (each key let go and struck).
///
/// `RAMP=4,8,12,...`: a ramp, one segment of `SEGMENT` seconds (default 3)
/// per number: each segment lets go of the last segment's keys and strikes
/// that many new keys at once (velocity 0.8), held through the segment, on
/// the armed track's instrument (a new chord every few seconds, the last
/// one's release tails overlapping). Keys are spread over five octaves
/// (`36 + 7k mod 60`), avoiding the chord's when `CHORD=1`. The ramp starts
/// a second into the measured run (the warm-up the report leaves out). Each
/// callback is filed under its segment; a segment breaks up when `BREAK`
/// (2) of its callbacks miss their deadline, and after two segments in a
/// row break up the run stops (`STOP`). `RAMP_DRUMS=1`: each number is
/// instead how many of the kit's twelve voices play on every sixteenth.
struct Player {
    ramp: Vec<usize>,
    segment: f64,
    chord: bool,
    drums: bool,
    /// The song plays the ramp (`chords`): only the segments are kept here.
    song: bool,
    start: f64,
    seg: usize,
    held: Vec<u8>,
    painted: usize,
    chord_at: f64,
    chord_down: bool,
}
impl Player {
    fn from_env(start: f64) -> Self {
        let ramp = std::env::var("RAMP")
            .ok()
            .map(|v| v.split(',').filter_map(|n| n.trim().parse().ok()).collect())
            .unwrap_or_default();
        Player {
            ramp,
            segment: std::env::var("SEGMENT").ok().and_then(|v| v.parse().ok()).unwrap_or(3.0),
            chord: std::env::var("CHORD").is_ok_and(|v| v == "1"),
            drums: std::env::var("RAMP_DRUMS").is_ok_and(|v| v == "1"),
            song: false,
            start,
            seg: 0,
            held: Vec::new(),
            painted: 0,
            chord_at: start - 1.0,
            chord_down: false,
        }
    }
    fn keys(&self) -> Vec<u8> {
        (0..60u8).map(|k| 36 + (k * 7) % 60).filter(|k| !(self.chord && CHORD_KEYS.contains(k))).collect()
    }
    fn tick(&mut self, host: &mut Host) {
        let now = host.now();
        if self.chord && now >= self.chord_at {
            host.set_sustain(true).unwrap();
            for key in CHORD_KEYS {
                if self.chord_down {
                    host.player_off(key).unwrap();
                }
                host.positioned_on(key, 0.8, None, None).unwrap();
            }
            self.chord_down = true;
            self.chord_at += 2.0;
        }
        if self.ramp.is_empty() || now < self.start {
            return;
        }
        let due = ((now - self.start) / self.segment).floor() as usize + 1;
        if due <= self.seg || due > self.ramp.len() {
            return;
        }
        // Two segments in a row broke up: the curve is known, stop.
        if self.seg >= 2 && LATE[self.seg].load(Ordering::Relaxed) >= BREAK && LATE[self.seg - 1].load(Ordering::Relaxed) >= BREAK {
            STOP.store(true, Ordering::Relaxed);
            return;
        }
        self.seg = due;
        SEGMENT.store(due, Ordering::Relaxed);
        let n = self.ramp[due - 1];
        if self.song {
            return;
        }
        if self.drums {
            use note_core::drum_machine::DrumEdit;
            for voice in self.painted..n.min(12) {
                let edit: DrumEdit = serde_json::from_value(serde_json::json!({"kind": "paint", "pattern": 0, "voice": voice, "steps": (0..16).collect::<Vec<u8>>(), "on": true})).unwrap();
                host.drum_edit(edit, None).unwrap();
            }
            self.painted = self.painted.max(n.min(12));
            return;
        }
        for key in self.held.drain(..) {
            host.player_off(key).unwrap();
        }
        let keys = self.keys();
        for &key in keys.iter().take(n) {
            host.positioned_on(key, 0.8, None, None).unwrap();
            self.held.push(key);
        }
    }
}

/// Measure `seconds` (paced or back to back, see `PACED`) with the player's
/// overlay (`Player`) on top, and report.
fn measure(m: Meter, renderer: Renderer, host: Host, seconds: f64, label: &str) {
    measure_from(m, renderer, host, seconds, label, None)
}
/// `measure`, the ramp's first segment at host time `song_ramp` when the
/// song plays the ramp (`chords`).
fn measure_from(mut m: Meter, mut renderer: Renderer, mut host: Host, seconds: f64, label: &str, song_ramp: Option<f64>) {
    m.skip(&mut host, &mut renderer);
    let mut player = Player::from_env(song_ramp.unwrap_or(host.now() + 1.0));
    player.song = song_ramp.is_some();
    let ramp = player.ramp.clone();
    if paced_mode() {
        let mut m = paced(renderer, &mut host, seconds, |host| player.tick(host));
        m.seg_keys = ramp;
        m.report(&format!("{label}, paced"));
    } else {
        let end = host.now() + seconds;
        while host.now() < end && !STOP.load(Ordering::Relaxed) {
            player.tick(&mut host);
            m.block(&mut host, &mut renderer);
        }
        m.seg_keys = ramp;
        m.report(label);
    }
    let _ = host.stop("callback cost");
}

/// `callback_cost chords <suite id> [seconds]`: the instrument alone on one
/// track, the song's chords growing by `RAMP` (default 4, 8, 12, 16, 24,
/// 32, 40, 48, 56, 64): a bar of `SEGMENT` seconds (default 3) per
/// number, each bar that many keys struck at once (velocity 0.75, spread
/// over the keyboard: `21 + 13k mod 88`) and held to the bar's end, after
/// one empty bar. The last bar's release tails overlap the next chord, as
/// when a player changes chords. How many voices of it play before
/// callbacks miss their deadline (see `Player` for the segments and the
/// early stop). Song notes, not the player's keys: the player's note bus
/// holds at most 32 keys (`bus::NoteBus::new(32)`), a song track more.
fn chords(id: &str, seconds: f64) {
    let (mut renderer, mut host) = host();
    host.put_instrument(id, note_instrument::suite(id).unwrap()).unwrap();
    let mut m = Meter::new();
    while host.now() < 0.3 {
        m.block(&mut host, &mut renderer);
    }
    host.select_instrument(Choice::Custom(id.into())).unwrap();
    if std::env::var("RAMP").is_err() {
        std::env::set_var("RAMP", "4,8,12,16,24,32,40,48,56,64");
    }
    let ramp: Vec<usize> = std::env::var("RAMP").unwrap().split(',').filter_map(|n| n.trim().parse().ok()).collect();
    let segment: f64 = std::env::var("SEGMENT").ok().and_then(|v| v.parse().ok()).unwrap_or(3.0);
    let bpm = 240.0 / segment;
    let mut notes = Vec::new();
    let mut id_n = 1;
    for (bar, n) in ramp.iter().enumerate() {
        for k in 0..*n {
            notes.push(serde_json::json!({"id": id_n, "midi": 21 + (k * 13) % 88, "velocity": 0.75, "beat": (bar + 1) * 4, "duration": 3.9}));
            id_n += 1;
        }
    }
    let length = (ramp.len() + 2) * 4;
    let song = serde_json::json!({"version": 6, "length": length, "bpm": bpm, "layers": [{"track": 0, "notes": notes}],
        "muted": [false], "soloed": [false], "quantize": [0], "instruments": [id], "tracks": 1});
    let doc: note_core::looper::Document = note_core::loop_format::sanitize_audio(&song, 4).unwrap().into();
    host.loop_command(note_core::looper::Command::Load(doc, String::new())).unwrap();
    host.set_loop_tempo(bpm).unwrap();
    while host.now() < 0.6 {
        m.block(&mut host, &mut renderer);
    }
    host.loop_command(note_core::looper::Command::Play).unwrap();
    let first = host.now() + segment;
    let seconds = seconds.min(segment * (ramp.len() + 1) as f64);
    measure_from(m, renderer, host, seconds, &format!("chords on {id}, ramp {:?}", std::env::var("RAMP").unwrap_or_default()), Some(first));
}

/// A near-empty four-track song on the Piano (one quiet short note: a song
/// needs one), playing (so the drum machine
/// plays), at `bpm`.
fn empty_song(host: &mut Host, bpm: f64) {
    host.put_instrument("note-piano", note_instrument::suite("note-piano").unwrap()).unwrap();
    let song = serde_json::json!({"version": 6, "length": 16, "bpm": bpm, "layers": [{"track": 0, "notes": [{"id": 1, "midi": 21, "velocity": 0.01, "beat": 0, "duration": 0.1}]}],
        "muted": vec![false; 4], "soloed": vec![false; 4], "quantize": vec![0; 4],
        "instruments": vec!["note-piano"; 4], "tracks": 4});
    let doc: note_core::looper::Document = note_core::loop_format::sanitize_audio(&song, 4).unwrap().into();
    host.loop_command(note_core::looper::Command::Load(doc, String::new())).unwrap();
    host.set_loop_tempo(bpm).unwrap();
}

/// `callback_cost drums [seconds]`: the drums alone. `RAMP_DRUMS=1` with
/// `RAMP=1,2,...,12`: that many of the kit's voices on every sixteenth at
/// 120 bpm (eight hits a second each). Without a ramp: the groove of
/// `drums()` (a kick, a hat and a snare).
fn drums_alone(seconds: f64) {
    let (mut renderer, mut host) = host();
    let mut m = Meter::new();
    while host.now() < 0.3 {
        m.block(&mut host, &mut renderer);
    }
    empty_song(&mut host, 120.0);
    if std::env::var("RAMP").is_err() {
        drums(&mut host);
    }
    while host.now() < 0.6 {
        m.block(&mut host, &mut renderer);
    }
    host.loop_command(note_core::looper::Command::Play).unwrap();
    measure(m, renderer, host, seconds, "drums");
}

/// `callback_cost idle [seconds]`: nothing playing, the eleven stock
/// instruments installed and the Piano chosen. `SKIP=35` measures past the
/// start-up window.
fn idle(seconds: f64) {
    let (mut renderer, mut host) = host();
    for id in SUITE {
        host.put_instrument(id, note_instrument::suite(id).unwrap()).unwrap();
    }
    let mut m = Meter::new();
    while host.now() < 0.3 {
        m.block(&mut host, &mut renderer);
    }
    host.select_instrument(Choice::Custom("note-piano".into())).unwrap();
    while host.now() < 0.6 {
        m.block(&mut host, &mut renderer);
    }
    measure(m, renderer, host, seconds, "idle: eleven stock instruments, nothing playing");
}

const SUITE: [&str; 11] = [
    "note-piano", "note-phase-77", "note-electric-piano", "note-organ", "note-clav",
    "note-bells", "note-waves", "note-bass", "note-synth", "note-strings", "note-star-saw",
];

/// `callback_cost keys [suite ids...]`: key to sound inside the engine, no
/// clock involved (back to back, nothing paced): for each instrument and
/// each path (a computer key: `Host::positioned_on`, as the desktop session
/// calls it; a MIDI keyboard: note-on bytes through `MidiPlayer`, as the
/// native MIDI input calls it), three keys (48, 60, 72), each struck after
/// 0.25 s of the instrument's silence. Prints, per key, the time from the
/// command reaching the host (between two callbacks, at the renderer's
/// clock: everything rendered so far) to the first output sample above the
/// silence before it (four times its loudest sample), above -60 dBFS and
/// above -40 dBFS. That is the live lead, the mixer's look-ahead and the
/// instrument's own attack; the wait for the control thread, the callback
/// and the device come on top (docs/engine/PERFORMANCE.md).
fn keys(ids: &[String]) {
    // Match the device's published buffer size when testing live MIDI.
    let published = if std::env::var("LIVE_LEAD").is_ok_and(|v| v == "1") {
        frames() as u32
    } else {
        0
    };
    let rate = f64::from(RATE);
    let mut rows = Vec::new();
    for id in ids {
        for path in ["computer", "midi"] {
            let (mut renderer, mut host) = host();
            host.put_instrument(id, note_instrument::suite(id).unwrap()).unwrap();
            let mut m = Meter::new();
            while host.now() < 0.3 {
                m.block(&mut host, &mut renderer);
            }
            host.select_instrument(Choice::Custom(id.clone())).unwrap();
            host.port.shared.callback_frames.store(published, Ordering::Relaxed);
            let mut midi = note_native_audio::control::MidiPlayer::default();
            while host.now() < 1.5 {
                m.block(&mut host, &mut renderer);
            }
            let mut out = vec![0.0f32; frames() * 2];
            let render = |host: &mut Host, renderer: &mut Renderer, out: &mut Vec<f32>| {
                renderer.output(out, 2, true);
                let now = host.now();
                host.pump(now).unwrap();
            };
            let mut trials = Vec::new();
            for key in [48u8, 60, 72] {
                let mut floor = 0.0f32;
                let quiet = host.now() + 0.25;
                while host.now() < quiet {
                    render(&mut host, &mut renderer, &mut out);
                    floor = out.iter().fold(floor, |a, v| a.max(v.abs()));
                }
                let pressed = (host.now() * rate).round() as i64;
                if path == "computer" {
                    host.positioned_on(key, 0.8, None, None).unwrap();
                } else {
                    midi.packet(&mut host, &[0x90, key, 101]).unwrap();
                }
                let mut at = pressed;
                let (mut first, mut m60, mut m40) = (None, None, None);
                let threshold = (floor * 4.0).max(1e-7);
                let end = host.now() + 0.5;
                while host.now() < end {
                    render(&mut host, &mut renderer, &mut out);
                    for (i, pair) in out.chunks(2).enumerate() {
                        let v = pair[0].abs().max(pair[1].abs());
                        let ms = (at + i as i64 - pressed) as f64 * 1e3 / rate;
                        if v > threshold && first.is_none() {
                            first = Some(ms);
                        }
                        if v > 1e-3 && m60.is_none() {
                            m60 = Some(ms);
                        }
                        if v > 1e-2 && m40.is_none() {
                            m40 = Some(ms);
                        }
                    }
                    at += (out.len() / 2) as i64;
                }
                if path == "computer" {
                    host.player_off(key).unwrap();
                } else {
                    midi.packet(&mut host, &[0x80, key, 0]).unwrap();
                }
                let rest = host.now() + 3.0;
                while host.now() < rest {
                    render(&mut host, &mut renderer, &mut out);
                }
                println!("keys {id} {path} key {key}: first sound {first:?} ms, -60 dBFS {m60:?} ms, -40 dBFS {m40:?} ms (silence before it {floor:e})");
                trials.push(serde_json::json!({"key": key, "first_ms": first, "m60_ms": m60, "m40_ms": m40, "floor": floor}));
            }
            let _ = host.stop("callback cost");
            rows.push(serde_json::json!({"id": id, "path": path, "frames": frames(), "trials": trials}));
        }
    }
    if std::env::var("JSON").is_ok_and(|v| v == "1") {
        // Report the actual lead for both offline and LIVE_LEAD runs.
        let lead = |f: u32| note_native_audio::control::live_lead(f, RATE) * 1e3;
        println!("json {}", serde_json::json!({"keys": rows, "frames": frames(), "rate": RATE, "test_lead_ms": lead(published), "app_lead_ms": lead(frames() as u32)}));
    }
}

fn host() -> (Renderer, Host) {
    // `HASH=1`: the host's noise seeded, so a render repeats exactly.
    if std::env::var("HASH").is_ok_and(|v| v == "1") {
        std::mem::forget(note_native_audio::render::SeededEntropy::enter(77));
    }
    let (mut renderer, port) = Renderer::new(RATE).unwrap();
    if !std::env::var("TRACK_WORKERS").is_ok_and(|value| value == "0") {
        renderer.enable_track_workers();
    }
    let mut host = Host::interactive(port, RATE, Some(600.0)).unwrap();
    host.set_library_characters(note_instrument::signature_characters())
        .unwrap();
    // `PARKED=<n>`: a library of n instruments of the player's own that the
    // song does not use (parked: listed and checked, no plan, no bus, no
    // recordings; residency.rs), to show what an unused library costs.
    let parked: usize = std::env::var("PARKED").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
    if parked > 0 {
        let mut definition: serde_json::Value =
            serde_json::from_str(note_instrument::bundled("rhodes").unwrap()).unwrap();
        let set = host.instruments().clone();
        for i in 0..parked {
            let id = format!("own-{i:03}");
            definition["id"] = id.clone().into();
            let mut set = set.lock_for_tools();
            let staged = set.stage_parked(&id, &definition.to_string()).unwrap();
            set.commit(staged).unwrap();
        }
        eprintln!("PARKED={parked}: {} definitions, {} loaded", set.read(|s| s.entries().count()), set.read(|s| s.loaded_count()));
    }
    // `METERS=1`: the Mixer showing (its meters); `SPECTRUM=<strip>`: and its display's live spectrum of that strip
    // (a track, or the master at the track count).
    if std::env::var("METERS").is_ok_and(|v| v == "1") || std::env::var("SPECTRUM").is_ok() {
        host.set_metering(true);
    }
    if let Some(strip) = std::env::var("SPECTRUM").ok().and_then(|v| v.parse().ok()) {
        host.set_spectrum(Some(strip));
    }
    (renderer, host)
}

/// Put `RACKS` on the strips (see the module notes).
fn apply_racks(host: &mut Host, racks: &str) {
    use note_core::loop_format::RackStrip;
    use note_core::rack::RackAction;
    match racks {
        "typical" => {
            host.rack(RackAction::Load { strip: RackStrip::Track(0), chain: "phased-seventies".into() }, None).unwrap();
            host.rack(RackAction::Load { strip: RackStrip::Master, chain: "master-tape-glue".into() }, None).unwrap();
        }
        "full" | "full-off" => {
            for strip in [RackStrip::Track(0), RackStrip::Track(1), RackStrip::Track(2), RackStrip::Track(3), RackStrip::Drums, RackStrip::Master] {
                for kind in ["phaser", "tape", "compressor", "plate", "chorus", "delay", "flanger", "spring"] {
                    host.rack(RackAction::Add { strip, unit_type: kind.into(), at: None }, None).unwrap();
                }
            }
            // `full-off`: the same racks with every unit switched off (the
            // routing and voices of `full`, without the units' work).
            if racks == "full-off" {
                for strip in [RackStrip::Track(0), RackStrip::Track(1), RackStrip::Track(2), RackStrip::Track(3), RackStrip::Drums, RackStrip::Master] {
                    for kind in ["phaser", "tape", "compressor", "plate", "chorus", "delay", "flanger", "spring"] {
                        host.rack(RackAction::SetOn { strip, unit: kind.into(), on: false }, None).unwrap();
                    }
                }
            }
            let state = host.rack_state();
            println!("racks: {} units on {} strips, cost {} of {}", state.strips.iter().map(|s| s.units.len()).sum::<usize>(),
                state.strips.iter().filter(|s| !s.units.is_empty()).count(), state.session_cost, state.session_budget);
        }
        "max" => {
            use note_native_audio::note_instrument::rack::{unit_cost, MENU, SESSION_BUDGET};
            let mut kinds: Vec<(u32, &str)> = MENU
                .iter()
                .flat_map(|(_, t)| t.iter().copied())
                .map(|k| (unit_cost(k).unwrap_or(0), k))
                .collect();
            kinds.sort_by(|a, b| b.cmp(a));
            println!("unit costs: {kinds:?}");
            let strips = [RackStrip::Track(0), RackStrip::Track(1), RackStrip::Track(2), RackStrip::Track(3), RackStrip::Drums, RackStrip::Master];
            let share = SESSION_BUDGET / strips.len() as u32;
            for strip in strips {
                let mut left = share;
                let mut added = Vec::new();
                while added.len() < note_native_audio::note_instrument::rack::MAX_UNITS {
                    let Some(&(c, k)) = kinds.iter().find(|(c, k)| *c <= left && *c > 0 && !added.contains(k)) else { break };
                    if host.rack(RackAction::Add { strip, unit_type: k.into(), at: None }, None).is_ok() {
                        left -= c;
                    }
                    added.push(k);
                }
                println!("{strip:?}: {added:?}, {} units of {share}", share - left);
            }
            let state = host.rack_state();
            println!("racks: {} units on {} strips, cost {} of {}", state.strips.iter().map(|s| s.units.len()).sum::<usize>(),
                state.strips.iter().filter(|s| !s.units.is_empty()).count(), state.session_cost, state.session_budget);
        }
        each if each.starts_with("each:") => {
            let kind = &each["each:".len()..];
            for strip in [RackStrip::Track(0), RackStrip::Track(1), RackStrip::Track(2), RackStrip::Track(3), RackStrip::Drums, RackStrip::Master] {
                host.rack(RackAction::Add { strip, unit_type: kind.into(), at: None }, None).unwrap();
            }
            println!("racks: one {kind} on each of six strips, cost {}", host.rack_state().session_cost);
        }
        _ => {}
    }
}

/// The drums: a kick, a hat and a snare every bar.
fn drums(host: &mut Host) {
    use note_core::drum_machine::DrumEdit;
    for (voice, steps) in [(0u8, vec![0u8, 8]), (4, vec![2, 6, 10, 14]), (1, vec![4, 12])] {
        let edit: DrumEdit = serde_json::from_value(serde_json::json!({"kind": "paint", "pattern": 0, "voice": voice, "steps": steps, "on": true})).unwrap();
        host.drum_edit(edit, None).unwrap();
    }
}

/// `callback_cost band [seconds]`: a four-track song on non-piano stock
/// instruments with the drums, at 100 bpm, looped: Electric piano chords
/// on every half bar, Strings chords a bar held into the next, a Bass line
/// in eighths, an Analog synth line in sixteenths, the kit's groove. `RACKS`
/// as for `strings-bass` (`max`: every strip's rack filled).
fn band(seconds: f64) {
    let (mut renderer, mut host) = host();
    let ids = ["note-electric-piano", "note-strings", "note-bass", "note-synth"];
    for id in ids {
        host.put_instrument(id, note_instrument::suite(id).unwrap()).unwrap();
    }
    let mut m = Meter::new();
    while host.now() < 0.3 {
        m.block(&mut host, &mut renderer);
    }
    host.select_instrument(Choice::Custom(ids[0].into())).unwrap();
    let chords: [[i32; 6]; 8] = [
        [48, 55, 60, 64, 67, 72],
        [45, 52, 57, 60, 64, 69],
        [41, 48, 53, 57, 60, 65],
        [43, 50, 55, 59, 62, 67],
        [48, 55, 60, 64, 67, 76],
        [45, 52, 57, 60, 64, 72],
        [41, 48, 53, 57, 65, 69],
        [43, 50, 55, 59, 62, 71],
    ];
    let mut id = 1;
    let mut note = |notes: &mut Vec<serde_json::Value>, midi: i32, velocity: f64, beat: f64, duration: f64| {
        notes.push(serde_json::json!({"id": id, "midi": midi, "velocity": velocity, "beat": beat, "duration": duration}));
        id += 1;
    };
    let (mut ep, mut strings, mut bass, mut synth) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for (bar, chord) in chords.iter().enumerate() {
        let b = (bar * 4) as f64;
        for half in 0..2 {
            for (k, key) in chord.iter().enumerate() {
                note(&mut ep, key + 12, 0.6 + 0.03 * k as f64, b + 2.0 * half as f64, 1.8);
            }
        }
        for key in chord {
            note(&mut strings, *key, 0.75, b, 5.0);
        }
        let r = chord[0] - 12;
        for e in 0..8 {
            note(&mut bass, r + [0, 12, 7, 12, 0, 7, 10, 7][e], 0.8, b + e as f64 * 0.5, 0.45);
        }
        for s in 0..16 {
            note(&mut synth, chord[[3, 4, 5, 4][s % 4]] + 12, 0.7, b + s as f64 * 0.25, 0.2);
        }
    }
    let layers = vec![
        serde_json::json!({"track": 0, "notes": ep}),
        serde_json::json!({"track": 1, "notes": strings}),
        serde_json::json!({"track": 2, "notes": bass}),
        serde_json::json!({"track": 3, "notes": synth}),
    ];
    let song = serde_json::json!({"version": 6, "length": 32, "bpm": 100, "layers": layers,
        "muted": [false, false, false, false], "soloed": [false, false, false, false], "quantize": [0, 0, 0, 0],
        "instruments": ids, "tracks": 4});
    let doc: note_core::looper::Document = note_core::loop_format::sanitize_audio(&song, 4).unwrap().into();
    host.loop_command(note_core::looper::Command::Load(doc, String::new())).unwrap();
    drums(&mut host);
    apply_racks(&mut host, &std::env::var("RACKS").unwrap_or_default());
    host.set_loop_tempo(100.0).unwrap();
    while host.now() < 0.6 {
        m.block(&mut host, &mut renderer);
    }
    host.loop_command(note_core::looper::Command::Play).unwrap();
    let label = format!("band: four tracks {ids:?} and the drums, racks {:?}", std::env::var("RACKS").unwrap_or_default());
    measure(m, renderer, host, seconds, &label);
}

fn strings_bass(seconds: f64) {
    let (mut renderer, mut host) = host();
    for id in ["note-strings", "note-bass"] {
        host.put_instrument(id, note_instrument::suite(id).unwrap()).unwrap();
    }
    let mut m = Meter::new();
    while host.now() < 0.3 {
        m.block(&mut host, &mut renderer);
    }
    host.select_instrument(Choice::Custom("note-strings".into())).unwrap();
    // Eight bars of 4/4: six-note chords, a bar each, held into the next.
    let chords: [[i32; 6]; 8] = [
        [48, 55, 60, 64, 67, 72],
        [45, 52, 57, 60, 64, 69],
        [41, 48, 53, 57, 60, 65],
        [43, 50, 55, 59, 62, 67],
        [48, 55, 60, 64, 67, 76],
        [45, 52, 57, 60, 64, 72],
        [41, 48, 53, 57, 65, 69],
        [43, 50, 55, 59, 62, 71],
    ];
    let mut layers = Vec::new();
    let mut id = 1;
    let mut strings = Vec::new();
    for (bar, chord) in chords.iter().enumerate() {
        for k in chord {
            strings.push(serde_json::json!({"id": id, "midi": k, "velocity": 0.75, "beat": bar * 4, "duration": 5.0}));
            id += 1;
        }
    }
    layers.push(serde_json::json!({"track": 0, "notes": strings}));
    let roots = [36, 33, 29, 31, 36, 33, 29, 31];
    let mut bass = Vec::new();
    for (bar, r) in roots.iter().enumerate() {
        for e in 0..8 {
            let k = r + [0, 12, 7, 12, 0, 7, 10, 7][e];
            bass.push(serde_json::json!({"id": id, "midi": k, "velocity": 0.8, "beat": bar as f64 * 4.0 + e as f64 * 0.5, "duration": 0.45}));
            id += 1;
        }
    }
    layers.push(serde_json::json!({"track": 1, "notes": bass}));
    let racks = std::env::var("RACKS").unwrap_or_default();
    // `FOUR=1`: the four tracks and the drums without racks (what `full`
    // plays, to weigh its racks alone).
    let full = racks.starts_with("full") || racks == "max" || racks.starts_with("each:") || std::env::var("FOUR").is_ok_and(|v| v == "1");
    if full {
        // Tracks 3 and 4 play the same parts again, so every rack runs.
        let again: Vec<serde_json::Value> = layers
            .iter()
            .map(|l| {
                let mut l = l.clone();
                l["track"] = serde_json::json!(l["track"].as_u64().unwrap() + 2);
                for n in l["notes"].as_array_mut().unwrap() {
                    n["id"] = serde_json::json!(n["id"].as_u64().unwrap() + 10_000);
                    // A fourth up: their own keys, their own voices.
                    n["midi"] = serde_json::json!(n["midi"].as_u64().unwrap() + 5);
                }
                l
            })
            .collect();
        layers.extend(again);
    }
    let song = serde_json::json!({"version": if full { 6 } else { 2 }, "length": 32, "bpm": 100, "layers": layers,
        "muted": [false, false, false, false], "soloed": [false, false, false, false], "quantize": [0, 0, 0, 0],
        "instruments": ["note-strings", "note-bass", "note-strings", "note-bass"], "tracks": if full { 4 } else { 2 }});
    let doc: note_core::looper::Document = note_core::loop_format::sanitize_audio(&song, 4).unwrap().into();
    host.loop_command(note_core::looper::Command::Load(doc, String::new())).unwrap();
    if full {
        drums(&mut host);
    }
    apply_racks(&mut host, &racks);
    host.set_loop_tempo(100.0).unwrap();
    while host.now() < 0.6 {
        m.block(&mut host, &mut renderer);
    }
    host.loop_command(note_core::looper::Command::Play).unwrap();
    if paced_mode() {
        m = paced(renderer, &mut host, seconds, |_| {});
        let ids = host.snapshot().looper.unwrap().instrument_ids.clone();
        m.report(&format!("Strings chords over a Bass line, paced (tracks {ids:?})"));
        let _ = host.stop("callback cost");
        return;
    }
    let end = host.now() + seconds;
    while host.now() < end {
        m.block(&mut host, &mut renderer);
    }
    let ids = host.snapshot().looper.unwrap().instrument_ids.clone();
    m.report(&format!("Strings chords over a Bass line (tracks {ids:?})"));
    let _ = host.stop("callback cost");
}

fn piano(definition: &str, score: &str, seconds: f64) {
    let (mut renderer, mut host) = host();
    let json = std::fs::read_to_string(definition).unwrap();
    let id = serde_json::from_str::<serde_json::Value>(&json).unwrap()["id"].as_str().unwrap().to_owned();
    host.put_instrument(&id, &json).unwrap();
    let mut m = Meter::new();
    while host.now() < 0.05 {
        m.block(&mut host, &mut renderer);
    }
    host.select_instrument(Choice::Custom(id.clone())).unwrap();
    while host.now() < 0.6 {
        m.block(&mut host, &mut renderer);
    }
    let start = host.now();
    let mut events: Vec<(f64, bool, u8, f64)> = Vec::new();
    for line in std::fs::read_to_string(score).unwrap().lines().filter(|l| !l.trim().is_empty()) {
        let v: Vec<f64> = line.split_whitespace().map(|x| x.parse().unwrap()).collect();
        let velocity = (v[2] / 16.0).clamp(0.01, 1.0);
        events.push((v[0], true, v[1] as u8, velocity));
        events.push((v[0] + v[3], false, v[1] as u8, 0.0));
    }
    events.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
    let mut next = 0;
    if paced_mode() {
        let m = paced(renderer, &mut host, seconds, |host| {
            while next < events.len() && start + events[next].0 <= host.now() {
                let (_, on, key, v) = events[next];
                if on {
                    host.positioned_on(key, v, None, None).unwrap();
                } else {
                    host.player_off(key).unwrap();
                }
                next += 1;
            }
        });
        m.report(&format!("{id} on {score}, paced"));
        let _ = host.stop("callback cost");
        return;
    }
    while host.now() < start + seconds {
        while next < events.len() && start + events[next].0 <= host.now() {
            let (_, on, key, v) = events[next];
            if on {
                host.positioned_on(key, v, None, None).unwrap();
            } else {
                host.player_off(key).unwrap();
            }
            next += 1;
        }
        m.block(&mut host, &mut renderer);
    }
    m.report(&format!("{id} on {score}"));
    let _ = host.stop("callback cost");
}

fn pianos(tracks: usize, kind: &str, seconds: f64) {
    let (mut renderer, mut host) = host();
    let stock = note_instrument::suite("note-piano").unwrap();
    let ids: Vec<String> = (0..tracks)
        .map(|t| match kind {
            "stock" => "note-piano".to_owned(),
            solo if solo.starts_with("solo:") => solo["solo:".len()..].to_owned(),
            _ => format!("library-piano-{}", t + 1),
        })
        .collect();
    host.put_instrument("note-piano", stock).unwrap();
    for id in ids.iter().filter(|id| *id != "note-piano") {
        if let Some(source) = note_instrument::suite(id) {
            host.put_instrument(id, source).unwrap();
            continue;
        }
        let mut doc: serde_json::Value = serde_json::from_str(stock).unwrap();
        doc["id"] = id.clone().into();
        host.put_instrument(id, &doc.to_string()).unwrap();
    }
    let mut m = Meter::new();
    while host.now() < 0.3 {
        m.block(&mut host, &mut renderer);
    }
    host.select_instrument(Choice::Custom(ids[0].clone())).unwrap();
    let pattern = std::env::var("PATTERN").unwrap_or_else(|_| "dense".into());
    let mut layers = Vec::new();
    let mut id = 1;
    let mut note = |notes: &mut Vec<serde_json::Value>, midi: i32, velocity: f64, beat: f64, duration: f64| {
        notes.push(serde_json::json!({"id": id, "midi": midi, "velocity": velocity, "beat": beat, "duration": duration}));
        id += 1;
    };
    let bpm = match pattern.as_str() {
        // `PATTERN=ballad`: a two-hand ballad at 80 bpm under the sustain
        // pedal, changed every bar: a bass note, the left hand's fifth,
        // octave and tenth, the right hand's chord and a melody over it,
        // twelve new notes a bar, every note held to the next bar's first
        // beat (the pedal baked into the durations, as a song carries it,
        // the dampers landing just after the next bar's strike).
        "ballad" => {
            let roots = [36, 33, 29, 31]; // C, A, F, G
            let thirds = [4, 3, 4, 4];
            let melody = [[79, 77, 76, 74], [76, 74, 72, 71], [72, 74, 76, 77], [79, 81, 79, 74]];
            for t in 0..tracks {
                let shift = [0, 2, -3, 5, -5, 7][t];
                let mut notes = Vec::new();
                for bar in 0..4 {
                    let (r, third, b) = (roots[bar] + shift, thirds[bar], (bar * 4) as f64);
                    let held = |beat: f64| b + 4.0 - beat + 0.1;
                    let m = |i: usize| melody[bar][i] + shift;
                    note(&mut notes, r, 0.7, b, held(b));
                    for (k, step) in [12 + 12, 24 + third, 24 + 7].iter().enumerate() {
                        note(&mut notes, r + step, 0.45 + 0.03 * k as f64, b, held(b));
                    }
                    note(&mut notes, m(0), 0.68, b, held(b));
                    note(&mut notes, r + 7, 0.5, b + 1.0, held(b + 1.0));
                    note(&mut notes, m(1), 0.6, b + 1.5, held(b + 1.5));
                    note(&mut notes, r + 12, 0.5, b + 2.0, held(b + 2.0));
                    note(&mut notes, m(2), 0.64, b + 2.0, held(b + 2.0));
                    note(&mut notes, r + 12 + third, 0.48, b + 3.0, held(b + 3.0));
                    note(&mut notes, m(3), 0.6, b + 3.0, held(b + 3.0));
                    note(&mut notes, m(3) - 2, 0.55, b + 3.5, held(b + 3.5));
                }
                layers.push(serde_json::json!({"track": t, "notes": notes}));
            }
            80
        }
        // `PATTERN=repeated`: fast repeated chords without the pedal: six
        // notes (the left hand's octave, the right hand's triad and its top
        // doubled) in eighths at 140 bpm, each held a third of a beat, a new
        // chord each bar: 28 strikes a second, most of them restrikes of
        // keys still ringing.
        "repeated" => {
            let voicings: [[i32; 6]; 4] = [[0, 12, 24, 28, 31, 36], [-3, 9, 21, 24, 28, 33], [-7, 5, 17, 21, 24, 29], [-5, 7, 19, 23, 26, 31]];
            for t in 0..tracks {
                let root = [36, 38, 33, 41, 31, 43][t];
                let mut notes = Vec::new();
                for (bar, chord) in voicings.iter().enumerate() {
                    for e in 0..8 {
                        let accent = if e % 2 == 0 { 0.1 } else { 0.0 };
                        for (k, step) in chord.iter().enumerate() {
                            note(&mut notes, root + step, 0.6 + accent + 0.02 * k as f64, (bar * 4) as f64 + e as f64 * 0.5, 0.33);
                        }
                    }
                }
                layers.push(serde_json::json!({"track": t, "notes": notes}));
            }
            140
        }
        // The stress pattern (`dense`, the default): six notes on every
        // beat, held almost to the next, a new voicing each bar.
        _ => {
            let voicings: [[i32; 6]; 4] = [[0, 7, 12, 16, 19, 24], [-3, 4, 9, 12, 16, 21], [-7, 0, 5, 9, 12, 17], [-5, 2, 7, 11, 14, 19]];
            for t in 0..tracks {
                let root = [36, 48, 60, 72, 43, 55][t];
                let mut notes = Vec::new();
                for (bar, voicing) in voicings.iter().enumerate() {
                    for beat in 0..4 {
                        for (k, step) in voicing.iter().enumerate() {
                            note(&mut notes, root + step, 0.55 + 0.05 * k as f64, (bar * 4 + beat) as f64, 0.9);
                        }
                    }
                }
                layers.push(serde_json::json!({"track": t, "notes": notes}));
            }
            100
        }
    };
    let song = serde_json::json!({"version": 6, "length": 16, "bpm": bpm, "layers": layers,
        "muted": vec![false; tracks], "soloed": vec![false; tracks], "quantize": vec![0; tracks],
        "instruments": ids, "tracks": tracks});
    let doc: note_core::looper::Document = note_core::loop_format::sanitize_audio(&song, note_core::config::TRACK_COUNT).unwrap().into();
    host.loop_command(note_core::looper::Command::Load(doc, String::new())).unwrap();
    // `DRUMS=1`: the drums' groove too (`drums()`); `RACKS` as for `band`.
    if std::env::var("DRUMS").is_ok_and(|v| v == "1") {
        drums(&mut host);
    }
    apply_racks(&mut host, &std::env::var("RACKS").unwrap_or_default());
    host.set_loop_tempo(f64::from(bpm)).unwrap();
    while host.now() < 0.6 {
        m.block(&mut host, &mut renderer);
    }
    host.loop_command(note_core::looper::Command::Play).unwrap();
    let label = format!("{tracks} track(s) of piano, pattern {pattern}, {kind} (tracks {ids:?})");
    measure(m, renderer, host, seconds, &label);
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if std::env::var("RT").is_ok_and(|v| v == "1") && !paced_mode() {
        #[cfg(target_os = "macos")]
        {
            let answer = realtime::time_constraint(frames() as f64 / f64::from(RATE));
            println!("time-constraint policy: kernel answer {answer} (0: set)");
        }
    }
    match args.first().map(String::as_str) {
        Some("band") => band(args.get(1).and_then(|s| s.parse().ok()).unwrap_or(30.0)),
        Some("chords") => chords(&args[1], args.get(2).and_then(|s| s.parse().ok()).unwrap_or(30.0)),
        Some("drums") => drums_alone(args.get(1).and_then(|s| s.parse().ok()).unwrap_or(15.0)),
        Some("idle") => idle(args.get(1).and_then(|s| s.parse().ok()).unwrap_or(10.0)),
        Some("keys") => {
            let ids: Vec<String> = if args.len() > 1 { args[1..].to_vec() } else { SUITE.iter().map(|s| s.to_string()).collect() };
            keys(&ids)
        }
        Some("strings-bass") => strings_bass(args.get(1).and_then(|s| s.parse().ok()).unwrap_or(30.0)),
        Some("piano") => piano(&args[1], &args[2], args.get(3).and_then(|s| s.parse().ok()).unwrap_or(60.0)),
        Some("pianos") => pianos(
            args.get(1).and_then(|s| s.parse().ok()).unwrap_or(1).clamp(1, note_core::config::TRACK_COUNT),
            args.get(2).map_or("stock", String::as_str),
            args.get(3).and_then(|s| s.parse().ok()).unwrap_or(20.0),
        ),
        _ => eprintln!("usage: callback_cost strings-bass [seconds] | piano <definition.json> <score> [seconds] | pianos <1-6> <stock|library|solo:<suite id>> [seconds] | band [seconds] | chords <suite id> [seconds] | drums [seconds] | idle [seconds] | keys [suite ids]"),
    }
}
