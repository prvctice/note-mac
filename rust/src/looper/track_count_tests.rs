//! A song's own number of tracks (`Config::variable_tracks`, the desktop):
//! one for a new song, one more or one fewer by command, kept through a
//! save, and two (or as many as its parts reach) for every song saved
//! before songs chose their count.
use super::*;
use crate::config::{LEGACY_TRACKS, TRACK_COUNT};
use serde_json::json;

pub(super) struct Host {
    time: f64,
    pub(super) events: Vec<Effect>,
    /// It re-addresses held notes when tracks move (`MoveTracks`), as the
    /// desktop and web hosts do; without it the looper strikes them again.
    moves: bool,
}
impl Host {
    pub(super) fn new() -> Self {
        Self {
            time: 0.0,
            events: vec![],
            moves: false,
        }
    }
    pub(super) fn run(&mut self, looper: &Looper, command: Command) -> Response {
        let mut operation = looper.begin(command);
        let mut reply = None;
        loop {
            match operation.advance(reply.take()) {
                Advance::Complete(value) => return value,
                Advance::Failed(error) => panic!("host operation failed: {error:?}"),
                Advance::Waiting => panic!("missing effect"),
                Advance::Effect(effect) => {
                    let result = match &effect {
                        Effect::Clock => Reply::Number(self.time),
                        Effect::Tempo => Reply::Number(120.0),
                        Effect::Meter => Reply::Number(4.0),
                        Effect::CountIn => Reply::Number(0.0),
                        Effect::SetTimer(_) => Reply::Timer(Some(1)),
                        Effect::AudioRecord { .. } => Reply::Number(7.0),
                        Effect::MoveTracks { .. } if self.moves => Reply::Number(1.0),
                        _ => Reply::Unit,
                    };
                    self.events.push(effect);
                    reply = Some(Ok(result));
                }
            }
        }
    }
    pub(super) fn ok(&mut self, looper: &Looper, command: Command) -> bool {
        match self.run(looper, command) {
            Response::Bool(b) => b,
            other => panic!("expected a bool, got {other:?}"),
        }
    }
    /// The newest publication.
    pub(super) fn published(&self) -> &Publication {
        self.events
            .iter()
            .rev()
            .find_map(|e| match e {
                Effect::Publish(p) => Some(p),
                _ => None,
            })
            .expect("a publication")
    }
    pub(super) fn in_use(&self) -> usize {
        self.published().tracks_in_use.unwrap_or(2)
    }
    pub(super) fn document(&mut self, looper: &Looper) -> Option<Document> {
        match self.run(looper, Command::Snapshot) {
            Response::Document(doc) => doc,
            _ => panic!("document"),
        }
    }
    fn tick_to(&mut self, looper: &Looper, to: f64) {
        while self.time < to - 1e-9 {
            self.time = (self.time + 0.01).min(to);
            self.run(looper, Command::Tick);
        }
    }
    /// One pass recorded on `track`: a note of `midi`.
    pub(super) fn pass(&mut self, looper: &Looper, track: usize, midi: f64) {
        self.run(looper, Command::Arm(track as f64));
        self.run(looper, Command::Record);
        let capture = |on| Command::Capture {
            on,
            midi,
            velocity: 0.7,
            at: None,
        };
        self.run(looper, capture(true));
        let t = self.time;
        self.tick_to(looper, t + 0.25);
        self.run(looper, capture(false));
        let t = self.time;
        self.tick_to(looper, t + 0.25);
        self.run(looper, Command::Finish(String::new()));
    }
}
pub(super) fn desktop() -> Looper {
    Looper::new(Config {
        audio: true,
        variable_tracks: true,
        audio_count_in: 0.0,
        ..Config::default()
    })
}
fn note(beat: f64, midi: f64) -> serde_json::Value {
    json!({"id": midi, "beat": beat, "duration": 1, "midi": midi, "velocity": 0.5})
}
/// A stored song read as the desktop reads it (version 1–5).
pub(super) fn read(value: &serde_json::Value) -> Document {
    loop_format::sanitize_audio(value, TRACK_COUNT)
        .expect("a valid song")
        .into()
}
/// The document as the desktop stores it (native-window's
/// `public_loop_document`: instrument names as text, each per-track array
/// cut to the tracks in use).
pub(super) fn stored(doc: &Document) -> serde_json::Value {
    let data = LoopData {
        meter: doc.meter,
        version: doc.version,
        length: doc.length,
        end_set: doc.end_set,
        layers: doc.layers.clone(),
        muted: doc.muted.clone(),
        soloed: doc.soloed.clone(),
        quantize: doc.quantize.clone(),
        strength: doc.strength.clone(),
        instruments: doc
            .instruments
            .iter()
            .map(|id| id.as_ref().map(|id| String::from_utf16(&id.0).unwrap()))
            .collect(),
        cycle: doc.cycle,
        kinds: doc.kinds.clone(),
        sound: doc.sound.as_deref().cloned(),
        drums: doc.drums.as_deref().cloned(),
        tracks: doc.tracks,
        names: Some(doc.names.clone()),
        racks: doc.racks.as_deref().cloned(),
    };
    serde_json::to_value(data.stored()).unwrap()
}
/// The document stored and read again.
fn reread(doc: &Document) -> (serde_json::Value, Document) {
    let value = stored(doc);
    (value.clone(), read(&value))
}

#[test]
fn a_new_song_uses_one_track_and_grows_and_shrinks_by_command() {
    let looper = desktop();
    let mut host = Host::new();
    host.run(&looper, Command::Clear);
    assert_eq!(host.in_use(), 1, "a new song has one track");
    assert_eq!(
        host.published().tracks.len(),
        TRACK_COUNT,
        "every track the host has is published"
    );
    assert!(!host.ok(&looper, Command::RemoveTrack), "never fewer than one");
    for n in 2..=TRACK_COUNT {
        assert!(host.ok(&looper, Command::AddTrack));
        assert_eq!(host.in_use(), n);
    }
    assert!(!host.ok(&looper, Command::AddTrack), "never more than the host has");
    assert_eq!(host.in_use(), TRACK_COUNT);
    // Each add is an undo step.
    host.run(&looper, Command::Undo);
    assert_eq!(host.in_use(), TRACK_COUNT - 1);
    host.run(&looper, Command::Redo);
    assert_eq!(host.in_use(), TRACK_COUNT);
    for n in (1..TRACK_COUNT).rev() {
        assert!(host.ok(&looper, Command::RemoveTrack));
        assert_eq!(host.in_use(), n);
    }
    // A new song after a four-track one starts with one again.
    for _ in 1..TRACK_COUNT {
        host.ok(&looper, Command::AddTrack);
    }
    host.run(&looper, Command::Arm(3.0));
    host.run(&looper, Command::Clear);
    assert_eq!(host.in_use(), 1);
    assert_eq!(host.published().armed, 0);
}

#[test]
fn removing_the_armed_last_track_takes_its_parts_and_settings_and_undo_brings_them_back() {
    let looper = desktop();
    let mut host = Host::new();
    host.run(&looper, Command::Clear);
    host.ok(&looper, Command::AddTrack);
    host.ok(&looper, Command::AddTrack);
    host.pass(&looper, 0, 60.0);
    host.pass(&looper, 2, 64.0);
    host.run(&looper, Command::Mute(2.0, true));
    host.run(&looper, Command::Quantize(2.0, 0.5));
    host.run(
        &looper,
        Command::SetInstrument(2.0, Some(InstrumentId::from("note-organ"))),
    );
    let mut sound = loop_format::SongSound::default();
    sound.tracks = vec![loop_format::TrackSound::default(); TRACK_COUNT];
    sound.tracks[2].attitude = Some(
        serde_json::from_value(json!({"character": "worn-cassette", "axes": [0.5, 0.5]})).unwrap(),
    );
    host.run(&looper, Command::SetSound(Some(sound.clone())));
    assert_eq!(host.published().armed, 2);
    assert_eq!(host.in_use(), 3);
    let before = host.document(&looper).unwrap();
    assert_eq!(before.tracks, Some(3));
    assert_eq!(before.version, 6, "three tracks: version 6");

    assert!(host.ok(&looper, Command::RemoveTrack));
    assert_eq!(host.in_use(), 2);
    assert_eq!(host.published().armed, 1, "the new last track is armed");
    let after = host.document(&looper).unwrap();
    assert_eq!(after.tracks, Some(2));
    assert!(after.layers.iter().all(|l| l.track < 2.0), "its parts went");
    assert_eq!(after.layers.len(), 1);
    assert!(!after.muted[2] && after.quantize[2] == 0.0 && after.instruments[2].is_none());
    assert!(after.sound.is_none(), "its sound fields went (the only ones)");
    assert!(
        after.version < 5,
        "two tracks: the version it always had ({})",
        after.version
    );
    // Its notes no longer sound.
    host.events.clear();
    host.run(&looper, Command::Play);
    let t = host.time;
    host.tick_to(&looper, t + 2.5);
    assert!(!host
        .events
        .iter()
        .any(|e| matches!(e, Effect::NoteOn { track: 2, .. })));
    host.run(&looper, Command::Stop(String::new()));

    host.run(&looper, Command::Undo);
    assert_eq!(host.in_use(), 3, "undo brings the track back");
    let back = host.document(&looper).unwrap();
    assert_eq!(stored(&back), stored(&before));
    host.run(&looper, Command::Redo);
    assert_eq!(host.in_use(), 2);
    host.run(&looper, Command::Undo);
    assert_eq!(
        stored(&host.document(&looper).unwrap()),
        stored(&before),
        "undo after redo brings it back again"
    );
}

