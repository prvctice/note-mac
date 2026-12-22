//! The Mixer racks through the real host and renderer on a simulated clock
//! (nothing reaches a device): units added, set, switched, moved and
//! removed under sound, heard in the capture; undo; the strip's limits;
//! saved chains; a track with a rack plays through its own slot.
use super::*;
use crate::render::{Renderer, BLOCK};
use note_core::loop_format::RackStrip;
use note_core::looper::Command;
use note_core::rack::RackAction;

const RATE: u32 = 48000;
const T0: RackStrip = RackStrip::Track(0);

struct Rig {
    host: Host,
    renderer: Renderer,
}
impl Rig {
    fn new() -> Self {
        let (renderer, port) = Renderer::new(RATE).unwrap();
        let mut host = Host::interactive(port, RATE, Some(60.0)).unwrap();
        host.set_loop_tempo(120.0).unwrap();
        Self { host, renderer }
    }
    fn until(&mut self, time: f64) {
        while self.host.now() < time {
            let mut output = [0.0f32; BLOCK * 2];
            self.renderer.output(&mut output, 2, false);
            self.host.pump(self.host.now()).unwrap();
            assert_eq!(self.host.port.shared.fault.load(Ordering::Acquire), 0);
        }
    }
    fn mono(&self, from: f64, to: f64) -> Vec<f64> {
        let frames = self.host.capture.frames();
        let (a, b) = ((from * f64::from(RATE)) as usize, (to * f64::from(RATE)) as usize);
        frames[a..b.min(frames.len())]
            .iter()
            .map(|f| f64::from(f[0] + f[1]) * 0.5)
            .collect()
    }
    fn level(&self, from: f64, to: f64) -> f64 {
        let x = self.mono(from, to);
        let rms = (x.iter().map(|v| v * v).sum::<f64>() / x.len() as f64).sqrt();
        20.0 * rms.max(1e-12).log10()
    }
    /// The largest second difference (a step shows as a spike).
    fn kink(&self, from: f64, to: f64) -> f64 {
        self.mono(from, to)
            .windows(3)
            .map(|w| (w[2] - 2.0 * w[1] + w[0]).abs())
            .fold(0.0, f64::max)
    }
    fn rack(&mut self, action: RackAction) -> std::sync::Arc<note_core::rack::RackState> {
        self.host.rack(action, None).unwrap()
    }
    fn close(mut self) {
        self.host.stop("test").unwrap();
        self.until(self.host.now() + crate::render::DRAIN_SECONDS);
    }
}
/// A held Organ fifth on track 1, the room off.
fn organ(r: &mut Rig) {
    r.host
        .set_sound(SoundSettings {
            reverb: 0.0,
            ..r.host.snapshot().sound
        })
        .unwrap();
    r.host.select_instrument(Instrument::Organ).unwrap();
    r.host.player_on(60, 0.8).unwrap();
    r.host.player_on(67, 0.8).unwrap();
}
fn add(kind: &str) -> RackAction {
    RackAction::Add {
        strip: T0,
        unit_type: kind.into(),
        at: None,
    }
}
fn set(unit: &str, param: &str, value: f64) -> RackAction {
    RackAction::Set {
        strip: T0,
        unit: unit.into(),
        param: param.into(),
        value,
    }
}

/// D2: a momentarily full command queue is "try again", not "refused".
/// A rack stored as refused would never be retried while the song holds it
/// (and would count as settled, so a bounce would render without it).
#[test]
fn a_rack_sent_while_the_queue_is_full_plays_once_there_is_room() {
    let mut r = Rig::new();
    organ(&mut r);
    r.until(0.5);
    while r.host.port.commands.sustain(false).is_ok() {}
    r.rack(add("saturation"));
    assert!(r.host.racks.refused[0].is_none(), "busy is not refused");
    assert!(r.host.racks.notice.is_none(), "{:?}", r.host.racks.notice);
    assert!(!r.host.racks_settled(), "a bounce waits for it");
    r.until(0.6);
    assert!(r.host.racks.running[0].is_some(), "it plays once the queue has room");
    assert!(r.host.racks_settled());
    // A values-only change while the queue is full is sent later, not lost
    // (the running record must not move before the send).
    while r.host.port.commands.sustain(false).is_ok() {}
    r.rack(set("saturation", "output_db", -12.0));
    r.until(0.7);
    let running = r.host.racks.running[0].as_ref().unwrap();
    assert_eq!(running.rack.units[0].values.get("output_db"), Some(&-12.0));
    assert!(r.host.racks_settled());
    r.close();
}

