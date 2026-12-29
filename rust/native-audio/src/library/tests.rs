//! The library on a temporary folder: loading (rates, sample formats,
//! layouts, the memory budget, validation errors with their JSON paths),
//! the watcher (debounce, half-written files, atomic renames, removal) and
//! the live swap through a real host on a simulated clock. Nothing here
//! reads or writes the real `~/Library`, opens a device or plays aloud.
use super::*;
use crate::control::{Choice, Host};
use crate::render::{Renderer, BLOCK};
use serde_json::{json, Value};
use std::time::SystemTime;

pub(crate) const RATE: u32 = 48000;

/// A fresh folder under the system temp dir, removed on drop.
pub(crate) struct Temp(pub PathBuf);
impl Temp {
    pub fn new(name: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "note-library-test-{name}-{}-{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Format {
    I16,
    I24,
    I32,
    F32,
}
/// A WAV file's bytes: interleaved samples in -1..1.
pub(crate) fn wav(rate: u32, channels: u16, format: Format, samples: &[f32]) -> Vec<u8> {
    let (tag, bits) = match format {
        Format::I16 => (1u16, 16u16),
        Format::I24 => (1, 24),
        Format::I32 => (1, 32),
        Format::F32 => (3, 32),
    };
    let width = usize::from(bits / 8);
    let mut data = Vec::with_capacity(samples.len() * width);
    for &x in samples {
        let x = x.clamp(-1.0, 1.0);
        match format {
            Format::I16 => data.extend_from_slice(&((x * 32767.0).round() as i16).to_le_bytes()),
            Format::I24 => {
                data.extend_from_slice(&((x * 8_388_607.0).round() as i32).to_le_bytes()[..3])
            }
            Format::I32 => data.extend_from_slice(
                &((f64::from(x) * 2_147_483_647.0).round() as i32).to_le_bytes(),
            ),
            Format::F32 => data.extend_from_slice(&x.to_le_bytes()),
        }
    }
    let mut out = Vec::new();
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&tag.to_le_bytes());
    out.extend_from_slice(&channels.to_le_bytes());
    out.extend_from_slice(&rate.to_le_bytes());
    out.extend_from_slice(&(rate * u32::from(channels) * u32::from(bits / 8)).to_le_bytes());
    out.extend_from_slice(&(channels * bits / 8).to_le_bytes());
    out.extend_from_slice(&bits.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend_from_slice(&data);
    out
}
/// A decaying sine (a plucked note), interleaved.
pub(crate) fn tone(rate: u32, channels: u16, hz: f64, seconds: f64, amplitude: f64) -> Vec<f32> {
    let frames = (seconds * f64::from(rate)) as usize;
    let mut out = Vec::with_capacity(frames * usize::from(channels));
    for i in 0..frames {
        let t = i as f64 / f64::from(rate);
        let attack = (t / 0.004).min(1.0);
        let x = amplitude
            * attack
            * (-t / (seconds * 0.6)).exp()
            * (std::f64::consts::TAU * hz * t).sin();
        for c in 0..channels {
            // The right channel is a little quieter: stereo stays stereo.
            out.push((x * if c == 1 { 0.8 } else { 1.0 }) as f32);
        }
    }
    out
}
/// A sampled library definition with one zone per `(file, root_key,
/// lowest, highest)`.
pub(crate) fn definition(id: &str, zones: &[(&str, u8, u8, u8)]) -> Value {
    let mut doc: Value = serde_json::from_str(note_instrument::bundled("piano").unwrap()).unwrap();
    doc["id"] = id.into();
    doc["name"] = format!("Captured {id}").into();
    doc["description"] = "A test recording played back from its own files.".into();
    doc["license"] = "Test tones generated in the test.".into();
    doc["tags"] = json!(["test", "plucked"]);
    doc["voice"]["sources"] = json!([{
        "type": "samples",
        "zones": zones.iter().map(|(file, root, lo, hi)| json!({
            "file": file, "root_key": root, "keys": {"lowest": lo, "highest": hi}
        })).collect::<Vec<_>>(),
    }]);
    doc["voice"]["chain"] = json!([]);
    doc
}
/// Write `files` (relative path, bytes) into `<root>/instruments/<id>/`.
pub(crate) fn write(root: &Path, id: &str, files: &[(&str, Vec<u8>)]) -> PathBuf {
    let dir = root.join("instruments").join(id);
    for (name, bytes) in files {
        let path = dir.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }
    dir
}
fn json_bytes(value: &Value) -> Vec<u8> {
    serde_json::to_vec_pretty(value).unwrap()
}
/// Frequency by positive zero crossings over the middle of `x`.
pub(crate) fn pitch(x: &[f32], rate: u32) -> f64 {
    let x = &x[x.len() / 8..x.len() * 7 / 8];
    let crossings: Vec<f64> = x
        .windows(2)
        .enumerate()
        .filter(|(_, w)| w[0] <= 0.0 && w[1] > 0.0)
        .map(|(i, w)| i as f64 + f64::from(w[0] / (w[0] - w[1])))
        .collect();
    let periods = (crossings.len() - 1) as f64;
    periods * f64::from(rate) / (crossings[crossings.len() - 1] - crossings[0])
}
fn peak(x: &[f32]) -> f32 {
    x.iter().fold(0.0, |p, v| p.max(v.abs()))
}

#[test]
fn recordings_load_at_any_rate_bit_depth_and_layout() {
    let temp = Temp::new("formats");
    for rate in [44100u32, 48000, 96000] {
        for format in [Format::I16, Format::I24, Format::I32, Format::F32] {
            for channels in [1u16, 2] {
                let id = format!(
                    "tone-{rate}-{}-{channels}",
                    format!("{format:?}").to_lowercase()
                );
                let dir = write(
                    &temp.0,
                    &id,
                    &[
                        (
                            "definition.json",
                            json_bytes(&definition(&id, &[("samples/a4.wav", 69, 0, 127)])),
                        ),
                        (
                            "samples/a4.wav",
                            wav(
                                rate,
                                channels,
                                format,
                                &tone(rate, channels, 440.0, 0.5, 0.5),
                            ),
                        ),
                    ],
                );
                let prepared = load_instrument(&dir, RATE, Budget::DEFAULT, usize::MAX)
                    .unwrap_or_else(|f| panic!("{id}: {:?}", f.issues));
                assert_eq!(prepared.rate, RATE);
                assert_eq!(prepared.info.family, "sampled");
                assert_eq!(prepared.zones.len(), 1);
                let pcm = &prepared.zones[0].pcm;
                let info = pcm.info();
                assert_eq!(
                    info.rate,
                    f64::from(RATE),
                    "{id}: converted to the engine rate"
                );
                assert_eq!(info.channels, usize::from(channels), "{id}");
                assert!(
                    (info.frames as i64 - (RATE / 2) as i64).abs() <= 1,
                    "{id}: {} frames",
                    info.frames
                );
                let left = pcm.channel(0).unwrap();
                let hz = pitch(left, RATE);
                assert!((hz - 440.0).abs() < 0.05, "{id}: {hz} Hz");
                let level = peak(left);
                assert!((level - 0.5).abs() < 0.01, "{id}: peak {level}");
                if channels == 2 {
                    let right = peak(pcm.channel(1).unwrap());
                    assert!((right / level - 0.8).abs() < 0.01, "{id}: stereo kept");
                }
                assert_eq!(prepared.bytes(), info.frames * info.channels * 4);
            }
        }
    }
}

#[test]
fn validation_errors_name_the_file_and_the_json_path() {
    let temp = Temp::new("errors");
    let tone = wav(RATE, 1, Format::I16, &tone(RATE, 1, 220.0, 0.2, 0.5));
    let issue = |id: &str, files: &[(&str, Vec<u8>)]| {
        let dir = write(&temp.0, id, files);
        let failure = load_instrument(&dir, RATE, Budget::DEFAULT, usize::MAX).unwrap_err();
        assert!(!failure.issues.is_empty(), "{id}");
        (failure.issues[0].clone(), failure.incomplete)
    };
    // A zone whose file is missing.
    let (i, incomplete) = issue(
        "no-file",
        &[(
            "definition.json",
            json_bytes(&definition("no-file", &[("samples/gone.wav", 57, 0, 127)])),
        )],
    );
    assert_eq!(i.file, "samples/gone.wav");
    assert_eq!(i.path.as_deref(), Some("$.voice.sources[0].zones[0].file"));
    assert!(!incomplete);
    // A value the format refuses: the compiler's own path.
    let mut doc = definition("bad-root", &[("samples/a.wav", 57, 0, 127)]);
    doc["voice"]["sources"][0]["zones"][0]["root_key"] = 300.into();
    let (i, _) = issue(
        "bad-root",
        &[
            ("definition.json", json_bytes(&doc)),
            ("samples/a.wav", tone.clone()),
        ],
    );
    assert_eq!(i.file, "definition.json");
    assert_eq!(
        i.path.as_deref(),
        Some("$.voice.sources[0].zones[0].root_key")
    );
    // An unknown field.
    let mut doc = definition("extra", &[("samples/a.wav", 57, 0, 127)]);
    doc["voice"]["sources"][0]["zones"][0]["tuning"] = 3.into();
    let (i, _) = issue(
        "extra",
        &[
            ("definition.json", json_bytes(&doc)),
            ("samples/a.wav", tone.clone()),
        ],
    );
    assert!(
        i.path
            .as_deref()
            .unwrap()
            .starts_with("$.voice.sources[0].zones[0]"),
        "{i}"
    );
    // The id must be the folder's name.
    let (i, _) = issue(
        "folder-name",
        &[
            (
                "definition.json",
                json_bytes(&definition("other-name", &[("samples/a.wav", 57, 0, 127)])),
            ),
            ("samples/a.wav", tone.clone()),
        ],
    );
    assert_eq!(i.path.as_deref(), Some("$.id"));
    assert!(i.message.contains("folder-name"), "{i}");
    // A character in the wrong file.
    let attitude = note_instrument::chain::character("worn-cassette").unwrap();
    let (i, _) = issue(
        "wrong-field",
        &[
            (
                "definition.json",
                json_bytes(&definition("wrong-field", &[("samples/a.wav", 57, 0, 127)])),
            ),
            ("samples/a.wav", tone.clone()),
            ("environment.json", attitude.as_bytes().to_vec()),
        ],
    );
    assert_eq!(
        (i.file.as_str(), i.path.as_deref()),
        ("environment.json", Some("$.field"))
    );
    // Three channels.
    let (i, _) = issue(
        "surround",
        &[
            (
                "definition.json",
                json_bytes(&definition("surround", &[("samples/a.wav", 57, 0, 127)])),
            ),
            ("samples/a.wav", wav(RATE, 3, Format::I16, &vec![0.1; 3000])),
        ],
    );
    assert!(i.message.contains("3 channels"), "{i}");
    // Not JSON at all (complete, so not a writer at work).
    let (i, incomplete) = issue("not-json", &[("definition.json", b"{\"id\": }".to_vec())]);
    assert_eq!(
        (i.file.as_str(), i.path.as_deref()),
        ("definition.json", Some("$"))
    );
    assert!(!incomplete);
    // A character-only capture (a strum: no clean notes) says so. Writers
    // put definition.json last, so a missing one is retried quietly first
    // (the watcher reports it after its grace period).
    let attitude = note_instrument::chain::character("worn-cassette").unwrap();
    let (i, incomplete) = issue("strum", &[("attitude.json", attitude.as_bytes().to_vec())]);
    assert!(
        i.message.contains("only its attitude and environment") && incomplete,
        "{i}"
    );
    // A built-in's id cannot be a library folder.
    let (i, _) = issue(
        "rhodes",
        &[("definition.json", json_bytes(&definition("rhodes", &[])))],
    );
    assert!(i.message.contains("built-in"), "{i}");
    // A capture report that is not an object only warns.
    let dir = write(
        &temp.0,
        "with-report",
        &[
            (
                "definition.json",
                json_bytes(&definition("with-report", &[("samples/a.wav", 57, 0, 127)])),
            ),
            ("samples/a.wav", tone.clone()),
            ("capture.json", b"[1, 2]".to_vec()),
        ],
    );
    let prepared = load_instrument(&dir, RATE, Budget::DEFAULT, usize::MAX).unwrap();
    assert_eq!(prepared.warnings[0].file, "capture.json");
}

#[test]
fn folder_characters_replace_the_definitions_fields() {
    let temp = Temp::new("characters");
    let tone = wav(RATE, 1, Format::I16, &tone(RATE, 1, 220.0, 0.2, 0.5));
    let dir = write(
        &temp.0,
        "worn",
        &[
            (
                "definition.json",
                json_bytes(&definition("worn", &[("samples/a.wav", 57, 0, 127)])),
            ),
            ("samples/a.wav", tone),
            (
                "attitude.json",
                note_instrument::chain::character("worn-cassette")
                    .unwrap()
                    .as_bytes()
                    .to_vec(),
            ),
            (
                "environment.json",
                note_instrument::chain::character("small-wood-room")
                    .unwrap()
                    .as_bytes()
                    .to_vec(),
            ),
        ],
    );
    let prepared = load_instrument(&dir, RATE, Budget::DEFAULT, usize::MAX).unwrap();
    let compiled = note_instrument::compile(&prepared.source).unwrap();
    let chain = compiled.chain().unwrap();
    let characters: Vec<_> = chain.fields().iter().map(|f| f.character.clone()).collect();
    assert_eq!(
        characters,
        [Some("worn-cassette".into()), Some("small-wood-room".into())]
    );
    assert!(
        prepared.info.words.contains(&"worn".to_owned()),
        "{:?}",
        prepared.info.words
    );
    // Standalone characters are read and checked too.
    std::fs::create_dir_all(temp.0.join("characters")).unwrap();
    let plate = note_instrument::chain::character("seventies-plate").unwrap();
    let mut mine: Value = serde_json::from_str(plate).unwrap();
    mine["id"] = json!("my-plate");
    std::fs::write(temp.0.join("characters/my-plate.json"), json_bytes(&mine)).unwrap();
    let info = load_character(&temp.0.join("characters/my-plate.json")).unwrap();
    assert_eq!((info.id.as_str(), info.field), ("my-plate", "environment"));
    std::fs::write(temp.0.join("characters/misnamed.json"), plate).unwrap();
    let failure = load_character(&temp.0.join("characters/misnamed.json")).unwrap_err();
    assert_eq!(failure.issues[0].path.as_deref(), Some("$.id"));
    // A shipped character's id is flagged (the shipped one is what plays).
    std::fs::write(temp.0.join("characters/seventies-plate.json"), plate).unwrap();
    let failure = load_character(&temp.0.join("characters/seventies-plate.json")).unwrap_err();
    assert!(
        failure.issues[0].message.contains("shipped"),
        "{:?}",
        failure.issues
    );
    // So is one that names an impulse file: a standalone character has no
    // folder to read it from, so it could never be prepared.
    let mut room = mine.clone();
    room["id"] = json!("my-room");
    room["chain"] =
        json!([{"type": "reverb", "algorithm": "impulse", "impulse": {"path": "room-ir.wav"}}]);
    std::fs::write(temp.0.join("characters/my-room.json"), json_bytes(&room)).unwrap();
    let failure = load_character(&temp.0.join("characters/my-room.json")).unwrap_err();
    assert_eq!(
        failure.issues[0].path.as_deref(),
        Some("$.chain[0].impulse.path")
    );
}

#[test]
fn impulse_files_in_the_folder_resolve_for_the_chain() {
    let temp = Temp::new("impulse");
    let mut doc = definition("in-a-room", &[("samples/a.wav", 57, 0, 127)]);
    doc["environment"] = json!({"chain": [{"type": "reverb", "algorithm": "impulse", "impulse": {"path": "rooms/small.wav"}}]});
    // A short decaying noise burst, at another rate.
    let ir: Vec<f32> = (0..4410)
        .map(|i| ((i * 7919 % 1000) as f32 / 500.0 - 1.0) * (-(i as f32) / 800.0).exp())
        .collect();
    let dir = write(
        &temp.0,
        "in-a-room",
        &[
            ("definition.json", json_bytes(&doc)),
            (
                "samples/a.wav",
                wav(RATE, 1, Format::F32, &tone(RATE, 1, 220.0, 0.2, 0.5)),
            ),
            ("rooms/small.wav", wav(44100, 1, Format::I24, &ir)),
        ],
    );
    let prepared = load_instrument(&dir, RATE, Budget::DEFAULT, usize::MAX)
        .unwrap_or_else(|f| panic!("{:?}", f.issues));
    let data = prepared
        .impulses
        .get("rooms/small.wav")
        .expect("the impulse was read");
    assert_eq!(data.rate, f64::from(RATE));
    assert!((data.left.len() as i64 - 4800).abs() <= 1);
    // The plan resolves it from memory (no file read on the control thread).
    let compiled = note_instrument::compile(&prepared.source).unwrap();
    assert!(compiled
        .chain()
        .unwrap()
        .prepare(
            f64::from(RATE),
            &compiled.chain().unwrap().default_inputs(),
            &prepared.resolver()
        )
        .is_ok());
    // A missing impulse names its file.
    std::fs::remove_file(dir.join("rooms/small.wav")).unwrap();
    let failure = load_instrument(&dir, RATE, Budget::DEFAULT, usize::MAX).unwrap_err();
    assert_eq!(failure.issues[0].file, "rooms/small.wav");
    assert_eq!(
        failure.issues[0].path.as_deref(),
        Some("$.environment.chain[0].impulse.path"),
        "an impulse problem names where the definition asks for it"
    );
}

#[cfg(unix)]
#[test]
fn an_instrument_folder_may_be_a_link_but_its_files_may_not() {
    // Big instruments may live on an external drive: the folder in
    // instruments/ is a link to it, and the watcher follows it.
    let temp = Temp::new("linked");
    let drive = temp.0.join("drive/far-away");
    let tone = wav(RATE, 1, Format::I16, &tone(RATE, 1, 220.0, 0.2, 0.5));
    std::fs::create_dir_all(drive.join("samples")).unwrap();
    std::fs::write(drive.join("samples/a.wav"), &tone).unwrap();
    std::fs::write(
        drive.join("definition.json"),
        json_bytes(&definition("far-away", &[("samples/a.wav", 57, 0, 127)])),
    )
    .unwrap();
    let instruments = temp.0.join("instruments");
    std::fs::create_dir_all(&instruments).unwrap();
    std::os::unix::fs::symlink(&drive, instruments.join("far-away")).unwrap();
    let listed = folders(&instruments);
    assert_eq!(listed.len(), 1, "a linked instrument folder is listed");
    let prepared = load_instrument(&listed[0].1, RATE, Budget::DEFAULT, usize::MAX).unwrap();
    assert_eq!(prepared.id, "far-away");
    assert!(fingerprint(&listed[0].1)
        .iter()
        .any(|f| f.0 == "samples/a.wav"));
    // A file inside an instrument folder that is a link is not followed.
    std::fs::rename(drive.join("samples/a.wav"), temp.0.join("a.wav")).unwrap();
    std::os::unix::fs::symlink(temp.0.join("a.wav"), drive.join("samples/a.wav")).unwrap();
    let failure = load_instrument(&listed[0].1, RATE, Budget::DEFAULT, usize::MAX).unwrap_err();
    assert!(
        failure.issues[0].message.contains("symbolic link"),
        "{:?}",
        failure.issues
    );
}

#[test]
fn the_memory_budget_is_enforced_and_reported() {
    let temp = Temp::new("budget");
    let doc = definition(
        "big",
        &[
            ("samples/low.wav", 45, 0, 60),
            ("samples/high.wav", 69, 61, 127),
        ],
    );
    let dir = write(
        &temp.0,
        "big",
        &[
            ("definition.json", json_bytes(&doc)),
            (
                "samples/low.wav",
                wav(RATE, 2, Format::I16, &tone(RATE, 2, 110.0, 1.0, 0.5)),
            ),
            (
                "samples/high.wav",
                wav(RATE, 2, Format::I16, &tone(RATE, 2, 440.0, 1.0, 0.5)),
            ),
        ],
    );
    // Each recording is 1 s stereo at 48 kHz: 384,000 bytes.
    let fits = load_instrument(&dir, RATE, Budget::DEFAULT, usize::MAX).unwrap();
    assert_eq!(fits.bytes(), 2 * 384_000);
    // The instrument budget is held at the worst-case engine rate (96 kHz),
    // where each recording needs 768,000 bytes: 1,000,000 holds one, not
    // two, even though both would fit at 48 kHz.
    let tight = Budget {
        instrument_bytes: 1_000_000,
        library_bytes: 10_000_000,
    };
    let failure = load_instrument(&dir, RATE, tight, usize::MAX).unwrap_err();
    let issue = &failure.issues[0];
    assert_eq!(issue.file, "samples/high.wav");
    assert_eq!(
        issue.path.as_deref(),
        Some("$.voice.sources[0].zones[1].file")
    );
    assert!(
        issue.message.contains("memory budget") && issue.message.contains("MiB"),
        "{issue}"
    );
    // What other instruments already hold counts against the library's.
    let failure = load_instrument(&dir, RATE, Budget::DEFAULT, 300_000).unwrap_err();
    assert_eq!(failure.issues[0].file, "samples/low.wav");
    // At 96 kHz the same files need twice the memory.
    let doubled = load_instrument(&dir, 96000, Budget::DEFAULT, usize::MAX).unwrap();
    assert_eq!(doubled.bytes(), 4 * 384_000);
}

#[test]
fn a_half_written_file_reads_as_incomplete() {
    let temp = Temp::new("truncated");
    let whole = wav(RATE, 1, Format::I16, &tone(RATE, 1, 220.0, 0.5, 0.5));
    let dir = write(
        &temp.0,
        "partial",
        &[
            (
                "definition.json",
                json_bytes(&definition("partial", &[("samples/a.wav", 57, 0, 127)])),
            ),
            ("samples/a.wav", whole[..whole.len() / 2].to_vec()),
        ],
    );
    let failure = load_instrument(&dir, RATE, Budget::DEFAULT, usize::MAX).unwrap_err();
    assert!(failure.incomplete, "{:?}", failure.issues);
    let json = json_bytes(&definition("partial", &[("samples/a.wav", 57, 0, 127)]));
    std::fs::write(dir.join("definition.json"), &json[..json.len() / 2]).unwrap();
    let failure = load_instrument(&dir, RATE, Budget::DEFAULT, usize::MAX).unwrap_err();
    assert!(failure.incomplete, "{:?}", failure.issues);
}

// ---------------------------------------------------------------------
// The watcher and the live host.

/// A real host and renderer on a simulated clock, with the library
/// watching a temporary folder.
pub(crate) struct Rig {
    pub renderer: Renderer,
    pub host: Host,
    pub library: Library,
    /// Every captured sample (left channel), in order.
    pub heard: Vec<f32>,
    pub temp: Temp,
}
pub(crate) fn fast() -> Timing {
    Timing {
        poll: Duration::from_millis(15),
        settle: Duration::from_millis(60),
        grace: Duration::from_millis(1500),
    }
}
impl Rig {
    pub fn new(name: &str) -> Self {
        Self::timed(name, fast())
    }
    /// A rig whose folder watcher runs at `timing`.
    pub fn timed(name: &str, timing: Timing) -> Self {
        let temp = Temp::new(name);
        let (renderer, port) = Renderer::new(RATE).unwrap();
        let host = Host::interactive(port, RATE, None).unwrap();
        let mut library = Library::start(Paths::at(&temp.0), Budget::DEFAULT, timing).unwrap();
        library.attach(RATE);
        let mut host = host;
        // The stock suite installs on the first pump, before any
        // folder is written.
        library.pump(&mut host);
        Self {
            renderer,
            host,
            library,
            heard: Vec::new(),
            temp,
        }
    }
    /// Render `blocks` blocks, pumping the host and the library.
    pub fn step(&mut self, blocks: usize) {
        for _ in 0..blocks {
            self.renderer.output(&mut [0.0; BLOCK * 2], 2, false);
            while let Ok(pcm) = self.host.port.capture.pop() {
                self.heard.extend_from_slice(&pcm.left[..pcm.len]);
            }
            let now = self.host.now();
            self.host.pump(now).unwrap();
            self.library.pump(&mut self.host);
        }
    }
    /// Run (simulated audio, real watcher time) until `done` or `seconds`
    /// of real time pass.
    pub fn until(&mut self, seconds: f64, mut done: impl FnMut(&mut Self) -> bool) -> bool {
        let deadline = Instant::now() + Duration::from_secs_f64(seconds);
        while Instant::now() < deadline {
            self.step(4);
            if done(self) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(3));
        }
        false
    }
    pub fn entry(&self, id: &str) -> Option<Entry> {
        self.library.catalog().snapshot().entry(id).cloned()
    }
    /// Wait until `id` is ready and loaded at a generation past
    /// `generation_above`: the player chooses it (a library instrument
    /// loads only once something uses it; residency.rs).
    pub fn ready(&mut self, id: &str, generation_above: u64) -> Entry {
        let ok = self.until(10.0, |rig| {
            if rig.entry(id).is_some_and(|e| e.status == Status::Ready)
                && rig.host.selected_choice().id() != id
            {
                let _ = rig
                    .host
                    .select_instrument(crate::control::Choice::Custom(id.to_owned()));
            }
            rig.entry(id).is_some_and(|e| {
                e.status == Status::Ready
                    && e.loaded
                    && e.generation.is_some_and(|g| g > generation_above)
            })
        });
        assert!(ok, "{id} did not become ready: {:?}", self.entry(id));
        self.entry(id).unwrap()
    }
    /// Play one note on the player and return what was heard.
    pub fn play(&mut self, midi: u8, seconds: f64) -> Vec<f32> {
        let start = self.heard.len();
        self.host.player_on(midi, 0.8).unwrap();
        let blocks = (seconds * f64::from(RATE) / BLOCK as f64) as usize;
        self.step(blocks);
        self.host.player_off(midi).unwrap();
        self.step(blocks / 2);
        self.heard[start..].to_vec()
    }
    /// Stop the host with library instruments installed: it drains (every
    /// recording returned, every packet acknowledged), as closing the app
    /// requires. A chain's own tail may still ring (the Piano's open
    /// strings sustain for many seconds): a closing window cuts it after
    /// the drain time, as the session does (`Host::drained_but_tails`).
    pub fn drain(&mut self) {
        self.host.stop("test-close").unwrap();
        let blocks = (crate::render::DRAIN_SECONDS * f64::from(RATE) / BLOCK as f64) as usize;
        for _ in 0..blocks {
            self.step(1);
            if self.host.drained() {
                break;
            }
        }
        assert!(self.host.drained_but_tails(), "{}", self.host.cleanup());
        assert_eq!(self.host.library_report()["live"], 0);
    }
    /// Host commands of `kind` for the folder's instruments (the bundled
    /// suite's installs are not counted).
    fn starts(&self, kind: &str) -> usize {
        self.host
            .commands
            .iter()
            .filter(|row| row["intent"]["kind"] == kind && !bundled_row(row))
            .count()
    }
}
/// A host command row about a bundled instrument.
fn bundled_row(row: &Value) -> bool {
    row["intent"]["id"]
        .as_str()
        .is_some_and(note_instrument::is_signature_id)
}
fn rms(x: &[f32]) -> f64 {
    (x.iter().map(|v| f64::from(*v).powi(2)).sum::<f64>() / x.len().max(1) as f64).sqrt()
}
fn note_files(id: &str, hz: f64, root: u8) -> Vec<(&'static str, Vec<u8>)> {
    vec![
        (
            "definition.json",
            json_bytes(&definition(id, &[("samples/note.wav", root, 0, 127)])),
        ),
        (
            "samples/note.wav",
            wav(44100, 1, Format::I24, &tone(44100, 1, hz, 1.5, 0.6)),
        ),
    ]
}