#[test]
fn removing_the_only_content_leaves_an_empty_song_and_refuses_while_recording() {
    let looper = desktop();
    let mut host = Host::new();
    host.run(&looper, Command::Clear);
    host.ok(&looper, Command::AddTrack);
    host.pass(&looper, 1, 62.0);
    assert!(host.ok(&looper, Command::RemoveTrack));
    assert!(host.document(&looper).is_none(), "nothing left");
    assert_eq!(host.in_use(), 1);
    host.run(&looper, Command::Undo);
    assert_eq!(host.in_use(), 2);
    assert_eq!(host.document(&looper).unwrap().layers.len(), 1);
    // While recording neither changes the count.
    host.run(&looper, Command::Arm(0.0));
    host.run(&looper, Command::Record);
    assert!(!host.ok(&looper, Command::AddTrack));
    assert!(!host.ok(&looper, Command::RemoveTrack));
    host.run(&looper, Command::Stop(String::new()));
}

#[test]
fn songs_load_with_their_count_and_save_it() {
    let looper = desktop();
    let mut host = Host::new();
    for n in 1..=TRACK_COUNT {
        let layers: Vec<_> = (0..n)
            .map(|t| json!({"track": t, "notes": [note(0.0, 60.0 + t as f64)]}))
            .collect();
        let mut value = json!({"version": 2, "length": 4, "layers": layers});
        if n != LEGACY_TRACKS {
            value["tracks"] = json!(n);
        }
        if n > LEGACY_TRACKS {
            value["version"] = json!(6);
        }
        assert!(host.ok(&looper, Command::Load(read(&value), String::new())));
        assert_eq!(host.in_use(), n);
        let doc = host.document(&looper).unwrap();
        assert_eq!(doc.tracks, Some(n));
        let (stored, again) = reread(&doc);
        assert_eq!(stored["tracks"].as_u64(), (n != 2).then_some(n as u64));
        assert_eq!(stored["muted"].as_array().unwrap().len(), n, "{n} tracks stored");
        assert_eq!(stored["version"], if n > 2 { 6 } else { 2 });
        assert_eq!(again.tracks, Some(n), "{n} tracks round-trip");
        assert_eq!(again.layers, doc.layers);
    }
    // An empty added track is kept by the save.
    let value = json!({"version": 2, "length": 4, "layers": [{"track": 0, "notes": [note(0.0, 60.0)]}], "tracks": 1});
    host.run(&looper, Command::Load(read(&value), String::new()));
    host.ok(&looper, Command::AddTrack);
    host.ok(&looper, Command::AddTrack);
    let (stored, again) = reread(&host.document(&looper).unwrap());
    assert_eq!((stored["tracks"].as_u64(), again.tracks), (Some(3), Some(3)));
    // Loading a one-track song while track 3 is armed arms its track.
    assert_eq!(host.published().armed, 0);
}

#[test]
fn a_song_from_before_the_count_opens_with_two_tracks_or_as_many_as_it_reaches() {
    // A layer on track 4, no count: four tracks.
    let reach = read(&json!({"version": 2, "length": 4, "layers": [{"track": 3, "notes": [note(0.0, 60.0)]}]}));
    assert_eq!(reach.tracks, Some(4));
    assert_eq!(reach.version, 6, "and it is saved as version 6");
    // One track's notes, no count: two tracks (as it always opened).
    let one = read(&json!({"version": 2, "length": 4, "layers": [{"track": 0, "notes": [note(0.0, 60.0)]}]}));
    assert_eq!(one.tracks, Some(2));
    // A count smaller than the parts reach: the parts win.
    let short = read(&json!({"version": 6, "length": 4, "tracks": 1, "layers": [{"track": 2, "notes": [note(0.0, 60.0)]}]}));
    assert_eq!(short.tracks, Some(3));
    // A count past the host's, or not a whole number: not a count.
    for bad in [json!(9), json!(0), json!(1.5), json!("3")] {
        let doc = read(&json!({"version": 2, "length": 4, "tracks": bad, "layers": [{"track": 0, "notes": [note(0.0, 60.0)]}]}));
        assert_eq!(doc.tracks, Some(2), "{bad}");
    }
    // The website's reader keeps its two and never writes version 6.
    let web = loop_format::sanitize(
        &json!({"version": 2, "length": 4, "tracks": 1, "layers": [{"track": 0, "notes": [note(0.0, 60.0)]}]}),
        2,
    )
    .unwrap();
    assert_eq!((web.version, web.tracks), (2, None));
    assert!(loop_format::sanitize(&json!({"version": 6, "length": 4, "layers": [{"track": 0, "notes": [note(0.0, 60.0)]}]}), 2).is_none());
}

/// Two-track songs of every older version open with two tracks and the
/// same content, and save again exactly as they were, keeping their
/// version (older builds still open them).
#[test]
fn two_track_songs_of_versions_two_to_five_open_and_save_unchanged() {
    let v2 = json!({
        "version": 2, "length": 8,
        "layers": [
            {"track": 0, "notes": [note(0.0, 60.0), note(2.0, 64.0)], "span": [0, 4]},
            {"track": 1, "notes": [note(4.0, 48.0)], "span": [4, 8], "group": 3, "take": 1, "active": true},
            {"track": 1, "notes": [note(4.5, 50.0)], "span": [4, 8], "group": 3, "take": 2, "active": false}
        ],
        "muted": [false, true], "soloed": [false, false], "quantize": [0.25, 0.0],
        "instruments": ["note-piano", "note-organ"], "cycle": [0.0, 4.0]
    });
    let mut v3 = v2.clone();
    v3["version"] = json!(3);
    v3["kinds"] = json!(["midi", "audio"]);
    v3["layers"] = json!([
        {"track": 0, "notes": [note(0.0, 60.0)], "span": [0, 4]},
        {"track": 1, "notes": [], "span": [0, 4], "audio": {"id": "take-1", "at": 0}}
    ]);
    v3["sound"] = json!({"environment": {"character": "seventies-plate", "axes": [0.5, 0.5]},
        "tracks": [{"attitude": {"character": "worn-cassette", "axes": [0.4, 0.6]}}, {}]});
    let mut v4 = v2.clone();
    v4["version"] = json!(4);
    v4["drums"] = serde_json::to_value(crate::drum_machine::DrumMachine::default()).unwrap();
    // Version 5: a drum pad plays its own sound.
    let mut v5 = v2.clone();
    v5["version"] = json!(5);
    v5["drums"] = json!({"kit": "note-kit-tight", "voices": [{"level": 0.8, "sample": 0}],
        "samples": [{"hash": "ab".repeat(32), "name": "Kick 01.wav"}],
        "patterns": [{"slot": 0, "lanes": [{"steps": [{"at": 0}]}]}]});
    let looper = desktop();
    let mut host = Host::new();
    for (version, value) in [(2, v2), (3, v3), (4, v4), (5, v5)] {
        let doc = read(&value);
        assert_eq!(doc.tracks, Some(2), "v{version}: two tracks");
        assert_eq!(doc.version, version);
        assert!(host.ok(&looper, Command::Load(doc.clone(), String::new())));
        assert_eq!(host.in_use(), 2, "v{version}");
        let saved = host.document(&looper).unwrap();
        let (stored, again) = reread(&saved);
        assert_eq!(stored["version"], version, "v{version} keeps its version");
        assert!(stored.get("tracks").is_none(), "v{version}: no count written");
        for key in ["muted", "soloed", "quantize", "cycle"] {
            assert_eq!(stored[key], value[key], "v{version} {key}");
        }
        assert_eq!(stored["instruments"], value["instruments"], "v{version} instruments");
        if version == 3 {
            assert_eq!(stored["kinds"], value["kinds"]);
            assert_eq!(stored["sound"], value["sound"]);
        }
        if version == 5 {
            assert_eq!(stored["drums"]["samples"], value["drums"]["samples"]);
        }
        assert_eq!(again.layers, doc.layers, "v{version}: the same parts");
        assert_eq!(stored, self::stored(&again), "v{version}: a fixed point");
    }
}