#[test]
fn a_track_rack_is_heard_follows_undo_and_shows_its_units() {
    let mut r = Rig::new();
    organ(&mut r);
    r.until(1.0);
    let dry = r.level(0.6, 1.0);
    // An EQ (its front controls), then a saturation 12 dB down.
    let state = r.rack(add("eq"));
    let unit = &state.strip(T0).unwrap().units[0];
    assert_eq!((unit.unit_type.as_str(), unit.name.as_str(), unit.on), ("eq", "EQ", true));
    let fronts: Vec<&str> = unit
        .params
        .iter()
        .filter(|p| p.front.is_some())
        .map(|p| p.label.as_str())
        .collect();
    assert_eq!(fronts, ["Low", "Mid", "High"]);
    r.rack(RackAction::Remove { strip: T0, unit: "eq".into() });
    r.rack(add("saturation"));
    r.rack(set("saturation", "drive_db", 0.0));
    r.rack(set("saturation", "output_db", -12.0));
    r.until(2.0);
    let cut = r.level(1.6, 2.0);
    assert!((dry - cut - 12.0).abs() < 1.0, "the unit takes the track 12 dB down: {dry:.1} to {cut:.1} dB");
    assert!(r.host.racks_settled());
    // Undo both moves, the add, the remove and the first add: dry again.
    for _ in 0..5 {
        r.host.loop_command(Command::Undo).unwrap();
    }
    r.until(3.0);
    let back = r.level(2.6, 3.0);
    assert!((back - dry).abs() < 0.5, "undone: {back:.1} vs {dry:.1}");
    assert!(r.host.rack_state().strip(T0).unwrap().units.is_empty());
    r.close();
}

#[test]
fn continuous_controls_keep_the_live_rack_and_held_notes() {
    use note_core::mixer::Key;
    let mut r = Rig::new();
    organ(&mut r);
    r.rack(add("phaser"));
    r.until(0.6);
    let before = r.host.snapshot();
    let layout = r.host.rack_layout(T0).unwrap();
    for step in 1..=120 {
        let v = step as f64 / 120.0;
        r.host.edit_song_mix(|h| h.set_mixer(0, Key::Level, -6.0 * v)).unwrap();
        r.host.set_mixer(0, Key::Mid, 3.0 * v).unwrap();
        let state = r.host.rack(set("phaser", "mix", v), Some(55)).unwrap();
        r.until(0.6 + v);
        let view = r.host.snapshot();
        assert_eq!(view.held, before.held);
        assert_eq!(r.host.rack_layout(T0), Some(layout));
        assert!(std::sync::Arc::ptr_eq(&view.racks, &state));
        assert_eq!(state.session_cost, before.racks.session_cost);
        assert_eq!(r.host.loop_snapshot().unwrap().revision, view.looper.unwrap().revision);
    }
    assert!(r.host.rack(set("phaser", "mix", f64::NAN), None).is_err());
    assert!(r.host.rack(set("phaser", "missing", 0.5), None).is_err());
    assert!(r.level(1.3, 1.6).is_finite());
    assert!(r.level(1.3, 1.6) > -80.0);
    r.host.loop_command(Command::Undo).unwrap();
    r.until(1.7);
    assert_eq!(r.host.rack_state().strip(T0), before.racks.strip(T0));
    r.close();
}

