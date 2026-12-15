//! Portable musical-preference projection using the existing settings keys.
//! Platforms retain file/object services. Unknown settings and unused instrument
//! fields survive projection so a partial host cannot erase another capability.
use crate::{instrument_catalog, settings, transport};
use serde_json::{json, Value};
use std::collections::BTreeMap;

pub const ORGAN_REGISTRATIONS: [(&str, &str); 4] = [
    ("original", "Original"),
    ("jazz", "Jazz"),
    ("gospel", "Gospel"),
    ("mellow", "Mellow"),
];
pub const ORGAN_CHORUSES: [(&str, &str); 3] = [("off", "Off"), ("warm", "Warm"), ("wide", "Wide")];
pub const ORGAN_SPEEDS: [(&str, &str); 3] =
    [("still", "Still"), ("slow", "Slow"), ("fast", "Fast")];
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Organ {
    pub registration: String,
    pub chorus: String,
    pub rotary: String,
}
impl Default for Organ {
    fn default() -> Self {
        Self {
            registration: "original".into(),
            chorus: "off".into(),
            rotary: "slow".into(),
        }
    }
}
impl Organ {
    pub fn valid(&self) -> bool {
        ORGAN_REGISTRATIONS.iter().any(|c| c.0 == self.registration)
            && ORGAN_CHORUSES.iter().any(|c| c.0 == self.chorus)
            && ORGAN_SPEEDS.iter().any(|c| c.0 == self.rotary)
    }
    fn read(value: &Value, mut out: Self) -> Self {
        for (key, field, choices, fallback) in [
            (
                "organRegistration",
                &mut out.registration,
                ORGAN_REGISTRATIONS.as_slice(),
                "original",
            ),
            (
                "organChorus",
                &mut out.chorus,
                ORGAN_CHORUSES.as_slice(),
                "off",
            ),
            ("rotary", &mut out.rotary, ORGAN_SPEEDS.as_slice(), "slow"),
        ] {
            if let Some(value) = value.get(key) {
                *field = value
                    .as_str()
                    .filter(|v| choices.iter().any(|c| c.0 == *v))
                    .unwrap_or(fallback)
                    .into();
            }
        }
        out
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sound {
    pub attack: f64,
    pub release: f64,
    pub brightness: f64,
    pub volume: f64,
    pub reverb: f64,
}
impl Sound {
    /// The admitted range of each control (attack, release, brightness,
    /// reverb, volume).
    const ATTACK: (f64, f64) = (0.001, 2.0);
    const RELEASE: (f64, f64) = (0.05, 3.0);
    const BRIGHTNESS: (f64, f64) = (1500.0 / 8500.0, 14000.0 / 8500.0);
    const UNIT: (f64, f64) = (0.0, 1.0);
    /// The admitted controls in the existing native instrument host. Units are
    /// seconds, brightness relative to 8500 Hz, a linear monitor volume, and room mix.
    pub fn valid(self) -> bool {
        let within = |v: f64, (low, high): (f64, f64)| v.is_finite() && (low..=high).contains(&v);
        within(self.attack, Self::ATTACK)
            && within(self.release, Self::RELEASE)
            && within(self.brightness, Self::BRIGHTNESS)
            && within(self.reverb, Self::UNIT)
            && within(self.volume, Self::UNIT)
    }
    /// The nearest admitted sound (a non-finite control takes its range's
    /// low end): what an instrument definition's own starting sound becomes
    /// as a setting, so the preferences always admit the current sound.
    pub fn admitted(self) -> Self {
        let near = |v: f64, (low, high): (f64, f64)| {
            if v.is_finite() {
                v.clamp(low, high)
            } else {
                low
            }
        };
        Self {
            attack: near(self.attack, Self::ATTACK),
            release: near(self.release, Self::RELEASE),
            brightness: near(self.brightness, Self::BRIGHTNESS),
            reverb: near(self.reverb, Self::UNIT),
            volume: near(self.volume, Self::UNIT),
        }
    }
}
/// Percentage of the original click level, independent of the song mix.
pub const DEFAULT_METRONOME_VOLUME: u8 = 25;

#[derive(Clone, Debug, PartialEq)]
pub struct MusicSettings {
    pub instrument: String,
    pub bpm: f64,
    pub count_in: u8,
    pub metronome_volume: u8,
    pub accompaniment_volume: f64,
    pub sound: Sound,
    pub sounds: BTreeMap<String, Sound>,
    pub organ: Organ,
    pub mixer: crate::mixer::MixerState,
    /// Loop playback on (the looper repeats its loop) or off: the desktop
    /// engine's, saved as `loopPlayback` (absent in older preferences: on, as
    /// the looper starts).
    pub loop_playback: bool,
}
/// A forgiving read: the settings, and the preferences (in words) that went
/// back to their defaults because what was saved could not be used.
#[derive(Clone, Debug, PartialEq)]
pub struct Read {
    pub settings: MusicSettings,
    pub defaulted: Vec<&'static str>,
}
impl Read {
    /// What the voice says once, in plain words (None: nothing went back).
    pub fn notice(&self) -> Option<String> {
        let list = &self.defaulted;
        let words = match list.len() {
            0 => return None,
            1 => list[0].to_owned(),
            n => format!("{} and {}", list[..n - 1].join(", "), list[n - 1]),
        };
        let plural = list.len() > 1;
        Some(format!(
            "Your saved {words} could not be read, so {} went back to {} default{}.",
            if plural { "they" } else { "it" },
            if plural { "their" } else { "its" },
            if plural { "s" } else { "" }
        ))
    }
}
impl MusicSettings {
    pub fn valid(&self) -> bool {
        instrument_catalog::by_id(&self.instrument).is_some()
            && self.bpm.is_finite()
            && (transport::TEMPO_MIN..=transport::TEMPO_MAX).contains(&self.bpm)
            && settings::valid_count_in(self.count_in as f64)
            && self.metronome_volume <= 100
            && self.accompaniment_volume.is_finite()
            && (0.0..=3.0).contains(&self.accompaniment_volume)
            && self.sound.valid()
            && self.organ.valid()
            && self
                .sounds
                .iter()
                .all(|(id, s)| instrument_catalog::by_id(id).is_some() && s.valid())
    }
    /// This is the musical subset of a current settings document, not the scene
    /// migration pipeline. Unsupported future schema versions are never rewritten.
    /// One field that is missing, of the wrong type or out of range keeps its
    /// default on its own (the others are kept): see [`MusicSettings::read_with`].
    pub fn read(value: &Value, defaults: &Self) -> Result<Self, String> {
        Self::read_with(value, defaults, &|_| None).map(|read| read.settings)
    }
    /// [`MusicSettings::read`], with `known` naming the built-in an instrument
    /// id the built-in catalog does not know stands for (a stock-suite id: its
    /// built-in), and saying which preferences went back to their defaults.
    /// Only a document that is not an object, or is from a newer (or an
    /// unreadable) schema, is an error.
    pub fn read_with(value: &Value, defaults: &Self, known: &dyn Fn(&str) -> Option<String>) -> Result<Read, String> {
        if !value.is_object() {
            return Err("Saved preferences must be an object.".into());
        }
        if let Some(version) = value.get("schemaVersion") {
            let version = version
                .as_u64()
                .ok_or("Invalid preferences schema version.")?;
            if version > settings::schema_version() as u64 {
                return Err("Preferences were saved by a newer application.".into());
            }
        }
        let mut out = defaults.clone();
        let mut defaulted: Vec<&'static str> = Vec::new();
        if let Some(id) = value.get("instrument") {
            match id.as_str() {
                Some(id) if instrument_catalog::by_id(id).is_some() => out.instrument = id.into(),
                Some(id) => match known(id).filter(|b| instrument_catalog::by_id(b).is_some()) {
                    Some(builtin) => out.instrument = builtin,
                    None => defaulted.push("instrument"),
                },
                None => defaulted.push("instrument"),
            }
        }
        if let Some(bpm) = value.get("bpm") {
            match bpm.as_f64().filter(|b| b.is_finite() && (transport::TEMPO_MIN..=transport::TEMPO_MAX).contains(b)) {
                Some(bpm) => out.bpm = bpm,
                None => defaulted.push("tempo"),
            }
        }
        if let Some(bars) = value.get("countIn") {
            out.count_in = bars
                .as_f64()
                .filter(|n| settings::valid_count_in(*n))
                .unwrap_or(1.0) as u8;
        }
        if let Some(volume) = value.get("metronomeVolume") {
            match volume.as_f64().filter(|n| n.fract() == 0.0 && (0.0..=100.0).contains(n)) {
                Some(n) => out.metronome_volume = n as u8,
                None => defaulted.push("metronome volume"),
            }
        }
        if let Some(value) = value.get("accompanimentVolume") {
            let volume = value
                .as_f64()
                .filter(|n| n.is_finite())
                .unwrap_or(1.5)
                .clamp(0.0, 3.0);
            out.accompaniment_volume = if volume == 0.0 { 0.0 } else { volume };
        }
        if let Some(on) = value.get("loopPlayback") {
            out.loop_playback = on.as_bool().unwrap_or(true);
        }
        out.mixer.load_json(&value["mixer"]);
        out.sound = read_sound(value, out.sound, true, &mut defaulted);
        out.organ = Organ::read(value, out.organ);
        if let Some(record) = instrument_catalog::by_id(&out.instrument) {
            out.sound.attack = record.attack_ms(out.sound.attack * 1000.0) / 1000.0;
        }
        if let Some(sounds) = value.get("instrumentSounds") {
            match sounds.as_object() {
                None => defaulted.push("instrument sounds"),
                Some(sounds) => {
                    for (id, value) in sounds {
                        if instrument_catalog::by_id(id).is_none() {
                            continue;
                        }
                        let fallback = out.sounds.get(id).copied().unwrap_or(out.sound);
                        let mut own = Vec::new();
                        let sound = read_sound(value, fallback, false, &mut own);
                        out.sounds.insert(id.clone(), sound);
                        if !own.is_empty() && !defaulted.contains(&"instrument sounds") {
                            defaulted.push("instrument sounds");
                        }
                    }
                }
            }
        }
        // Whatever still falls outside (a default that does not itself admit,
        // say): back to the defaults' admitted sound.
        if !out.valid() {
            out.sound = out.sound.admitted();
            out.sounds.retain(|id, s| instrument_catalog::by_id(id).is_some() && s.valid());
            if !out.valid() {
                return Err("Saved musical preferences are outside the supported controls.".into());
            }
        }
        defaulted.dedup();
        Ok(Read { settings: out, defaulted })
    }
    /// Preserve unknown keys, unknown voices and each voice's unused controls.
    /// Only fields represented by this musical snapshot are replaced.
    pub fn merge(&self, mut value: Value) -> Result<Value, String> {
        if !self.valid() {
            return Err("Invalid musical preferences snapshot.".into());
        }
        if !value.is_object() {
            value = json!({});
        }
        value["schemaVersion"] = json!(settings::schema_version());
        value["instrument"] = json!(self.instrument);
        value["bpm"] = json!(self.bpm);
        value["countIn"] = json!(self.count_in);
        value["metronomeVolume"] = json!(self.metronome_volume);
        value["accompanimentVolume"] = json!(self.accompaniment_volume);
        // The shared schema resets the click at session startup. It is never an
        // automatic speaker-enable setting in the native host.
        value["metronomeOn"] = json!(false);
        value["loopPlayback"] = json!(self.loop_playback);
        value["organRegistration"] = json!(self.organ.registration);
        value["organChorus"] = json!(self.organ.chorus);
        value["rotary"] = json!(self.organ.rotary);
        value["mixer"] = self.mixer.merge_json(value["mixer"].take());
        write_sound(&mut value, self.sound, true);
        if !value["instrumentSounds"].is_object() {
            value["instrumentSounds"] = json!({});
        }
        for (id, sound) in &self.sounds {
            if !value["instrumentSounds"][id].is_object() {
                value["instrumentSounds"][id] = json!({});
            }
            write_sound(&mut value["instrumentSounds"][id], *sound, false);
        }
        Ok(value)
    }
}
/// A sound's controls: each one missing, of the wrong type or out of its
/// range keeps `sound`'s (its name goes in `defaulted`).
pub(crate) fn read_sound(value: &Value, mut sound: Sound, global: bool, defaulted: &mut Vec<&'static str>) -> Sound {
    if !value.is_object() {
        defaulted.push("sound");
        return sound;
    }
    let within = |v: f64, (low, high): (f64, f64)| v.is_finite() && (low..=high).contains(&v);
    for (key, word, target, scale, range) in [
        ("attackMs", "attack", &mut sound.attack, 1000.0, Sound::ATTACK),
        ("releaseMs", "release", &mut sound.release, 1000.0, Sound::RELEASE),
        ("brightness", "brightness", &mut sound.brightness, 8500.0, Sound::BRIGHTNESS),
        ("reverb", "room", &mut sound.reverb, 1.0, Sound::UNIT),
    ] {
        if let Some(v) = value.get(key) {
            match v.as_f64().map(|v| v / scale).filter(|v| within(*v, range)) {
                Some(v) => *target = v,
                None => defaulted.push(word),
            }
        }
    }
    if global {
        if let Some(v) = value.get("volume") {
            match v.as_f64().filter(|v| within(*v, Sound::UNIT)) {
                Some(v) => sound.volume = v,
                None => defaulted.push("level"),
            }
        }
    }
    sound
}
pub(crate) fn write_sound(value: &mut Value, sound: Sound, global: bool) {
    value["attackMs"] = json!(sound.attack * 1000.0);
    value["releaseMs"] = json!(sound.release * 1000.0);
    value["brightness"] = json!(sound.brightness * 8500.0);
    value["reverb"] = json!(sound.reverb);
    if global {
        value["volume"] = json!(sound.volume);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn defaults() -> MusicSettings {
        MusicSettings {
            instrument: "glass".into(),
            bpm: 100.0,
            count_in: 1,
            metronome_volume: DEFAULT_METRONOME_VOLUME,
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
            mixer: crate::mixer::MixerState::new(crate::mixer::Shape::new(
                crate::config::TRACK_COUNT as u32,
            )),
            loop_playback: true,
        }
    }
    /// Preferences saved by the two-track app (strips track0, track1 and
    /// master) read into the four-track mixer: those strips as saved, the
    /// later tracks' at their defaults, and they save back with every strip.
    #[test]
    fn two_strip_mixer_preferences_read_into_every_track() {
        let saved = json!({"instrument": "glass", "bpm": 120, "mixer": {
            "track0": {"level": -4.5, "pan": -0.05, "low": 0.0, "mid": 0.0, "high": -1.5},
            "track1": {"level": -3.2, "pan": 0.17, "low": -1.0, "mid": 0.0, "high": 0.0},
            "master": {"level": 3.1, "low": 1.5, "mid": -1.5, "high": -1.5}
        }});
        let read = MusicSettings::read(&saved, &defaults()).unwrap();
        assert_eq!(read.mixer.shape().tracks as usize, crate::config::TRACK_COUNT);
        let strip = |name: &str| read.mixer.get(name).unwrap();
        assert_eq!((strip("track0").level, strip("track0").pan), (-4.5, Some(-0.05)));
        assert_eq!((strip("track1").level, strip("track1").low), (-3.2, -1.0));
        assert_eq!(strip("master").level, 3.1);
        let fresh = defaults();
        for name in ["track2", "track3"] {
            assert_eq!(strip(name), fresh.mixer.get(name).unwrap(), "{name} at its default");
        }
        let again = read.merge(json!({})).unwrap();
        assert_eq!(again["mixer"]["track1"]["level"], json!(-3.2));
        assert!(again["mixer"]["track3"].is_object());
    }
    /// Loop playback is saved and read back; preferences saved before it
    /// existed read as on.
    #[test]
    fn loop_playback_roundtrips_and_older_preferences_read_on() {
        let mut off = defaults();
        off.loop_playback = false;
        let saved = off.merge(json!({})).unwrap();
        assert_eq!(saved["loopPlayback"], json!(false));
        assert!(!MusicSettings::read(&saved, &defaults()).unwrap().loop_playback);
        let older = json!({"instrument":"glass","bpm":120});
        assert!(MusicSettings::read(&older, &off).unwrap().loop_playback == off.loop_playback);
        assert!(MusicSettings::read(&older, &defaults()).unwrap().loop_playback);
    }
    #[test]
    fn organ_choices_roundtrip_existing_keys_and_invalid_values_use_schema_defaults() {
        for (registration, _) in ORGAN_REGISTRATIONS {
            for (chorus, _) in ORGAN_CHORUSES {
                for (rotary, _) in ORGAN_SPEEDS {
                    let saved = json!({"organRegistration":registration,"organChorus":chorus,"rotary":rotary,"future":{"keep":true}});
                    let parsed = MusicSettings::read(&saved, &defaults()).unwrap();
                    assert_eq!(
                        parsed.organ,
                        Organ {
                            registration: registration.into(),
                            chorus: chorus.into(),
                            rotary: rotary.into()
                        }
                    );
                    let merged = parsed.merge(saved.clone()).unwrap();
                    for key in ["organRegistration", "organChorus", "rotary", "future"] {
                        assert_eq!(merged[key], saved[key]);
                    }
                }
            }
        }
        let mut fallback = defaults();
        fallback.organ = Organ {
            registration: "jazz".into(),
            chorus: "wide".into(),
            rotary: "fast".into(),
        };
        assert_eq!(
            MusicSettings::read(&json!({}), &fallback).unwrap().organ,
            fallback.organ
        );
        for invalid in [json!("unknown"), json!(null), json!(1)] {
            let parsed = MusicSettings::read(
                &json!({"organRegistration":invalid,"organChorus":invalid,"rotary":invalid}),
                &fallback,
            )
            .unwrap();
            assert_eq!(parsed.organ, Organ::default());
        }
    }
    #[test]
    fn projection_uses_existing_units_and_preserves_unrepresented_settings() {
        let base = json!({"schemaVersion":5,"countIn":2,"bpm":145,"instrument":"rhodes","attackMs":32,"releaseMs":1200,
            "brightness":4250,"volume":0.4,"reverb":0.6,"worlds":{"paper":{"grain":0.8}},
            "instrumentSounds":{"glass":{"attackMs":16,"releaseMs":900,"brightness":5000,"reverb":0.5},"future-voice":{"mode":"keep"}}});
        let mut settings = MusicSettings::read(&base, &defaults()).unwrap();
        assert_eq!(
            settings.sound,
            Sound {
                attack: 0.032,
                release: 1.2,
                brightness: 0.5,
                volume: 0.4,
                reverb: 0.6
            }
        );
        settings.count_in = 0;
        settings.sound.release = 1.8;
        let merged = settings.merge(base.clone()).unwrap();
        assert_eq!(merged["releaseMs"], 1800.0);
        assert_eq!(merged["countIn"], 0);
        for field in ["reverb", "worlds"] {
            assert_eq!(merged[field], base[field]);
        }
        assert_eq!(merged["instrumentSounds"]["glass"]["reverb"], 0.5);
        assert_eq!(
            merged["instrumentSounds"]["future-voice"],
            base["instrumentSounds"]["future-voice"]
        );
        assert_eq!(MusicSettings::read(&merged, &defaults()).unwrap(), settings);
    }
    #[test]
    fn metronome_volume_accepts_only_whole_percentages_and_roundtrips_mute() {
        let old = MusicSettings::read(&json!({}), &defaults()).unwrap();
        assert_eq!(old.metronome_volume, 25);
        for percent in [0, 1, 37, 100] {
            let saved = json!({"metronomeVolume":percent,"volume":0.2});
            let parsed = MusicSettings::read(&saved, &defaults()).unwrap();
            assert_eq!(parsed.metronome_volume, percent);
            assert_eq!(parsed.sound.volume, 0.2);
            assert_eq!(parsed.merge(saved).unwrap()["metronomeVolume"], percent);
        }
        for bad in [json!(-1), json!(101), json!(0.5), json!("75"), Value::Null] {
            let parsed = MusicSettings::read(&json!({"metronomeVolume":bad}), &defaults()).unwrap();
            assert_eq!(parsed.metronome_volume, DEFAULT_METRONOME_VOLUME);
        }
    }
    #[test]
    fn room_monitor_and_backing_use_their_existing_independent_keys() {
        let saved = json!({"volume":0.2,"reverb":0.7,"accompanimentVolume":0.6,
            "instrumentSounds":{"glass":{"reverb":0.4}},"future":{"keep":true}});
        let parsed = MusicSettings::read(&saved, &defaults()).unwrap();
        assert_eq!(parsed.sound.volume, 0.2);
        assert_eq!(parsed.sound.reverb, 0.7);
        assert_eq!(parsed.accompaniment_volume, 0.6);
        assert_eq!(parsed.sounds["glass"].reverb, 0.4);
        let merged = parsed.merge(saved.clone()).unwrap();
        assert_eq!(merged["volume"], saved["volume"]);
        assert_eq!(merged["reverb"], saved["reverb"]);
        assert_eq!(merged["accompanimentVolume"], saved["accompanimentVolume"]);
        assert_eq!(merged["future"], saved["future"]);
        for (input, expected) in [
            (json!(-1), 0.0),
            (json!(9), 3.0),
            (json!(null), 1.5),
            (json!("0.4"), 1.5),
        ] {
            assert_eq!(
                MusicSettings::read(&json!({"accompanimentVolume":input}), &defaults())
                    .unwrap()
                    .accompaniment_volume,
                expected
            );
        }
    }
    #[test]
    fn invalid_count_in_matches_shared_load_rule_and_only_a_non_object_or_future_version_fails() {
        for count in [json!(-1), json!(3), json!(null), json!("2"), json!(1.5)] {
            assert_eq!(
                MusicSettings::read(&json!({"countIn":count}), &defaults())
                    .unwrap()
                    .count_in,
                1
            );
        }
        for bad in [json!([]), json!({"schemaVersion":6}), json!({"schemaVersion":"5"})] {
            assert!(MusicSettings::read(&bad, &defaults()).is_err(), "{bad}");
        }
    }
    /// One preference that cannot be used goes back to its default on its own;
    /// the others are kept, and the read says which went back.
    #[test]
    fn one_bad_field_falls_back_alone() {
        let kept = json!({"bpm":132,"countIn":2,"volume":0.4,"reverb":0.2});
        for (bad, word) in [
            (json!({"instrument":"unknown"}), "instrument"),
            (json!({"instrument":7}), "instrument"),
            (json!({"bpm":999}), "tempo"),
            (json!({"bpm":"fast"}), "tempo"),
            (json!({"releaseMs":-1}), "release"),
            (json!({"attackMs":"16"}), "attack"),
            (json!({"brightness":0}), "brightness"),
            (json!({"reverb":2}), "room"),
            (json!({"volume":2}), "level"),
            (json!({"instrumentSounds":{"glass":{"attackMs":"16"}}}), "instrument sounds"),
            (json!({"instrumentSounds":[]}), "instrument sounds"),
        ] {
            let mut doc = kept.clone();
            for (k, v) in bad.as_object().unwrap() {
                doc[k] = v.clone();
            }
            let read = MusicSettings::read_with(&doc, &defaults(), &|_| None).unwrap();
            assert_eq!(read.defaulted, vec![word], "{bad}");
            assert!(read.settings.valid());
            let s = &read.settings;
            if word != "tempo" {
                assert_eq!(s.bpm, 132.0, "{bad}: the tempo is kept");
            } else {
                assert_eq!(s.bpm, defaults().bpm);
            }
            assert_eq!(s.count_in, 2, "{bad}: the count-in is kept");
            if word != "level" {
                assert_eq!(s.sound.volume, 0.4, "{bad}");
            }
            if word != "room" {
                assert_eq!(s.sound.reverb, 0.2, "{bad}");
            }
            if word == "instrument" {
                assert_eq!(s.instrument, defaults().instrument);
            }
            assert!(read.notice().unwrap().contains(word), "{:?}", read.notice());
            // The strict-looking read is the same forgiving read.
            assert_eq!(MusicSettings::read(&doc, &defaults()).unwrap(), read.settings);
        }
        let none = MusicSettings::read_with(&kept, &defaults(), &|_| None).unwrap();
        assert_eq!((none.defaulted.len(), none.notice()), (0, None));
    }
    /// The settings.json a QA run of the packaged app was refused with (the
    /// stock suite's id, which the built-in catalog does not know): it reads,
    /// the stock instrument standing for its built-in, nothing defaulted; with
    /// no resolver the instrument alone goes back to its default.
    #[test]
    fn the_stock_suite_id_from_a_qa_run_reads() {
        let saved = json!({"schemaVersion": 5, "instrument": "note-electric-piano", "bpm": 100, "countIn": 0});
        let suite = |id: &str| (id == "note-electric-piano").then(|| "rhodes".to_owned());
        let read = MusicSettings::read_with(&saved, &defaults(), &suite).unwrap();
        assert_eq!((read.settings.instrument.as_str(), read.settings.bpm, read.settings.count_in), ("rhodes", 100.0, 0));
        assert!(read.defaulted.is_empty());
        let alone = MusicSettings::read_with(&saved, &defaults(), &|_| None).unwrap();
        assert_eq!(alone.defaulted, vec!["instrument"]);
        assert_eq!((alone.settings.instrument.as_str(), alone.settings.bpm, alone.settings.count_in), ("glass", 100.0, 0));
        assert_eq!(
            alone.notice().as_deref(),
            Some("Your saved instrument could not be read, so it went back to its default.")
        );
        // And it saves.
        assert!(read.settings.merge(saved.clone()).is_ok() && alone.settings.merge(saved).is_ok());
    }
}
