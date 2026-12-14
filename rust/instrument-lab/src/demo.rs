//! Demo renders for listening: every shipped character on a short phrase
//! that suits it (built-in piano and Rhodes, or the synthetic singer on an
//! audio track), the voice-and-piano recipe, and dry references. Each is
//! rendered through the app's renderer, normalized to -16 LUFS (or less,
//! when a peak would pass -1 dBTP), written as a 24-bit WAV and listed in
//! `index.md` and `index.json` with its words, description and key
//! measurements. Deterministic: the same build renders the same files.
use crate::render::Definition;
use crate::voice::{sung_line, Take};
use crate::{
    analysis, capture, render_phrase, render_song, track_sound, wav, Audio, Options, Phrase, Song,
    TrackAudio,
};
use note_instrument::chain::{character, compile_character, ApplyMode};
use note_instrument::{apply_character, bundled};
use serde_json::{json, Value};
use std::path::Path;

/// The loudness every demo is matched to.
pub const TARGET_LUFS: f64 = -16.0;
/// The highest true peak a normalized demo may reach.
pub const CEILING_DBTP: f64 = -1.0;

/// One rendered demo.
#[derive(Clone, Debug)]
pub struct Entry {
    pub file: String,
    pub title: String,
    /// What plays: "piano", "rhodes", "voice" or "voice + piano".
    pub source: String,
    /// The characters in it, attitude first.
    pub characters: Vec<String>,
    pub words: Vec<String>,
    pub description: String,
    /// Before normalization.
    pub rendered_lufs: f64,
    pub gain_db: f64,
    pub lufs: f64,
    pub true_peak_db: f64,
    pub crest_db: f64,
    pub loudness_range: Option<f64>,
    pub rt60: Option<f64>,
    /// The chains' bus cost (units of the 160 budget), summed.
    pub cost: u32,
}
impl Entry {
    pub fn to_json(&self) -> Value {
        let r = |x: f64| (x * 10.0).round() / 10.0;
        json!({
            "file": self.file,
            "title": self.title,
            "source": self.source,
            "characters": self.characters,
            "words": self.words,
            "description": self.description,
            "rendered_lufs": r(self.rendered_lufs),
            "gain_db": r(self.gain_db),
            "lufs": r(self.lufs),
            "true_peak_dbtp": r(self.true_peak_db),
            "crest_db": r(self.crest_db),
            "loudness_range_lu": self.loudness_range.map(r),
            "rt60_s": self.rt60.map(|v| (v * 100.0).round() / 100.0),
            "bus_cost_units": self.cost,
        })
    }
}