#[test]
fn rack_edits_under_playback_make_no_click() {
    let mut r = Rig::new();
    organ(&mut r);
    r.until(1.0);
    let steady = r.kink(0.5, 1.0);
    let mut worst = 0.0f64;
    let mut at = 1.0;
    let steps: Vec<RackAction> = vec![
        add("phaser"),
        add("plate"),
        add("tape"),
        set("phaser", "rate", 2.0),
        set("plate", "mix", 0.6),
        RackAction::SetOn { strip: T0, unit: "phaser".into(), on: false },
        RackAction::Move { strip: T0, from: 2, to: 0 },
        RackAction::SetOn { strip: T0, unit: "phaser".into(), on: true },
        RackAction::Remove { strip: T0, unit: "tape".into() },
        RackAction::Load { strip: T0, chain: "phased-seventies".into() },
        RackAction::Clear { strip: T0 },
    ];
    for step in steps {
        let name = format!("{step:?}");
        r.rack(step);
        r.until(at + 0.3);
        eprintln!("{name}: {:.5}", r.kink(at, at + 0.3));
        worst = worst.max(r.kink(at, at + 0.3));
        at += 0.3;
    }
    // A phaser sweeping and a plate add their own movement; a step would be
    // many times the held chord's own.
    assert!(worst < 2.0 * steady.max(1e-4), "an edit stepped: {worst:.5} vs {steady:.5}");
    r.close();
}

/// The stock instruments bring their own chain to a track with effects. As
/// the last effect goes, or another instrument comes, that chain leaves
/// too, and what still sounds in it goes out through the effects.
#[test]
fn the_last_effect_or_the_instrument_goes_without_a_click() {
    let step = |r: &Rig, from, to| {
        r.mono(from, to).windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f64::max)
    };
    let play = |id: &str, kind: &str, change: &dyn Fn(&mut Rig)| {
        let mut r = Rig::new();
        for id in [id, "note-bells"] {
            r.host.put_instrument(id, note_instrument::suite(id).unwrap()).unwrap();
        }
        r.host.select_instrument(Choice::Custom(id.into())).unwrap();
        r.rack(add(kind));
        r.until(0.2);
        for midi in [48, 55, 60, 64] {
            r.host.player_on(midi, 0.7).unwrap();
        }
        r.until(1.2);
        change(&mut r);
        r.until(1.4);
        let kinks = r.kink(1.2, 1.4) / r.kink(0.9, 1.2);
        let steps = step(&r, 1.2, 1.4) / step(&r, 0.9, 1.2);
        eprintln!("{id}, {kind}: {kinks:.2} {steps:.2}");
        r.close();
        (kinks, steps)
    };
    for id in ["note-organ", "note-overtone", "note-electric-piano"] {
        for kind in ["saturation", "limiter", "tape", "plate"] {
            let (gone, _) = play(id, kind, &|r| {
                r.rack(RackAction::Clear { strip: T0 });
            });
            assert!(gone < 5.0, "{id}: taking {kind} off stepped, {gone:.1} times its usual");
        }
        let (back, _) = play(id, "saturation", &|r| {
            r.rack(RackAction::Clear { strip: T0 });
            r.until(1.21);
            r.rack(add("plate"));
        });
        assert!(back < 5.0, "{id}: an effect in place of another stepped, {back:.1}");
    }
    // (The two instruments' own levels still change at once, so the step is
    // read here, not the finer kink.)
    let (_, other) = play("note-electric-piano", "saturation", &|r| {
        r.host.set_track_instrument(0, Choice::Custom("note-bells".into())).unwrap();
    });
    assert!(other < 3.0, "another instrument under an effect stepped, {other:.1}");
}

#[test]
fn a_track_with_a_rack_plays_through_its_own_slot() {
    let mut r = Rig::new();
    organ(&mut r);
    r.until(0.5);
    let plays = r.host.track_plays().unwrap();
    assert_eq!(plays[0].bus, player_controls::TrackBus::Instrument);
    r.rack(add("tremolo"));
    let plays = r.host.track_plays().unwrap();
    assert_ne!(plays[0].bus, player_controls::TrackBus::Instrument, "{:?}", plays[0].bus);
    r.until(1.5);
    assert!(r.host.track_sounds_settled().unwrap());
    r.rack(RackAction::Clear { strip: T0 });
    let plays = r.host.track_plays().unwrap();
    assert_eq!(plays[0].bus, player_controls::TrackBus::Instrument);
    r.until(2.0);
    r.close();
}