/// The website's looper (no `variable_tracks`): every song uses its
/// tracks, nothing adds or removes one, and its saves are what they were.
#[test]
fn a_host_without_variable_tracks_keeps_every_track() {
    let looper = Looper::new(Config {
        tracks: 2,
        ..Config::default()
    });
    let mut host = Host::new();
    host.run(&looper, Command::Clear);
    assert_eq!(host.in_use(), 2);
    assert!(!host.ok(&looper, Command::AddTrack));
    assert!(!host.ok(&looper, Command::RemoveTrack));
    host.pass(&looper, 0, 60.0);
    let doc = host.document(&looper).unwrap();
    let stored = serde_json::to_value(&doc).unwrap();
    assert_eq!(stored["version"], 2);
    assert!(stored.get("tracks").is_none());
    assert_eq!(stored["muted"], json!([false, false]));
}

/// Arming a track past the count (today's interface, which shows two
/// tracks) puts it in use, and undoing an earlier step keeps it.
#[test]
fn arming_a_later_track_puts_it_in_use_for_good() {
    let looper = desktop();
    let mut host = Host::new();
    host.run(&looper, Command::Clear);
    host.pass(&looper, 0, 60.0);
    assert_eq!(host.in_use(), 1);
    host.run(&looper, Command::Arm(1.0));
    assert_eq!(host.in_use(), 2);
    host.run(&looper, Command::Undo);
    assert_eq!(host.in_use(), 2);
    assert_eq!(host.published().armed, 1);
}

/// A song of more than two tracks whose drum pad plays its own sound is
/// version 6, and keeps its drum sample through a save and a read.
#[test]
fn more_tracks_and_a_drum_sample_write_six_and_keep_the_sample() {
    let drums = json!({"kit": "note-kit-tight", "voices": [{"level": 0.8, "sample": 0}],
        "samples": [{"hash": "cd".repeat(32), "name": "Snare.wav"}],
        "patterns": [{"slot": 0, "lanes": [{"steps": [{"at": 0}]}]}]});
    let value = json!({"version": 6, "length": 4, "tracks": 3, "drums": drums,
        "layers": [{"track": 2, "notes": [note(0.0, 60.0)]}]});
    let doc = read(&value);
    assert_eq!((doc.version, doc.tracks), (6, Some(3)));
    let looper = desktop();
    let mut host = Host::new();
    assert!(host.ok(&looper, Command::Load(doc, String::new())));
    let (stored, again) = reread(&host.document(&looper).unwrap());
    assert_eq!(stored["version"], 6);
    assert_eq!(stored["tracks"], 3);
    assert_eq!(stored["drums"]["samples"], value["drums"]["samples"]);
    assert_eq!(again.drums.as_deref().unwrap().voice_sample(0).unwrap().name, "Snare.wav");
    // Back to two tracks: its version is the drum sample's again.
    host.run(&looper, Command::Arm(0.0));
    assert!(host.ok(&looper, Command::RemoveTrack));
    let (stored, _) = reread(&host.document(&looper).unwrap());
    assert_eq!(stored["version"], 5);
    assert!(stored.get("tracks").is_none());
}

/// A mute, solo or quantize chosen for a track past the song's count puts
/// it in use (the two-track interface keeps working on a new one-track
/// song, and nothing it sets is lost on save), and undo keeps it. An
/// instrument alone does not: hosts give every track one.
#[test]
fn a_setting_on_a_later_track_puts_it_in_use() {
    let looper = desktop();
    let mut host = Host::new();
    host.run(&looper, Command::Clear);
    assert_eq!(host.in_use(), 1);
    host.run(&looper, Command::SetInstrument(3.0, Some(InstrumentId::from("note-organ"))));
    assert_eq!(host.in_use(), 1, "an instrument alone");
    host.run(&looper, Command::Quantize(1.0, 0.25));
    assert_eq!(host.in_use(), 2);
    host.run(&looper, Command::Undo);
    assert_eq!(host.in_use(), 2, "in use for good");
    host.run(&looper, Command::Redo);
    host.run(&looper, Command::Mute(2.0, true));
    assert_eq!(host.in_use(), 3);
    host.run(&looper, Command::Solo(3.0, true));
    assert_eq!(host.in_use(), 4);
    host.run(&looper, Command::Solo(3.0, false));
    host.pass(&looper, 0, 60.0);
    let (stored, again) = reread(&host.document(&looper).unwrap());
    assert_eq!(stored["tracks"], 4);
    assert_eq!(stored["muted"], json!([false, false, true, false]));
    assert_eq!(stored["quantize"][1], 0.25);
    assert_eq!(stored["instruments"][3], "note-organ");
    assert_eq!(again.tracks, Some(4));
}

/// A host gives every track an instrument and player controls, used or
/// not: on a track the song does not use they are no edit (an old song
/// reopens unchanged) and are not stored.
#[test]
fn an_unused_tracks_instrument_and_controls_are_no_edit() {
    let looper = desktop();
    let mut host = Host::new();
    let value = json!({"version": 2, "length": 4, "layers": [{"track": 0, "notes": [note(0.0, 60.0)]}]});
    assert!(host.ok(&looper, Command::Load(read(&value), String::new())));
    assert_eq!(host.in_use(), 2);
    host.events.clear();
    host.run(&looper, Command::SetInstrument(3.0, Some(InstrumentId::from("rhodes"))));
    let mut sound = loop_format::SongSound::default();
    sound.tracks = vec![loop_format::TrackSound::default(); TRACK_COUNT];
    sound.tracks[3].controls = Some(loop_format::TrackControls {
        instrument: "rhodes".into(),
        values: Default::default(),
    });
    host.run(&looper, Command::SetSound(Some(sound)));
    assert!(!host.events.iter().any(|e| matches!(e, Effect::Changed)), "no edit");
    assert_eq!(host.in_use(), 2);
    let doc = host.document(&looper).unwrap();
    assert!(doc.sound.is_none(), "an unused track keeps no controls");
    let (stored, _) = reread(&doc);
    assert_eq!(stored["version"], 2);
    assert_eq!(stored["instruments"].as_array().unwrap().len(), 2);
    // Once the track is in use, its instrument is stored.
    host.run(&looper, Command::Mute(3.0, true));
    let (stored, _) = reread(&host.document(&looper).unwrap());
    assert_eq!(stored["instruments"][3], "rhodes");
}

/// A track added to the song comes in empty: an instrument a host gave it
/// while it was out of the song (the selection's `keep` gives every track
/// one) does not come with it. Undo takes the track back out, redo adds it
/// empty again.
#[test]
fn an_added_track_comes_in_without_what_it_held_out_of_the_song() {
    let looper = desktop();
    let mut host = Host::new();
    let value = json!({"version": 2, "length": 4, "layers": [{"track": 0, "notes": [note(0.0, 60.0)]}]});
    assert!(host.ok(&looper, Command::Load(read(&value), String::new())));
    assert_eq!(host.in_use(), 2);
    host.run(&looper, Command::SetInstrument(2.0, Some(InstrumentId::from("piano"))));
    host.run(&looper, Command::SetInstrument(3.0, Some(InstrumentId::from("piano"))));
    let instrument = |host: &mut Host, t: f64| match host.run(&looper, Command::Query(Query::Instrument(t))) {
        Response::Instrument(id) => id,
        other => panic!("{other:?}"),
    };
    assert!(host.ok(&looper, Command::AddTrack));
    assert_eq!(host.in_use(), 3);
    assert_eq!(instrument(&mut host, 2.0), None, "the added track names none");
    assert_eq!(instrument(&mut host, 3.0), Some(InstrumentId::from("piano")), "an unused one is untouched");
    host.run(&looper, Command::SetInstrument(2.0, Some(InstrumentId::from("note-piano"))));
    host.run(&looper, Command::Undo);
    assert_eq!(host.in_use(), 2);
    host.run(&looper, Command::Redo);
    assert_eq!(host.in_use(), 3);
    assert_eq!(instrument(&mut host, 2.0), Some(InstrumentId::from("note-piano")));
}