fn dressed(base: &str, characters: &[&str]) -> Result<Definition, String> {
    let id = if base == "piano" { "note-piano" } else { base };
    let source = note_instrument::suite(id)
        .or_else(|| bundled(id))
        .ok_or_else(|| format!("no instrument '{base}'"))?;
    let mut doc: Value = serde_json::from_str(source).map_err(|e| e.to_string())?;
    let fields = doc.as_object_mut().unwrap();
    fields.remove("attitude");
    fields.remove("environment");
    fields.insert("id".into(), format!("{base}_demo").into());
    let mut json = doc.to_string();
    for id in characters {
        let c = character(id).ok_or_else(|| format!("no character '{id}'"))?;
        json = apply_character(&json, c, ApplyMode::Replace).map_err(|e| e.to_string())?;
    }
    Ok(Definition::Json(json))
}
fn note(key: f64, velocity: f64, start: f64, duration: f64) -> String {
    format!(
        r#"{{"key": {key}, "velocity": {velocity:.2}, "start": {start:.3}, "duration": {duration:.3}}}"#
    )
}
/// i - VI - III - VII in A minor, two seconds a chord, with a melody on
/// top: the phrase the piano and Rhodes demos play.
fn progression(soft: bool) -> String {
    let v = if soft { 0.08 } else { 0.0 };
    let chords: [&[f64]; 4] = [
        &[45.0, 52.0, 57.0, 60.0, 64.0],
        &[41.0, 48.0, 53.0, 57.0, 60.0],
        &[48.0, 55.0, 60.0, 64.0, 67.0],
        &[43.0, 50.0, 55.0, 59.0, 62.0],
    ];
    let melody = [
        (76.0, 0.0, 0.9),
        (74.0, 1.0, 0.45),
        (72.0, 1.5, 0.45),
        (72.0, 2.0, 1.4),
        (69.0, 3.5, 0.45),
        (67.0, 4.0, 0.9),
        (72.0, 5.0, 0.9),
        (71.0, 6.0, 1.6),
    ];
    let mut notes = Vec::new();
    for (k, chord) in chords.iter().enumerate() {
        for (i, key) in chord.iter().enumerate() {
            notes.push(note(*key, 0.62 - v - 0.03 * i as f64, k as f64 * 2.0, 1.85));
        }
    }
    for (key, start, duration) in melody {
        notes.push(note(key, 0.72 - v, start + 0.02, duration));
    }
    format!(
        r#"{{"tail": 2.5, "pedal": [{{"down": 0.05, "up": 1.9}}, {{"down": 2.05, "up": 3.9}}, {{"down": 4.05, "up": 5.9}}, {{"down": 6.05, "up": 7.9}}], "notes": [{}]}}"#,
        notes.join(", ")
    )
}
/// Chord stabs on a 90 bpm grid, the transport running (for beat keys).
fn boom_bap() -> String {
    let beat = 60.0 / 90.0;
    let chords: [&[f64]; 2] = [&[57.0, 60.0, 64.0, 67.0], &[53.0, 57.0, 60.0, 64.0]];
    let mut notes = Vec::new();
    for bar in 0..3 {
        let chord = chords[bar % 2];
        for (hit, length) in [(0.0, 1.4), (1.5, 0.4), (2.0, 1.8)] {
            for key in chord {
                notes.push(note(
                    *key,
                    0.72,
                    (bar as f64 * 4.0 + hit) * beat,
                    length * beat,
                ));
            }
        }
        notes.push(note(
            if bar % 2 == 0 { 45.0 } else { 41.0 },
            0.8,
            bar as f64 * 4.0 * beat,
            3.6 * beat,
        ));
    }
    format!(
        r#"{{"tail": 2.0, "beat": {{"bpm": 90, "start": 0}}, "notes": [{}]}}"#,
        notes.join(", ")
    )
}
/// Sparse stabs, so echoes and swirl have room.
fn sparse() -> String {
    let stabs: [(&[f64], f64); 4] = [
        (&[57.0, 64.0, 69.0, 72.0], 0.0),
        (&[53.0, 60.0, 65.0, 69.0], 1.6),
        (&[55.0, 62.0, 67.0, 71.0], 3.2),
        (&[52.0, 59.0, 64.0, 67.0], 4.8),
    ];
    let mut notes = Vec::new();
    for (chord, at) in stabs {
        for key in chord {
            notes.push(note(*key, 0.7, at, 0.35));
        }
    }
    format!(r#"{{"tail": 3.5, "notes": [{}]}}"#, notes.join(", "))
}

/// A demo to render: its file name, title and how to render it.
type Job<'a> = (
    String,
    String,
    Box<dyn Fn() -> Result<Rendered, String> + 'a>,
);
fn push<'a>(
    jobs: &mut Vec<Job<'a>>,
    name: &str,
    title: &str,
    render: Box<dyn Fn() -> Result<Rendered, String> + 'a>,
) {
    jobs.push((name.to_owned(), title.to_owned(), render));
}