#[test]
fn end_to_end_a_folder_becomes_a_playable_instrument_that_changes_and_leaves() {
    let mut rig = Rig::new("e2e");
    // Nothing yet: the catalog is empty and the player plays Glass.
    rig.step(4);
    // Only the instruments that ship with the app.
    assert!(rig
        .library
        .catalog()
        .snapshot()
        .instruments
        .iter()
        .all(|e| e.bundled));
    // A guitar-ish pluck: A3 (220 Hz) recorded at 44.1 kHz, 24-bit.
    let written = Instant::now();
    write(&rig.temp.0, "plucked", &note_files("plucked", 220.0, 57));
    let entry = rig.ready("plucked", 0);
    let ready_after = written.elapsed();
    assert_eq!(entry.family, "sampled");
    assert_eq!(entry.name, "Captured plucked");
    assert_eq!(entry.zones, 1);
    assert_eq!(entry.bytes, 72_000 * 4, "1.5 s at 48 kHz, mono");
    assert!(entry.errors.is_empty());
    println!(
        "plucked: ready {:.0} ms after writing (load {:.1} ms), {} bytes",
        ready_after.as_secs_f64() * 1000.0,
        entry.load_seconds.unwrap() * 1000.0,
        entry.bytes
    );
    // Play it from the keyboard: A3 and A4.
    rig.host
        .select_instrument(Choice::Custom("plucked".into()))
        .unwrap();
    assert_eq!(rig.host.snapshot().choice, Choice::Custom("plucked".into()));
    let a3 = rig.play(57, 0.6);
    assert!(rms(&a3) > 1e-3, "it sounds: rms {}", rms(&a3));
    let attack = a3.iter().position(|v| v.abs() > 1e-3).unwrap();
    let hz = pitch(&a3[attack + 2400..attack + 2400 + 14400], RATE);
    assert!((hz - 220.0).abs() < 1.0, "A3 plays at {hz} Hz");
    let a4 = rig.play(69, 0.6);
    let attack = a4.iter().position(|v| v.abs() > 1e-3).unwrap();
    let hz = pitch(&a4[attack + 2400..attack + 2400 + 14400], RATE);
    assert!(
        (hz - 440.0).abs() < 2.0,
        "A4 is the recording an octave up: {hz} Hz"
    );
    assert_eq!(rig.starts("start-custom"), 2);
    // Change the definition: the same recording now claims to be C4 (60),
    // so A3 plays three semitones lower.
    let mut doc = definition("plucked", &[("samples/note.wav", 60, 0, 127)]);
    doc["name"] = "Plucked, retuned".into();
    std::fs::write(
        rig.temp.0.join("instruments/plucked/definition.json"),
        json_bytes(&doc),
    )
    .unwrap();
    let entry = rig.ready("plucked", entry.generation.unwrap());
    assert_eq!(entry.name, "Plucked, retuned");
    let lower = rig.play(57, 0.6);
    let attack = lower.iter().position(|v| v.abs() > 1e-3).unwrap();
    let hz = pitch(&lower[attack + 2400..attack + 2400 + 14400], RATE);
    let expected = 220.0 * 2f64.powf(-3.0 / 12.0);
    assert!(
        (hz - expected).abs() < 1.0,
        "retuned A3 plays at {hz} Hz, not {expected}"
    );
    // Only the definition changed: the recording was kept, not copied.
    let installs: Vec<_> = rig
        .host
        .commands
        .iter()
        .filter(|row| row["intent"]["kind"] == "install-library" && !bundled_row(row))
        .map(|row| row["intent"]["fresh"].as_u64().unwrap())
        .collect();
    assert_eq!(installs, [1, 0]);
    // Delete it: its notes stop being accepted; the player falls back to
    // the stock Piano (nothing plays an instrument that is gone).
    std::fs::remove_dir_all(rig.temp.0.join("instruments/plucked")).unwrap();
    assert!(rig.until(10.0, |rig| rig.entry("plucked").is_none()));
    assert!(rig
        .host
        .library_ids()
        .iter()
        .all(|id| note_instrument::suite(id).is_some()));
    assert!(rig
        .host
        .instruments()
        .read(|set| set.custom("plucked").is_none()));
    assert_eq!(rig.host.selected_choice().id(), "note-piano");
    assert!(rig.until(10.0, |rig| rig.host.used_instruments_bound()));
    let fallback = rig.play(57, 0.3);
    assert!(rms(&fallback) > 1e-4, "the fallback sounds");
    // Every recording came back and was dropped off the audio thread.
    rig.step(200);
    assert_eq!(rig.host.library_report()["live"], 0);
    assert_eq!(
        rig.host
            .port
            .shared
            .fault
            .load(std::sync::atomic::Ordering::Acquire),
        0
    );
    rig.drain();
}