#[test]
fn a_strip_refuses_past_its_limits_in_plain_words() {
    let mut r = Rig::new();
    r.until(0.1);
    for _ in 0..8 {
        r.rack(add("eq"));
    }
    let e = r.host.rack(add("eq"), None).unwrap_err();
    assert!(e.contains("holds 8"), "{e}");
    r.rack(RackAction::Clear { strip: T0 });
    for _ in 0..4 {
        r.rack(add("amp"));
    }
    let e = r.host.rack(add("amp"), None).unwrap_err();
    assert!(e.contains("more than one strip can run"), "{e}");
    // The session's ceiling: heavy racks on every strip until one is refused.
    let mut refused = None;
    'fill: for strip in [RackStrip::Track(1), RackStrip::Track(2), RackStrip::Track(3), RackStrip::Master] {
        for _ in 0..4 {
            if let Err(e) = r.host.rack(
                RackAction::Add { strip, unit_type: "amp".into(), at: None },
                None,
            ) {
                if !e.contains("more than one strip") {
                    refused = Some(e);
                    break 'fill;
                }
                break;
            }
        }
    }
    let e = refused.expect("the session ceiling refuses one");
    assert_eq!(e, "That is more effects than this song can run at once. Remove one first.");
    let state = r.host.rack_state();
    assert!(state.session_cost <= state.session_budget);
    r.close();
}