struct Rendered {
    audio: Audio,
    characters: Vec<String>,
    source: &'static str,
    cost: u32,
}
fn phrase_render(
    base: &'static str,
    characters: &[&str],
    phrase: &str,
    options: &Options,
) -> Result<Rendered, String> {
    let definition = dressed(base, characters)?;
    let r = render_phrase(&definition, &Phrase::from_json(phrase)?, options)?;
    Ok(Rendered {
        cost: r.report.chain.as_ref().map_or(0, |c| c.cost),
        audio: r.audio,
        characters: characters.iter().map(|s| s.to_string()).collect(),
        source: base,
    })
}
fn chain_cost(sound: &Value) -> u32 {
    note_instrument::chain::compile_track_sound(sound)
        .ok()
        .flatten()
        .map_or(0, |c| c.cost())
}
fn voice_render(
    take: &Take,
    attitude: Option<&str>,
    environment: Option<&str>,
    options: &Options,
) -> Result<Rendered, String> {
    let sound = (attitude.is_some() || environment.is_some())
        .then(|| track_sound(attitude, environment))
        .transpose()?;
    let cost = sound.as_ref().map_or(0, chain_cost);
    let audio = render_song(
        &Song {
            audio: vec![TrackAudio::new(1, &take.audio, sound)],
            tail: 2.5,
            ..Song::new(take.audio.rate)
        },
        options,
    )?;
    Ok(Rendered {
        audio,
        characters: attitude
            .into_iter()
            .chain(environment)
            .map(str::to_owned)
            .collect(),
        source: "voice",
        cost,
    })
}
/// The voice on track 1 through `attitude`, the piano on track 0 through
/// make-room-for-the-voice (keyed by track 1), in one song environment.
fn pairing(
    take: &Take,
    attitude: Option<&str>,
    environment: Option<&str>,
    options: &Options,
) -> Result<Rendered, String> {
    let piano = dressed("piano", &["make-room-for-the-voice"])?;
    // The chords under the whole take, held, louder than the demo phrase
    // so the piano sits a few dB under the singer.
    let mut notes = Vec::new();
    for (k, root) in [45.0, 41.0, 48.0, 43.0, 45.0, 41.0, 48.0]
        .iter()
        .enumerate()
    {
        for (i, interval) in [0.0, 7.0, 12.0, 16.0].iter().enumerate() {
            notes.push(note(
                root + interval,
                0.8 - 0.04 * i as f64,
                k as f64 * 2.0,
                1.95,
            ));
        }
    }
    let phrase = Phrase::from_json(&format!(
        r#"{{"tail": 2.5, "notes": [{}]}}"#,
        notes.join(", ")
    ))?;
    let sound = attitude.map(|a| track_sound(Some(a), None)).transpose()?;
    let env = environment
        .map(|e| character(e).ok_or_else(|| format!("no character '{e}'")))
        .transpose()?;
    let piano_cost = piano
        .compile()
        .map_err(|e| e.to_string())?
        .chain()
        .map_or(0, |c| c.cost());
    let env_cost = env.map_or(0, |e| compile_character(e).map_or(0, |c| c.chain().cost()));
    let cost = sound.as_ref().map_or(0, chain_cost) + piano_cost + env_cost;
    let audio = render_song(
        &Song {
            instrument: Some((&piano, &phrase)),
            instrument_track: Some(0),
            audio: vec![TrackAudio::new(1, &take.audio, sound)],
            environment: env.map(|e| (e, None)),
            ..Song::new(take.audio.rate)
        },
        options,
    )?;
    let mut characters: Vec<String> = attitude.into_iter().map(str::to_owned).collect();
    characters.push("make-room-for-the-voice".into());
    characters.extend(environment.map(str::to_owned));
    Ok(Rendered {
        audio,
        characters,
        source: "voice + piano",
        cost,
    })
}

