//! The owner's real session, rendered headless (investigation harness, not
//! a pinned test): his settings and a song as the app opens them (library,
//! suite takeover, records restored), then one piano phrase played live
//! through the keys path (`positioned_on`, velocity 0.7). Writes the
//! monitor (what he hears) and the `pre_master` tap as float WAVs, and
//! prints the session's state and the measurements as one JSON line.
//!
//! Env: PS_SETTINGS, PS_SONG (files copied into a temp data dir), PS_OUT
//! (path prefix), PS_LABEL, PS_STAGE (`open` | `drums-played` | `dry` |
//! `panel`), PS_ARM (optional track to arm before playing).
use super::*;
use note_native_audio::render::SeededEntropy;


struct Sess {
    renderer: Renderer,
    host: Host,
    library: note_native_audio::library::Library,
    records: Vec<Persistence>,
    admitted: bool,
    monitor: Vec<[f32; 2]>,
}
impl Sess {
    fn new(dir: &std::path::Path) -> Self {
        use note_native_audio::library::{Budget, Library, Paths, Timing};
        let (renderer, port) = Renderer::new(48000).unwrap();
        let mut host = Host::interactive(port, 48000, Some(600.0)).unwrap();
        hooks::at_open(&mut host);
        let mut library = Library::start(
            Paths::at(dir.join("library")),
            Budget::DEFAULT,
            Timing::default(),
        )
        .unwrap();
        library.attach(48000);
        let records = vec![
            Persistence::start_settings(dir.to_path_buf(), &host),
            Persistence::start(dir.to_path_buf(), &host),
        ];
        Self {
            renderer,
            host,
            library,
            records,
            admitted: false,
            monitor: Vec::new(),
        }
    }
    fn turn(&mut self) {
        let mut buf = [0.0f32; BLOCK * 2];
        self.renderer.output(&mut buf, 2, true);
        for f in buf.chunks(2) {
            self.monitor.push([f[0], f[1]]);
        }
        let now = self.host.now();
        self.host.pump(now).unwrap();
        self.library.pump(&mut self.host);
        Persistence::pump_records(&mut self.records, &mut self.host, now);
        if !self.admitted {
            self.admitted = Persistence::admit_suite_adoption(&self.records, &mut self.host);
        }
    }
    fn settle(&mut self) {
        let start = Instant::now();
        while Persistence::combined_status(&self.records).loading
            || !matches!(
                self.host.selected_choice(),
                note_native_audio::control::Choice::Custom(_)
            )
        {
            self.turn();
            assert!(
                start.elapsed() < Duration::from_secs(20),
                "session start did not settle"
            );
            thread::sleep(Duration::from_millis(1));
        }
    }
    fn run(&mut self, seconds: f64) {
        let end = self.host.now() + seconds;
        while self.host.now() < end {
            self.turn();
        }
    }
    fn wait_bound(&mut self, id: &str) {
        let start = Instant::now();
        while !matches!(
            self.host.plan_outcome(id),
            Some(note_native_audio::control::PlanOutcome::Bound { .. })
        ) {
            self.turn();
            thread::sleep(Duration::from_millis(1));
            assert!(
                start.elapsed() < Duration::from_secs(20),
                "{id} did not bind"
            );
        }
    }
    fn state(&mut self) -> Value {
        let snapshot = self.host.snapshot();
        let looper = snapshot.looper.as_ref();
        let armed = looper.map(|l| l.state.armed);
        let mut tracks = Vec::new();
        for t in 0..2 {
            let instrument = hooks::track_instrument(&mut self.host, t);
            let controls: Vec<(String, f64)> = self
                .host
                .track_player_controls(t)
                .map(|cs| cs.into_iter().map(|c| (c.name, c.value)).collect())
                .unwrap_or_default();
            tracks.push(json!({"instrument": instrument, "controls": controls}));
        }
        let plans: Vec<Value> = [
            "note-piano",
            "note-electric-piano",
            "note-organ",
            "note-clav",
            "note-bells",
            "note-waves",
            "note-kit-basement",
        ]
        .iter()
        .map(|id| json!({"id": id, "outcome": format!("{:?}", self.host.plan_outcome(id))}))
        .collect();
        json!({
            "armed": armed,
            "selected": format!("{:?}", self.host.selected_choice()),
            "tracks": tracks,
            "plans": plans,
            "settings": format!("{:?}", self.host.music_settings()),
        })
    }
}

/// The phrase: (seconds, midi, held seconds).
const PHRASE: &[(f64, u8, f64)] = &[
    (0.0, 48, 1.2),
    (0.0, 52, 1.2),
    (0.0, 55, 1.2),
    (0.0, 60, 1.2),
    (1.5, 64, 0.4),
    (2.0, 67, 0.4),
    (2.5, 72, 0.8),
    (3.5, 53, 1.2),
    (3.5, 57, 1.2),
    (3.5, 60, 1.2),
    (3.5, 65, 1.2),
    (5.0, 48, 0.5),
    (5.6, 62, 0.5),
    (6.2, 69, 0.5),
    (7.0, 55, 0.15),
    (7.0, 59, 0.15),
    (7.0, 62, 0.15),
    (7.0, 67, 0.15),
];
const PHRASE_END: f64 = 11.5;
/// The staccato chord's onset (the tail is measured from its key up).
const STACCATO: f64 = 7.0;