/// A place the song stops using retires its identity,
/// whichever track went, so a host keeping settings per identity (the
/// mixer's strips) never hands a removed track's sound to a new one.
#[test]
fn a_place_the_song_stops_using_takes_a_new_identity() {
    for how in ["last", "middle", "clear"] {
        let looper = desktop();
        let mut host = Host::new();
        assert!(host.ok(&looper, Command::Load(read(&every_track_its_own(4, false)), String::new())), "{how}");
        let before = host.published().track_ids.clone();
        match how {
            "last" => assert!(host.ok(&looper, Command::RemoveTrack)),
            "middle" => assert!(host.ok(&looper, Command::RemoveTrackAt(1.0))),
            _ => {
                host.run(&looper, Command::Clear);
            }
        }
        let after = host.published().track_ids.clone();
        let kept = host.in_use();
        for t in kept..4 {
            assert!(!before.contains(&after[t]), "{how}: free place {} keeps an identity it had: {before:?} -> {after:?}", t + 1);
        }
        let mut seen = after.clone();
        seen.sort();
        seen.dedup();
        assert_eq!(seen.len(), TRACK_COUNT, "{how}: identities stay distinct: {after:?}");
        if how == "clear" {
            continue;
        }
        // Undo brings the removed track back with the identity it had;
        // redo takes it away again, as it was.
        host.run(&looper, Command::Undo);
        assert_eq!(host.published().track_ids, before, "{how}: undo");
        host.run(&looper, Command::Redo);
        assert_eq!(host.published().track_ids, after, "{how}: redo");
        // A track added later is a new one.
        assert!(host.ok(&looper, Command::AddTrack));
        let added = host.published().track_ids[3];
        assert!(!before.contains(&added), "{how}: the added track's identity {added} was a removed track's ({before:?})");
    }
}

fn rename(host: &mut Host, looper: &Looper, t: usize, name: Option<&str>) -> bool {
    host.ok(looper, Command::RenameTrack(t as f64, name.map(str::to_owned)))
}
fn names(host: &mut Host, looper: &Looper) -> Vec<Option<String>> {
    match host.run(looper, Command::TrackInfo) {
        Response::Tracks(t) => t.into_iter().map(|t| t.name).collect(),
        other => panic!("{other:?}"),
    }
}

/// A track's own name: kept clean, one undo step, part of the song, stored
/// only when some track has one (a song without names saves as before),
/// gone with its track and back with the remove's undo.
#[test]
fn a_track_takes_its_own_name_as_one_undo_step_and_the_song_keeps_it() {
    let looper = desktop();
    let mut host = Host::new();
    let value = json!({"version": 2, "length": 4, "layers": [{"track": 0, "notes": [note(0.0, 60.0)]}, {"track": 1, "notes": [note(1.0, 62.0)]}]});
    assert!(host.ok(&looper, Command::Load(read(&value), String::new())));
    let plain = stored(&host.document(&looper).unwrap());
    assert!(plain.get("names").is_none(), "no names: none stored");
    // Sanitized: control characters out, spaces folded, trimmed, 24 at most.
    assert!(rename(&mut host, &looper, 0, Some("  Lead\tvocal\n ")));
    assert_eq!(names(&mut host, &looper)[..2], [Some("Lead vocal".into()), None]);
    assert!(!rename(&mut host, &looper, 0, Some("Lead vocal")), "the same name is no change");
    assert!(rename(&mut host, &looper, 1, Some("a very long name for a bass line indeed")));
    assert_eq!(names(&mut host, &looper)[1].as_deref(), Some("a very long name for a b"));
    // A track not in use is refused; so is one past the engine.
    assert!(!rename(&mut host, &looper, 2, Some("Pads")));
    assert!(!rename(&mut host, &looper, 9, Some("Pads")));
    // Stored, read back.
    let (saved, reread) = reread(&host.document(&looper).unwrap());
    assert_eq!(saved["names"], json!(["Lead vocal", "a very long name for a b"]));
    assert_eq!(saved["version"], 2, "names are no version change");
    assert_eq!(reread.names[..2], [Some("Lead vocal".into()), Some("a very long name for a b".into())]);
    // Undo, one step each; redo.
    host.run(&looper, Command::Undo);
    assert_eq!(names(&mut host, &looper)[..2], [Some("Lead vocal".into()), None]);
    host.run(&looper, Command::Redo);
    assert_eq!(names(&mut host, &looper)[1].as_deref(), Some("a very long name for a b"));
    // Empty or spaces: back to the default; none left, none stored.
    assert!(rename(&mut host, &looper, 1, Some("   ")));
    assert!(rename(&mut host, &looper, 0, None));
    assert_eq!(stored(&host.document(&looper).unwrap()), plain, "byte for byte as before");
    // Removed with its track; the remove's undo brings it back.
    assert!(host.ok(&looper, Command::AddTrack));
    assert!(rename(&mut host, &looper, 2, Some("Pads")));
    assert!(host.ok(&looper, Command::RemoveTrack));
    assert_eq!(names(&mut host, &looper)[2], None);
    host.run(&looper, Command::Undo);
    assert_eq!(host.in_use(), 3);
    assert_eq!(names(&mut host, &looper)[2].as_deref(), Some("Pads"));
    // A new song names no track.
    host.run(&looper, Command::Clear);
    assert!(names(&mut host, &looper).iter().all(Option::is_none));
}

/// Names as a song file holds them: anything not a usable string is the
/// default; names past the tracks in use are not kept; the website's reader
/// leaves them.
#[test]
fn a_songs_names_are_read_leniently_and_only_by_the_desktop() {
    let value = json!({"version": 2, "length": 4, "layers": [{"track": 0, "notes": [note(0.0, 60.0)]}],
        "names": ["Keys\u{0007}", 17, "", "Gone"]});
    let doc = read(&value);
    assert_eq!(doc.names[..4], [Some("Keys".into()), None, None, None]);
    let stored = stored(&doc);
    assert_eq!(stored["names"], json!(["Keys", null]));
    let none = json!({"version": 2, "length": 4, "layers": [{"track": 0, "notes": [note(0.0, 60.0)]}], "names": "Keys"});
    assert!(read(&none).names.iter().all(Option::is_none));
    let web = loop_format::sanitize(&value, LEGACY_TRACKS).unwrap();
    assert_eq!(web.names, None, "the website's reader keeps no names");
    assert_eq!(loop_format::track_name("\u{200b}"), Some("\u{200b}".into()), "a visible-less character is the player's");
    assert_eq!(loop_format::track_name(" \r\n "), None);
}

/// A song of `n` tracks where every track is told apart by all that is its
/// own: track `t`'s part plays midi 60 + t (track 1 an audio take with a
/// take group of two when `audio`), and its mute, quantize, instrument,
/// name and attitude are its own.
fn every_track_its_own(n: usize, audio: bool) -> serde_json::Value {
    let ids = ["note-piano", "note-organ", "note-bells", "note-clav"];
    let layers: Vec<serde_json::Value> = (0..n)
        .flat_map(|t| {
            if audio && t == 1 {
                vec![
                    json!({"track": t, "notes": [], "span": [0, 4], "group": 7, "take": 1, "active": false, "audio": {"id": "take-1", "at": 0}}),
                    json!({"track": t, "notes": [], "span": [0, 4], "group": 7, "take": 2, "active": true, "audio": {"id": "take-2", "at": 0}}),
                ]
            } else {
                vec![json!({"track": t, "notes": [note(t as f64, 60.0 + t as f64)], "span": [0, 4]})]
            }
        })
        .collect();
    let kinds: Vec<&str> = (0..n).map(|t| if audio && t == 1 { "audio" } else { "midi" }).collect();
    let attitude = |t: usize| json!({"attitude": {"character": "worn-cassette", "axes": [0.1 * t as f64, 0.5]}});
    json!({"version": 6, "length": 8, "tracks": n, "layers": layers, "kinds": kinds,
        "muted": (0..n).map(|t| t == 2).collect::<Vec<_>>(), "soloed": vec![false; n],
        "quantize": (0..n).map(|t| [0.0, 0.25, 0.5, 1.0][t]).collect::<Vec<_>>(),
        "instruments": &ids[..n], "names": (0..n).map(|t| format!("Part {}", t + 1)).collect::<Vec<_>>(),
        "sound": {"tracks": (0..n).map(attitude).collect::<Vec<_>>()}})
}