/// Render every demo into `out` (created if needed) and write the index.
/// `progress` hears each file as it is written.
pub fn render_demos(
    out: &Path,
    options: &Options,
    mut progress: impl FnMut(&Entry),
) -> Result<Vec<Entry>, String> {
    std::fs::create_dir_all(out).map_err(|e| format!("{}: {e}", out.display()))?;
    let take = sung_line(48000, -6.0);
    let (piano, rhodes) = (progression(false), progression(true));
    let (boom, space) = (boom_bap(), sparse());
    let o = options;
    let mut jobs: Vec<Job> = Vec::new();
    push(
        &mut jobs,
        "00-dry-piano",
        "Dry piano (reference)",
        Box::new(|| phrase_render("piano", &[], &piano, o)),
    );
    push(
        &mut jobs,
        "00-dry-rhodes",
        "Dry Rhodes (reference)",
        Box::new(|| phrase_render("rhodes", &[], &rhodes, o)),
    );
    push(
        &mut jobs,
        "00-dry-voice",
        "Dry voice (reference)",
        Box::new(|| voice_render(&take, None, None, o)),
    );
    // Instrument attitudes and environments.
    let on_instrument: [(&'static str, &'static str, &str); 15] = [
        ("worn-cassette", "piano", "progression"),
        ("dusty-vinyl", "piano", "progression"),
        ("warm-tube-studio", "rhodes", "progression"),
        ("lofi-sampler-pump", "rhodes", "progression"),
        ("clean-studio", "piano", "progression"),
        ("basement-tape-4track", "piano", "progression"),
        ("sunday-morning-soul", "rhodes", "progression"),
        ("dusty-boom-bap", "rhodes", "boom-bap"),
        ("night-drive-chorus", "rhodes", "sparse"),
        ("seventies-plate", "rhodes", "progression"),
        ("small-wood-room", "piano", "progression"),
        ("big-hall", "piano", "progression"),
        ("close-and-dry", "piano", "progression"),
        ("cathedral", "piano", "sparse"),
        ("church-hall-gospel", "piano", "progression"),
    ];
    for (i, (id, base, which)) in on_instrument.into_iter().enumerate() {
        let phrase = match which {
            "boom-bap" => &boom,
            "sparse" => &space,
            _ if base == "piano" => &piano,
            _ => &rhodes,
        };
        let shown = if base == "piano" { "piano" } else { "Rhodes" };
        push(
            &mut jobs,
            &format!("{:02}-{id}-{base}", i + 1),
            &format!("{id} on the {shown}"),
            Box::new(move || phrase_render(base, &[id], phrase, o)),
        );
    }
    // The singer.
    let take = &take;
    for (i, id) in [
        "intimate-vocal",
        "soul-vocal-70s",
        "modern-pop-vocal",
        "lofi-vocal",
        "radio-vocal",
    ]
    .into_iter()
    .enumerate()
    {
        push(
            &mut jobs,
            &format!("{:02}-{id}-voice", 16 + i),
            &format!("{id} on the voice"),
            Box::new(move || voice_render(take, Some(id), None, o)),
        );
    }
    push(
        &mut jobs,
        "21-vocal-plate-voice",
        "vocal-plate on the dry voice",
        Box::new(move || voice_render(take, None, Some("vocal-plate"), o)),
    );
    push(
        &mut jobs,
        "22-slap-room-voice",
        "slap-room on the dry voice",
        Box::new(move || voice_render(take, None, Some("slap-room"), o)),
    );
    push(
        &mut jobs,
        "23-make-room-for-the-voice-piano",
        "make-room-for-the-voice: the piano under a dry voice on track 1",
        Box::new(move || pairing(take, None, None, o)),
    );
    push(
        &mut jobs,
        "24-pairing-soul-voice-piano-vocal-plate",
        "The recipe: soul-vocal-70s voice, make-room piano, one vocal-plate",
        Box::new(move || pairing(take, Some("soul-vocal-70s"), Some("vocal-plate"), o)),
    );
    push(
        &mut jobs,
        "25-pairing-soul-voice-piano-small-wood-room",
        "The recipe in a small wood room",
        Box::new(move || pairing(take, Some("soul-vocal-70s"), Some("small-wood-room"), o)),
    );

    let mut entries = Vec::new();
    for (name, title, render) in jobs {
        let r = render()?;
        let entry = write(out, &name, &title, r)?;
        progress(&entry);
        entries.push(entry);
    }
    write_index(out, &entries)?;
    Ok(entries)
}