#[test]
fn rapid_writes_settle_into_one_load_and_half_written_files_wait() {
    // A settle no gap between the writes below reaches, even on a slow
    // machine where a 20 ms sleep and two blocks take far longer.
    let settle = Duration::from_millis(500);
    let mut rig = Rig::timed("debounce", Timing { settle, ..fast() });
    let dir = rig.temp.0.join("instruments/busy");
    std::fs::create_dir_all(dir.join("samples")).unwrap();
    std::fs::write(
        dir.join("samples/note.wav"),
        wav(RATE, 1, Format::I16, &tone(RATE, 1, 220.0, 0.5, 0.5)),
    )
    .unwrap();
    // Ten versions, 20 ms apart (a tool saving as it goes).
    for k in 0..10 {
        let mut doc = definition("busy", &[("samples/note.wav", 57, 0, 127)]);
        doc["name"] = format!("Busy {k}").into();
        std::fs::write(dir.join("definition.json"), json_bytes(&doc)).unwrap();
        std::thread::sleep(Duration::from_millis(20));
        rig.step(2);
    }
    let entry = rig.ready("busy", 0);
    assert_eq!(entry.name, "Busy 9");
    rig.until(1.0, |_| false);
    let installs = rig.starts("install-library");
    assert_eq!(installs, 1, "the writes settle into one load");
    // A recording written in two halves: nothing is reported until it is
    // whole.
    let whole = wav(RATE, 1, Format::I16, &tone(RATE, 1, 330.0, 0.5, 0.5));
    write(
        &rig.temp.0,
        "halves",
        &[
            (
                "definition.json",
                json_bytes(&definition("halves", &[("samples/note.wav", 64, 0, 127)])),
            ),
            ("samples/note.wav", whole[..whole.len() / 2].to_vec()),
        ],
    );
    let quiet = rig.until(0.8, |rig| {
        rig.entry("halves")
            .is_some_and(|e| e.status != Status::Loading)
    });
    assert!(
        !quiet,
        "a half-written file is not an error yet: {:?}",
        rig.entry("halves")
    );
    std::fs::write(
        rig.temp.0.join("instruments/halves/samples/note.wav"),
        &whole,
    )
    .unwrap();
    rig.ready("halves", 0);
    // A file that stays broken past the grace period is reported.
    write(
        &rig.temp.0,
        "broken",
        &[
            (
                "definition.json",
                json_bytes(&definition("broken", &[("samples/note.wav", 64, 0, 127)])),
            ),
            ("samples/note.wav", whole[..100].to_vec()),
        ],
    );
    assert!(rig.until(8.0, |rig| rig
        .entry("broken")
        .is_some_and(|e| e.status == Status::Error)));
    let entry = rig.entry("broken").unwrap();
    assert_eq!(entry.errors[0].file, "samples/note.wav");
    assert!(!entry.playing);
}