/// Remove any track (`RemoveTrackAt`), at every place of two, three and
/// four tracks, with each track armed in turn: what is the removed track's
/// goes, every later track moves up one place with all that is its own, the
/// record target follows its rule, the places' identities move with their
/// tracks, and one undo puts every track back as it was (redo again).
#[test]
fn removing_any_track_moves_the_later_ones_up_whole_and_undo_puts_them_back() {
    for audio in [false, true] {
        for n in 2..=4usize {
            if audio && n < 3 {
                continue; // the audio track in the middle and after it
            }
            for k in 0..n {
                for armed in 0..n {
                    let what = format!("{n} tracks, remove {}, Track {} armed, audio {audio}", k + 1, armed + 1);
                    let looper = desktop();
                    let mut host = Host::new();
                    assert!(host.ok(&looper, Command::Load(read(&every_track_its_own(n, audio)), String::new())), "{what}");
                    host.run(&looper, Command::Arm(armed as f64));
                    if audio && armed == 1 {
                        // An audio track is armed through its targets.
                        host.run(&looper, Command::RecordTargets { midi: Some(0.0), audio: Some(1.0) });
                    }
                    let armed_before = host.published().armed;
                    let with_audio_before = host.published().with_audio;
                    let ids_before = host.published().track_ids.clone();
                    let before = stored(&host.document(&looper).unwrap());
                    assert!(host.ok(&looper, Command::RemoveTrackAt(k as f64)), "{what}");
                    assert_eq!(host.in_use(), n - 1, "{what}");
                    let after = stored(&host.document(&looper).unwrap());
                    // Every field per track: the old track at old index j
                    // (j != k) is now at j - (j > k).
                    let moved = |j: usize| if j > k { j - 1 } else { j };
                    for j in (0..n).filter(|&j| j != k) {
                        let i = moved(j);
                        // An absent list (kinds when all are MIDI) is every track's default.
                        let at = |doc: &serde_json::Value, key: &str, t: usize| match (&doc[key][t], key) {
                            (serde_json::Value::Null, "kinds") => json!("midi"),
                            (v, _) => v.clone(),
                        };
                        for key in ["muted", "quantize", "instruments", "names", "kinds"] {
                            assert_eq!(at(&after, key, i), at(&before, key, j), "{what}: {key} of old Track {}", j + 1);
                        }
                        assert_eq!(after["sound"]["tracks"][i], before["sound"]["tracks"][j], "{what}: sound of old Track {}", j + 1);
                        let parts = |doc: &serde_json::Value, t: usize| {
                            doc["layers"].as_array().unwrap().iter()
                                .filter(|l| l["track"] == json!(t))
                                .map(|l| { let mut l = l.clone(); l.as_object_mut().unwrap().remove("track"); l })
                                .collect::<Vec<_>>()
                        };
                        assert_eq!(parts(&after, i), parts(&before, j), "{what}: the parts of old Track {}", j + 1);
                    }
                    assert_eq!(after["layers"].as_array().unwrap().iter().filter(|l| l["track"] == json!(n - 1)).count(), 0, "{what}");
                    assert_eq!(after["names"].as_array().map_or(0, |a| a.len()), n - 1, "{what}: names");
                    // The record target.
                    let p = host.published();
                    let expect = if armed_before == k { if k == n - 1 { n - 2 } else { k } } else { moved(armed_before) };
                    assert_eq!(p.armed, expect, "{what}: armed");
                    if let Some(a) = with_audio_before {
                        assert_eq!(p.with_audio, (a != k).then(|| moved(a)).filter(|&t| t != p.armed), "{what}: with audio");
                    }
                    // The places' identities move with their tracks (the
                    // last's leaving moves none).
                    let ids = p.track_ids.clone();
                    for j in (0..n).filter(|&j| j != k) {
                        if k < n - 1 {
                            assert_eq!(ids[moved(j)], ids_before[j], "{what}: Track {}'s place identity", j + 1);
                        }
                    }
                    // Undo puts every track back; redo again.
                    host.run(&looper, Command::Undo);
                    assert_eq!(host.in_use(), n, "{what}: undo");
                    assert_eq!(stored(&host.document(&looper).unwrap()), before, "{what}: undo puts all back");
                    assert_eq!(host.published().track_ids, ids_before, "{what}: undo moves the places back");
                    if k < n - 1 {
                        assert_eq!(host.published().armed, armed_before, "{what}: undo puts the record target back");
                    }
                    host.run(&looper, Command::Redo);
                    assert_eq!(stored(&host.document(&looper).unwrap()), after, "{what}: redo");
                    assert_eq!(host.published().track_ids, ids, "{what}: redo's places");
                    host.run(&looper, Command::Undo);
                    assert_eq!(stored(&host.document(&looper).unwrap()), before, "{what}: undo after redo");
                }
            }
        }
    }
    // Refused: a track the song does not use, one track left, recording.
    let looper = desktop();
    let mut host = Host::new();
    assert!(host.ok(&looper, Command::Load(read(&every_track_its_own(2, false)), String::new())));
    assert!(!host.ok(&looper, Command::RemoveTrackAt(2.0)));
    assert!(!host.ok(&looper, Command::RemoveTrackAt(-1.0)));
    assert!(host.ok(&looper, Command::RemoveTrackAt(0.0)));
    assert!(!host.ok(&looper, Command::RemoveTrackAt(0.0)), "one track left");
    host.run(&looper, Command::Undo);
    host.run(&looper, Command::Arm(0.0));
    host.run(&looper, Command::Record);
    assert!(!host.ok(&looper, Command::RemoveTrackAt(1.0)), "not while recording");
}

/// A song that ends with two tracks and no names, after a middle track
/// went, saves in the shape a two-track song always had.
#[test]
fn a_three_track_song_less_its_middle_saves_as_a_two_track_song() {
    let looper = desktop();
    let mut host = Host::new();
    let mut three = every_track_its_own(3, false);
    three.as_object_mut().unwrap().remove("names");
    three.as_object_mut().unwrap().remove("sound");
    assert!(host.ok(&looper, Command::Load(read(&three), String::new())));
    assert!(host.ok(&looper, Command::RemoveTrackAt(1.0)));
    let saved = stored(&host.document(&looper).unwrap());
    assert!(saved.get("names").is_none() && saved.get("tracks").is_none(), "{saved}");
    assert!(saved["version"].as_u64().unwrap() <= 2, "{saved}");
    assert_eq!(saved["instruments"], json!(["note-piano", "note-bells"]));
}

/// The save path's verdict on a document the looper holds: the desktop's
/// writer re-reads what it is about to write (native-window
/// `files::prepare`) and refuses the save when the reader refuses it, so a
/// document the looper can hold must read, and read back as itself.
fn assert_saves(doc: &Document, label: &str) {
    let value = stored(doc);
    let read = loop_format::sanitize_audio(&value, TRACK_COUNT)
        .unwrap_or_else(|| panic!("{label}: the save path refuses {value}"));
    assert_eq!(
        stored(&read.into()),
        value,
        "{label}: the saved song reads back as itself"
    );
}
fn check_saves(host: &mut Host, looper: &Looper, label: &str) {
    if let Some(doc) = host.document(looper) {
        assert_saves(&doc, label);
    }
}
fn drum_beat(host: &mut Host, looper: &Looper) {
    for step in [0, 4, 8, 12] {
        host.run(
            looper,
            Command::Drum {
                edit: crate::drum_machine::DrumEdit::Toggle {
                    pattern: 0,
                    voice: 0,
                    step,
                },
                gesture: None,
            },
        );
    }
}
/// The Sound panel: every track's instrument controls, used or not.
fn move_controls(host: &mut Host, looper: &Looper, at: f64) {
    let mut sound = loop_format::SongSound::default();
    sound.tracks = (0..TRACK_COUNT)
        .map(|_| loop_format::TrackSound {
            controls: Some(loop_format::TrackControls {
                instrument: "note-piano".into(),
                values: [("pad_x".to_owned(), at)].into_iter().collect(),
            }),
            ..Default::default()
        })
        .collect();
    host.run(looper, Command::SetSound(Some(sound)));
}

