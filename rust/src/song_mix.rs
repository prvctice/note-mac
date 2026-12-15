//! A song's mix: what it sounds like beyond its music. The mixer, the
//! sound controls and the song room (`sound`), each instrument's own sound
//! (`sounds`), the organ, and the scene the page shows. It is stored in
//! the saved song beside `bpm`, not inside the undoable document (a fader
//! move is not an undo step):
//!
//! ```json
//! "mix": {
//!   "mixer":  {"track0": {"level": -3, "pan": 0.1, …}, …, "master": {…}},
//!   "sound":  {"attackMs": 16, "releaseMs": 700, "brightness": 8500, "volume": 0.85, "reverb": 0.35},
//!   "sounds": {"rhodes": {"attackMs": 4, "releaseMs": 900, "brightness": 6000, "reverb": 0.2}},
//!   "organ":  {"registration": "jazz", "chorus": "warm", "rotary": "slow"},
//!   "scene":  {…}
//! }
//! ```
//!
//! Each part uses the units and keys of the preferences file
//! (`settings.json`), and is read the same forgiving way: a control that is
//! missing or cannot be used keeps the session's, alone. The scene is the
//! page's to define: here it is only checked to be an object within
//! [`MAX_SCENE_BYTES`]. A song without `mix` (every song saved before it
//! existed) plays with the session's mix, as it always has. Older builds
//! ignore the field, so the song's format version does not change.
use crate::mixer::MixerState;
use crate::music_settings::{read_sound, write_sound, MusicSettings, Organ, Sound};
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// The largest scene a song keeps (its JSON, in bytes).
pub const MAX_SCENE_BYTES: usize = 64 * 1024;

#[derive(Clone, Debug, PartialEq)]
pub struct SongMix {
    pub mixer: MixerState,
    pub sound: Sound,
    pub sounds: BTreeMap<String, Sound>,
    pub organ: Organ,
    /// The page's scene snapshot, as it gave it (`None`: the scene the
    /// session shows).
    pub scene: Option<Value>,
}

/// `value` as a scene a song may keep: an object within the cap.
pub fn scene(value: &Value) -> Option<Value> {
    let bytes = serde_json::to_vec(value).ok()?;
    (value.is_object() && bytes.len() <= MAX_SCENE_BYTES).then(|| value.clone())
}

