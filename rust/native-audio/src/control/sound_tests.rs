//! The sound fields through the real host and renderer on a simulated
//! clock (nothing reaches a device): a track's attitude chosen, its axis
//! moved, a knob overridden (and kept through later axis moves), reset;
//! the song's environment and a track's override; a song's sound kept in
//! its document and reopened; the beat grid reaching `beat` keys. Every
//! change is heard: the rendered music (the capture tap) changes
//! measurably each time.
use super::*;
use crate::render::{Renderer, BLOCK};
use note_core::looper;
use serde_json::json;

const RATE: u32 = 48000;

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
            // Rendered into this buffer only: nothing plays aloud.
            self.renderer.output(&mut output, 2, false);
            self.host.pump(self.host.now()).unwrap();
            assert_eq!(self.host.port.shared.fault.load(Ordering::Acquire), 0);
        }
    }
    fn mono(&self, from: f64, to: f64) -> Vec<f64> {
        let frames = self.host.capture.frames();
        let (a, b) = (
            (from * f64::from(RATE)) as usize,
            (to * f64::from(RATE)) as usize,
        );
        frames[a..b.min(frames.len())]
            .iter()
            .map(|f| f64::from(f[0] + f[1]) * 0.5)
            .collect()
    }
    /// High-band energy relative to the whole (second difference, +12 dB
    /// per octave), in dB.
    fn brightness(&self, from: f64, to: f64) -> f64 {
        let x = self.mono(from, to);
        let total: f64 = x.iter().map(|v| v * v).sum();
        let high: f64 = x
            .windows(3)
            .map(|w| (w[2] - 2.0 * w[1] + w[0]).powi(2))
            .sum();
        10.0 * (high / total).log10()
    }
    fn level(&self, from: f64, to: f64) -> f64 {
        let x = self.mono(from, to);
        let rms = (x.iter().map(|v| v * v).sum::<f64>() / x.len() as f64).sqrt();
        20.0 * rms.max(1e-12).log10()
    }
    fn sound(&mut self, action: SoundAction) -> SoundView {
        self.host.sound(action).unwrap()
    }
    fn acks(&self, operation: &str) -> Vec<String> {
        self.host
            .commands
            .iter()
            .filter(|c| c["intent"]["operation"] == operation)
            .map(|c| c["status"].as_str().unwrap_or_default().to_owned())
            .collect()
    }
    fn close(mut self) {
        self.host.stop("test").unwrap();
        self.until(self.host.now() + crate::render::DRAIN_SECONDS);
    }
}
fn parameter<'a>(view: &'a SoundView, id: &str) -> &'a ParameterView {
    view.parameters
        .iter()
        .find(|p| p.state.id == id)
        .unwrap_or_else(|| panic!("no {id}"))
}
const T0: SoundTarget = SoundTarget::Track(0);