/// A short first take recorded over the drums with the Sound panel open must
/// not raise "Tracks: The loop is too large or invalid to save.". A first
/// take over drums alone in
/// Pattern mode holds the song's length at 0 until the take ends (the take
/// makes the song); an edit in the meantime (the Sound panel's pad, a drum
/// step) published a document of length 0, which the writer's reader
/// refuses (a song is 1 to 4096 beats). The song the looper holds during
/// that take is its drums, at their own length.
#[test]
fn a_first_take_over_the_drums_saves_the_song_it_is_recorded_over() {
    let looper = desktop();
    let mut host = Host::new();
    host.run(&looper, Command::SetLoop(false));
    drum_beat(&mut host, &looper);
    let before = host.document(&looper).expect("a song of drums alone");
    assert_eq!(before.length, 4.0, "one bar of drums");
    host.run(&looper, Command::Record);
    host.tick_to(&looper, 0.5);
    move_controls(&mut host, &looper, 0.3);
    let during = host.document(&looper).expect("the drums are still the song");
    assert_eq!(during.length, 4.0, "the drums' own length while the take records");
    assert_saves(&during, "during a first take over drums");
}

/// Whatever the desktop looper holds is a document the save path accepts
/// and reads back as itself: one to four tracks, with and without drums
/// and track names, first takes of 1 to 16 bars, during and after a take
/// and an overdub, with the Sound panel moving and after a track goes.
#[test]
fn every_song_the_desktop_looper_holds_saves_and_reads_back_as_itself() {
    for n in 1..=TRACK_COUNT {
        for drums in [false, true] {
            for named in [false, true] {
                for bars in 1..=16u32 {
                    let label = format!("{n} tracks, drums {drums}, names {named}, {bars} bars");
                    let at = |what: &str| format!("{label}: {what}");
                    let looper = desktop();
                    let mut host = Host::new();
                    if drums {
                        drum_beat(&mut host, &looper);
                    }
                    for _ in 1..n {
                        assert!(host.ok(&looper, Command::AddTrack));
                    }
                    if named {
                        assert!(host.ok(
                            &looper,
                            Command::RenameTrack((n - 1) as f64, Some("Lead line".into()))
                        ));
                    }
                    move_controls(&mut host, &looper, 0.2);
                    check_saves(&mut host, &looper, &at("before a take"));
                    // A first take on track 1 of `bars` bars (120 bpm: a bar
                    // is 2 s), the Sound panel moving while it records.
                    host.run(&looper, Command::Arm(0.0));
                    host.run(&looper, Command::Record);
                    check_saves(&mut host, &looper, &at("a first take armed"));
                    let capture = |on, midi| Command::Capture {
                        on,
                        midi,
                        velocity: 0.7,
                        at: None,
                    };
                    let start = host.time;
                    host.run(&looper, capture(true, 60.0));
                    host.tick_to(&looper, start + 0.4);
                    move_controls(&mut host, &looper, 0.4);
                    check_saves(&mut host, &looper, &at("a first take, a note held"));
                    host.run(&looper, capture(false, 60.0));
                    let end = start + f64::from(bars) * 2.0;
                    host.tick_to(&looper, end - 0.6);
                    host.run(&looper, capture(true, 62.0));
                    host.tick_to(&looper, end - 0.3);
                    host.run(&looper, capture(false, 62.0));
                    check_saves(&mut host, &looper, &at("a first take, before it ends"));
                    host.tick_to(&looper, end + 0.05);
                    host.run(&looper, Command::Finish(String::new()));
                    check_saves(&mut host, &looper, &at("after the first take"));
                    let taken = host.document(&looper).unwrap();
                    // Repeat follows the drum pattern's bar from the outset.
                    // Only a song without a range takes its length from this recording.
                    let length = if drums { 4.0 } else { f64::from(bars * 4) };
                    assert_eq!(taken.length, length, "{}", at("the take's length"));
                    assert_eq!(
                        taken.layers.iter().map(|l| l.notes.len()).sum::<usize>(),
                        2,
                        "{}",
                        at("the take's notes")
                    );
                    // An overdub on the last track.
                    let last = n - 1;
                    host.run(&looper, Command::Arm(last as f64));
                    host.run(&looper, Command::Record);
                    let t = host.time;
                    host.run(&looper, capture(true, 67.0));
                    host.tick_to(&looper, t + 0.5);
                    move_controls(&mut host, &looper, 0.7);
                    check_saves(&mut host, &looper, &at("overdubbing"));
                    host.run(&looper, capture(false, 67.0));
                    host.tick_to(&looper, t + 1.0);
                    host.run(&looper, Command::Finish(String::new()));
                    check_saves(&mut host, &looper, &at("after the overdub"));
                    assert_eq!(
                        host.document(&looper).unwrap().layers.iter().filter(|l| l.track == last as f64 && l.notes.iter().any(|n| n.midi == 67.0)).count(),
                        1,
                        "{}",
                        at("the overdub's part")
                    );
                    if n > 1 {
                        assert!(host.ok(&looper, Command::RemoveTrackAt(0.0)));
                        check_saves(&mut host, &looper, &at("the first track removed"));
                    }
                    for t in 0..TRACK_COUNT {
                        host.run(&looper, Command::ClearTrack(t as f64));
                    }
                    check_saves(&mut host, &looper, &at("every part cleared"));
                }
            }
        }
    }
}

/// Tracks that move while their notes sound keep them: removing Track 1 of
/// four while Tracks 1, 3 and 4 hold long notes ends Track 1's note on its
/// place, re-addresses Tracks 3 and 4's (`MoveTracks`, now Tracks 2 and 3)
/// and strikes nothing again; their key-ups name their new places. The
/// removal's undo moves them back the same way (and the returning Track 1
/// strikes its own note). A host that cannot re-address (it answers 0)
/// gets them ended and struck again on their new places, as before.
#[test]
fn moved_tracks_keep_their_held_notes() {
    let held = |midi: f64| json!({"id": midi, "beat": 0.0, "duration": 7.0, "midi": midi, "velocity": 0.6});
    let value = json!({"version": 6, "length": 8, "tracks": 4, "kinds": ["midi", "midi", "midi", "midi"],
        "quantize": [0, 0, 0, 0], "muted": [false, false, false, false], "soloed": [false, false, false, false],
        "layers": [{"track": 0, "notes": [held(50.0)]}, {"track": 2, "notes": [held(60.0)]}, {"track": 3, "notes": [held(64.0)]}]});
    let ons = |events: &[Effect], midi: f64| events.iter().filter(|e| matches!(e, Effect::NoteOn { midi: m, .. } if *m == midi)).count();
    let offs = |events: &[Effect], midi: f64| -> Vec<usize> {
        events.iter().filter_map(|e| match e { Effect::NoteOff { midi: m, track, .. } if *m == midi => Some(*track), _ => None }).collect()
    };
    let moves = |events: &[Effect]| -> Vec<Vec<(usize, usize)>> {
        events.iter().filter_map(|e| match e { Effect::MoveTracks { moves } => Some(moves.clone()), _ => None }).collect()
    };
    for readdresses in [true, false] {
        let looper = desktop();
        let mut host = Host::new();
        host.moves = readdresses;
        assert!(host.ok(&looper, Command::Load(read(&value), String::new())));
        host.run(&looper, Command::Play);
        host.tick_to(&looper, 1.0);
        assert_eq!((ons(&host.events, 50.0), ons(&host.events, 60.0), ons(&host.events, 64.0)), (1, 1, 1));
        host.events.clear();
        assert!(host.ok(&looper, Command::RemoveTrackAt(0.0)));
        assert_eq!(offs(&host.events, 50.0), vec![0], "the removed track's note ends on its place");
        assert_eq!(ons(&host.events, 50.0), 0);
        if !readdresses {
            // As before: ended on the old places, struck on the new ones.
            assert_eq!(offs(&host.events, 60.0), vec![2]);
            assert_eq!(offs(&host.events, 64.0), vec![3]);
            assert_eq!((ons(&host.events, 60.0), ons(&host.events, 64.0)), (1, 1));
            continue;
        }
        assert_eq!(moves(&host.events), vec![vec![(2, 1), (3, 2)]]);
        assert!(offs(&host.events, 60.0).is_empty() && offs(&host.events, 64.0).is_empty(), "nothing ends");
        assert_eq!((ons(&host.events, 60.0), ons(&host.events, 64.0)), (0, 0), "nothing is struck again");
        // Undo while they still sound: they move back, still not struck.
        host.events.clear();
        host.tick_to(&looper, 1.5);
        host.run(&looper, Command::Undo);
        assert_eq!(host.in_use(), 4);
        assert_eq!(moves(&host.events), vec![vec![(1, 2), (2, 3)]]);
        assert_eq!((ons(&host.events, 60.0), ons(&host.events, 64.0)), (0, 0), "nothing is struck again");
        assert_eq!(ons(&host.events, 50.0), 1, "the returning track strikes its own note");
        // Redo, then each ends at its key-up (beat 7, 3.5 s) on its new place.
        host.run(&looper, Command::Redo);
        assert_eq!(moves(&host.events).last(), Some(&vec![(2, 1), (3, 2)]));
        host.events.clear();
        host.tick_to(&looper, 3.7);
        assert_eq!(offs(&host.events, 60.0), vec![1], "Track 3's note ends on Track 2");
        assert_eq!(offs(&host.events, 64.0), vec![2], "Track 4's note ends on Track 3");
        assert_eq!((ons(&host.events, 60.0), ons(&host.events, 64.0)), (0, 0));
        host.run(&looper, Command::Stop(String::new()));
    }
}

