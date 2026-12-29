use super::{
    json, song_control, transport, Command, Op, Response, Result, Value, WebControl,
    START_TEMPO, TRACK_COUNT,
};
use crate::loop_format::{self, SongSound};

// These properties are owned by the looper. An edit can remove one (the last
// rack unit, for instance); an old copy must never put it back on save.
const ARRANGEMENT: &[&str] = &[
    "version",
    "length",
    "endSet",
    "cycle",
    "layers",
    "muted",
    "soloed",
    "quantize",
    "quantizeStrength",
    "instruments",
    "kinds",
    "sound",
    "drums",
    "tracks",
    "names",
    "racks",
];

impl WebControl {
    pub fn open_song(&mut self, source: Value) -> Result<()> {
        if self.in_pass() {
            return Err("Stop recording before opening a song.".into());
        }
        let data = loop_format::sanitize_audio(&source, TRACK_COUNT)
            .ok_or("This song has an invalid or unsupported format.")?;
        let bpm = match source.get("bpm") {
            Some(value) => value
                .as_f64()
                .filter(|v| (transport::TEMPO_MIN..=transport::TEMPO_MAX).contains(v))
                .ok_or("This song has an invalid tempo.")?,
            None => START_TEMPO,
        };
        if source.get("mix").is_some_and(|value| !value.is_object()) {
            return Err("This song has an invalid mix.".into());
        }
        if source.get("tracks").is_some_and(|v| {
            !v.as_f64()
                .is_some_and(|n| n.fract() == 0. && (1.0..=TRACK_COUNT as f64).contains(&n))
        }) {
            return Err(format!(
                "This version of NOTE supports up to {TRACK_COUNT} tracks."
            ));
        }
        // The desktop's reader can repair malformed parts. When exchanging
        // current files, refuse a section this build would silently discard.
        // All file checks precede the load, which stops playing and clears undo.
        if source["version"]
            .as_f64()
            .is_some_and(|v| v >= f64::from(loop_format::MOVES_VERSION - 1))
        {
            let normalized = serde_json::to_value(&data).map_err(|e| e.to_string())?;
            for &key in &["sound", "racks", "drums", "layers", "instruments"] {
                if let Some(path) = unread_field(&source[key], &normalized[key]) {
                    return Err(format!(
                        "This song uses an unsupported field in {key}{path}."
                    ));
                }
            }
        }
        let document = data.into();
        if !matches!(
            self.run_loop(Command::Load(document, String::new()))?,
            Response::Bool(true)
        ) {
            return Err("This song could not be opened.".into());
        }
        self.interrupt_recall(true);
        self.audition_off();
        self.tempo = bpm;
        self.places = Default::default();
        self.follow_track_moves();
        self.refresh_loop()?;
        // Selecting through the instrument menu would assign the outgoing
        // song's instrument to other tracks with no explicit assignment.
        self.selection = self
            .track_instruments()
            .get(self.armed())
            .and_then(Option::as_deref)
            .unwrap_or("note-piano") // Preserve the sound of older files without an instrument.
            .to_owned();
        self.follow_mutes(false);
        self.follow_drums();
        self.refresh_click()?;
        self.mixer.load_json(&source["mix"]["mixer"]);
        self.ops.push(Op::Strips {
            strips: self.mixer.strips().to_vec(),
        });
        let Value::Object(mut properties) = source else {
            unreachable!()
        };
        for key in ARRANGEMENT {
            properties.remove(*key);
        }
        self.song_properties = properties;
        Ok(())
    }

    pub fn save_song(&mut self, saved_at: Option<u64>) -> Result<Value> {
        if self.in_pass() {
            return Err("Stop recording before saving a song.".into());
        }
        let document = self
            .song_document()?
            .ok_or("Record something before saving a song.")?;
        let mut value = serde_json::to_value(song_control::public_document(&document)?)
            .map_err(|e| e.to_string())?;
        value
            .as_object_mut()
            .unwrap()
            .extend(self.song_properties.clone());
        // Only a song with movement says 9, so an older NOTE still opens the rest.
        let moves = document.layers.iter().any(|l| !l.moves.is_empty());
        value["version"] = json!(if moves {
            loop_format::MOVES_VERSION
        } else {
            loop_format::MOVES_VERSION - 1
        });
        value["bpm"] = json!(self.tempo);
        if let Some(time) = saved_at {
            value["savedAt"] = json!(time);
        }
        let mixer = self.mixer.merge_json(value["mix"]["mixer"].take());
        value["mix"]["mixer"] = mixer;
        Ok(value)
    }

    pub fn set_song_sound(&mut self, value: Value) -> Result<()> {
        let sound = if value.is_null() {
            None
        } else {
            let parsed: SongSound = serde_json::from_value(value.clone())
                .map_err(|_| "These song sound settings are invalid.")?;
            if parsed.is_empty() {
                None
            } else {
                Some(
                    SongSound::read(&value, TRACK_COUNT)
                        .ok_or("These song sound settings are invalid.")?,
                )
            }
        };
        self.loop_command(Command::SetSound(sound))?;
        Ok(())
    }
}

// Nonempty data missing from the typed document, including lost array
// members. The shared writer omits default false/null and empty collections.
fn unread_field(source: &Value, normalized: &Value) -> Option<String> {
    match source {
        Value::Object(map) => map.iter().find_map(|(key, value)| {
            if key == "on" && value == &Value::Bool(true) && normalized.get(key).is_none() {
                // Enabled rack units and drum steps can omit their default.
                return None;
            }
            unread_field(value, &normalized[key]).map(|sub| format!(".{key}{sub}"))
        }),
        Value::Array(items) => items.iter().enumerate().find_map(|(i, value)| {
            unread_field(value, &normalized[i]).map(|sub| format!("[{i}]{sub}"))
        }),
        Value::Null | Value::Bool(false) => None,
        _ => normalized.is_null().then(String::new),
    }
}