/// A shipped character's mapped parameter `id` at axes (`x`, `y`), from
/// its own document (so a retune does not need the test retyped).
fn mapped(character: &str, id: &str, x: f64, y: f64) -> f64 {
    let doc = note_instrument::chain::character(character).unwrap();
    let c = note_instrument::chain::compile_character(doc).unwrap();
    let mut inputs = c.chain().default_inputs();
    inputs.axes = [[x, y]; 2];
    c.chain()
        .parameter(id)
        .unwrap_or_else(|| panic!("no {id} in {character}"))
        .evaluate(f64::from(RATE), &inputs)
}
/// A shipped character's default axes.
fn default_axes(character: &str) -> [f64; 2] {
    let doc = note_instrument::chain::character(character).unwrap();
    note_instrument::chain::compile_character(doc)
        .unwrap()
        .info()
        .axes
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
#[test]
fn an_attitude_moves_live_and_a_knob_outlives_the_axes_until_reset() {
    let mut r = Rig::new();
    organ(&mut r);
    r.until(0.8);
    let dry = r.brightness(0.4, 0.8);

    // Choose the worn cassette for track 1 (the armed track the player plays).
    let view = r.sound(SoundAction::Choose {
        target: T0,
        field: Field::Attitude,
        character: Some("worn-cassette".into()),
    });
    assert_eq!(view.fields.len(), 1);
    assert_eq!(view.fields[0].name.as_deref(), Some("Worn cassette"));
    assert!(view.fields[0].words.contains(&"cassette".to_owned()));
    let [x0, y0] = default_axes("worn-cassette");
    assert_eq!(view.fields[0].axes, [x0, y0]);
    let hf = parameter(&view, "attitude.deck.hf_loss");
    assert!(hf.state.mapped && !hf.state.overridden);
    assert_eq!(hf.state.unit, "Hz");
    assert!(view.parameters.len() > 30, "every block's parameters");
    r.until(1.6);
    let worn = r.brightness(1.2, 1.6);

    // Worn all the way: the tape loses its top.
    let view = r.sound(SoundAction::Axes {
        target: T0,
        field: Field::Attitude,
        x: 1.0,
        y: y0,
    });
    let worn_out = mapped("worn-cassette", "attitude.deck.hf_loss", 1.0, y0);
    assert!(worn_out < mapped("worn-cassette", "attitude.deck.hf_loss", x0, y0));
    assert_eq!(
        parameter(&view, "attitude.deck.hf_loss").state.value,
        worn_out
    );
    r.until(2.4);
    let fully = r.brightness(2.0, 2.4);

    // Override the tape's top end: it opens up again.
    let view = r.sound(SoundAction::Set {
        target: T0,
        id: "attitude.deck.hf_loss".into(),
        value: 22000.0,
    });
    let hf = parameter(&view, "attitude.deck.hf_loss");
    assert!(hf.state.overridden && hf.state.value == 22000.0);
    r.until(3.2);
    let opened = r.brightness(2.8, 3.2);

    // A later axis move leaves the knob where it was put.
    let view = r.sound(SoundAction::Axes {
        target: T0,
        field: Field::Attitude,
        x: 0.9,
        y: y0,
    });
    let hf = parameter(&view, "attitude.deck.hf_loss");
    assert!(hf.state.overridden && hf.state.value == 22000.0);
    assert!(
        (hf.field_value - mapped("worn-cassette", "attitude.deck.hf_loss", 0.9, y0)).abs() < 1e-6
    );
    // ... while the mapped parameters around it follow.
    assert!(
        (parameter(&view, "attitude.deck.wow").state.value
            - mapped("worn-cassette", "attitude.deck.wow", 0.9, y0))
        .abs()
            < 1e-9
    );
    r.until(4.0);
    let kept = r.brightness(3.6, 4.0);

    // Back to the field.
    let view = r.sound(SoundAction::Reset {
        target: T0,
        id: Some("attitude.deck.hf_loss".into()),
        field: None,
    });
    let hf = parameter(&view, "attitude.deck.hf_loss");
    assert!(!hf.state.overridden && hf.state.value == hf.field_value);
    r.until(4.8);
    let reset = r.brightness(4.4, 4.8);
    println!(
        "brightness: dry {dry:.2}, worn {worn:.2}, fully worn {fully:.2}, overridden {opened:.2}, \
         moved {kept:.2}, reset {reset:.2} dB"
    );
    assert!(
        (worn - dry).abs() > 1.0,
        "the cassette changes it: {worn} vs {dry}"
    );
    assert!(
        fully < worn - 1.0,
        "worn darkens further: {fully} vs {worn}"
    );
    assert!(
        opened > fully + 1.0,
        "the knob opens it: {opened} vs {fully}"
    );
    assert!(
        (kept - opened).abs() < 0.6 * (opened - fully),
        "the axis move barely changes it while the knob holds: {kept} vs {opened}"
    );
    assert!(
        reset < kept - 1.0,
        "reset gives the top back to the field: {reset} vs {kept}"
    );

    // One chain publication; every move after it was a parameter batch.
    assert_eq!(r.acks("input-chain"), ["Ok"]);
    let batches = r.acks("track-params");
    assert!(
        batches.len() >= 4 && batches.iter().all(|s| s == "Ok"),
        "{batches:?}"
    );
    // Every override of the field back at once.
    r.sound(SoundAction::Set {
        target: T0,
        id: "attitude.glue.ratio".into(),
        value: 6.0,
    });
    let view = r.sound(SoundAction::Reset {
        target: T0,
        id: None,
        field: Some(Field::Attitude),
    });
    assert!(view.parameters.iter().all(|p| !p.state.overridden));
    assert!(r.host.sound_snapshot().song.tracks[0]
        .attitude
        .as_ref()
        .unwrap()
        .parameters
        .is_empty());
    // Untouched again: the track's voices return to the instrument's bus.
    let view = r.sound(SoundAction::Choose {
        target: T0,
        field: Field::Attitude,
        character: None,
    });
    assert!(view.fields.is_empty() && view.parameters.is_empty());
    r.until(5.6);
    let back = r.brightness(5.2, 5.6);
    let mut reference = Rig::new();
    organ(&mut reference);
    reference.until(5.6);
    let never = reference.brightness(5.2, 5.6);
    assert!(
        (back - never).abs() < 0.2,
        "untouched sounds as if it never had a sound: {back} vs {never}"
    );
    reference.close();
    r.host.player_off(60).unwrap();
    r.host.player_off(67).unwrap();
    r.close();
}

#[test]
fn fields_are_checked_and_a_track_cannot_listen_to_itself() {
    let mut r = Rig::new();
    let wrong = r.host.sound(SoundAction::Choose {
        target: T0,
        field: Field::Attitude,
        character: Some("big-hall".into()),
    });
    assert!(wrong
        .unwrap_err()
        .contains("an environment, not an attitude"));
    assert!(r
        .host
        .sound(SoundAction::Choose {
            target: SoundTarget::Song,
            field: Field::Attitude,
            character: Some("worn-cassette".into()),
        })
        .is_err());
    assert!(r
        .host
        .sound(SoundAction::Choose {
            target: T0,
            field: Field::Attitude,
            character: Some("no-such".into()),
        })
        .is_err());
    // make-room-for-the-voice listens to track 2: not on track 2 itself.
    let own = r.host.sound(SoundAction::Choose {
        target: SoundTarget::Track(1),
        field: Field::Attitude,
        character: Some("make-room-for-the-voice".into()),
    });
    assert!(own.unwrap_err().contains("other track"));
    r.sound(SoundAction::Choose {
        target: T0,
        field: Field::Attitude,
        character: Some("make-room-for-the-voice".into()),
    });
    r.until(0.1);
    assert!(r
        .host
        .sound(SoundAction::Set {
            target: T0,
            id: "attitude.nothing.here".into(),
            value: 1.0,
        })
        .is_err());
    // Nothing half-changed.
    assert_eq!(r.acks("input-chain"), ["Ok"]);
    let characters = r.host.sound_snapshot().characters;
    let shipped = note_instrument::chain::CHARACTERS.len();
    assert_eq!(characters.len(), shipped);
    assert_eq!(
        characters
            .iter()
            .filter(|c| c.field == Field::Environment)
            .count(),
        note_instrument::chain::CHARACTERS
            .iter()
            .filter(|(_, doc)| doc.contains("\"field\": \"environment\""))
            .count()
    );
    r.close();
}

/// How fast a struck Glass note's tail falls after its release (dB per
/// second, a least-squares slope over 50 ms frames 0.2–1.75 s after it).
fn tail(r: &mut Rig, at: f64) -> f64 {
    r.until(at);
    r.host.player_on(72, 0.9).unwrap();
    r.until(at + 0.25);
    r.host.player_off(72).unwrap();
    r.until(at + 2.2);
    let points: Vec<(f64, f64)> = (0..31)
        .map(|k| {
            let t = at + 0.45 + 0.05 * k as f64;
            (t, r.level(t, t + 0.05))
        })
        .collect();
    let n = points.len() as f64;
    let (mt, ml) = points
        .iter()
        .fold((0.0, 0.0), |(a, b), (t, l)| (a + t / n, b + l / n));
    let (num, den) = points.iter().fold((0.0, 0.0), |(a, b), (t, l)| {
        (a + (t - mt) * (l - ml), b + (t - mt).powi(2))
    });
    num / den
}

/// Seconds between tail measurements after a cathedral note: long enough
/// that its own tail (RT60 at every frequency, since November 5) has gone
/// under the next note's before the next slope is read.
const CATHEDRAL_GAP: f64 = 9.0;
/// The mean tail slope of two notes `CATHEDRAL_GAP` apart from `at`. A
/// few Glass partials ringing in a long modulated room beat differently
/// from note to note, so one note's 1.5 s slope varies by a few dB/s.
fn tails(r: &mut Rig, at: f64) -> f64 {
    0.5 * (tail(r, at) + tail(r, at + CATHEDRAL_GAP))
}

#[test]
fn the_song_environment_is_shared_and_a_track_can_take_its_own() {
    let mut r = Rig::new();
    let room = tail(&mut r, 0.2);
    let view = r.sound(SoundAction::Choose {
        target: SoundTarget::Song,
        field: Field::Environment,
        character: Some("cathedral".into()),
    });
    assert_eq!(view.fields[0].character.as_deref(), Some("cathedral"));
    assert!(view
        .parameters
        .iter()
        .all(|p| p.state.id.starts_with("environment.")));
    let cathedral = tails(&mut r, 2.6);
    // Track 1 takes its own, close and dry, room.
    r.sound(SoundAction::Choose {
        target: T0,
        field: Field::Environment,
        character: Some("close-and-dry".into()),
    });
    let own = tail(&mut r, 2.6 + 2.0 * CATHEDRAL_GAP);
    // Song again.
    r.sound(SoundAction::Choose {
        target: T0,
        field: Field::Environment,
        character: None,
    });
    let song = tails(&mut r, 2.6 + 2.0 * CATHEDRAL_GAP + 2.4);
    // Vaster: the song's decay follows its axis live.
    let view = r.sound(SoundAction::Axes {
        target: SoundTarget::Song,
        field: Field::Environment,
        x: 0.5,
        y: 0.0,
    });
    let decay = parameter(&view, "environment.nave.decay");
    assert!(decay.state.mapped);
    assert_eq!(
        decay.state.value,
        mapped("cathedral", "environment.nave.decay", 0.5, 0.0)
    );
    let [cx, cy] = default_axes("cathedral");
    assert!(decay.state.value < mapped("cathedral", "environment.nave.decay", cx, cy));
    let small = tails(&mut r, 2.6 + 4.0 * CATHEDRAL_GAP + 2.4);
    println!(
        "tails fall (dB/s): room {room:.1}, cathedral {cathedral:.1}, own close room {own:.1}, \
         song again {song:.1}, smaller cathedral {small:.1}"
    );
    assert!(
        cathedral > room + 10.0,
        "the cathedral rings on: {cathedral} vs {room}"
    );
    assert!(
        own < cathedral - 10.0,
        "the track's own room: {own} vs {cathedral}"
    );
    // The same room twice, each the mean of two notes: one note's slope
    // through the modulated cathedral varies by up to 6 dB/s (its top end
    // rings the full decay since November 5 and beats with the
    // modulation), two notes' mean by about 3.
    assert!(
        (song - cathedral).abs() < 4.0,
        "back in the song's: {song} vs {cathedral}"
    );
    assert!(
        small < song - 2.0,
        "smaller falls faster: {small} vs {song}"
    );
    assert!(r.acks("environment").iter().all(|s| s == "Ok"));
    assert_eq!(r.acks("environment-params"), ["Ok"]);
    r.close();
}

fn document_with(sound: Option<Value>) -> looper::Document {
    let mut value = json!({"version":3,"length":4,"layers":[{"track":0,"notes":[
        {"beat":0,"duration":1,"midi":60,"velocity":0.5}]}]});
    if let Some(sound) = sound {
        value["sound"] = sound;
    } else {
        value["version"] = json!(2);
    }
    note_core::loop_format::sanitize_audio(&value, 2)
        .unwrap()
        .into()
}

#[test]
fn a_songs_sound_is_kept_in_its_document_and_reopened() {
    let mut r = Rig::new();
    // Something to keep the sound with.
    r.host
        .loop_command(looper::Command::Load(document_with(None), String::new()))
        .unwrap();
    r.until(0.1);
    r.sound(SoundAction::Choose {
        target: SoundTarget::Song,
        field: Field::Environment,
        character: Some("seventies-plate".into()),
    });
    r.sound(SoundAction::Choose {
        target: SoundTarget::Track(1),
        field: Field::Attitude,
        character: Some("dusty-vinyl".into()),
    });
    r.sound(SoundAction::Choose {
        target: SoundTarget::Track(1),
        field: Field::Environment,
        character: Some("small-wood-room".into()),
    });
    r.sound(SoundAction::Axes {
        target: SoundTarget::Track(1),
        field: Field::Attitude,
        x: 0.8,
        y: 0.2,
    });
    let before = r.sound(SoundAction::Set {
        target: SoundTarget::Track(1),
        id: "attitude.surface.crackle".into(),
        value: 12.0,
    });
    // Moves reach the document a moment later (not every frame of a drag).
    r.until(0.4);
    let stored = r
        .host
        .snapshot()
        .looper
        .unwrap()
        .document
        .as_ref()
        .clone()
        .unwrap();
    let sound = *stored.sound.clone().unwrap();
    assert_eq!(sound.tracks[1].attitude.as_ref().unwrap().axes, [0.8, 0.2]);
    assert_eq!(
        sound.tracks[1].attitude.as_ref().unwrap().parameters["attitude.surface.crackle"],
        12.0
    );
    let file = serde_json::to_value(&stored).unwrap();
    assert_eq!(file["version"], 3);
    r.close();

    // Reopen the file in a new session.
    let mut again = Rig::new();
    let reread: looper::Document = note_core::loop_format::sanitize_audio(&file, 2)
        .unwrap()
        .into();
    again
        .host
        .loop_command(looper::Command::Load(reread, String::new()))
        .unwrap();
    again.until(0.1);
    let after = again
        .host
        .sound(SoundAction::Describe {
            target: SoundTarget::Track(1),
        })
        .unwrap();
    assert_eq!(after.fields, before.fields);
    let values = |v: &SoundView| {
        v.parameters
            .iter()
            .map(|p| (p.state.id.clone(), p.state.value, p.state.overridden))
            .collect::<Vec<_>>()
    };
    assert_eq!(values(&after), values(&before));
    assert_eq!(again.host.sound_snapshot().song, sound);
    assert!(again.acks("environment").iter().all(|s| s == "Ok"));
    assert_eq!(
        again.acks("input-chain"),
        vec!["Ok"; crate::render::TRACKS as usize],
        "every track's slot"
    );

    // An old song opens as it always sounded: no sound fields.
    again
        .host
        .loop_command(looper::Command::Load(document_with(None), String::new()))
        .unwrap();
    again.until(0.2);
    let snapshot = again.host.sound_snapshot();
    assert!(snapshot.song.is_empty() && snapshot.layouts == [0; note_core::config::TRACK_COUNT]);
    // A song naming a character this NOTE does not have still opens.
    again
        .host
        .loop_command(looper::Command::Load(
            document_with(Some(
                json!({"tracks":[{"attitude":{"character":"gone-tape","axes":[0.5,0.5]}}]}),
            )),
            String::new(),
        ))
        .unwrap();
    again.until(0.3);
    let snapshot = again.host.sound_snapshot();
    assert!(snapshot.notice.unwrap().contains("gone-tape"));
    assert!(snapshot.song.is_empty());
    again.close();
}

#[test]
fn the_beat_grid_follows_the_transport_and_pumps_a_beat_keyed_chain() {
    let mut r = Rig::new();
    r.host
        .set_library_characters(vec![json!({
            "format": "note.character/1", "field": "attitude", "id": "beat-pump",
            "name": "Beat pump", "description": "Ducks hard on every beat of the transport.",
            "words": ["pumping"],
            "chain": [{ "type": "compressor", "key": "beat", "threshold_db": -30, "ratio": 4,
                "attack": 0.001, "release": 0.12, "key_decay": 0.12 }]
        })])
        .unwrap();
    let shipped = note_instrument::chain::CHARACTERS.len();
    assert_eq!(r.host.sound_snapshot().characters.len(), shipped + 1);
    assert!(!r.host.sound_snapshot().characters[shipped].builtin);
    r.sound(SoundAction::Choose {
        target: T0,
        field: Field::Attitude,
        character: Some("beat-pump".into()),
    });
    r.host.select_instrument(Instrument::Organ).unwrap();
    r.host.player_on(60, 0.8).unwrap();
    r.until(1.0);
    assert!(r.host.beat_grid().is_none(), "no transport, no beat");
    // Frame levels by beat phase (20 ms frames).
    let swing = |r: &Rig, from: f64, to: f64, origin: f64| {
        let x = r.mono(from, to);
        let frame = (0.02 * f64::from(RATE)) as usize;
        let (mut early, mut late) = (Vec::new(), Vec::new());
        for (i, chunk) in x.chunks(frame).enumerate() {
            let t = from + (i * frame) as f64 / f64::from(RATE);
            let phase = ((t - origin) / 0.5).rem_euclid(1.0);
            let rms = (chunk.iter().map(|v| v * v).sum::<f64>() / chunk.len() as f64).sqrt();
            if phase < 0.12 {
                early.push(rms);
            } else if (0.5..0.9).contains(&phase) {
                late.push(rms);
            }
        }
        let mean = |v: &[f64]| v.iter().sum::<f64>() / v.len() as f64;
        20.0 * (mean(&late) / mean(&early)).log10()
    };
    let still = swing(&r, 0.5, 1.0, 0.0);
    // The loop transport runs; the click is on only to compare its beats.
    r.host
        .click_command(note_core::click_controller::Command::Set(true))
        .unwrap();
    r.host.loop_command(looper::Command::Record).unwrap();
    // The first note starts the loop.
    r.host.player_on(64, 0.6).unwrap();
    r.until(1.05);
    let grid = r.host.beat_grid().expect("the loop's beat grid");
    assert!((grid.period - 24000.0).abs() < 1e-6, "120 bpm at 48 kHz");
    assert_eq!(r.acks("beat"), ["Ok"]);
    r.until(3.5);
    let origin = grid.origin / f64::from(RATE);
    let pumping = swing(&r, 2.5, 3.5, origin);
    // The grid is the click's: every loop click falls on a grid beat.
    let clicks: Vec<f64> = r
        .host
        .events
        .iter()
        .filter(|e| e["kind"] == "click")
        .map(|e| e["when"].as_f64().unwrap())
        .collect();
    assert!(clicks.len() >= 4);
    for when in clicks {
        let phase = ((when - origin) / 0.5).rem_euclid(1.0);
        assert!(
            phase.min(1.0 - phase) * 0.5 < 1.0 / f64::from(RATE),
            "click {when}: {phase}"
        );
    }
    // The grid lands on the loop's beats: the looper's beat at a frame
    // matches the grid's phase there.
    let beat = r.host.loop_beat().unwrap().unwrap();
    let phase = ((r.host.now() - origin) / 0.5).rem_euclid(1.0);
    let drift = (phase - beat.rem_euclid(1.0) + 0.5).rem_euclid(1.0) - 0.5;
    assert!(
        drift.abs() * 0.5 < 0.001,
        "grid phase {phase} vs beat {beat}"
    );
    // A tempo change moves the grid; muting the click keeps it.
    r.host.set_loop_tempo(90.0).unwrap();
    r.host
        .click_command(note_core::click_controller::Command::Set(false))
        .unwrap();
    r.until(3.6);
    assert!(!r.host.snapshot().click.enabled);
    let slower = r.host.beat_grid().unwrap();
    assert!((slower.period - 32000.0).abs() < 1e-6);
    r.host
        .loop_command(looper::Command::Stop(String::new()))
        .unwrap();
    r.until(3.7);
    assert!(r.host.beat_grid().is_none(), "stopped: no beat");
    println!("beat pump: still {still:.2} dB, pumping {pumping:.2} dB");
    assert!(still.abs() < 0.5, "no swing without a beat: {still}");
    assert!(
        pumping > 3.0,
        "the held note swells after every beat: {pumping}"
    );
    assert!(r.acks("beat").iter().all(|s| s == "Ok"));
    r.host.player_off(60).unwrap();
    r.close();
}

/// Choose fields, idle, then close: whether the host drains within the
/// renderer's close-time drain.
fn drains_with(choices: &[(SoundTarget, Field, &str)], seconds: f64) -> (bool, u64) {
    let mut r = Rig::new();
    for &(target, field, id) in choices {
        r.sound(SoundAction::Choose {
            target,
            field,
            character: Some(id.into()),
        });
    }
    r.until(1.5);
    r.host.stop("test").unwrap();
    r.until(r.host.now() + seconds);
    let tail = r.host.port.shared.mixer_tail_frames.load(Ordering::Acquire);
    (r.host.drained(), tail)
}
#[test]
fn a_session_with_sound_fields_drains_when_it_closes() {
    // A song environment's feedback network settles into a residue far
    // below a sample's resolution; it must not hold the close open. A
    // cathedral rings longer than the renderer's drain time: the window's
    // close waits for the tail it knows (up to 30 s).
    for (choices, seconds) in [
        (
            &[(T0, Field::Attitude, "worn-cassette")][..],
            crate::render::DRAIN_SECONDS,
        ),
        (
            &[(SoundTarget::Song, Field::Environment, "seventies-plate")][..],
            crate::render::DRAIN_SECONDS,
        ),
        (
            &[(T0, Field::Environment, "small-wood-room")][..],
            crate::render::DRAIN_SECONDS,
        ),
        (
            &[
                (T0, Field::Attitude, "worn-cassette"),
                (SoundTarget::Song, Field::Environment, "cathedral"),
                (SoundTarget::Track(1), Field::Environment, "small-wood-room"),
            ][..],
            20.0,
        ),
    ] {
        let (drained, tail) = drains_with(choices, seconds);
        assert!(drained, "{choices:?}: {tail} tail frames left");
    }
}
#[test]
fn a_tail_longer_than_a_close_is_all_that_is_left_to_cut() {
    // A cathedral after a note rings longer than the close-time drain; all
    // else drains, which is what a closing window waits for.
    let mut r = Rig::new();
    r.sound(SoundAction::Choose {
        target: SoundTarget::Song,
        field: Field::Environment,
        character: Some("cathedral".into()),
    });
    r.host.player_on(60, 0.9).unwrap();
    r.until(0.4);
    r.host.player_off(60).unwrap();
    r.host.stop("test").unwrap();
    r.until(r.host.now() + crate::render::DRAIN_SECONDS);
    assert!(!r.host.drained(), "the cathedral still rings");
    assert!(r.host.drained_but_tails(), "{}", r.host.cleanup());
}

#[test]
fn window_close_fades_the_heard_electric_piano_and_acknowledges_a_silent_callback() {
    let mut r = Rig::new();
    let ep = "note-electric-piano";
    r.host.put_instrument(ep, note_instrument::suite(ep).unwrap()).unwrap();
    r.until(0.1);
    r.host.set_track_instrument(0, Choice::Custom(ep.into())).unwrap();
    r.host.loop_command(looper::Command::Arm(0.0)).unwrap();
    r.sound(SoundAction::Choose {
        target: SoundTarget::Song,
        field: Field::Environment,
        character: Some("cathedral".into()),
    });
    r.until(0.3);
    let mut out = [0.0f32; BLOCK * 2];
    r.renderer.output_to_device(&mut out, 2);
    // This muted callback predates an unmute and must never satisfy quit.
    assert!(out.iter().all(|&sample| sample == 0.0));
    r.host.port.shared.monitor_enabled.store(true, Ordering::Release);
    r.host.player_on(60, 0.9).unwrap();
    for _ in 0..50 {
        r.renderer.output_to_device(&mut out, 2);
        r.host.pump(r.host.now()).unwrap();
    }
    assert!(out.iter().any(|sample| sample.abs() > 1e-4), "{}", r.host.cleanup());

    r.host.port.shared.monitor_enabled.store(false, Ordering::Release);
    r.renderer.close_fade.request();
    r.host.stop("window-close").unwrap();
    assert!(!r.renderer.close_fade.silent());
    let mut gains = Vec::new();
    for _ in 0..30 { // 160 ms, including the silent callback after the ramp.
        r.renderer.output_to_device(&mut out, 2);
        r.host.pump(r.host.now()).unwrap();
        let pcm = r.host.capture.frames();
        let block = &pcm[pcm.len() - BLOCK..];
        for (dry, heard) in block.iter().zip(out.chunks_exact(2)) {
            if dry[0].abs() > 1e-5 {
                gains.push(heard[0] / dry[0]);
            }
        }
        if r.renderer.close_fade.silent() {
            assert!(out.iter().all(|&sample| sample == 0.0));
            assert!(block.iter().any(|s| s[0].abs() > 1e-5), "the recorded effect still rings");
            break;
        }
    }
    assert!(r.renderer.close_fade.silent(), "the callback completed the monitor fade");
    assert!(gains[0] > 0.3);
    assert!(gains.iter().any(|&g| (0.03..0.1).contains(&g)), "the monitor fades gradually");
    assert!(gains.windows(2).all(|w| w[1] <= w[0] + 1e-5 && w[0] - w[1] < 0.02));
    assert_eq!(gains.last(), Some(&0.0));
    assert!(r.host.drained_but_tails(), "{}", r.host.cleanup());
    assert!(!r.host.drained(), "the environment is still rendering its natural tail");
    assert_eq!(r.host.voices.counts().forced, 0);
}

#[test]
fn a_library_instrument_on_a_track_plays_through_the_tracks_sound() {
    let mut r = Rig::new();
    let mut definition: Value =
        serde_json::from_str(note_instrument::bundled("rhodes").unwrap()).unwrap();
    definition["id"] = "my-ep".into();
    r.host
        .put_instrument("my-ep", &definition.to_string())
        .unwrap();
    r.until(0.1);
    r.host
        .set_track_instrument(
            0,
            super::super::instrument_host::Choice::Custom("my-ep".into()),
        )
        .unwrap();
    r.host.loop_command(looper::Command::Arm(0.0)).unwrap();
    let play = |r: &mut Rig, at: f64| {
        r.until(at);
        r.host.player_on(72, 0.9).unwrap();
        r.until(at + 0.6);
        r.host.player_off(72).unwrap();
        r.brightness(at + 0.1, at + 0.5)
    };
    let plain = play(&mut r, 0.3);
    r.sound(SoundAction::Choose {
        target: T0,
        field: Field::Attitude,
        character: Some("lofi-sampler-pump".into()),
    });
    let treated = play(&mut r, 1.6);
    println!("library instrument: plain {plain:.2}, lo-fi {treated:.2} dB");
    assert!((treated - plain).abs() > 1.0, "{treated} vs {plain}");
    assert_eq!(r.acks("input-chain"), ["Ok"]);
    r.close();
}

#[test]
fn a_songs_library_character_applies_when_the_library_arrives() {
    let mut r = Rig::new();
    let song = json!({"tracks":[{"attitude":{"character":"tape-of-mine","axes":[0.3,0.7]}}]});
    r.host
        .loop_command(looper::Command::Load(
            document_with(Some(song)),
            String::new(),
        ))
        .unwrap();
    r.until(0.2);
    assert!(r
        .host
        .sound_snapshot()
        .notice
        .unwrap()
        .contains("tape-of-mine"));
    let mut tape: Value =
        serde_json::from_str(note_instrument::chain::character("worn-cassette").unwrap()).unwrap();
    tape["id"] = "tape-of-mine".into();
    tape["name"] = "Tape of mine".into();
    r.host.set_library_characters(vec![tape]).unwrap();
    let s = r.host.sound_snapshot();
    assert!(s.notice.is_none(), "{:?}", s.notice);
    let attitude = s.song.tracks[0].attitude.clone().unwrap();
    assert_eq!(
        (attitude.character.as_str(), attitude.axes),
        ("tape-of-mine", [0.3, 0.7])
    );
    assert_ne!(s.layouts[0], 0, "its chain runs");
    assert!(s
        .characters
        .iter()
        .any(|c| c.id == "tape-of-mine" && !c.builtin));
    r.close();
}

#[test]
fn a_drags_last_move_reaches_the_document_when_the_session_closes() {
    let stored_axes = |r: &Rig| {
        let stored = r
            .host
            .snapshot()
            .looper
            .unwrap()
            .document
            .as_ref()
            .clone()
            .unwrap();
        stored.sound.unwrap().tracks[0]
            .attitude
            .as_ref()
            .unwrap()
            .axes
    };
    let mut r = Rig::new();
    r.host
        .loop_command(looper::Command::Load(document_with(None), String::new()))
        .unwrap();
    r.until(0.1);
    r.sound(SoundAction::Choose {
        target: T0,
        field: Field::Attitude,
        character: Some("worn-cassette".into()),
    });
    // The last move of a drag, then at once the close's first step (the
    // window's close-prepare releases the player before it saves).
    r.sound(SoundAction::Axes {
        target: T0,
        field: Field::Attitude,
        x: 0.9,
        y: 0.1,
    });
    r.host.release_player().unwrap();
    assert_eq!(stored_axes(&r), [0.9, 0.1], "close-prepare writes it");
    // And a stop with a move still pending writes it before the song
    // closes.
    r.sound(SoundAction::Axes {
        target: T0,
        field: Field::Attitude,
        x: 0.2,
        y: 0.7,
    });
    assert_ne!(stored_axes(&r), [0.2, 0.7], "not yet: a drag waits");
    r.host.flush_sound_document().unwrap();
    assert_eq!(stored_axes(&r), [0.2, 0.7]);
    r.sound(SoundAction::Axes {
        target: T0,
        field: Field::Attitude,
        x: 0.4,
        y: 0.4,
    });
    r.host.stop("test").unwrap();
    assert_eq!(stored_axes(&r), [0.4, 0.4], "stop writes it");
    r.until(r.host.now() + crate::render::DRAIN_SECONDS);
}

/// Track 0 on the stock Organ with an attitude (its voices play through
/// the track's sound slot), the pad's Leslie at `pad_y`; a held fifth.
fn organ_slot(pad_y: f64) -> (Rig, Vec<f64>) {
    let mut r = Rig::new();
    r.host
        .set_sound(SoundSettings {
            reverb: 0.0,
            ..r.host.snapshot().sound
        })
        .unwrap();
    r.host
        .put_instrument("note-organ", note_instrument::suite("note-organ").unwrap())
        .unwrap();
    r.until(0.1);
    r.host
        .set_track_instrument(
            0,
            super::super::instrument_host::Choice::Custom("note-organ".into()),
        )
        .unwrap();
    r.host.loop_command(looper::Command::Arm(0.0)).unwrap();
    r.sound(SoundAction::Choose {
        target: T0,
        field: Field::Attitude,
        character: Some("worn-cassette".into()),
    });
    r.sound(SoundAction::Controls {
        target: T0,
        values: vec![("pad_y".to_owned(), pad_y)],
    });
    // The cabinet winds up or down to its speed.
    r.until(2.5);
    r.host.player_on(60, 0.8).unwrap();
    r.host.player_on(67, 0.8).unwrap();
    r.until(4.0);
    let out = r.mono(2.6, 4.0);
    (r, out)
}

#[test]
fn a_track_sound_keeps_its_instruments_body_at_the_tracks_controls() {
    let (mut r, slow) = organ_slot(0.0);
    // The slot's chain is the Organ's body, then the attitude.
    let live = r.host.sound_fields.tracks[0]
        .as_ref()
        .expect("a slot chain");
    let blocks: Vec<&str> = live.chain.blocks().iter().map(|b| b.id.as_str()).collect();
    assert_eq!(
        &blocks[..4],
        ["drawbars", "scanner", "amp", "cabinet"],
        "{blocks:?}"
    );
    assert!(live.chain.field(Field::Attitude).is_some());
    assert_eq!(
        live.body.as_ref().map(|(id, _)| id.as_str()),
        Some("note-organ")
    );
    let speed = live.chain.parameter("body.cabinet.speed").unwrap().index;
    let at_rest = live.controls.values()[speed];
    // The body is the instrument's, not a field's: the view leaves it out.
    let view = r.sound(SoundAction::Describe { target: T0 });
    assert!(view
        .parameters
        .iter()
        .all(|p| !p.state.id.starts_with("body.")));
    assert!(view
        .parameters
        .iter()
        .any(|p| p.state.id.starts_with("attitude.")));
    // The pad reaches the slot's body (the Leslie spins up).
    r.sound(SoundAction::Controls {
        target: T0,
        values: vec![("pad_y".to_owned(), 1.0)],
    });
    let live = r.host.sound_fields.tracks[0].as_ref().unwrap();
    assert!(live.controls.values()[speed] > at_rest);
    assert_eq!(r.acks("input-chain"), ["Ok"]);
    r.close();
    // And it is heard: slow against fast, far beyond run to run.
    let (again, slow_again) = organ_slot(0.0);
    again.close();
    let (fast_rig, fast) = organ_slot(1.0);
    fast_rig.close();
    let distance = |a: &[f64], b: &[f64]| {
        let n = a.len().min(b.len());
        let diff: f64 = (0..n).map(|i| (a[i] - b[i]).powi(2)).sum();
        let energy: f64 = (0..n).map(|i| a[i] * a[i] + b[i] * b[i]).sum();
        diff / energy.max(1e-12)
    };
    assert!(slow.iter().any(|v| v.abs() > 1e-3), "the Organ sounds");
    let noise = distance(&slow, &slow_again);
    let moved = distance(&slow, &fast);
    println!("organ slot: slow vs fast {moved:.2e}, run to run {noise:.2e}");
    assert!(
        moved > (20.0 * noise).max(1e-3),
        "{moved:.2e} vs {noise:.2e}"
    );
}

/// A library instrument with an attitude and an environment of its own:
/// the Rhodes voice, a clean tape attitude (no hiss) whose `x` dulls the top,
/// and a small room.
fn own_fields_instrument(r: &mut Rig) {
    let mut definition: Value =
        serde_json::from_str(note_instrument::bundled("rhodes").unwrap()).unwrap();
    definition["id"] = "my-reed".into();
    definition["attitude"] = json!({
        "name": "Clean tape", "description": "A clean deck; worn dulls the top.",
        "words": ["clean", "warm"], "axes": {"x": 0.3, "y": 0.5},
        "chain": [
            {"type": "compressor", "id": "squeeze", "detector": "rms", "threshold_db": "-24 - 8 * y",
             "ratio": "3 + 3 * y", "knee_db": 10, "attack": 0.02, "release": 0.35, "makeup_db": 2},
            {"type": "tape", "id": "deck", "wow": "0.02 + 0.06 * x", "flutter": 0.01, "bump_db": 2.5,
             "bump_hz": 95, "hf_loss": "lerp(18000, 8000, x)", "hiss_db": -120, "age": 0}
        ]
    });
    definition["environment"] = json!({
        "name": "Close", "description": "A small hard room.", "words": ["close", "dry"],
        "axes": {"x": 0.2, "y": 0.2},
        "chain": [{"type": "reverb", "id": "room", "algorithm": "fdn", "size": 0.2,
                   "decay": "lerp(0.2, 0.9, y)", "predelay": 0.005, "damping": 0.5, "damping_hz": 3500,
                   "diffusion": 0.8, "modulation": 0.1, "width": 0.4, "early": 0.4, "low_cut": 150,
                   "high_cut": 5000, "mix": "lerp(0.03, 0.25, x)"}]
    });
    r.host
        .put_instrument("my-reed", &definition.to_string())
        .unwrap();
    r.until(0.1);
    r.host
        .set_track_instrument(
            0,
            super::super::instrument_host::Choice::Custom("my-reed".into()),
        )
        .unwrap();
    r.host.loop_command(looper::Command::Arm(0.0)).unwrap();
}
/// The noise floor between `from` and `to` (dB, first difference: a DC
/// offset is not noise).
fn floor(r: &Rig, from: f64, to: f64) -> f64 {
    let x = r.mono(from, to);
    let e = x.windows(2).map(|w| (w[1] - w[0]).powi(2)).sum::<f64>() / x.len() as f64;
    10.0 * e.max(1e-24).log10()
}

#[test]
fn the_square_moves_a_library_instruments_own_fields_and_never_swaps_in_a_character() {
    let mut r = Rig::new();
    own_fields_instrument(&mut r);
    r.until(0.3);
    // Published: what the square starts from.
    let fields = r.host.sound_snapshot().instrument_fields[0].clone();
    assert_eq!(fields.instrument.as_deref(), Some("my-reed"));
    assert_eq!(fields.attitude, Some([0.3, 0.5]));
    assert_eq!(fields.environment, Some([0.2, 0.2]));
    // A built-in has none.
    assert_eq!(
        r.host.sound_snapshot().instrument_fields[1],
        InstrumentFields::default()
    );
    // The square's first touch: the instrument's own fields, then a move.
    r.sound(SoundAction::Own {
        target: T0,
        field: Field::Attitude,
    });
    r.sound(SoundAction::Own {
        target: T0,
        field: Field::Environment,
    });
    let view = r.sound(SoundAction::Axes {
        target: T0,
        field: Field::Attitude,
        x: 0.8,
        y: 0.5,
    });
    // The axes move the definition's own mapped parameters.
    let hf = parameter(&view, "attitude.deck.hf_loss").state.value;
    assert!((hf - (18000.0 + (8000.0 - 18000.0) * 0.8)).abs() < 1.0, "{hf}");
    assert_eq!(parameter(&view, "attitude.deck.hiss_db").state.value, -120.0);
    assert!(view.parameters.iter().all(|p| !p.state.id.starts_with("attitude.noise")));
    let names: Vec<_> = view.fields.iter().map(|f| f.name.clone()).collect();
    assert_eq!(names, [Some("Clean tape".into()), Some("Close".into())]);
    let stored = r.host.sound_snapshot().song.tracks[0].clone();
    let attitude = stored.attitude.unwrap();
    assert!(attitude.own && attitude.character == "my-reed" && attitude.axes == [0.8, 0.5]);
    assert!(stored.environment.unwrap().own);
    // The track's chain is the definition's: its blocks, no shipped character.
    let live = r.host.sound_fields.tracks[0].as_ref().expect("the track's chain");
    let blocks: Vec<&str> = live.chain.blocks().iter().map(|b| b.id.as_str()).collect();
    assert_eq!(blocks, ["squeeze", "deck", "room"], "{blocks:?}");
    // Heard: no hiss under the instrument's own fields; the saved bad
    // state (Worn cassette, Small wood room) hisses.
    let play = |r: &mut Rig, at: f64| {
        r.until(at);
        r.host.player_on(60, 0.8).unwrap();
        r.until(at + 0.5);
        r.host.player_off(60).unwrap();
        r.until(at + 4.0);
        (r.level(at + 0.1, at + 0.4), floor(r, at + 3.0, at + 4.0))
    };
    let (own_level, own_floor) = play(&mut r, 0.5);
    r.sound(SoundAction::Choose {
        target: T0,
        field: Field::Attitude,
        character: Some("worn-cassette".into()),
    });
    r.sound(SoundAction::Axes {
        target: T0,
        field: Field::Attitude,
        x: 0.274,
        y: 0.35,
    });
    let (worn_level, worn_floor) = play(&mut r, 5.0);
    println!(
        "own fields: level {own_level:.1}, floor {own_floor:.1} dB; worn cassette: level {worn_level:.1}, floor {worn_floor:.1} dB"
    );
    assert!(own_level > -60.0, "the note plays: {own_level}");
    assert!(own_floor < -110.0, "no hiss: {own_floor}");
    assert!(worn_floor > own_floor + 20.0, "{worn_floor} vs {own_floor}");
    // Refused for a field the instrument does not have (a built-in).
    assert!(r
        .host
        .sound(SoundAction::Own {
            target: SoundTarget::Track(1),
            field: Field::Attitude,
        })
        .is_err());
    r.close();
}

#[test]
fn an_own_field_reopens_with_the_song_and_follows_the_definition() {
    let mut r = Rig::new();
    // A song saved with track 1 on the instrument's own attitude.
    let song = json!({"tracks":[{"attitude":{"character":"my-reed","axes":[0.5,0.5],"own":true}}]});
    r.host
        .loop_command(looper::Command::Load(document_with(Some(song)), String::new()))
        .unwrap();
    own_fields_instrument(&mut r);
    r.until(0.5);
    let blocks = |r: &Rig| -> Vec<String> {
        r.host.sound_fields.tracks[0]
            .as_ref()
            .map_or_else(Vec::new, |l| l.chain.blocks().iter().map(|b| b.id.clone()).collect())
    };
    assert_eq!(blocks(&r), ["squeeze", "deck"], "reopened as the instrument's own");
    let view = r.sound(SoundAction::Describe { target: T0 });
    let hf = parameter(&view, "attitude.deck.hf_loss").state.value;
    assert!((hf - 13000.0).abs() < 1.0, "{hf}");
    // The definition changes: the track plays the new one (one source of
    // truth), at the track's axes.
    let mut definition: Value = serde_json::from_str(
        &r.host
            .custom
            .set
            .read(|s| s.custom("my-reed").unwrap().source().to_owned()),
    )
    .unwrap();
    definition["attitude"]["chain"][1]["hf_loss"] = "lerp(16000, 4000, x)".into();
    r.host
        .put_instrument("my-reed", &definition.to_string())
        .unwrap();
    r.until(1.0);
    let view = r.sound(SoundAction::Describe { target: T0 });
    let hf = parameter(&view, "attitude.deck.hf_loss").state.value;
    assert!((hf - 10000.0).abs() < 1.0, "{hf}");
    // Kept in the document as the instrument's own field.
    r.sound(SoundAction::Axes {
        target: T0,
        field: Field::Attitude,
        x: 0.25,
        y: 0.5,
    });
    r.host.flush_sound_document().unwrap();
    let stored = r.host.snapshot().looper.unwrap().document.as_ref().clone().unwrap();
    let sound = serde_json::to_value(stored.sound.unwrap()).unwrap();
    assert_eq!(sound["tracks"][0]["attitude"]["own"], true);
    assert_eq!(sound["tracks"][0]["attitude"]["character"], "my-reed");
    assert_eq!(sound["tracks"][0]["attitude"]["axes"], json!([0.25, 0.5]));
    // On another instrument the field is left out: the instrument plays
    // as made, nothing fails.
    r.host
        .set_track_instrument(0, super::super::instrument_host::Choice::Builtin(Instrument::Organ))
        .unwrap();
    r.until(1.5);
    assert!(blocks(&r).is_empty(), "{:?}", blocks(&r));
    r.close();
}

#[test]
fn a_new_library_instrument_starts_at_its_own_tone_not_the_last_ones() {
    let mut r = Rig::new();
    // The Tone left at 7400 Hz on the instrument before (b = 0.87).
    r.host
        .set_sound(SoundSettings {
            brightness: 7400.0 / note_instrument::BRIGHTNESS_HZ,
            ..r.host.snapshot().sound
        })
        .unwrap();
    let mut plain: Value =
        serde_json::from_str(note_instrument::bundled("rhodes").unwrap()).unwrap();
    plain["id"] = "my-plain".into();
    assert!(plain["controls"].get("defaults").is_none());
    let mut own = plain.clone();
    own["id"] = "my-dark".into();
    own["controls"]["defaults"] =
        json!({"attack_ms": 2, "release_ms": 400, "brightness": 4250, "reverb": 0.1});
    for d in [&plain, &own] {
        r.host
            .put_instrument(d["id"].as_str().unwrap(), &d.to_string())
            .unwrap();
    }
    r.until(0.1);
    r.host
        .select_instrument(super::super::instrument_host::Choice::Custom("my-plain".into()))
        .unwrap();
    r.until(0.2);
    // No defaults of its own: b = 1, as render_phrase renders it.
    assert_eq!(r.host.snapshot().sound.brightness, 1.0);
    r.host
        .select_instrument(super::super::instrument_host::Choice::Custom("my-dark".into()))
        .unwrap();
    r.until(0.3);
    assert_eq!(r.host.snapshot().sound.brightness, 0.5, "its own default");
    r.close();
}

#[test]
fn a_track_with_its_instruments_own_fields_and_a_rack_plays_both() {
    use note_core::loop_format::RackStrip;
    use note_core::rack::RackAction;
    let strip = RackStrip::Track(0);
    let mut r = Rig::new();
    own_fields_instrument(&mut r);
    r.until(0.3);
    r.sound(SoundAction::Own {
        target: T0,
        field: Field::Attitude,
    });
    r.sound(SoundAction::Own {
        target: T0,
        field: Field::Environment,
    });
    let play = |r: &mut Rig, at: f64| {
        r.until(at);
        r.host.player_on(60, 0.8).unwrap();
        r.until(at + 0.5);
        r.host.player_off(60).unwrap();
        r.until(at + 4.0);
        (r.level(at + 0.1, at + 0.4), floor(r, at + 3.0, at + 4.0))
    };
    let own_blocks = |r: &Rig| -> Vec<String> {
        let live = r.host.sound_fields.tracks[0]
            .as_ref()
            .expect("the track's chain");
        live.chain.blocks().iter().map(|b| b.id.clone()).collect()
    };
    let (own_level, own_floor) = play(&mut r, 0.5);
    // A rack on the same track: a saturation stage 12 dB down.
    for action in [
        RackAction::Add {
            strip,
            unit_type: "saturation".into(),
            at: None,
        },
        RackAction::Set {
            strip,
            unit: "saturation".into(),
            param: "drive_db".into(),
            value: 0.0,
        },
        RackAction::Set {
            strip,
            unit: "saturation".into(),
            param: "output_db".into(),
            value: -12.0,
        },
    ] {
        r.host.rack(action, None).unwrap();
    }
    r.until(5.0);
    assert!(r.host.racks_settled());
    assert!(r.host.track_sounds_settled().unwrap());
    // Both: the slot still runs the instrument's own fields (its blocks, no
    // character), and the installed slot knows the track has a rack.
    assert_eq!(own_blocks(&r), ["squeeze", "deck", "room"]);
    assert!(r.host.sound_fields.installed[0]
        .as_ref()
        .is_some_and(|i| i.rack));
    let stored = r.host.sound_snapshot().song.tracks[0].clone();
    assert!(stored.attitude.is_some_and(|a| a.own) && stored.environment.is_some_and(|e| e.own));
    let (racked_level, racked_floor) = play(&mut r, 5.0);
    println!(
        "own fields: {own_level:.1} dB (floor {own_floor:.1}); with the rack: {racked_level:.1} dB (floor {racked_floor:.1})"
    );
    assert!(
        (own_level - racked_level - 12.0).abs() < 1.5,
        "the rack takes the own-field track 12 dB down: {own_level:.1} to {racked_level:.1} dB"
    );
    assert!(racked_floor < -100.0, "still no hiss: {racked_floor}");
    // The rack cleared: the own fields stay, the level comes back.
    r.host.rack(RackAction::Clear { strip }, None).unwrap();
    r.until(10.0);
    assert!(r.host.track_sounds_settled().unwrap());
    assert_eq!(own_blocks(&r), ["squeeze", "deck", "room"]);
    let (back, _) = play(&mut r, 10.0);
    assert!(
        (back - own_level).abs() < 1.0,
        "{back:.1} vs {own_level:.1}"
    );
    r.close();
}

/// How many tracks the song uses, as published.
fn in_use(r: &Rig) -> Option<usize> {
    r.host
        .looping
        .as_ref()
        .and_then(|l| l.publication.as_ref())
        .and_then(|p| p.tracks_in_use)
}
/// A three-track song with fields on tracks 2 and 3, then a new song (the
/// app's New song: the looper emptied, the song's mix left as it was).
fn new_song_after_three_tracks(r: &mut Rig) {
    let three = note_core::loop_format::sanitize_audio(
        &json!({"version":3,"length":4,"tracks":3,"layers":[
            {"track":0,"notes":[{"beat":0,"duration":1,"midi":60,"velocity":0.5}]},
            {"track":1,"notes":[{"beat":1,"duration":1,"midi":64,"velocity":0.5}]},
            {"track":2,"notes":[{"beat":2,"duration":1,"midi":67,"velocity":0.5}]}],
            "instruments":["glass","rhodes","organ","glass"]}),
        crate::render::TRACKS as usize,
    )
    .unwrap()
    .into();
    r.host
        .loop_command(looper::Command::Load(three, String::new()))
        .unwrap();
    r.until(r.host.now() + 0.1);
    for track in [1, 2] {
        r.sound(SoundAction::Choose {
            target: SoundTarget::Track(track),
            field: Field::Attitude,
            character: Some("dusty-vinyl".into()),
        });
    }
    r.until(r.host.now() + 0.4);
    assert_eq!(in_use(r), Some(3));
    let guard = LoopLoadGuard {
        revision: r.host.snapshot().looper.unwrap().revision,
        settings_revision: r.host.settings_revision(),
    };
    r.host.open_song_document(None, 120.0, None, guard).unwrap();
    r.until(r.host.now() + 0.5);
    assert_eq!(in_use(r), Some(1), "a new song has one track");
}
/// No track past the first has a field, live or in the song.
fn only_the_first_track_has_fields(r: &Rig) {
    let document = r.host.snapshot().looper.unwrap().document.as_ref().clone();
    let sound = document.and_then(|d| d.sound);
    assert!(
        sound.as_ref().is_none_or(|s| s.tracks.iter().skip(1).all(|t| t.attitude.is_none() && t.environment.is_none())),
        "no other track's sound came with it: {sound:?}"
    );
    assert!(r.host.sound_snapshot().song.tracks.iter().skip(1).all(|t| t.attitude.is_none()));
}

/// A new song after a three-track song with sound fields on its tracks: it
/// has one track, and choosing that track's instrument and sound never
/// brings the previous song's tracks or their sound back (the host's live
/// fields used to stay the previous song's while the new song had no
/// document, and the next write put them, and their tracks, into it).
#[test]
fn a_new_song_after_a_bigger_one_keeps_one_track_when_its_instrument_changes() {
    let mut r = Rig::new();
    new_song_after_three_tracks(&mut r);
    // Choose its instrument (a built-in).
    r.host.set_track_instrument(0, Instrument::Rhodes).unwrap();
    r.until(r.host.now() + 1.0);
    assert_eq!(in_use(&r), Some(1), "still one track after choosing its instrument");
    only_the_first_track_has_fields(&r);
    // A field chosen on the empty new song stays chosen (it is the song's
    // too, before any music), and still on one track.
    r.sound(SoundAction::Choose {
        target: SoundTarget::Track(0),
        field: Field::Attitude,
        character: Some("worn-cassette".into()),
    });
    r.until(r.host.now() + 1.0);
    assert_eq!(
        r.host.sound_snapshot().song.tracks[0].attitude.as_ref().map(|a| a.character.as_str()),
        Some("worn-cassette")
    );
    assert_eq!(in_use(&r), Some(1));
    only_the_first_track_has_fields(&r);
    r.close();
}

/// The same with a library instrument that brings fields of its own.
#[test]
fn a_new_song_after_a_bigger_one_keeps_one_track_on_a_library_instrument() {
    let mut r = Rig::new();
    new_song_after_three_tracks(&mut r);
    own_fields_instrument(&mut r);
    r.until(r.host.now() + 1.0);
    r.host.flush_sound_document().unwrap();
    r.until(r.host.now() + 0.5);
    assert_eq!(in_use(&r), Some(1), "still one track on a library instrument");
    only_the_first_track_has_fields(&r);
    r.close();
}