fn play_phrase(s: &mut Sess) -> (usize, usize) {
    let mut events: Vec<(f64, bool, u8)> = Vec::new();
    for &(t, m, d) in PHRASE {
        events.push((t, true, m));
        events.push((t + d, false, m));
    }
    events.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap().then(a.1.cmp(&b.1)));
    let t0 = s.host.now();
    let start_monitor = s.monitor.len();
    let start_capture = s.host.capture.frames().len();
    let mut next = 0;
    while s.host.now() < t0 + PHRASE_END {
        while next < events.len() && s.host.now() >= t0 + events[next].0 {
            let (_, on, m) = events[next];
            if on {
                s.host.positioned_on(m, 0.7, None, None).unwrap();
            } else {
                s.host.player_off(m).unwrap();
            }
            next += 1;
        }
        s.turn();
    }
    (start_monitor, start_capture)
}

fn write_wav(path: &str, frames: &[[f32; 2]]) {
    let mut out = Vec::with_capacity(44 + frames.len() * 8);
    let data = (frames.len() * 8) as u32;
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&3u16.to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&48000u32.to_le_bytes());
    out.extend_from_slice(&(48000u32 * 8).to_le_bytes());
    out.extend_from_slice(&8u16.to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data.to_le_bytes());
    for f in frames {
        out.extend_from_slice(&f[0].to_le_bytes());
        out.extend_from_slice(&f[1].to_le_bytes());
    }
    fs::write(path, out).unwrap();
}

#[path = "piano_session_hooks.rs"]
mod hooks;
#[path = "piano_session_metrics.rs"]
mod metrics;

#[test]
#[ignore = "investigation harness: PS_* env"]
fn render_the_owners_piano_session() {
    let env = |k: &str| std::env::var(k).ok();
    let settings = env("PS_SETTINGS").unwrap();
    let song = env("PS_SONG");
    let out = env("PS_OUT").unwrap();
    let label = env("PS_LABEL").unwrap_or_default();
    let stage = env("PS_STAGE").unwrap_or_else(|| "open".into());
    let _entropy = SeededEntropy::enter(0x50_4941_4e4f);
    let temp = Temp::new();
    fs::copy(&settings, temp.0.join(SETTINGS_FILE_NAME)).unwrap();
    if let Some(song) = &song {
        fs::copy(song, temp.0.join(FILE_NAME)).unwrap();
    }
    let mut s = Sess::new(&temp.0);
    s.settle();
    s.wait_bound("note-piano");
    s.run(1.0);
    let opened = s.state();
    if let Some(arm) = env("PS_ARM") {
        let arm: f64 = arm.parse().unwrap();
        s.host
            .loop_command(note_core::looper::Command::Arm(arm))
            .unwrap();
        s.run(0.3);
    }
    match stage.as_str() {
        "open" => {}
        "idle" => {
            let seconds: f64 = env("PS_IDLE").unwrap().parse().unwrap();
            s.run(seconds);
        }
        "panel" => hooks::panel_open(&mut s),
        "drums-played" => hooks::drums_played(&mut s),
        "dry" => {
            // The voice alone: the stock Piano's definition without its
            // attitude and environment chains (character off), same id.
            let json = include_str!("../../../instrument/suite/note-piano.json");
            let mut def: Value = serde_json::from_str(json).unwrap();
            let obj = def.as_object_mut().unwrap();
            obj.remove("attitude");
            obj.remove("environment");
            s.host
                .put_instrument("note-piano", &serde_json::to_string(&def).unwrap())
                .unwrap();
            s.run(0.2);
            s.wait_bound("note-piano");
        }
        other => panic!("stage {other}"),
    }
    s.run(1.0);
    let before = s.state();
    let (m0, c0) = play_phrase(&mut s);
    let after = s.state();
    let monitor = s.monitor[m0..].to_vec();
    let pre = s.host.capture.frames()[c0..].to_vec();
    write_wav(&format!("{out}-monitor.wav"), &monitor);
    write_wav(&format!("{out}-pre.wav"), &pre);
    let commands: Vec<Value> = s
        .host
        .commands
        .iter()
        .filter(|c| {
            let k = c["intent"]["kind"].as_str().unwrap_or("");
            k == "install-plan"
                || k == "remove-plan"
                || (k == "mixer-control" && c["intent"]["operation"] != "beat")
                || k == "suite-controls"
        })
        .cloned()
        .collect();
    let report = json!({
        "label": label,
        "stage": stage,
        "opened": opened,
        "before": before,
        "after": after,
        "monitor": metrics::measure(&monitor, STACCATO + 0.15),
        "pre_master": metrics::measure(&pre, STACCATO + 0.15),
        "commands": commands,
    });
    fs::write(
        format!("{out}.json"),
        serde_json::to_string_pretty(&report).unwrap(),
    )
    .unwrap();
    println!("PS_REPORT {}", serde_json::to_string(&report).unwrap());
}
