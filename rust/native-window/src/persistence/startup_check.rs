//! The owner's saved data opened as this build opens it at startup
//! (investigation harness, not a pinned test). `NOTE_STARTUP_DIR` names a
//! COPY of his data folder: the session writes to it (saves), so never his
//! own. Headless: a host as the app opens it, the instrument library from
//! the folder (its own instruments and characters, the stock suite), the
//! settings and loop records restored, the suite takeover, then every song
//! in the folder read and planned as a song open plans it
//! (`loop_load::Prepared::read`) and loaded into the looper. Prints one
//! line per step; anything refused is printed with its message and makes
//! the test fail at the end.
use super::*;
use note_native_audio::library::{Budget, Library, Paths, Timing};

#[test]
#[ignore = "investigation harness: NOTE_STARTUP_DIR, a copy of the data folder"]
fn the_owners_saved_data_opens_on_this_build() {
    let Some(dir) = std::env::var_os("NOTE_STARTUP_DIR") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    let mut refused: Vec<String> = Vec::new();
    let mut say = |line: String, bad: bool| {
        println!("{}{line}", if bad { "REFUSED " } else { "ok      " });
        if bad {
            refused.push(line);
        }
    };

    // The preferences as the native records read them.
    let settings: Value = serde_json::from_slice(&fs::read(dir.join("settings.json")).unwrap()).unwrap();
    let (mut renderer, port) = Renderer::new(48000).unwrap();
    let mut host = Host::interactive(port, 48000, Some(600.0)).unwrap();
    host.ready_drum_pads().unwrap();
    match note_core::music_settings::MusicSettings::read(&settings, &host.music_settings()) {
        Ok(m) => say(format!("settings.json preferences: instrument {} at {} bpm, {} saved sounds", m.instrument, m.bpm, m.sounds.len()), false),
        Err(e) => say(format!("settings.json preferences: {e}"), true),
    }

    // The web view's own saved preferences (`note.settings` from its local
    // storage, decoded to `NOTE_WEB_SETTINGS`), which the page sends at
    // startup: read against a host with nothing restored (as if the data
    // folder had no settings), the case in which the session applies them.
    let web: Option<Value> = std::env::var_os("NOTE_WEB_SETTINGS")
        .map(|p| serde_json::from_slice(&fs::read(p).unwrap()).unwrap());
    if let Some(web) = &web {
        let (_fresh_renderer, fresh_port) = Renderer::new(48000).unwrap();
        let mut fresh = Host::interactive(fresh_port, 48000, None).unwrap();
        match crate::session::initialize_preferences(&mut fresh, web.clone()) {
            Ok(None) => say(format!("web preferences on a fresh host (saved instrument {}): accepted, instrument {} at {} bpm", web["instrument"], fresh.music_settings().instrument, fresh.music_settings().bpm), false),
            Ok(Some(notice)) => say(format!("web preferences on a fresh host: notice {notice}"), true),
            Err(e) => say(format!("web preferences on a fresh host: {e}"), true),
        }
        let _ = fresh.stop("startup check");
    }

    // The library from the folder, the records, the suite takeover: the
    // session's startup turns until the records have restored and the
    // selection is on the suite.
    let mut library = Library::start(Paths::resolve(&dir), Budget::DEFAULT, Timing::default()).unwrap();
    library.attach(48000);
    let mut records = vec![
        Persistence::start_settings(dir.clone(), &host),
        Persistence::start(dir.clone(), &host),
    ];
    let mut admitted = false;
    let mut turn = |host: &mut Host, library: &mut Library, records: &mut Vec<Persistence>, admitted: &mut bool| {
        let mut buf = [0.0f32; note_native_audio::render::BLOCK * 2];
        renderer.output(&mut buf, 2, true);
        let now = host.now();
        host.pump(now).unwrap();
        library.pump(host);
        Persistence::pump_records(records, host, now);
        if !*admitted {
            *admitted = Persistence::admit_suite_adoption(records, host);
        }
    };
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(30) {
        turn(&mut host, &mut library, &mut records, &mut admitted);
        let status = Persistence::combined_status(&records);
        if !status.loading
            && admitted
            && matches!(host.selected_choice(), note_native_audio::control::Choice::Custom(_))
        {
            break;
        }
        thread::sleep(Duration::from_millis(1));
    }
    let status = Persistence::combined_status(&records);
    say(
        format!("records restored: loading {}, error {:?}", status.loading, status.error),
        status.loading || status.error.is_some(),
    );
    say(format!("suite takeover: admitted {admitted}, selected {:?}", host.selected_choice()), !admitted);
    // And as the session applies them once the records have restored.
    if let Some(web) = &web {
        match crate::session::initialize_preferences(&mut host, web.clone()) {
            Ok(None) => say(format!("web preferences after the records restored: accepted (restored at {:?})", host.snapshot().settings_restored_at), false),
            Ok(Some(notice)) => say(format!("web preferences after the records restored: notice {notice}"), true),
            Err(e) => say(format!("web preferences after the records restored: {e}"), true),
        }
    }
    // Audition in groups that fit alongside the song and its drum kit.
    // Pinning the entire catalog can exhaust the renderer's custom buses.
    let groups = note_native_audio::note_instrument::SUITE
        .chunks(note_native_audio::control::residency::SPARE_BUSES);
    for group in groups {
        let already_used = host.used_instruments();
        for &(id, _) in group {
            host.pin_instrument(id).unwrap();
        }
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(5) {
            turn(&mut host, &mut library, &mut records, &mut admitted);
            if group.iter().all(|(id, _)| {
                matches!(host.plan_outcome(id), Some(note_native_audio::control::PlanOutcome::Bound { .. }))
            }) {
                break;
            }
            thread::sleep(Duration::from_millis(1));
        }
        for &(id, _) in group {
            let outcome = host.plan_outcome(id);
            let bound = matches!(outcome, Some(note_native_audio::control::PlanOutcome::Bound { .. }));
            say(format!("stock {id}: {outcome:?}"), !bound);
        }
        // Let temporary audition pins expire on the offline renderer clock.
        let deadline = host.now() + 35.0;
        while host.now() < deadline && !host.used_instruments().is_subset(&already_used) {
            turn(&mut host, &mut library, &mut records, &mut admitted);
        }
    }
    let catalog = library.catalog().snapshot();
    for e in &catalog.instruments {
        let bad = !e.errors.is_empty();
        say(
            format!("library instrument {} ({}, {}): {:?}{}", e.id, e.origin, e.family, e.status,
                if bad { format!(" errors {:?}", e.errors) } else { String::new() }),
            bad,
        );
    }
    for c in &catalog.characters {
        let bad = !c.errors.is_empty();
        say(format!("library character {} ({}){}", c.id, c.field,
            if bad { format!(" errors {:?}", c.errors) } else { String::new() }), bad);
    }
    // Preserve the original before the test loads other songs into the session.
    let saved: Option<Value> = fs::read(dir.join(FILE_NAME)).ok().map(|bytes| {
        let value: Value = serde_json::from_slice(&bytes).unwrap();
        if value.get("loop").is_some() { value["loop"].clone() } else { value }
    });
    // Every song, as a song open plans and loads it.
    let songs = crate::songs::Songs::open(&dir);
    let songs = match songs {
        Ok(s) => s,
        Err(e) => {
            say(format!("songs index: {e}"), true);
            panic!("{refused:#?}");
        }
    };
    let listed = songs.list();
    say(format!("songs index: {} songs, current {}", listed.len(), songs.current()), false);
    for l in listed {
        let id = l.entry.id.clone();
        // The open song's music is the session's (`current-loop.json`, which
        // the loop record restored above): planned and loaded from there.
        // (A new song with nothing played yet has no current-loop.json: the
        // records restore it as empty, as the app does.)
        let read = if l.current {
            match fs::read(dir.join(FILE_NAME)) {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
                other => other
                    .map_err(|e| e.to_string())
                    .and_then(|b| serde_json::from_slice::<Value>(&b).map_err(|e| e.to_string()))
                    .map(|v| Some(if v.get("loop").is_some() { v["loop"].clone() } else { v })),
            }
        } else {
            songs.read_song(&id)
        };
        let value = match read {
            Ok(Some(v)) => v,
            Ok(None) => {
                say(format!("song {id} ({}): no saved music", l.entry.name.as_deref().unwrap_or("untitled")), false);
                continue;
            }
            Err(e) => {
                say(format!("song {id} ({}): read: {e}", l.entry.name.as_deref().unwrap_or("untitled")), true);
                continue;
            }
        };
        let tempo = value["bpm"].as_f64().unwrap_or(120.0);
        match crate::loop_load::Prepared::read(&value, tempo, &host.selected_choice(), 48000, host.instruments()) {
            Ok(_) => {}
            Err(e) => {
                say(format!("song {id} ({}): plan: {e}", l.entry.name.as_deref().unwrap_or("untitled")), true);
                continue;
            }
        }
        let Some(sanitized) = note_core::loop_format::sanitize_audio(&value, note_core::config::TRACK_COUNT) else {
            say(format!("song {id} ({}): unreadable as a loop", l.entry.name.as_deref().unwrap_or("untitled")), true);
            continue;
        };
        let view = host.snapshot().looper.unwrap();
        let guard = note_native_audio::control::LoopLoadGuard {
            revision: view.revision,
            settings_revision: host.settings_revision(),
        };
        let doc: note_core::looper::Document = sanitized.into();
        match host.replace_loop_document(doc, tempo, guard) {
            Ok(_) => {
                for _ in 0..40 {
                    turn(&mut host, &mut library, &mut records, &mut admitted);
                }
                let revision = host.snapshot().looper.map(|l| l.revision);
                say(format!("song {id} ({}): opens, {tempo} bpm, loop revision {revision:?}", l.entry.name.as_deref().unwrap_or("untitled")), false);
            }
            Err(e) => say(format!("song {id} ({}): load: {e}", l.entry.name.as_deref().unwrap_or("untitled")), true),
        }
    }
    // The trashed songs and the cleared loops (restorable): each planned
    // and loaded the same way.
    for folder in ["songs/trash", "songs/cleared"] {
        let mut files: Vec<_> = fs::read_dir(dir.join(folder))
            .map(|d| d.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "json")).collect())
            .unwrap_or_default();
        files.sort();
        let (mut opened, total) = (0, files.len());
        for path in files {
            let name = format!("{folder}/{}", path.file_name().unwrap().to_string_lossy());
            let Ok(value) = fs::read(&path).map_err(|e| e.to_string()).and_then(|b| serde_json::from_slice::<Value>(&b).map_err(|e| e.to_string())) else {
                say(format!("{name}: not JSON"), true);
                continue;
            };
            let tempo = value["bpm"].as_f64().unwrap_or(120.0);
            if let Err(e) = crate::loop_load::Prepared::read(&value, tempo, &host.selected_choice(), 48000, host.instruments()) {
                say(format!("{name}: plan: {e}"), true);
                continue;
            }
            let Some(sanitized) = note_core::loop_format::sanitize_audio(&value, note_core::config::TRACK_COUNT) else {
                say(format!("{name}: unreadable as a loop"), true);
                continue;
            };
            let view = host.snapshot().looper.unwrap();
            let guard = note_native_audio::control::LoopLoadGuard {
                revision: view.revision,
                settings_revision: host.settings_revision(),
            };
            match host.replace_loop_document(sanitized.into(), tempo, guard) {
                Ok(_) => {
                    for _ in 0..10 {
                        turn(&mut host, &mut library, &mut records, &mut admitted);
                    }
                    opened += 1;
                }
                Err(e) => say(format!("{name}: load: {e}"), true),
            }
        }
        say(format!("{folder}: {opened} of {total} open"), opened != total);
    }
    let status = Persistence::combined_status(&records);
    say(format!("records after the songs: error {:?}", status.error), status.error.is_some());

    // His open song again (current-loop.json), then each track armed in
    // turn: the keys play the armed track's instrument, and a pad move as
    // the Sound panel sends it (to the armed track) lands on that track and
    // no other.
    // Also the same song with the Electric piano on Track 1 and the Piano on
    // Track 2 (night-9's report), whatever his song holds today.
    let cases: Vec<(&str, Value)> = saved
        .map(|v| {
            let mut pianos = v.clone();
            pianos["instruments"][0] = json!("note-electric-piano");
            pianos["instruments"][1] = json!("note-piano");
            if let Some(tracks) = pianos["sound"]["tracks"].as_array_mut() {
                for t in tracks.iter_mut() {
                    *t = serde_json::json!({});
                }
            }
            vec![("his open song", v), ("his open song on the Electric piano and the Piano", pianos)]
        })
        .unwrap_or_default();
    for (case, value) in cases {
        let tempo = value["bpm"].as_f64().unwrap_or(120.0);
        if let Some(sanitized) = note_core::loop_format::sanitize_audio(&value, note_core::config::TRACK_COUNT) {
            let view = host.snapshot().looper.unwrap();
            let guard = note_native_audio::control::LoopLoadGuard {
                revision: view.revision,
                settings_revision: host.settings_revision(),
            };
            host.replace_loop_document(sanitized.into(), tempo, guard).unwrap();
            for _ in 0..40 {
                turn(&mut host, &mut library, &mut records, &mut admitted);
            }
            for armed in 0..2usize {
                host.loop_command(note_core::looper::Command::Arm(armed as f64)).unwrap();
                for _ in 0..10 {
                    turn(&mut host, &mut library, &mut records, &mut admitted);
                }
                let instrument = host.track_instrument(armed).unwrap();
                let keys = host.selected_choice();
                say(
                    format!("{case}, Track {} armed: the keys play {:?}, the track holds {:?}", armed + 1, keys, instrument),
                    keys != instrument,
                );
                let declared = host.track_player_controls(armed).unwrap();
                if !declared.iter().any(|c| c.name == "pad_y") {
                    say(format!("{case}, Track {} armed: {:?} has no pad", armed + 1, instrument), false);
                    continue;
                }
                let other = host.track_player_controls(1 - armed).unwrap_or_default();
                let target = if declared.iter().find(|c| c.name == "pad_y").unwrap().value < 0.5 { 0.83 } else { 0.17 };
                host.sound(note_native_audio::control::sound::SoundAction::Controls {
                    target: note_native_audio::control::sound::SoundTarget::Track(armed),
                    values: vec![("pad_y".to_owned(), target)],
                })
                .unwrap();
                for _ in 0..5 {
                    turn(&mut host, &mut library, &mut records, &mut admitted);
                }
                let after = host.track_player_controls(armed).unwrap();
                let landed = after.iter().find(|c| c.name == "pad_y").map(|c| c.value);
                let untouched = host.track_player_controls(1 - armed).unwrap_or_default() == other;
                say(
                    format!(
                        "{case}, Track {} armed: a pad move to {target} reaches it ({landed:?}), the other track untouched: {untouched}",
                        armed + 1
                    ),
                    landed != Some(target) || !untouched,
                );
            }
        }
    }

    drop(records);
    library.stop();
    let _ = host.stop("startup check");

    // Songs on the three newest stock instruments (the Bass, the Analog
    // synth, the Strings), every pairing of them in both track positions
    // of a two-track fixture, each saved as the session saves and
    // reopened on them in a new session.
    for (first, second) in [("note-bass", "note-synth"), ("note-synth", "note-strings"), ("note-strings", "note-bass")] {
        for (line, bad) in save_and_reopen(&dir, first, second) {
            say(line, bad);
        }
    }
    assert!(refused.is_empty(), "refused: {refused:#?}");
}