#[test]
fn atomic_renames_install_and_replace_whole_versions() {
    let mut rig = Rig::new("rename");
    let instruments = rig.temp.0.join("instruments");
    // A folder written under a hidden name, then renamed into place.
    let staging = instruments.join(".incoming");
    for (name, bytes) in note_files("arrived", 220.0, 57) {
        let path = staging.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }
    rig.until(0.3, |_| false);
    assert!(rig.entry("arrived").is_none(), "hidden folders are ignored");
    std::fs::rename(&staging, instruments.join("arrived")).unwrap();
    let first = rig.ready("arrived", 0);
    // A definition replaced by renaming a temporary file over it.
    let dir = instruments.join("arrived");
    let mut doc = definition("arrived", &[("samples/note.wav", 57, 0, 127)]);
    doc["name"] = "Arrived again".into();
    std::fs::write(dir.join("definition.json.tmp"), json_bytes(&doc)).unwrap();
    rig.until(0.3, |_| false);
    assert_eq!(
        rig.entry("arrived").unwrap().generation,
        first.generation,
        "temporary files are ignored"
    );
    std::fs::rename(dir.join("definition.json.tmp"), dir.join("definition.json")).unwrap();
    let second = rig.ready("arrived", first.generation.unwrap());
    assert_eq!(second.name, "Arrived again");
    // A recording replaced the same way loads fresh.
    std::fs::write(
        dir.join("samples/.note.wav"),
        wav(RATE, 2, Format::F32, &tone(RATE, 2, 247.0, 0.8, 0.5)),
    )
    .unwrap();
    std::fs::rename(dir.join("samples/.note.wav"), dir.join("samples/note.wav")).unwrap();
    let third = rig.ready("arrived", second.generation.unwrap());
    assert_eq!(third.bytes, 38_400 * 2 * 4);
    let fresh: Vec<u64> = rig
        .host
        .commands
        .iter()
        .filter(|row| row["intent"]["kind"] == "install-library" && !bundled_row(row))
        .map(|row| row["intent"]["fresh"].as_u64().unwrap())
        .collect();
    assert_eq!(fresh, [1, 0, 1]);
}

#[test]
fn a_bad_new_version_keeps_the_previous_one_playing() {
    let mut rig = Rig::new("bad-version");
    write(&rig.temp.0, "steady", &note_files("steady", 220.0, 57));
    let good = rig.ready("steady", 0);
    rig.host
        .select_instrument(Choice::Custom("steady".into()))
        .unwrap();
    // An invalid edit: reported with its path; the good version plays on.
    let mut doc = definition("steady", &[("samples/note.wav", 57, 0, 127)]);
    doc["voice"]["envelope"]["level"] = "0.8 * nonsense".into();
    std::fs::write(
        rig.temp.0.join("instruments/steady/definition.json"),
        json_bytes(&doc),
    )
    .unwrap();
    assert!(rig.until(8.0, |rig| rig
        .entry("steady")
        .is_some_and(|e| e.status == Status::Error)));
    let entry = rig.entry("steady").unwrap();
    assert!(entry.playing, "the previous version still plays");
    assert_eq!(
        entry.errors[0].path.as_deref(),
        Some("$.voice.envelope.level"),
        "{:?}",
        entry.errors
    );
    assert_eq!(
        rig.host
            .instruments()
            .read(|s| s.custom("steady").unwrap().generation()),
        good.generation.unwrap()
    );
    let heard = rig.play(57, 0.4);
    assert!(rms(&heard) > 1e-3, "still sounds");
    // Fixing it installs the fix.
    std::fs::write(
        rig.temp.0.join("instruments/steady/definition.json"),
        json_bytes(&definition("steady", &[("samples/note.wav", 57, 0, 127)])),
    )
    .unwrap();
    let fixed = rig.ready("steady", good.generation.unwrap());
    assert!(fixed.errors.is_empty() && fixed.playing);
}

/// A library whose folder is not there at all (nothing written yet; a
/// drive not mounted) takes nothing for gone: the song keeps the id and
/// plays the fallback until the instrument arrives. (With the library's
/// folder there, an instrument whose own folder is gone plays the Piano:
/// `missing_tests.rs`.)
#[test]
fn a_song_keeps_a_missing_instruments_id_and_plays_the_fallback() {
    use note_core::looper;
    let mut rig = Rig::new("missing");
    assert!(!rig.temp.0.join("instruments").exists());
    let data = json!({"version":2,"length":4,"layers":[{"track":0,"notes":[{"id":1,"midi":60,"velocity":0.7,"beat":0,"duration":1}]}],
        "instruments":["not-here-yet",null]});
    let document: looper::Document = note_core::loop_format::sanitize(&data, 2).unwrap().into();
    rig.host
        .loop_command(looper::Command::Load(document, String::new()))
        .unwrap();
    rig.step(2);
    let view = rig.host.snapshot().looper.unwrap();
    assert_eq!(view.instrument_ids[0].as_deref(), Some("not-here-yet"));
    assert_eq!(view.instruments[0], Some(crate::control::FALLBACK));
    rig.host.loop_command(looper::Command::Play).unwrap();
    let start = rig.heard.len();
    rig.step(200);
    assert!(
        rms(&rig.heard[start..]) > 1e-4,
        "the track plays the fallback"
    );
    assert_eq!(rig.starts("start-custom"), 0);
    assert!(rig.host.events.iter().all(|row| row["kind"] != "fault"));
    // The id stays in the song (it saves and reopens with it).
    let saved = rig.host.snapshot().looper.unwrap().document;
    let saved = (*saved).as_ref().unwrap();
    assert_eq!(
        saved.instruments[0]
            .as_ref()
            .map(|id| String::from_utf16(&id.0).unwrap()),
        Some("not-here-yet".into())
    );
    // Once the instrument arrives, the same song plays it.
    write(
        &rig.temp.0,
        "not-here-yet",
        &note_files("not-here-yet", 220.0, 57),
    );
    rig.ready("not-here-yet", 0);
    rig.step(400);
    assert!(
        rig.starts("start-custom") > 0,
        "the track now plays its instrument"
    );
}

/// Load a folder written by `files` directly, outside the watched folder.
fn prepared(rig: &Rig, id: &str, files: &[(&str, Vec<u8>)]) -> Prepared {
    let dir = write(&rig.temp.0.join("direct"), id, files);
    load_instrument(&dir, RATE, Budget::DEFAULT, usize::MAX).unwrap()
}
fn sustained(id: &str, hz: f64, gain_db: f64) -> Vec<(&'static str, Vec<u8>)> {
    let mut doc = definition(id, &[("samples/long.wav", 57, 0, 127)]);
    doc["voice"]["sources"][0]["zones"][0]["gain_db"] = gain_db.into();
    vec![
        ("definition.json", json_bytes(&doc)),
        (
            "samples/long.wav",
            wav(RATE, 1, Format::F32, &tone(RATE, 1, hz, 6.0, 0.5)),
        ),
    ]
}
fn custom_starts(rig: &Rig) -> Vec<u64> {
    rig.host
        .commands
        .iter()
        .filter(|row| row["intent"]["kind"] == "start-custom")
        .map(|row| row["intent"]["generation"].as_u64().unwrap())
        .collect()
}
fn bind(rig: &mut Rig, id: &str, generation: u64) {
    assert!(
        rig.until(5.0, |rig| matches!(
            rig.host.library_outcome(id),
            crate::control::LibraryOutcome::Ready { generation: g, .. } if g == generation
        )),
        "{id} {generation}: {:?}",
        rig.host.library_outcome(id)
    );
}