#[test]
fn recall_keeps_one_valid_track_through_save_and_refuses_conflicts_without_an_edit() {
    let l = desktop();
    let mut h = Host::new();
    h.run(&l, Command::Clear);
    h.pass(&l, 0, 55.);
    let before = h.document(&l).unwrap();
    let keep = |track, at| Command::KeepPhrase {
        region: ClipRegion {
            track: 0, start: 0., end: 0.875, audio: None, loop_end: None,
            group: None, take: None, active: None, wheels: vec![], moves: vec![],
            notes: vec![RegionClipNote {
                beat: 0., duration: 0.875, midi: 68., velocity: 0.375, raw: None,
            }],
        },
        instrument: InstrumentId::from("note-electric-piano"),
        track, at,
    };
    for target in [0, 2, TRACK_COUNT] {
        assert!(matches!(h.run(&l, keep(target, 0.)), Response::Indexes(None)));
    }
    assert_eq!(stored(&h.document(&l).unwrap()), stored(&before));
    assert!(matches!(h.run(&l, keep(1, 0.625)), Response::Indexes(Some(_))));
    let (_, saved) = reread(&h.document(&l).unwrap());
    assert_eq!(saved.tracks, Some(2));
    assert_eq!(saved.layers.len(), 2);
    let note = &saved.layers[1].notes[0];
    assert_eq!((note.midi, note.beat, note.duration, note.velocity), (68., 0.625, 0.875, 0.375));
    h.run(&l, Command::Undo);
    assert_eq!(stored(&h.document(&l).unwrap()), stored(&before));
    h.run(&l, Command::Load(saved, String::new()));
    assert_eq!(h.in_use(), 2);
    assert_eq!(h.document(&l).unwrap().layers.len(), 2);
    assert!(h.ok(&l, Command::AddTrack));
    h.run(&l, Command::Quantize(2., 0.5));
    assert!(matches!(h.run(&l, keep(2, 1.)), Response::Indexes(None)));
    h.run(&l, Command::Quantize(2., 0.));
    assert!(h.ok(&l, Command::SetKind(2., TrackKind::Audio)));
    assert!(matches!(h.run(&l, keep(2, 1.)), Response::Indexes(None)));
    h.run(&l, Command::SetLength(16.));
    assert!(matches!(h.run(&l, keep(3, 15.75)), Response::Indexes(None)));
    assert_eq!(h.in_use(), 3);
}

#[test]
fn duplicate_track_keeps_independent_midi_audio_takes_and_history() {
    let l = desktop();
    let mut h = Host::new();
    let copy = |track, content| Command::DuplicateTrack { track, content };
    assert!(h.ok(&l, Command::Load(read(&every_track_its_own(3, true)), String::new())));
    assert!(!h.ok(&l, copy(3, true)));
    let before = stored(&h.document(&l).unwrap());
    assert!(h.ok(&l, copy(1, true)));
    let doc = h.document(&l).unwrap();
    let a = &doc.layers;
    assert_eq!(a.len(), 6);
    assert_ne!(a[1].group, a[4].group);
    assert_eq!(a[4].group, a[5].group);
    for i in 1..=2 {
        assert_eq!(a[i].audio, a[i + 3].audio);
        assert_eq!(a[i].active, a[i + 3].active);
        assert_ne!(a[i].key, a[i + 3].key);
    }
    let after = stored(&doc);
    assert_eq!(after["names"][3], "Part 2 copy");
    assert_eq!(after["kinds"][3], "audio");
    assert_eq!(after["sound"]["tracks"][3], after["sound"]["tracks"][1]);
    assert_eq!(stored(&read(&after)), after);
    h.run(&l, Command::Undo);
    assert_eq!(stored(&h.document(&l).unwrap()), before);
    h.run(&l, Command::Redo);
    assert_eq!(stored(&h.document(&l).unwrap()), after);
    assert!(h.ok(&l, copy(2, true)));
    let doc = h.document(&l).unwrap();
    assert_ne!(doc.layers[3].notes[0].id, doc.layers[6].notes[0].id);
    assert_eq!(doc.layers[3].notes[0].midi, doc.layers[6].notes[0].midi);
    assert!(doc.muted[4]);
    assert_eq!(doc.quantize[2], doc.quantize[4]);
    assert!(h.ok(&l, copy(2, false)));
    let doc = h.document(&l).unwrap();
    assert_eq!(doc.instruments[2], doc.instruments[5]);
    assert_eq!(doc.layers.len(), 7);
    assert!(!h.ok(&l, copy(0, false)));
}

/// A native Recall keep is one transaction, even if it adds a strip or
/// converts a layer into the first take of a group.
mod performance {
    use super::*;
    use crate::loop_format::TrackControls;