impl SongMix {
    /// The mix `settings` hold, with the page's `scene`.
    pub fn of(settings: &MusicSettings, scene: Option<Value>) -> Self {
        Self {
            mixer: settings.mixer.clone(),
            sound: settings.sound,
            sounds: settings.sounds.clone(),
            organ: settings.organ.clone(),
            scene: scene.as_ref().and_then(self::scene),
        }
    }
    /// The mix as a song stores it.
    pub fn to_value(&self) -> Value {
        let mut sound = json!({});
        write_sound(&mut sound, self.sound, true);
        let mut sounds = json!({});
        for (id, s) in &self.sounds {
            sounds[id] = json!({});
            write_sound(&mut sounds[id], *s, false);
        }
        let mut value = json!({
            "mixer": self.mixer.merge_json(json!({})),
            "sound": sound,
            "sounds": sounds,
            "organ": {
                "registration": self.organ.registration,
                "chorus": self.organ.chorus,
                "rotary": self.organ.rotary,
            },
        });
        if let Some(scene) = &self.scene {
            value["scene"] = scene.clone();
        }
        value
    }
    /// A song's stored `mix` over `session` (what a part it lacks, or
    /// cannot use, keeps). `None`: the song has no mix (or not an object):
    /// it plays with the session's.
    pub fn read(value: &Value, session: &MusicSettings) -> Option<Self> {
        Self::read_for(value, session, |_| false)
    }
    /// Read a song with its assigned suite or personal instruments. Their
    /// stashes belong to this song, outside the built-in preference catalog.
    pub fn read_for(value: &Value, session: &MusicSettings, owns: impl Fn(&str) -> bool) -> Option<Self> {
        if !value.is_object() {
            return None;
        }
        let organ = &value["organ"];
        let mut organ_keys = json!({});
        for (key, stored) in [
            ("organRegistration", "registration"),
            ("organChorus", "chorus"),
            ("rotary", "rotary"),
        ] {
            if let Some(v) = organ.get(stored) {
                organ_keys[key] = v.clone();
            }
        }
        // The preferences' own reader, on the keys it knows them by.
        let mut keys = organ_keys;
        if value["sounds"].is_object() {
            keys["instrumentSounds"] = value["sounds"].clone();
        }
        let mut defaulted = Vec::new();
        let sound = read_sound(&value["sound"], session.sound, true, &mut defaulted);
        let read = MusicSettings::read(&keys, session).ok()?;
        let mut mixer = session.mixer.clone();
        if value["mixer"].is_object() {
            mixer.load_json(&value["mixer"]);
        }
        let mut mix = Self {
            mixer,
            sound,
            sounds: read.sounds,
            organ: read.organ,
            scene: scene(&value["scene"]),
        };
        if !mix.apply(session).valid() {
            return None;
        }
        if let Some(sounds) = value["sounds"].as_object() {
            for (id, entry) in sounds {
                if crate::instrument_catalog::by_id(id).is_some() || !owns(id) || !entry.is_object() {
                    continue;
                }
                // Volume belongs to the whole song. An instrument only supplies
                // its envelope, brightness and reverb.
                let stash = read_sound(entry, sound, false, &mut defaulted);
                mix.sounds.insert(id.clone(), stash);
            }
        }
        Some(mix)
    }
    /// The settings for playing this song, including its own instrument stashes.
    pub fn apply(&self, settings: &MusicSettings) -> MusicSettings {
        MusicSettings {
            mixer: self.mixer.clone(),
            sound: self.sound,
            sounds: self.sounds.clone(),
            organ: self.organ.clone(),
            ..settings.clone()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mixer::{Patch, Shape};

    fn session() -> MusicSettings {
        MusicSettings {
            instrument: "glass".into(),
            bpm: 100.0,
            count_in: 1,
            metronome_volume: crate::music_settings::DEFAULT_METRONOME_VOLUME,
            accompaniment_volume: 1.5,
            sound: Sound {
                attack: 0.016,
                release: 0.7,
                brightness: 1.0,
                volume: 0.85,
                reverb: 0.35,
            },
            sounds: BTreeMap::new(),
            organ: Organ::default(),
            mixer: MixerState::new(Shape::new(crate::config::TRACK_COUNT as u32)),
            loop_playback: true,
        }
    }
    fn song_settings() -> MusicSettings {
        let mut s = session();
        s.mixer
            .set(
                "track0",
                &Patch {
                    level: Some(-9.0),
                    pan: None,
                    low: None,
                    mid: None,
                    high: None,
                },
            )
            .unwrap();
        s.sound.reverb = 0.8;
        s.sounds.insert(
            "rhodes".into(),
            Sound {
                reverb: 0.1,
                ..s.sound
            },
        );
        s.organ.registration = "jazz".into();
        s
    }

    #[test]
    fn a_mix_round_trips_through_its_stored_form() {
        let scene = json!({"scene": "constellation", "light": 0.4});
        let mix = SongMix::of(&song_settings(), Some(scene.clone()));
        let stored = mix.to_value();
        let text = serde_json::to_string(&stored).unwrap();
        let read = SongMix::read(&serde_json::from_str(&text).unwrap(), &session()).unwrap();
        assert_eq!(read, mix);
        assert_eq!(read.scene, Some(scene));
        let applied = read.apply(&session());
        assert_eq!(applied.mixer.get("track0").unwrap().level, -9.0);
        assert_eq!(
            (applied.sound.reverb, applied.organ.registration.as_str()),
            (0.8, "jazz")
        );
        assert_eq!(applied.sounds["rhodes"].reverb, 0.1);
        assert_eq!(
            (applied.instrument.as_str(), applied.bpm),
            ("glass", 100.0),
            "the rest is the session's"
        );
    }

    #[test]
    fn a_song_without_a_mix_has_none_and_a_bad_part_keeps_the_sessions() {
        for absent in [Value::Null, json!(3), json!("mix")] {
            assert_eq!(SongMix::read(&absent, &session()), None);
        }
        let mut stored = SongMix::of(&song_settings(), None).to_value();
        stored["sound"]["reverb"] = json!(7);
        stored["organ"]["chorus"] = json!("loud");
        stored["sounds"]["not-an-instrument"] = json!({"reverb": 0.3});
        stored.as_object_mut().unwrap().remove("mixer");
        let read = SongMix::read(&stored, &session()).unwrap();
        assert_eq!(read.sound.reverb, 0.35, "the session's room");
        assert_eq!(read.sound.volume, 0.85);
        assert_eq!(read.organ.chorus, "off");
        assert_eq!(read.organ.registration, "jazz");
        assert!(!read.sounds.contains_key("not-an-instrument"));
        assert_eq!(read.mixer, session().mixer, "the session's mixer");
    }

    #[test]
    fn the_scene_is_an_object_within_its_cap() {
        assert_eq!(scene(&json!(["not", "an", "object"])), None);
        let big = json!({"pixels": "x".repeat(MAX_SCENE_BYTES)});
        assert_eq!(scene(&big), None);
        let mut stored = SongMix::of(&session(), None).to_value();
        stored["scene"] = big;
        assert_eq!(
            SongMix::read(&stored, &session()).unwrap().scene,
            None,
            "the rest of the mix stays"
        );
    }
}