#[test]
fn a_replacement_while_notes_sound_lets_them_finish_and_new_notes_use_it() {
    let mut rig = Rig::new("replace-sounding");
    let first = prepared(&rig, "held", &sustained("held", 220.0, 0.0));
    let g1 = rig.host.put_library(first).unwrap();
    bind(&mut rig, "held", g1);
    rig.host
        .select_instrument(Choice::Custom("held".into()))
        .unwrap();
    rig.host.player_on(57, 0.8).unwrap();
    rig.step(40);
    let before = rig.heard.len();
    rig.step(40);
    let ringing = rms(&rig.heard[before..]);
    // A new version (6 dB quieter recording, another tone) while it rings.
    let second = prepared(&rig, "held", &sustained("held", 330.0, -6.0));
    let g2 = rig.host.put_library(second).unwrap();
    assert!(g2 > g1);
    bind(&mut rig, "held", g2);
    let after = rig.heard.len();
    rig.step(40);
    let still = rms(&rig.heard[after..]);
    assert!(
        still > 0.5 * ringing,
        "the held note keeps ringing: {still} vs {ringing}"
    );
    let hz = pitch(&rig.heard[after..], RATE);
    assert!(
        (hz - 220.0).abs() < 1.5,
        "on its own version's recording: {hz} Hz"
    );
    // A new note plays the new version.
    rig.host.player_off(57).unwrap();
    rig.step(200);
    let heard = rig.play(57, 0.5);
    let attack = heard.iter().position(|v| v.abs() > 1e-3).unwrap();
    let hz = pitch(&heard[attack + 2400..attack + 19200], RATE);
    assert!((hz - 330.0).abs() < 1.5, "the new version: {hz} Hz");
    assert_eq!(custom_starts(&rig), [g1, g2]);
    // The first version's recording was retired once the second bound and
    // came back once its note finished.
    rig.step(400);
    assert_eq!(rig.host.library_report()["live"], 1);
    assert_eq!(
        rig.host
            .port
            .shared
            .fault
            .load(std::sync::atomic::Ordering::Acquire),
        0
    );
    rig.drain();
}

#[test]
fn a_removal_while_notes_sound_lets_them_finish() {
    let mut rig = Rig::new("remove-sounding");
    let first = prepared(&rig, "leaving", &sustained("leaving", 220.0, 0.0));
    let g = rig.host.put_library(first).unwrap();
    bind(&mut rig, "leaving", g);
    rig.host
        .select_instrument(Choice::Custom("leaving".into()))
        .unwrap();
    rig.host.player_on(57, 0.8).unwrap();
    rig.step(60);
    rig.host.remove_library("leaving").unwrap();
    let after = rig.heard.len();
    rig.step(60);
    assert!(
        rms(&rig.heard[after..]) > 1e-3,
        "the held note finishes on its recording"
    );
    assert_eq!(
        rig.host.library_report()["live"],
        1,
        "still read by the note"
    );
    rig.host.player_off(57).unwrap();
    rig.step(600);
    assert_eq!(
        rig.host.library_report()["live"],
        0,
        "returned once the note ended"
    );
    assert_eq!(
        rig.host.library_outcome("leaving"),
        crate::control::LibraryOutcome::Absent
    );
    // New notes play the fallback.
    let before = custom_starts(&rig).len();
    let heard = rig.play(60, 0.3);
    assert_eq!(custom_starts(&rig).len(), before);
    assert!(rms(&heard) > 1e-4);
    assert_eq!(
        rig.host
            .port
            .shared
            .fault
            .load(std::sync::atomic::Ordering::Acquire),
        0
    );
}

#[test]
fn a_replacement_the_engine_refuses_keeps_the_previous_version() {
    let mut rig = Rig::new("refused");
    let first = prepared(&rig, "kept", &sustained("kept", 220.0, 0.0));
    let g1 = rig.host.put_library(first).unwrap();
    bind(&mut rig, "kept", g1);
    rig.host
        .select_instrument(Choice::Custom("kept".into()))
        .unwrap();
    // A broken loader: the recording is not at the engine rate, so the
    // renderer rejects its installation (and the version cannot play).
    let mut bad = prepared(&rig, "kept", &sustained("kept", 330.0, 0.0));
    let samples: Vec<f32> = tone(44100, 1, 330.0, 1.0, 0.5);
    bad.zones[0].pcm =
        note_dsp::sample::Pcm::new(44100.0, samples.into_boxed_slice(), None).unwrap();
    bad.zones[0].identity.hash ^= 1;
    let g2 = rig.host.put_library(bad).unwrap();
    assert!(rig.until(5.0, |rig| matches!(
        rig.host.library_outcome("kept"),
        crate::control::LibraryOutcome::Refused {
            restored: Some(_),
            ..
        }
    )));
    let crate::control::LibraryOutcome::Refused {
        generation,
        restored: Some(g3),
        error,
    } = rig.host.library_outcome("kept")
    else {
        unreachable!()
    };
    assert_eq!(generation, g2);
    assert!(g3 > g2 && error.contains("rejected"), "{error}");
    // The restored version binds and plays the first recording.
    assert!(rig.until(5.0, |rig| rig.host.library_playing("kept")));
    let heard = rig.play(57, 0.5);
    let attack = heard.iter().position(|v| v.abs() > 1e-3).unwrap();
    let hz = pitch(&heard[attack + 2400..attack + 19200], RATE);
    assert!(
        (hz - 220.0).abs() < 1.5,
        "the previous version plays: {hz} Hz"
    );
    assert_eq!(*custom_starts(&rig).last().unwrap(), g3);
    // The rejected recording came back; the kept one is still installed.
    rig.step(400);
    assert_eq!(rig.host.library_report()["live"], 1);
    assert_eq!(
        rig.host
            .port
            .shared
            .fault
            .load(std::sync::atomic::Ordering::Acquire),
        0
    );
    rig.drain();
}

#[test]
fn keys_no_zone_covers_are_refused_quietly() {
    let mut rig = Rig::new("uncovered");
    let files = vec![
        (
            "definition.json",
            json_bytes(&definition("narrow", &[("samples/n.wav", 60, 55, 65)])),
        ),
        (
            "samples/n.wav",
            wav(RATE, 1, Format::I16, &tone(RATE, 1, 261.6, 0.5, 0.5)),
        ),
    ];
    let p = prepared(&rig, "narrow", &files);
    let g = rig.host.put_library(p).unwrap();
    bind(&mut rig, "narrow", g);
    rig.host
        .select_instrument(Choice::Custom("narrow".into()))
        .unwrap();
    let heard = rig.play(30, 0.2);
    assert!(rms(&heard) < 1e-6, "an uncovered key is silent");
    assert!(rig
        .host
        .events
        .iter()
        .any(|row| row["kind"] == "custom-note-refused"));
    let heard = rig.play(60, 0.3);
    assert!(rms(&heard) > 1e-3);
    assert_eq!(
        rig.host
            .port
            .shared
            .fault
            .load(std::sync::atomic::Ordering::Acquire),
        0
    );
}

#[test]
fn two_captured_instruments_with_the_same_zone_numbers_sound_together() {
    // Every captured definition numbers its zones from 0. Zones are owned
    // by token, never cached by key, so both hold zone 0 at once, and a
    // replacement of one (old and new version both holding zone 0) leaves
    // the other playing.
    let mut rig = Rig::new("two-captured");
    let a = prepared(&rig, "low-one", &sustained("low-one", 220.0, 0.0));
    let b = prepared(&rig, "high-one", &sustained("high-one", 330.0, 0.0));
    let ga = rig.host.put_library(a).unwrap();
    let gb = rig.host.put_library(b).unwrap();
    bind(&mut rig, "low-one", ga);
    bind(&mut rig, "high-one", gb);
    // The low one plays a long note on a track; the player plays the high
    // one over it.
    let song = json!({"version": 2, "length": 8, "layers": [{"track": 1, "notes": [
        {"id": 1, "midi": 57, "velocity": 0.8, "beat": 0, "duration": 7.5}]}],
        "instruments": [null, "low-one"]});
    let document: note_core::looper::Document =
        note_core::loop_format::sanitize(&song, 2).unwrap().into();
    rig.host
        .loop_command(note_core::looper::Command::Load(document, String::new()))
        .unwrap();
    rig.host
        .loop_command(note_core::looper::Command::Play)
        .unwrap();
    rig.step(20);
    rig.host
        .select_instrument(Choice::Custom("high-one".into()))
        .unwrap();
    rig.host.player_on(64, 0.8).unwrap();
    rig.step(30);
    let up = 2f64.powf(7.0 / 12.0);
    let start = rig.heard.len();
    rig.step(60);
    let both = rig.heard[start..].to_vec();
    // Both tones are in the mix: correlate with each.
    let energy = |hz: f64, x: &[f32]| {
        let (mut re, mut im) = (0.0, 0.0);
        for (i, v) in x.iter().enumerate() {
            let p = std::f64::consts::TAU * hz * i as f64 / f64::from(RATE);
            re += f64::from(*v) * p.cos();
            im += f64::from(*v) * p.sin();
        }
        (re * re + im * im).sqrt() / x.len() as f64
    };
    let (low, high, off) = (
        energy(220.0, &both),
        energy(330.0 * up, &both),
        energy(300.0, &both),
    );
    assert!(
        low > 20.0 * off && high > 20.0 * off,
        "220 Hz {low}, 494 Hz {high}, 300 Hz {off}"
    );
    // Replace the high one (new recording) while both ring: the low one
    // keeps sounding, unchanged.
    let b2 = prepared(&rig, "high-one", &sustained("high-one", 392.0, 0.0));
    let gb2 = rig.host.put_library(b2).unwrap();
    bind(&mut rig, "high-one", gb2);
    let start = rig.heard.len();
    rig.step(40);
    assert!(
        energy(220.0, &rig.heard[start..]) > 0.5 * low,
        "the other instrument plays on"
    );
    rig.host.player_off(64).unwrap();
    rig.host
        .loop_command(note_core::looper::Command::Stop(String::new()))
        .unwrap();
    rig.step(300);
    let heard = rig.play(57, 0.5);
    let attack = heard.iter().position(|v| v.abs() > 1e-3).unwrap();
    let hz = pitch(&heard[attack + 2400..attack + 19200], RATE);
    assert!(
        (hz - 392.0).abs() < 2.0,
        "the replaced instrument's new recording: {hz} Hz"
    );
    rig.host
        .select_instrument(Choice::Custom("low-one".into()))
        .unwrap();
    let heard = rig.play(57, 0.5);
    let attack = heard.iter().position(|v| v.abs() > 1e-3).unwrap();
    let hz = pitch(&heard[attack + 2400..attack + 19200], RATE);
    assert!(
        (hz - 220.0).abs() < 1.5,
        "the other one is untouched: {hz} Hz"
    );
    rig.step(400);
    assert_eq!(rig.host.library_report()["live"], 2);
    assert_eq!(
        rig.host
            .port
            .shared
            .fault
            .load(std::sync::atomic::Ordering::Acquire),
        0
    );
    rig.drain();
}