    const REED: &str = "note-reed-71";
    fn controls(v: f64) -> Option<TrackControls> {
        Some(TrackControls {
            instrument: REED.into(),
            values: BTreeMap::from([("pad_x".into(), v)]),
        })
    }
    fn load(n: usize) -> (Looper, Host) {
        let l = desktop();
        let mut h = Host::new();
        let layers: Vec<_> = (0..n)
            .map(|i| json!({"track":i, "notes":[note(0.,60. + i as f64)], "span":[0,4]}))
            .collect();
        let doc = read(&json!({
            "version":6, "length":8, "tracks":n, "layers":layers,
            "instruments":vec![REED;n],
            "sound":{"tracks":[{"controls":controls(0.7)}]}
        }));
        assert!(h.ok(&l, Command::Load(doc, String::new())));
        (l, h)
    }
    fn keep(track: usize, alternative: bool, controls: Option<TrackControls>) -> Command {
        Command::KeepPerformance {
            track,
            alternative,
            source: Some(0),
            controls,
            at: 1.25,
            instrument: InstrumentId::from(REED),
            region: ClipRegion {
                track: 0,
                start: 0.25,
                end: 1.25,
                audio: None,
                loop_end: None,
                group: None,
                take: None,
                active: None,
                wheels: vec![],
                moves: vec![],
                notes: vec![RegionClipNote {
                    beat: 0.25,
                    duration: 1.,
                    midi: 73.,
                    velocity: 0.375,
                    raw: None,
                }],
            },
            wheels: vec![
                WheelPoint {
                    beat: 0.,
                    bend: 9000,
                    pad_y: Some(85),
                },
                WheelPoint {
                    beat: 0.625,
                    bend: 8192,
                    pad_y: None,
                },
            ],
            moves: vec![],
        }
    }
    fn roundtrip(l: &Looper, h: &mut Host, before: serde_json::Value) -> Document {
        let doc = h.document(l).unwrap();
        let (after, saved) = reread(&doc);
        assert_eq!(stored(&saved), after);
        h.run(l, Command::Undo);
        assert_eq!(stored(&h.document(l).unwrap()), before);
        h.run(l, Command::Redo);
        assert_eq!(stored(&h.document(l).unwrap()), after);
        assert!(h.ok(l, Command::Load(saved, String::new())));
        let reopened = h.document(l).unwrap();
        assert_eq!(stored(&reopened), after);
        reopened
    }
    #[test]
    fn recall_gives_a_fresh_strip_its_played_controls_and_relative_wheel_moves() {
        for new in [true, false] {
            for captured in [None, controls(0.25)] {
                let (l, mut h) = load(1);
                let mut sound = *h.document(&l).unwrap().sound.unwrap();
                sound.tracks.resize(TRACK_COUNT, Default::default());
                let played = |x| {
                    Some(loop_format::FieldSound {
                        character: "worn-cassette".into(),
                        axes: [x, 0.5],
                        parameters: BTreeMap::new(),
                        own: false,
                    })
                };
                (sound.tracks[0].attitude, sound.tracks[0].environment) = (played(0.9), played(0.2));
                if !new {
                    assert!(h.ok(&l, Command::AddTrack));
                    sound.tracks[1].controls = controls(0.5);
                }
                h.run(&l, Command::SetSound(Some(sound)));
                let before = stored(&h.document(&l).unwrap());
                assert!(matches!(h.run(&l, keep(1, false, captured.clone())),
                    Response::Indexes(Some(ids)) if ids == [1]));
                let doc = roundtrip(&l, &mut h, before);
                let sound = doc.sound.unwrap();
                assert_eq!(sound.tracks[0].controls, controls(0.7));
                assert_eq!(sound.tracks[1].controls, captured);
                // A new strip carries the played track's character and room;
                // a strip the song already had keeps its own.
                let copied = |field: &Option<loop_format::FieldSound>| new.then(|| field.clone()).flatten();
                assert_eq!(sound.tracks[1].attitude, copied(&sound.tracks[0].attitude));
                assert_eq!(sound.tracks[1].environment, copied(&sound.tracks[0].environment));
                assert_eq!(doc.instruments[1], Some(InstrumentId::from(REED)));
                assert_eq!(doc.layers[1].notes[0].beat, 1.5);
                let wheels = &doc.layers[1].wheels;
                assert_eq!((wheels[0].beat, wheels[1].beat), (1.5, 2.125));
                assert_eq!((wheels[0].bend, wheels[0].pad_y), (9000, Some(85)));
            }
        }
    }
    #[test]
    fn recall_pairs_then_appends_a_silent_take_without_disturbing_a_full_song() {
        let (l, mut h) = load(TRACK_COUNT);
        let id = InstrumentId::from(REED);
        for count in [2, 3] {
            let before = h.document(&l).unwrap();
            assert!(before.can_keep_alternative(0, &id, controls(0.7).as_ref()));
            assert!(!before.can_keep_alternative(0, &id, None));
            assert!(matches!(h.run(&l, keep(0, true, controls(0.7))),
                Response::Indexes(Some(ids)) if ids == [before.layers.len()]));
            let doc = roundtrip(&l, &mut h, stored(&before));
            let group = doc.layers[0].group.unwrap();
            let mut after = stored(&doc);
            after["layers"].as_array_mut().unwrap().pop();
            if count == 2 {
                for key in ["group", "take", "active"] {
                    after["layers"][0].as_object_mut().unwrap().remove(key);
                }
            }
            assert_eq!(after, stored(&before));
            assert_eq!(doc.layers[0].active, Some(true));
            let last = doc.layers.last().unwrap();
            assert_eq!(last.group, Some(group));
            assert_eq!(last.active, Some(false));
            assert_eq!(last.take, Some(count as f64));
            assert_eq!(last.wheels[0].beat, 1.5);
            assert!(h.ok(&l, Command::ChooseTake(group, count as f64)));
            assert_eq!(
                h.document(&l).unwrap().layers.last().unwrap().active,
                Some(true)
            );
            h.run(&l, Command::Undo);
        }
    }
    #[test]
    fn recall_rejects_conflicting_or_invalid_performances_before_history_or_allocation() {
        for n in [1, TRACK_COUNT] {
            let (l, mut h) = load(n);
            let before = stored(&h.document(&l).unwrap());
            let alt = n == TRACK_COUNT;
            let valid = || keep(if alt { 0 } else { 1 }, alt, controls(0.7));
            for case in 0..10 {
                let mut cmd = valid();
                let Command::KeepPerformance {
                    instrument,
                    wheels,
                    region,
                    at,
                    controls: sound,
                    track,
                    alternative,
                    ..
                } = &mut cmd
                else {
                    unreachable!()
                };
                match case {
                    0 => wheels[0].beat = f64::NAN,
                    1 => wheels[0].bend = 16384,
                    2 => wheels[1].pad_y = Some(128),
                    3 => wheels[1].beat = 1.01,
                    4 => wheels.reverse(),
                    5 => *sound = controls(-0.5),
                    6 => *instrument = InstrumentId::from("note-piano"),
                    7 => region.notes[0].midi = 129.,
                    8 => {
                        *alternative = !alt;
                        *track = 0;
                    }
                    _ => *at = if alt { 7.5 } else { MAX_BEATS },
                }
                assert!(
                    matches!(h.run(&l, cmd), Response::Indexes(None)),
                    "case {case}"
                );
            }
            assert_eq!(stored(&h.document(&l).unwrap()), before);
            assert!(l.state.borrow().undos.is_empty());
        }
    }

    #[test]
    fn recall_alternative_does_not_restrike_held_notes_or_play_inactive_wheels() {
        let (l, mut h) = load(TRACK_COUNT);
        h.run(&l, Command::Play);
        h.tick_to(&l, 0.2);
        assert!(h
            .events
            .iter()
            .any(|e| matches!(e, Effect::NoteOn { midi: 60., .. })));
        h.events.clear();
        assert!(matches!(
            h.run(&l, keep(0, true, controls(0.7))),
            Response::Indexes(Some(_))
        ));
        assert!(!h
            .events
            .iter()
            .any(|e| matches!(e, Effect::NoteOn { .. } | Effect::NoteOff { .. })));
        h.tick_to(&l, 1.0);
        assert!(!h
            .events
            .iter()
            .any(|e| matches!(e, Effect::NoteOn { midi: 73., .. })));
        let mut wheels = [None; TRACK_COUNT];
        l.wheels_at(1., 120., &mut wheels);
        assert_eq!(wheels[0], None);
        let group = h.document(&l).unwrap().layers[0].group.unwrap();
        assert!(h.ok(&l, Command::ChooseTake(group, 2.)));
        l.wheels_at(1., 120., &mut wheels);
        assert_eq!(wheels[0].unwrap().bend, 9000);
        h.run(&l, Command::Stop(String::new()));
    }

    #[test]
    fn recall_alternative_refuses_competing_layers_or_mismatched_settings() {
        let (l, mut h) = load(TRACK_COUNT);
        let before = h.document(&l).unwrap();
        let eligible = |doc: &Document| {
            doc.can_keep_alternative(0, &InstrumentId::from(REED), controls(0.7).as_ref())
        };
        assert!(eligible(&before));
        for case in 0..6 {
            let mut doc = before.clone();
            match case {
                0 => doc.muted[0] = true,
                1 => doc.quantize[0] = 0.25,
                2 => {
                    doc.layers.pop();
                } // compatible empty MIDI track
                3 => doc.layers.push(doc.layers[0].clone()),
                4 => doc.kinds[0] = TrackKind::Audio,
                _ => doc.instruments[0] = Some(InstrumentId::from("note-piano")),
            }
            assert!(!eligible(&doc), "case {case}");
        }
        assert!(matches!(
            h.run(&l, keep(0, true, controls(0.7))),
            Response::Indexes(Some(_))
        ));
        let mut doc = h.document(&l).unwrap();
        let group = doc.layers[0].group;
        doc.layers[1].group = group;
        assert!(!eligible(&doc), "a group cannot cross tracks");
        doc.layers[1].group = None;
        doc.layers[0].take = Some(2.);
        assert!(!eligible(&doc), "two takes cannot share an id");
        doc.layers[0].take = Some(1.);
        doc.layers[0].active = Some(false);
        assert!(!eligible(&doc), "no active original");
    }
}