/// A fresh session on `dir` as the app opens it (library, records, suite
/// takeover), turned until its records have restored, the takeover is
/// admitted and `ids` are bound.
fn session(dir: &std::path::Path, ids: &[&str]) -> (Renderer, Host, Library, Vec<Persistence>) {
    let (mut renderer, port) = Renderer::new(48000).unwrap();
    let mut host = Host::interactive(port, 48000, Some(600.0)).unwrap();
    host.ready_drum_pads().unwrap();
    let mut library = Library::start(Paths::resolve(dir), Budget::DEFAULT, Timing::default()).unwrap();
    library.attach(48000);
    let mut records = vec![
        Persistence::start_settings(dir.to_path_buf(), &host),
        Persistence::start(dir.to_path_buf(), &host),
    ];
    let mut admitted = false;
    let start = Instant::now();
    let mut pinned = false;
    while start.elapsed() < Duration::from_secs(30) {
        if admitted && !pinned {
            for id in ids { host.pin_instrument(id).unwrap(); }
            pinned = true;
        }
        turn(&mut renderer, &mut host, &mut library, &mut records, &mut admitted);
        let bound = |id: &&str| matches!(host.plan_outcome(id), Some(note_native_audio::control::PlanOutcome::Bound { .. }));
        if !Persistence::combined_status(&records).loading && admitted && ids.iter().all(bound) {
            break;
        }
        thread::sleep(Duration::from_millis(1));
    }
    (renderer, host, library, records)
}
fn turn(renderer: &mut Renderer, host: &mut Host, library: &mut Library, records: &mut Vec<Persistence>, admitted: &mut bool) {
    let mut buf = [0.0f32; note_native_audio::render::BLOCK * 2];
    renderer.output(&mut buf, 2, true);
    let now = host.now();
    host.pump(now).unwrap();
    library.pump(host);
    Persistence::pump_records(records, host, now);
    if !*admitted {
        *admitted = Persistence::admit_suite_adoption(records, host);
    }
}
/// A two-track song on `first` and `second`, loaded, saved through the
/// records on the session's own clock, then reopened in a new session:
/// one line per check, and whether it failed.
fn save_and_reopen(dir: &std::path::Path, first: &str, second: &str) -> Vec<(String, bool)> {
    let mut out = Vec::new();
    let pair = format!("{first} + {second}");
    let (mut renderer, mut host, mut library, mut records) = session(dir, &[first, second]);
    let song = json!({"version":2,"length":4,"bpm":100,
        "layers":[{"track":0,"notes":[{"id":1,"midi":36,"velocity":0.8,"beat":0,"duration":1}]},
                  {"track":1,"notes":[{"id":2,"midi":60,"velocity":0.7,"beat":1,"duration":1}]}],
        "muted":[false,false],"soloed":[false,false],"quantize":[0,0],"instruments":[first, second]});
    let view = host.snapshot().looper.unwrap();
    let guard = note_native_audio::control::LoopLoadGuard {
        revision: view.revision,
        settings_revision: host.settings_revision(),
    };
    if let Err(e) = host.replace_loop_document(note_core::loop_format::sanitize_audio(&song, note_core::config::TRACK_COUNT).unwrap().into(), 100.0, guard) {
        out.push((format!("{pair}: load: {e}"), true));
        return out;
    }
    let mut admitted = true;
    for _ in 0..40 {
        turn(&mut renderer, &mut host, &mut library, &mut records, &mut admitted);
    }
    let wall = host.now();
    for r in records.iter_mut() {
        r.save(&host, wall);
    }
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(10) {
        turn(&mut renderer, &mut host, &mut library, &mut records, &mut admitted);
        let s = Persistence::combined_status(&records);
        if !s.pending && !s.loading && start.elapsed() > Duration::from_millis(500) {
            break;
        }
        thread::sleep(Duration::from_millis(1));
    }
    let on_disk: Value = serde_json::from_slice(&fs::read(dir.join(FILE_NAME)).unwrap()).unwrap();
    let written = on_disk["instruments"][0] == first && on_disk["instruments"][1] == second;
    out.push((format!("{pair}: saved file's tracks {}, error {:?}", on_disk["instruments"], Persistence::combined_status(&records).error), !written));
    drop(records);
    library.stop();
    let _ = host.stop("startup check");

    let (_renderer, host, mut library, records) = session(dir, &[first, second]);
    let reopened = host.snapshot().looper.unwrap().instrument_ids.clone();
    let ok = reopened.first().and_then(|t| t.as_deref()) == Some(first)
        && reopened.get(1).and_then(|t| t.as_deref()) == Some(second);
    out.push((format!("{pair}: reopened, tracks {reopened:?}"), !ok));
    for id in [first, second] {
        let outcome = host.plan_outcome(id);
        out.push((format!("{pair}: reopened {id}: {outcome:?}"), !matches!(outcome, Some(note_native_audio::control::PlanOutcome::Bound { .. }))));
    }
    drop(records);
    library.stop();
    let mut host = host;
    let _ = host.stop("startup check");
    out
}