fn write(out: &Path, name: &str, title: &str, r: Rendered) -> Result<Entry, String> {
    let a = &r.audio;
    let rate = f64::from(a.rate);
    let rendered = analysis::integrated_loudness(&a.left, &a.right, rate)
        .ok_or_else(|| format!("{name}: silent render"))?;
    let peak = analysis::true_peak_db(&a.left, &a.right);
    let gain_db = (TARGET_LUFS - rendered).min(CEILING_DBTP - peak);
    let g = 10f64.powf(gain_db / 20.0) as f32;
    let audio = Audio {
        rate: a.rate,
        left: a.left.iter().map(|v| v * g).collect(),
        right: a.right.iter().map(|v| v * g).collect(),
    };
    let file = format!("{name}.wav");
    std::fs::write(
        out.join(&file),
        wav::encode_pcm24(audio.rate, &audio.left, &audio.right),
    )
    .map_err(|e| format!("{file}: {e}"))?;
    let report = capture::analyze(&audio, &capture::Options::default());
    let (mut words, mut description) = (Vec::new(), Vec::new());
    for id in &r.characters {
        if let Some(c) = character(id).and_then(|c| compile_character(c).ok()) {
            words.extend(c.info().words.iter().cloned());
            description.push(format!(
                "{}: {}",
                c.info().name.clone().unwrap_or_default(),
                c.info().description
            ));
        }
    }
    words.dedup();
    Ok(Entry {
        file,
        title: title.to_owned(),
        source: r.source.to_owned(),
        characters: r.characters,
        words,
        description: if description.is_empty() {
            "No character: the instrument or voice as it comes.".into()
        } else {
            description.join(" ")
        },
        rendered_lufs: rendered,
        gain_db,
        lufs: analysis::integrated_loudness(&audio.left, &audio.right, rate).unwrap_or(f64::NAN),
        true_peak_db: analysis::true_peak_db(&audio.left, &audio.right),
        crest_db: report.attitude.dynamics.crest_db,
        loudness_range: report.attitude.dynamics.loudness_range,
        rt60: report.environment.room.rt60,
        cost: r.cost,
    })
}

fn write_index(out: &Path, entries: &[Entry]) -> Result<(), String> {
    let json = json!({
        "target_lufs": TARGET_LUFS,
        "ceiling_dbtp": CEILING_DBTP,
        "rate": 48000,
        "format": "24-bit PCM stereo WAV",
        "demos": entries.iter().map(Entry::to_json).collect::<Vec<_>>(),
    });
    std::fs::write(
        out.join("index.json"),
        serde_json::to_string_pretty(&json).unwrap(),
    )
    .map_err(|e| format!("index.json: {e}"))?;
    let mut md = String::from(
        "# NOTE character demos\n\nEvery file is matched to -16 LUFS (quieter only where a peak \
         would pass -1 dBTP), so they compare fairly. Rendered offline through the app's renderer; \
         the voice is the synthetic singer on audio track 1.\n\n\
         | file | what plays | words | LUFS before | true peak | crest | loudness range | RT60 | bus cost |\n\
         | --- | --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |\n",
    );
    for e in entries {
        md += &format!(
            "| `{}` | {} | {} | {:.1} | {:.1} dBTP | {:.1} dB | {} | {} | {} |\n",
            e.file,
            e.title,
            e.words.join(", "),
            e.rendered_lufs,
            e.true_peak_db,
            e.crest_db,
            e.loudness_range
                .map_or("-".into(), |v| format!("{v:.1} LU")),
            e.rt60.map_or("-".into(), |v| format!("{v:.2} s")),
            e.cost
        );
    }
    md += "\n## What each one is\n\n";
    for e in entries {
        md += &format!("- **`{}`** ({}): {}\n", e.file, e.source, e.description);
    }
    std::fs::write(out.join("index.md"), md).map_err(|e| format!("index.md: {e}"))
}