/// The fundamental of a harmonic tone by autocorrelation: the shortest lag
/// whose correlation is within 10 % of the best, refined parabolically.
fn fundamental(x: &[f32], rate: u32) -> f64 {
    let corr = |lag: usize| -> f64 {
        x[..x.len() - lag]
            .iter()
            .zip(&x[lag..])
            .map(|(a, b)| f64::from(*a) * f64::from(*b))
            .sum()
    };
    let (lo, hi) = ((rate / 1500) as usize, (rate / 50) as usize);
    let values: Vec<f64> = (lo..=hi).map(corr).collect();
    let best = values.iter().cloned().fold(f64::MIN, f64::max);
    let i = (1..values.len() - 1)
        .find(|&i| {
            values[i] >= 0.9 * best && values[i] >= values[i - 1] && values[i] >= values[i + 1]
        })
        .unwrap();
    let (a, b, c) = (values[i - 1], values[i], values[i + 1]);
    let offset = 0.5 * (a - c) / (a - 2.0 * b + c);
    f64::from(rate) / ((lo + i) as f64 + offset)
}

/// The fundamental partial's own frequency (Hz): the autocorrelation's
/// period finds the note (a 16' foot an octave down included), then the
/// partial there is read directly, as the power centroid of the
/// Hann-windowed spectrum within a semitone of it (a single partial's own
/// frequency; oscillators detuned around the note, their power-weighted
/// mean). Autocorrelation alone reads a period that weighs in every
/// partial: a stiff string's upper partials are sharp of the harmonic
/// series, so it reads sharp of the string's fundamental.
fn fundamental_partial(x: &[f32], rate: u32) -> f64 {
    let coarse = fundamental(x, rate);
    let n = x.len();
    let power = |hz: f64| {
        let (mut re, mut im) = (0.0, 0.0);
        for (i, v) in x.iter().enumerate() {
            let w = 0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / n as f64).cos();
            let (s, c) = (std::f64::consts::TAU * hz * i as f64 / f64::from(rate)).sin_cos();
            re += f64::from(*v) * w * c;
            im += f64::from(*v) * w * s;
        }
        re * re + im * im
    };
    let (mut sum, mut weighted) = (0.0, 0.0);
    for k in -100..=100 {
        let hz = coarse * 2f64.powf(f64::from(k) / 1200.0);
        let p = power(hz);
        sum += p;
        weighted += p * hz;
    }
    weighted / sum
}

/// The capture fitter's own output, loaded and played live: run with
/// `NOTE_FITTED_INSTRUMENT=<folder written by render-phrase fit>` (ignored
/// otherwise: it needs a fitted folder). The folder is copied into a
/// temporary library; each zone's root key plays at its pitch.
#[test]
#[ignore]
fn a_folder_the_capture_fitter_wrote_plays_live() {
    let source =
        PathBuf::from(std::env::var_os("NOTE_FITTED_INSTRUMENT").expect("NOTE_FITTED_INSTRUMENT"));
    let id = source.file_name().unwrap().to_string_lossy().into_owned();
    let mut rig = Rig::new("fitted");
    let target = rig.temp.0.join("instruments").join(&id);
    fn copy(from: &Path, to: &Path) {
        std::fs::create_dir_all(to).unwrap();
        for entry in std::fs::read_dir(from).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                copy(&path, &to.join(entry.file_name()));
            } else {
                std::fs::copy(&path, to.join(entry.file_name())).unwrap();
            }
        }
    }
    copy(&source, &target);
    let entry = rig.ready(&id, 0);
    println!("{id}: {:?}", entry);
    assert_eq!(entry.family, "sampled");
    let compiled =
        note_instrument::compile(&std::fs::read_to_string(target.join("definition.json")).unwrap())
            .unwrap();
    rig.host
        .select_instrument(Choice::Custom(id.clone()))
        .unwrap();
    for zone in compiled.sample_zones().unwrap() {
        let heard = rig.play(zone.root_key, 0.6);
        let attack = heard
            .iter()
            .position(|v| v.abs() > 1e-3)
            .expect("it sounds");
        let hz = fundamental(&heard[attack + 2400..attack + 19200], RATE);
        let expected = 440.0 * 2f64.powf((f64::from(zone.root_key) - 69.0) / 12.0);
        let cents = 1200.0 * (hz / expected).log2();
        println!(
            "zone {} root {}: {hz:.2} Hz ({cents:+.1} cents)",
            zone.file, zone.root_key
        );
        assert!(
            cents.abs() < 30.0,
            "{}: {hz} Hz against {expected}",
            zone.file
        );
    }
    assert_eq!(
        rig.host
            .port
            .shared
            .fault
            .load(std::sync::atomic::Ordering::Acquire),
        0
    );
}

/// Brightness proxy: the RMS of the first difference against the RMS (dB).
fn edge_db(x: &[f32]) -> f64 {
    let d: Vec<f32> = x.windows(2).map(|w| w[1] - w[0]).collect();
    20.0 * (rms(&d) / rms(x).max(1e-12)).log10()
}

/// The stock suite ships with the library: with an empty folder its
/// instruments are listed (bundled, read-only, with their player
/// controls), install on the host, play at pitch (the Piano through the
/// piano host's Salamander recordings), stay inside the voice and bus
/// budgets, and their pad moves the sound. A user folder with a suite id
/// never replaces one. (The signature instruments do not install:
/// their ids open on the suite.)
#[test]
fn the_suite_ships_and_plays_at_pitch_and_its_pad_moves_it() {
    use crate::control::sound::{SoundAction, SoundTarget};
    let mut rig = Rig::new("suite");
    for (id, json) in note_instrument::SUITE {
        let entry = rig.ready(id, 0);
        assert!(entry.bundled, "{id} is bundled");
        assert!(entry.errors.is_empty(), "{id}: {:?}", entry.errors);
        let names: Vec<&str> = entry.controls.iter().map(|c| c.name.as_str()).collect();
        // Phase 77 has no pad or knobs; three synths add Glide.
        if id == "note-phase-77" {
            assert!(names.is_empty(), "{id}");
        } else {
            let glides = ["note-star-saw", "note-parlor-poly", "note-waves"].contains(&id);
            let count = if glides { 6 } else { 5 };
            assert_eq!(names, note_instrument::CONTROL_NAMES[..count], "{id}");
        }
        let compiled = note_instrument::compile(json).unwrap();
        assert!(
            compiled.cost() <= note_instrument::cost::MAX_VOICE,
            "{id} voice"
        );
        assert!(
            compiled.chain().unwrap().cost() <= note_instrument::chain::bus_cost::MAX_BUS,
            "{id} bus"
        );
    }
    let listed = rig.library.catalog().snapshot().instruments;
    assert!(listed.iter().all(|e| e.bundled));
    // Listed in the suite's own order (Piano first), as every list shows it.
    let ids: Vec<&str> = listed.iter().map(|e| e.id.as_str()).collect();
    let order: Vec<&str> = note_instrument::SUITE.iter().map(|(id, _)| *id).collect();
    assert_eq!(ids, order);
    assert!(listed
        .iter()
        .all(|e| note_instrument::signature(&e.id).is_none()));
    // A user folder named for one is refused and only warned about.
    write(
        &rig.temp.0,
        "note-clav",
        &note_files("note-clav", 220.0, 57),
    );
    assert!(rig.until(10.0, |rig| rig
        .entry("note-clav")
        .is_some_and(|e| !e.warnings.is_empty())));
    let clav = rig.entry("note-clav").unwrap();
    assert_eq!(clav.status, Status::Ready);
    assert!(clav.bundled && clav.errors.is_empty());
    for (id, _) in note_instrument::SUITE {
        rig.host
            .select_instrument(Choice::Custom(id.to_string()))
            .unwrap();
        // The Piano loads its recordings as the old Piano does: let them decode.
        rig.until(5.0, |rig| {
            let s = rig.host.piano_snapshot();
            s.queued == 0 && s.preparing == 0
        });
        // Pitch is read at the pad's dry corner: at rest a chorus or a
        // cabinet bends the pitch it is heard at by up to its depth (the
        // Bells' shimmer chorus, 3.5 ms at 0.31 Hz, about 13 cents), and
        // where in its sweep the note lands depends on how long the chain
        // has run (a fresh chain now settles on silence first).
        // Strings adds independent vibrato and detuning to each desk.
        // Measure the tuning of one straight bow. Restore the section
        // and its vibrato for the normal pad sweeps below.
        let mut restore = Vec::new();
        if id != "note-phase-77" {
            let mut values = vec![("pad_x".into(), 0.0), ("pad_y".into(), 0.0)];
            if id == "note-strings" {
                for c in rig.entry(id).unwrap().controls {
                    if matches!(c.name.as_str(), "k1" | "k2") {
                        values.push((c.name.clone(), 0.0));
                        restore.push((c.name, c.default));
                    }
                }
            }
            rig.host
                .sound(SoundAction::Controls {
                    target: SoundTarget::Track(0),
                    values,
                })
                .unwrap();
        }
        rig.step(40);
        // Star Saw's three detuned saws beat against each other, and their
        // phases and detune follow the frame the key lands on, which depends
        // on how long the loads took. A second reads one point of the beat
        // (10 cents has been seen); eight seconds tell the saws apart, so the
        // reading is their power-weighted mean.
        let held = if id == "note-star-saw" { 8.0 } else { 1.0 };
        // A bow is never the same twice: its force, its speed and the hair's
        // noise are drawn from the frame the key lands on, which here depends
        // on how long the loads took. Over 80 bows the Strings read from 0.8
        // to 10.4 cents, 4 of them past the limit below, the middle one 4.6:
        // the section's tuning is the middle of five.
        let bows = if id == "note-strings" { 5 } else { 1 };
        let mut readings = Vec::new();
        for bow in 0..bows {
            if bow > 0 {
                // The last bow rings out.
                rig.step(400);
            }
            let a3 = rig.play(57, held);
            let attack = a3
                .iter()
                .position(|v| v.abs() > 1e-3)
                .unwrap_or_else(|| panic!("{id} sounds"));
            // Over most of the held second: a slow ensemble or chorus bends the
            // pitch it is heard at by its depth, so a short window reads where
            // in the sweep it lands (which moves with when the plan bound); a
            // longer one reads its centre.
            let span = if id == "note-star-saw" {
                7 * RATE as usize
            } else {
                38400
            };
            let body = &a3[attack + 4800..(attack + 4800 + span).min(a3.len())];
            readings.push(fundamental_partial(body, RATE));
        }
        readings.sort_by(f64::total_cmp);
        let hz = readings[readings.len() / 2];
        eprintln!("{id}: A3 at {:+.2} cents", 1200.0 * (hz / 220.0).log2());
        // In tune with A3 (an organ's 16' foot reads an octave down).
        let cents = 1200.0 * (hz / 220.0).log2();
        let off = cents - 1200.0 * (cents / 1200.0).round();
        assert!(
            off.abs() < 8.0,
            "{id}: A3 plays at {hz:.2} Hz ({cents:+.1} cents)"
        );
        // The pad, end to end: across from one pole to the other moves it
        // (Phase 77 has none: its Sound square moves its own fields).
        if id == "note-phase-77" {
            continue;
        }
        if !restore.is_empty() {
            rig.host
                .sound(SoundAction::Controls {
                    target: SoundTarget::Track(0),
                    values: restore,
                })
                .unwrap();
        }
        let mut heard = Vec::new();
        for x in [0.0, 1.0] {
            rig.host
                .sound(SoundAction::Controls {
                    target: SoundTarget::Track(0),
                    values: vec![("pad_x".into(), x), ("pad_y".into(), x)],
                })
                .unwrap();
            rig.step(40);
            let note = rig.play(57, 1.0);
            assert!(rms(&note) > 1e-4, "{id} at pad {x}");
            heard.push((20.0 * rms(&note).log10(), edge_db(&note)));
        }
        let moved = (heard[1].0 - heard[0].0)
            .abs()
            .max((heard[1].1 - heard[0].1).abs());
        assert!(moved > 0.3, "{id}: the pad moves the sound ({heard:?})");
        println!(
            "{id}: A3 {hz:.2} Hz; pad 0 -> 1: level {:+.1} dB, edge {:+.1} dB",
            heard[1].0 - heard[0].0,
            heard[1].1 - heard[0].1
        );
    }
    assert_eq!(
        rig.host
            .port
            .shared
            .fault
            .load(std::sync::atomic::Ordering::Acquire),
        0
    );
    // The player's own follow the suite, by id (one sorting before "note").
    write(&rig.temp.0, "aa-mine", &note_files("aa-mine", 220.0, 57));
    rig.ready("aa-mine", 0);
    let ids: Vec<String> = rig
        .library
        .catalog()
        .snapshot()
        .instruments
        .into_iter()
        .map(|e| e.id)
        .collect();
    assert_eq!(ids[..order.len()], order[..]);
    assert_eq!(ids[order.len()], "aa-mine");
    // The glass's hall and echo ring for seconds: let them before closing.
    rig.step((15 * RATE as usize) / BLOCK);
    rig.drain();
}