#[test]
fn a_rack_saves_as_a_chain_loads_by_name_and_remembers_it() {
    let dir = std::env::temp_dir().join(format!("note-racks-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut r = Rig::new();
    r.host.set_rack_folder(Some(dir.clone()));
    r.until(0.1);
    let state = r.rack(RackAction::Load { strip: T0, chain: "worn-cassette".into() });
    let strip = state.strip(T0).unwrap();
    assert_eq!(strip.name.as_deref(), Some("Worn cassette"));
    assert!(!strip.changed);
    let state = r.rack(set("deck", "wow", 0.5));
    assert!(state.strip(T0).unwrap().changed, "edited since it was loaded");
    let state = r.rack(RackAction::SaveAs { strip: T0, name: "My cassette".into() });
    let strip = state.strip(T0).unwrap();
    assert_eq!((strip.chain.as_deref(), strip.changed), (Some("my-cassette"), false));
    let text = std::fs::read_to_string(dir.join("my-cassette.json")).unwrap();
    let doc: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(doc["format"], "note.chain/1");
    let chain = state.chains.iter().find(|c| c.id == "my-cassette").unwrap();
    assert!(!chain.builtin);
    assert_eq!(state.chains.iter().filter(|c| c.builtin).count(), 9);
    assert!(state.chains.iter().any(|c| c.builtin && c.id == "master-gentle"));
    // On the master too.
    let state = r.rack(RackAction::Load { strip: RackStrip::Master, chain: "my-cassette".into() });
    let master = state.strip(RackStrip::Master).unwrap();
    assert_eq!(master.units.len(), strip.units.len());
    let wow = |s: &note_core::rack::RackStripView| {
        s.units.iter().find(|u| u.unit_type == "tape").unwrap().params.iter().find(|p| p.key == "wow").unwrap().value
    };
    assert_eq!(wow(master), 0.5);
    r.close();
    let _ = std::fs::remove_dir_all(&dir);
}

/// Every effect in the Add menu: added to a strip, stored with the song,
/// opened again in another session and heard there.
#[test]
fn every_effect_in_the_menu_is_added_saved_reopened_and_heard() {
    use note_core::loop_format::sanitize_audio;
    let song = serde_json::json!({"version": 2, "length": 8, "tracks": 1, "instruments": ["organ"],
        "layers": [{"track": 0, "notes": [
            {"id": 1, "midi": 48, "velocity": 0.8, "beat": 0, "duration": 4},
            {"id": 2, "midi": 55, "velocity": 0.8, "beat": 0, "duration": 4},
            {"id": 3, "midi": 64, "velocity": 0.8, "beat": 0, "duration": 4}]}]});
    let open = |song: &serde_json::Value| {
        let mut r = Rig::new();
        let guard = LoopLoadGuard {
            revision: r.host.snapshot().looper.unwrap().revision,
            settings_revision: r.host.settings_revision(),
        };
        let document = sanitize_audio(song, note_core::config::TRACK_COUNT).unwrap();
        r.host.replace_loop_document(document.into(), 120.0, guard).unwrap();
        r.until(0.1);
        r
    };
    // Panned, and one side read: a width control has something to widen.
    let play = |song: &serde_json::Value| {
        let mut r = open(song);
        r.host.set_mixer(0, note_core::mixer::Key::Pan, 0.5).unwrap();
        r.host.loop_command(Command::Play).unwrap();
        r.until(1.2);
        let frames = r.host.capture.frames();
        let left: Vec<f64> = frames[(0.1 * f64::from(RATE)) as usize..].iter().map(|f| f64::from(f[0])).collect();
        r.close();
        left
    };
    let rms = |x: &mut dyn Iterator<Item = f64>| {
        let (n, sum) = x.fold((0, 0.0), |(n, sum), v| (n + 1, sum + v * v));
        (sum / f64::from(n)).sqrt()
    };
    for kind in note_instrument::rack::MENU.iter().flat_map(|(_, kinds)| *kinds) {
        let mut r = open(&song);
        let state = r.rack(add(kind));
        let unit = state.strip(T0).unwrap().units.first();
        let unit = unit.unwrap_or_else(|| panic!("{kind} was not added"));
        assert_eq!(unit.unit_type, *kind);
        let params = unit.params.clone();
        r.until(0.2);
        let shown = r.host.rack_state();
        let document = r.host.snapshot().looper.unwrap().document.as_ref().clone().unwrap();
        let stored = serde_json::to_value(&document).unwrap();
        r.close();

        let again = open(&stored);
        assert_eq!(again.host.rack_state().strip(T0).unwrap().units, shown.strip(T0).unwrap().units, "{kind}");
        again.close();
        let mut bypassed = stored.clone();
        bypassed["racks"]["tracks"][0]["units"][0]["on"] = false.into();
        let off = play(&bypassed);
        // As added, or (one that starts neutral, or waits for a louder
        // sound) with one of its front controls at an end.
        let ends = params.iter().take(4).flat_map(|p| [(&p.key, p.min), (&p.key, p.max)]);
        let heard = std::iter::once(None).chain(ends.map(Some)).find_map(|moved| {
            let mut song = stored.clone();
            if let Some((key, value)) = moved {
                song["racks"]["tracks"][0]["units"][0]["values"][key] = value.into();
            }
            let on = play(&song);
            let change = rms(&mut on.iter().zip(&off).map(|(a, b)| a - b)) / rms(&mut off.iter().copied());
            (change > 0.05).then_some((moved, change))
        });
        eprintln!("{kind}: {heard:?}");
        assert!(heard.is_some(), "{kind} is not heard");
    }
}

#[test]
fn removing_a_track_moves_its_neighbours_rack_with_it() {
    let mut r = Rig::new();
    r.until(0.1);
    r.host.loop_command(Command::AddTrack).unwrap();
    r.host.player_on(60, 0.5).unwrap();
    r.until(0.3);
    r.rack(RackAction::Add { strip: RackStrip::Track(1), unit_type: "plate".into(), at: None });
    r.host.loop_command(Command::RemoveTrackAt(0.0)).unwrap();
    r.until(0.6);
    let state = r.host.rack_state();
    assert_eq!(state.strip(T0).unwrap().units[0].unit_type, "plate", "track 2's rack is track 1's now");
    assert!(state.strip(RackStrip::Track(1)).unwrap().units.is_empty());
    r.close();
}

/// A saved chain renamed, deleted or imported in the library changes no
/// song: a strip that loaded it holds its own copy of the units (and the
/// name it showed); the chooser reads the folder again; the music never
/// stops; and a song whose rack names a chain that is gone opens and plays.
#[test]
fn a_renamed_or_deleted_chain_changes_no_song() {
    use note_file::kinds::chain;
    let dir = std::env::temp_dir().join(format!("note-racks-manage-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut r = Rig::new();
    r.host.set_rack_folder(Some(dir.clone()));
    organ(&mut r);
    r.until(0.5);
    r.rack(RackAction::Load { strip: T0, chain: "worn-cassette".into() });
    let state = r.rack(RackAction::SaveAs { strip: T0, name: "Late night".into() });
    let held = state.strip(T0).unwrap().clone();
    assert_eq!((held.chain.as_deref(), held.name.as_deref()), (Some("late-night"), Some("Late night")));
    let listed = |s: &note_core::rack::RackState| -> Vec<(String, String)> {
        s.chains.iter().filter(|c| !c.builtin).map(|c| (c.id.clone(), c.name.clone())).collect()
    };
    // Renamed in the library (as the Mixer's Rename… does): the list
    // says so; the strip, its units and its name are as they were.
    chain::rename(&dir, "late-night", "Small hours").unwrap();
    let state = r.rack(RackAction::ReadChains);
    assert_eq!(listed(&state), [("late-night".to_owned(), "Small hours".to_owned())]);
    assert_eq!(state.strip(T0).unwrap(), &held, "the strip is untouched");
    // Saving another rack under a name that is taken, yours or a shipped
    // chain's, numbers it: the chain that has the name stays as it is.
    let first = std::fs::read(dir.join("late-night.json")).unwrap();
    r.rack(RackAction::Load { strip: RackStrip::Master, chain: "seventies-plate".into() });
    for (name, kept) in [("Small hours", "Small hours 2"), ("Small hours", "Small hours 3"), ("Late night", "Late night"), ("Worn cassette", "Worn cassette 2")] {
        let state = r.rack(RackAction::SaveAs { strip: RackStrip::Master, name: name.into() });
        assert_eq!(state.strip(RackStrip::Master).unwrap().name.as_deref(), Some(kept));
    }
    let state = r.rack(RackAction::ReadChains);
    assert_eq!(listed(&state).len(), 5, "{:?}", listed(&state));
    assert_eq!(std::fs::read(dir.join("late-night.json")).unwrap(), first, "never written over");
    for (id, _) in listed(&state).iter().filter(|(id, _)| id != "late-night") {
        std::fs::remove_file(dir.join(format!("{id}.json"))).unwrap();
    }
    r.until(2.0);
    let level = r.level(1.5, 2.0);
    // Deleted (moved out of the folder, as to the Trash): gone from the
    // list; the strip plays on.
    let bin = dir.with_extension("trash");
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::rename(dir.join("late-night.json"), bin.join("late-night.json")).unwrap();
    let state = r.rack(RackAction::ReadChains);
    assert!(listed(&state).is_empty());
    let strip = state.strip(T0).unwrap();
    assert_eq!((strip.chain.as_deref(), strip.units.len()), (Some("late-night"), held.units.len()));
    r.until(3.0);
    assert!((r.level(2.5, 3.0) - level).abs() < 1.0, "{} then {}", level, r.level(2.5, 3.0));
    assert!(r.host.rack(RackAction::Load { strip: T0, chain: "late-night".into() }, None).unwrap_err().contains("no saved chain"));
    // Imported (as File → Import chain… does): listed at once.
    let doc = chain::read(&std::fs::read(bin.join("late-night.json")).unwrap()).unwrap();
    let mut other = doc.clone();
    other.name = "From a friend".into();
    other.id = "friend".into();
    chain::import(&chain::file_bytes(&other), &dir).unwrap();
    let state = r.rack(RackAction::ReadChains);
    assert!(listed(&state).iter().any(|(id, name)| id == "friend" && name == "From a friend"));
    // A song whose rack names a chain that is gone: it plays its own units.
    let units: Vec<note_core::loop_format::RackUnit> = doc
        .units
        .iter()
        .map(|u| note_core::loop_format::RackUnit {
            kind: u.kind.clone(),
            id: u.id.clone(),
            on: u.on,
            options: u.options.clone(),
            values: u.values.clone(),
        })
        .collect();
    r.host
        .loop_command(Command::Rack {
            strip: RackStrip::Track(1),
            rack: Some(note_core::loop_format::Rack {
                chain: Some("long-gone".into()),
                name: Some("Long gone".into()),
                edited: false,
                units,
            }),
            gesture: None,
        })
        .unwrap();
    r.until(3.5);
    assert!(r.host.racks_settled());
    let state = r.host.rack_state();
    let gone = state.strip(RackStrip::Track(1)).unwrap();
    assert_eq!((gone.chain.as_deref(), gone.name.as_deref(), gone.units.len()), (Some("long-gone"), Some("Long gone"), doc.units.len()));
    r.close();
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&bin);
}

#[test]
fn volume_lanes_drain_after_playback_and_reject_stale_edits() {
    let mut r = Rig::new();
    let doc = note_core::loop_format::sanitize_audio(&serde_json::json!({
        "version":2, "length":4, "instruments":["note-organ"],
        "layers":[{"track":0,"notes":[{"id":1,"midi":60,"beat":0,"velocity":0.8,"duration":3}]}]
    }), note_core::config::TRACK_COUNT).unwrap();
    r.host.loop_command(Command::Load(doc.into(), String::new())).unwrap();
    r.host.loop_command(Command::Play).unwrap();
    r.until(0.1);
    let revision = r.host.loop_revision();
    let edit = || RackAction::Volume {
        strip: RackStrip::Master, points: vec![[0., 1.], [1., 0.], [2., 1.]], revision,
    };
    r.rack(edit());
    r.until(1.3);
    assert!(r.host.rack(edit(), None).unwrap_err().contains("song changed"));
    r.host.stop("window-close").unwrap();
    r.until(r.host.now() + crate::render::DRAIN_SECONDS);
    assert!(r.host.drained_but_tails(), "{}", r.host.cleanup());
}

#[test]
fn live_solo_and_mute_preserve_sounding_notes_without_replaying_attacks() {
    let mut r = Rig::new();
    let layers: Vec<_> = (0..6).map(|track| {
        let notes: Vec<_> = (0..12).map(|k| serde_json::json!({
            "id":track*12+k+1,"midi":45+3*track+2*k,"duration":10.,
            "beat": k as f64 * 1.7 / 12. + track as f64 * 0.115, "velocity":0.78
        })).collect();
        serde_json::json!({"track":track,"notes":notes})
    }).collect();
    let doc = note_core::loop_format::sanitize_audio(&serde_json::json!({
        "version":6,"tracks":6,"length":16,"layers":layers
    }), note_core::config::TRACK_COUNT).unwrap();
    r.host.loop_command(Command::Load(doc.into(), String::new())).unwrap();
    r.host.loop_command(Command::Play).unwrap();
    r.until(1.6);
    let count = r.host.cleanup()["allocatedVoices"].as_u64().unwrap();
    assert_eq!(count, 72);
    for cmd in [
        Command::Solo(0., true), Command::Solo(1., true),
        Command::Solo(0., false), Command::Solo(1., false),
        Command::Mute(0., true), Command::Mute(0., false),
    ] {
        r.host.loop_command(cmd).unwrap();
        r.until(r.host.now() + 0.15);
        assert_eq!(r.host.cleanup()["allocatedVoices"], count);
    }
    // A jump from silence into a sustained chord is not a new onset.
    r.host.loop_command(Command::Locate(13.)).unwrap();
    r.until(r.host.now() + 0.15);
    r.host.loop_command(Command::Locate(5.)).unwrap();
    r.until(r.host.now() + 0.15);
    assert_eq!(r.host.cleanup()["allocatedVoices"], count);
    r.close();
}

#[test]
fn a_muted_strip_goes_quiet_then_resumes_the_same_voice() {
    let mut r = Rig::new();
    r.host.set_sound(SoundSettings { reverb: 0., ..r.host.snapshot().sound }).unwrap();
    let doc = note_core::loop_format::sanitize_audio(&serde_json::json!({
        "version":2,"length":8,"instruments":["note-organ"],
        "layers":[{"track":0,"notes":[{"id":1,"midi":60,"beat":0,"duration":7,"velocity":0.8}]}]
    }), note_core::config::TRACK_COUNT).unwrap();
    r.host.loop_command(Command::Load(doc.into(), String::new())).unwrap();
    r.host.loop_command(Command::Play).unwrap();
    r.until(0.4);
    r.host.loop_command(Command::Mute(0., true)).unwrap();
    r.until(1.);
    r.host.loop_command(Command::Mute(0., false)).unwrap();
    r.until(1.3);
    let a = r.level(0.2,0.39);
    let b = r.level(0.85,0.99);
    let c = r.level(1.15,1.29);
    assert!(a > -80. && b < a - 35. && c > -80., "before {a}, muted {b}, after {c}");
    assert_eq!(r.host.cleanup()["allocatedVoices"], 1);
    r.close();
}