/// The player's library is not capped (residency.rs): 34 instruments of their
/// own beside the suite, each chosen in turn plays at pitch, and only what
/// is used is loaded (no recording held for the rest, the loaded count
/// bounded); then a song of four tracks on four of them plus Drums plays,
/// and a song on four others replaces it at once. Memory follows what is
/// used, not the library's size.
#[test]
fn a_library_of_any_size_plays_every_instrument_and_loads_only_what_is_used() {
    use crate::control::residency::LOADED_TARGET;
    const N: usize = 34;
    let mut rig = Rig::new("many");
    rig.step(4);
    let ids: Vec<String> = (0..N).map(|i| format!("own-{i:02}")).collect();
    for id in &ids {
        write(&rig.temp.0, id, &note_files(id, 220.0, 57));
    }
    assert!(
        rig.until(30.0, |rig| ids
            .iter()
            .all(|id| rig.entry(id).is_some_and(|e| e.status == Status::Ready))),
        "every instrument is listed ready"
    );
    // Listed, checked, parked: no recording held, nothing loaded.
    assert!(ids.iter().all(|id| !rig.entry(id).unwrap().loaded));
    assert_eq!(rig.host.library_report()["live"], 0, "no recording of an unused instrument");
    let loaded = |rig: &Rig| rig.host.instruments().read(|s| s.loaded_count());
    assert!(loaded(&rig) <= LOADED_TARGET);
    // Each one, chosen, plays A3 in tune.
    for id in &ids {
        let entry = rig.ready(id, 0);
        assert_eq!(entry.zones, 1);
        let a3 = rig.play(57, 0.6);
        let attack = a3
            .iter()
            .position(|v| v.abs() > 1e-3)
            .unwrap_or_else(|| panic!("{id} sounds"));
        let body = &a3[attack + 2400..attack + 2400 + 9600];
        let hz = fundamental_partial(body, RATE);
        let cents = 1200.0 * (hz / 220.0).log2();
        assert!(cents.abs() < 10.0, "{id}: A3 at {hz:.2} Hz");
        assert!(loaded(&rig) <= LOADED_TARGET, "loaded: {}", loaded(&rig));
        let live = rig.host.library_report()["live"].as_u64().unwrap() as usize;
        assert!(live <= LOADED_TARGET, "recordings held: {live}");
    }
    // A song of four tracks on four of them, and the drums.
    let song = |first: usize| -> note_core::looper::Document {
        let instruments: Vec<Value> = (0..4).map(|t| Value::from(ids[first + t].clone())).collect();
        let layers: Vec<Value> = (0..4)
            .map(|t| json!({"track": t, "notes": [{"id": t + 1, "midi": 57, "velocity": 0.8, "beat": t, "duration": 0.5}]}))
            .collect();
        note_core::loop_format::sanitize_audio(
            &json!({"version": 3, "length": 4, "tracks": 4, "layers": layers, "instruments": instruments}),
            note_core::config::TRACK_COUNT,
        )
        .unwrap()
        .into()
    };
    let open = |rig: &mut Rig, doc: note_core::looper::Document| {
        let view = rig.host.snapshot().looper.unwrap();
        let guard = crate::control::LoopLoadGuard {
            revision: view.revision,
            settings_revision: rig.host.settings_revision(),
        };
        rig.host.replace_loop_document(doc, 120.0, guard).unwrap();
    };
    open(&mut rig, song(10));
    rig.host
        .drum_hit(36, 0.9, note_core::drum_machine::Quantize::Off, 1.0, false)
        .ok();
    assert!(
        rig.until(10.0, |rig| rig.host.used_instruments_bound()),
        "the song's four instruments and the kit play: {:?}",
        rig.host.used_instruments()
    );
    let used = rig.host.used_instruments();
    for t in 0..4 {
        assert!(used.contains(&ids[10 + t]), "{used:?}");
    }
    assert!(used.iter().any(|id| note_instrument::kit(id).is_some()), "the kit: {used:?}");
    // Each track sounds through its own instrument.
    rig.host.loop_command(note_core::looper::Command::Play).unwrap();
    let start = rig.heard.len();
    rig.step((2.2 * f64::from(RATE) / BLOCK as f64) as usize);
    let heard = rig.heard[start..].to_vec();
    rig.host.loop_command(note_core::looper::Command::Stop(String::new())).unwrap();
    let beat = (0.5 * f64::from(RATE)) as usize;
    for t in 0..4 {
        let window = &heard[(t * beat).min(heard.len())..((t + 1) * beat).min(heard.len())];
        assert!(rms(window) > 1e-3, "track {} sounds", t + 1);
    }
    // Another song on four other instruments: they load, the old ones park
    // as needed, and nothing is refused.
    open(&mut rig, song(20));
    assert!(
        rig.until(10.0, |rig| rig.host.used_instruments_bound()),
        "the next song's instruments play"
    );
    assert!(loaded(&rig) <= note_instrument::live::SLOTS);
    assert!(ids.iter().all(|id| rig.entry(id).unwrap().errors.is_empty()));
    rig.drain();
}

/// Parked instruments follow their folders while unused: an edit is listed
/// (and plays once chosen), a broken edit keeps the last good version, a
/// removal takes it out of the set; a used one still swaps live.
#[test]
fn parked_instruments_follow_edits_and_removals_and_load_the_latest() {
    let mut rig = Rig::new("parked-edits");
    rig.step(4);
    write(&rig.temp.0, "shelf", &note_files("shelf", 220.0, 57));
    write(&rig.temp.0, "gone", &note_files("gone", 220.0, 57));
    assert!(rig.until(10.0, |rig| ["shelf", "gone"]
        .iter()
        .all(|id| rig.entry(id).is_some_and(|e| e.status == Status::Ready))));
    let first = rig.entry("shelf").unwrap();
    assert!(!first.loaded);
    // An edit while parked: listed, still parked.
    let dir = rig.temp.0.join("instruments/shelf");
    let mut doc: Value = serde_json::from_slice(&std::fs::read(dir.join("definition.json")).unwrap()).unwrap();
    doc["name"] = "Shelf two".into();
    std::fs::write(dir.join("definition.json"), json_bytes(&doc)).unwrap();
    assert!(rig.until(10.0, |rig| rig.entry("shelf").is_some_and(|e| e.name == "Shelf two" && e.status == Status::Ready)));
    assert!(!rig.entry("shelf").unwrap().loaded);
    // A broken edit while parked: the last good version is kept (and plays).
    let good = std::fs::read(dir.join("definition.json")).unwrap();
    doc["voice"]["envelope"]["level"] = "loud".into();
    std::fs::write(dir.join("definition.json"), json_bytes(&doc)).unwrap();
    assert!(rig.until(10.0, |rig| rig.entry("shelf").is_some_and(|e| e.status == Status::Error)));
    assert!(rig.entry("shelf").unwrap().playing, "the last good version is there");
    std::fs::write(dir.join("definition.json"), &good).unwrap();
    let entry = rig.ready("shelf", first.generation.unwrap());
    assert!(entry.loaded && entry.name == "Shelf two");
    assert!(rms(&rig.play(57, 0.4)) > 1e-3, "the latest version plays");
    // Removing a parked one: out of the listing and the set.
    std::fs::remove_dir_all(rig.temp.0.join("instruments/gone")).unwrap();
    assert!(rig.until(10.0, |rig| rig.entry("gone").is_none()));
    assert!(!rig.host.instruments().has("gone"));
    // The live-state file says what the app made of each.
    let status: Value = serde_json::from_slice(&std::fs::read(rig.temp.0.join(STATUS_FILE)).unwrap()).unwrap();
    assert_eq!(status["format"], "note.library-status/1");
    let shelf = status["instruments"].as_array().unwrap().iter().find(|e| e["id"] == "shelf").unwrap();
    assert_eq!((shelf["state"].as_str(), shelf["loaded"].as_bool()), (Some("playing"), Some(true)));
    let parked = status["instruments"].as_array().unwrap().iter().find(|e| e["stock"] == true && e["loaded"] == false).unwrap();
    assert_eq!(parked["state"], "parked");
    rig.drain();
}

/// Choosing a parked instrument with recordings starts its load (app
/// timing, not the tests' fast one): its row says Loading until it is
/// bound, then it plays. The time from the choice to playable is printed,
/// not limited: it is the machine's. A typical sampled instrument: three
/// zones, 2 s stereo 24-bit at 44.1 kHz each.
#[test]
fn choosing_a_parked_sampled_instrument_loads_it_at_once() {
    let temp = Temp::new("choose-load");
    let (renderer, port) = Renderer::new(RATE).unwrap();
    let mut host = Host::interactive(port, RATE, None).unwrap();
    let mut library = Library::start(Paths::at(&temp.0), Budget::DEFAULT, Timing::default()).unwrap();
    library.attach(RATE);
    library.pump(&mut host);
    let mut rig = Rig { renderer, host, library, heard: Vec::new(), temp };
    let tone2 = |hz| wav(44100, 2, Format::I24, &tone(44100, 2, hz, 2.0, 0.5));
    let files = vec![
        ("definition.json", json_bytes(&definition("three-zones", &[("samples/a.wav", 48, 0, 52), ("samples/b.wav", 57, 53, 64), ("samples/c.wav", 69, 65, 127)]))),
        ("samples/a.wav", tone2(130.81)),
        ("samples/b.wav", tone2(220.0)),
        ("samples/c.wav", tone2(440.0)),
    ];
    write(&rig.temp.0, "three-zones", &files);
    assert!(rig.until(10.0, |rig| rig.entry("three-zones").is_some_and(|e| e.status == Status::Ready)));
    assert!(!rig.entry("three-zones").unwrap().loaded, "parked until chosen");
    let mut times = Vec::new();
    for round in 0..3 {
        if round > 0 {
            // Back to parked: chose something else and let it fall out.
            rig.host.select_instrument(Choice::Builtin(crate::control::Instrument::Glass)).unwrap();
            let id = "three-zones";
            assert!(rig.until(5.0, |rig| {
                let _ = rig.host.park_for_tests(id);
                !rig.host.library_loaded(id) && rig.entry(id).is_some_and(|e| e.status == Status::Ready)
            }));
        }
        let chosen = Instant::now();
        rig.host.select_instrument(Choice::Custom("three-zones".into())).unwrap();
        // Inspect the first pump before until() advances four more audio
        // blocks. A fast read can already be bound by the fourth block.
        rig.step(1);
        let said_loading = rig.entry("three-zones").is_some_and(|e| e.status == Status::Loading);
        // A read that beat the first pump has nothing left to show.
        let loaded_already = rig.host.library_loaded("three-zones");
        assert!(rig.until(5.0, |rig| {
            matches!(rig.host.library_outcome("three-zones"), crate::control::LibraryOutcome::Ready { .. })
        }));
        let ms = chosen.elapsed().as_secs_f64() * 1000.0;
        println!("three-zones: chosen to playable in {ms:.0} ms (loading shown: {said_loading})");
        assert!(
            said_loading || loaded_already,
            "its row says Loading while its files are read"
        );
        times.push(ms);
        assert!(rms(&rig.play(57, 0.3)) > 1e-3);
    }
    println!("three-zones: chosen to playable {:?} ms", times.iter().map(|t| t.round()).collect::<Vec<_>>());
    rig.drain();
}

// ---------------------------------------------------------------------
// Delete (the Sound panel's Delete…): the tracks and the selection move to
// the stock Piano, the folder goes (to the Trash: here a scratch folder
// stands in for it), and the engine releases the instrument while the
// audio runs on.

/// The fault counter: nonzero once the renderer refused or dropped work.
fn faults(rig: &Rig) -> u32 {
    rig.host
        .port
        .shared
        .fault
        .load(std::sync::atomic::Ordering::Acquire)
}
/// Move instrument `id`'s folder out of the library, as the Trash does.
fn trash(rig: &Rig, id: &str) {
    let bin = rig.temp.0.join("scratch-trash");
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::rename(rig.temp.0.join("instruments").join(id), bin.join(id)).unwrap();
}
fn status_ids(rig: &Rig) -> Vec<String> {
    let status: Value =
        serde_json::from_slice(&std::fs::read(rig.temp.0.join(STATUS_FILE)).unwrap()).unwrap();
    status["instruments"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["id"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn deleting_an_instrument_a_track_plays_moves_it_to_the_piano_and_the_audio_runs_on() {
    use note_core::looper;
    let mut rig = Rig::new("delete-in-use");
    write(&rig.temp.0, "leaving", &sustained("leaving", 220.0, 0.0));
    rig.ready("leaving", 0);
    // The song: track 1 plays it, track 2 the Piano.
    let notes: Vec<Value> = (0..4)
        .map(|i| json!({"id": i + 1, "midi": 57, "velocity": 0.8, "beat": i, "duration": 0.9}))
        .collect();
    let data = json!({"version": 2, "length": 4,
        "layers": [{"track": 0, "notes": notes}, {"track": 1, "notes": [{"id": 9, "midi": 60, "velocity": 0.7, "beat": 0, "duration": 2}]}],
        "instruments": ["leaving", "note-piano"]});
    let document: looper::Document = note_core::loop_format::sanitize(&data, 2).unwrap().into();
    rig.host
        .loop_command(looper::Command::Load(document, String::new()))
        .unwrap();
    rig.step(2);
    rig.host.loop_command(looper::Command::Play).unwrap();
    // Notes have played on it, and one is held on the player.
    rig.step(200);
    rig.host.player_on(57, 0.8).unwrap();
    rig.step(40);
    assert!(custom_starts(&rig).len() > 1);
    assert!(rig.entry("leaving").unwrap().loaded);

    let moved = rig.host.leave_instrument("leaving").unwrap();
    assert_eq!(moved, [0], "only the track that played it moves");
    rig.step(4);
    let ids = rig.host.snapshot().looper.unwrap().instrument_ids;
    assert_eq!(ids[0].as_deref(), Some("note-piano"), "it plays the Piano now");
    assert_eq!(ids[1].as_deref(), Some("note-piano"));
    assert_eq!(rig.host.selected_choice().id(), "note-piano");
    // Its notes stay.
    let saved = rig.host.snapshot().looper.unwrap().document;
    let saved = (*saved).as_ref().unwrap();
    assert_eq!(saved.layers.iter().find(|l| l.track == 0.0).unwrap().notes.len(), 4);

    trash(&rig, "leaving");
    let before = rig.heard.len();
    assert!(rig.until(10.0, |rig| rig.entry("leaving").is_none()));
    assert!(!rig.host.instruments().has("leaving"));
    // The held note finishes on its recording, then everything is returned.
    rig.host.player_off(57).unwrap();
    rig.step(600);
    assert_eq!(rig.host.library_report()["live"], 0, "its recordings are retired");
    assert_eq!(
        rig.host.library_outcome("leaving"),
        crate::control::LibraryOutcome::Absent
    );
    // The audio never stopped: the song played on through all of it.
    let after = &rig.heard[before..];
    let second = (RATE as usize).min(after.len());
    for window in after.chunks(second) {
        if window.len() == second {
            assert!(rms(window) > 1e-4, "a silent second while the instrument left");
        }
    }
    assert_eq!(faults(&rig), 0);
    assert!(rig.host.events.iter().all(|row| row["kind"] != "fault"));
    assert!(!status_ids(&rig).contains(&"leaving".to_owned()), "its live state goes too");
    rig.drain();
}

#[test]
fn deleting_an_instrument_nothing_plays_only_takes_it_off_the_list() {
    let mut rig = Rig::new("delete-idle");
    write(&rig.temp.0, "idle", &note_files("idle", 220.0, 57));
    assert!(rig.until(10.0, |rig| rig
        .entry("idle")
        .is_some_and(|e| e.status == Status::Ready)));
    assert!(!rig.entry("idle").unwrap().loaded, "parked: nothing uses it");
    let chosen = rig.host.selected_choice();
    assert_eq!(rig.host.leave_instrument("idle").unwrap(), Vec::<usize>::new());
    assert_eq!(rig.host.selected_choice(), chosen, "the selection stays");
    trash(&rig, "idle");
    assert!(rig.until(10.0, |rig| rig.entry("idle").is_none()));
    assert!(!rig.host.instruments().has("idle"));
    assert!(rms(&rig.play(60, 0.3)) > 1e-4, "the player plays on");
    assert_eq!(faults(&rig), 0);
    rig.drain();
}

#[test]
fn a_closed_song_that_names_a_deleted_instrument_opens_on_the_piano() {
    use note_core::looper;
    let mut rig = Rig::new("delete-closed");
    write(&rig.temp.0, "here", &note_files("here", 220.0, 57));
    assert!(rig.until(10.0, |rig| rig.entry("here").is_some()));
    let paths = Paths::at(&rig.temp.0);
    let mut data = json!({"version": 2, "length": 4,
        "layers": [{"track": 0, "notes": [{"id": 1, "midi": 60, "velocity": 0.7, "beat": 0, "duration": 3}]}],
        "instruments": ["gone-one", "here", "glass", "rhodes", "note-piano", null]});
    let replaced = fallback_missing(&mut data, &paths);
    assert_eq!(replaced, ["gone-one"]);
    assert_eq!(
        data["instruments"],
        json!(["note-piano", "here", "glass", "rhodes", "note-piano", null]),
        "built-ins, the suite, old ids and instruments that are there stay"
    );
    assert!(fallback_missing(&mut data, &paths).is_empty(), "once is enough");
    // It opens and plays.
    let document: looper::Document = note_core::loop_format::sanitize(&data, 2).unwrap().into();
    rig.host
        .loop_command(looper::Command::Load(document, String::new()))
        .unwrap();
    rig.step(2);
    rig.host.loop_command(looper::Command::Play).unwrap();
    let start = rig.heard.len();
    rig.step(200);
    assert!(rms(&rig.heard[start..]) > 1e-4, "the track plays the Piano");
    assert_eq!(faults(&rig), 0);
    rig.drain();
}

/// A chain written into `<library>/chains` while the app
/// runs (note-mcp `put_chain`, another copy) reaches the Mixer's list
/// without a restart or a chain action in the app.
#[test]
fn a_chain_written_into_the_folder_reaches_the_mixers_list() {
    let mut rig = Rig::new("chains-watch");
    rig.step(4);
    let listed = |rig: &mut Rig| rig.host.rack_state().chains.iter().any(|c| c.id == "folder-tape");
    assert!(!listed(&mut rig));
    let dir = rig.temp.0.join("chains");
    std::fs::create_dir_all(&dir).unwrap();
    let doc = serde_json::json!({"format": "note.chain/1", "id": "folder-tape", "name": "Folder tape",
        "units": [{"type": "phaser", "rate": 0.3}]});
    std::fs::write(dir.join("folder-tape.json"), serde_json::to_vec(&doc).unwrap()).unwrap();
    assert!(rig.until(5.0, listed), "the written chain is listed");
}
