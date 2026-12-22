//! The drum machine's sampler on disk: the user's audio files become pad
//! samples in the app's own content-addressed store, and the pads' sounds
//! become user kits. Ordinary threads only (the host runs imports and loads
//! on loader threads, `control/drum_samples.rs`).
//!
//! **Import** ([`import`]): a WAV, AIFF/AIFF-C or FLAC file (the app's
//! shared readers: `note_instrument::library::{wav, aiff}` and
//! `note_audio_assets`' FLAC decoder; the format is the file's magic bytes,
//! not its name), mono or stereo, any common rate and bit depth. MP3, M4A,
//! Ogg and other formats are refused in plain words. A recording longer
//! than [`MAX_SECONDS`] is trimmed to it with a [`FADE_SECONDS`] fade, not
//! refused. Silence before the hit is kept (the user chose the file).
//!
//! **Store** (`<audio>/samples/<hash>.wav`, beside the takes): the trimmed
//! recording at its own rate and channel count as a 32-bit float WAV; its
//! name is the SHA-256 of those bytes. One copy however many pads, songs or
//! kits use it, and the same file imported twice is the same copy. A song
//! names its samples by hash ([`note_core::drum_machine::PadSample`]), so it
//! plays after the original file is moved or deleted. Nothing removes a
//! stored sample.
//!
//! **Load** ([`load`]): a stored sample, resampled offline (windowed sinc,
//! `audio_input::resample`) to the engine's rate, as a [`Pcm`] ready to
//! publish to the renderer's sample bank.
//!
//! **User kits** ([`Kits`], `<data>/drum-kits/<id>.json`): a name and a
//! [`KitSound`] (the stock kit under the samples, every voice's controls,
//! choke group and sample). Ids are `user-<n>`, never reused: a song names
//! the kit it loaded, and must not find another there. Deleting one moves
//! its file to the Mac's Trash (`drum-kits/.last-id` keeps its number; an
//! earlier NOTE moved it to `drum-kits/trash/`); a song holds its own copy
//! of the kit's sounds, so no song changes. A kit from a kit file (`.notekit`,
//! `note_file::kinds::kit`) is added by [`Kits::adopt`]: a kit with the
//! same sound is that kit (nothing added), else a new kit, its name made
//! unique (`Basement kit 2`).
use crate::audio_input::resample::resample_offline;
use note_core::drum_machine::{sample_name, sanitize_name, valid_sample_hash, KitSound};
use note_dsp::sample::Pcm;
use note_instrument::library::{aiff, wav, write_atomic};
/// The store's names: SHA-256, the one content hash NOTE uses (the song
/// file format's, `note_file::hash`).
pub use note_file::hash::sha256;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// The longest recording a pad takes (seconds at its own rate); longer is
/// trimmed. Enough for any drum, a long crash or a reversed cymbal swell (a
/// pad is a one-shot, not a track), and what every drum hit may sound for:
/// its controller's backstop (`percussion::TAIL_SECONDS`) fades it out by
/// then.
pub const MAX_SECONDS: f64 = 15.0;
/// A trimmed recording's fade-out (raised cosine).
pub const FADE_SECONDS: f64 = 0.01;
/// The largest file an import reads.
const MAX_FILE_BYTES: u64 = 1 << 30;
/// The store's folder under the audio folder.
pub const SAMPLES_DIR: &str = "samples";

/// A decoded recording: its rate and one plane per channel (1 or 2).
#[derive(Clone, Debug, PartialEq)]
pub struct Audio {
    pub rate: u32,
    pub planes: Vec<Vec<f32>>,
}
impl Audio {
    pub fn frames(&self) -> usize {
        self.planes.first().map_or(0, Vec::len)
    }
    pub fn seconds(&self) -> f64 {
        self.frames() as f64 / f64::from(self.rate.max(1))
    }
}

/// What an import made: the stored sample's hash, the name to show, and
/// whether it was trimmed to [`MAX_SECONDS`].
pub struct Imported {
    pub hash: String,
    pub name: String,
    pub trimmed: bool,
    /// Already in the store (the same recording was imported before).
    pub existed: bool,
    /// The stored recording at the engine's rate.
    pub pcm: Pcm,
}
impl std::fmt::Debug for Imported {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Imported")
            .field("hash", &self.hash)
            .field("name", &self.name)
            .field("trimmed", &self.trimmed)
            .field("existed", &self.existed)
            .field("info", &self.pcm.info())
            .finish()
    }
}

/// Why a file cannot go on a pad, in plain words.
fn unsupported(bytes: &[u8]) -> String {
    let kind = if bytes.starts_with(b"ID3")
        || (bytes.len() > 1 && bytes[0] == 0xff && bytes[1] & 0xe0 == 0xe0)
    {
        Some("MP3")
    } else if bytes.get(4..8) == Some(b"ftyp") {
        Some("M4A or AAC")
    } else if bytes.starts_with(b"OggS") {
        Some("Ogg")
    } else if bytes.starts_with(b"caff") {
        Some("CAF")
    } else {
        None
    };
    match kind {
        Some(kind) => {
            format!("{kind} files can't go on a pad. Use a WAV, AIFF or FLAC file.")
        }
        None => "That isn't an audio file a pad can play. Use a WAV, AIFF or FLAC file.".into(),
    }
}

/// Decode WAV, AIFF/AIFF-C or FLAC bytes into mono or stereo planes.
pub fn decode(bytes: &[u8]) -> Result<Audio, String> {
    let unreadable = |e: String| format!("That file can't be read ({e}).");
    let interleaved = match bytes.get(0..4) {
        Some(b"RIFF") => wav::parse(bytes).map_err(|e| unreadable(e.message))?,
        Some(b"FORM") => aiff::parse(bytes).map_err(|e| unreadable(e.message))?,
        Some(b"fLaC") => {
            if bytes.len() < 42 {
                return Err(unreadable("the FLAC file is cut short".into()));
            }
            // STREAMINFO: the rate is 20 bits at byte 18.
            let rate = (u32::from(bytes[18]) << 12)
                | (u32::from(bytes[19]) << 4)
                | (u32::from(bytes[20]) >> 4);
            let pcm = note_audio_assets::decode_flac(bytes, f64::from(rate))
                .map_err(|e| unreadable(format!("FLAC: {e:?}")))?;
            let planes: Vec<Vec<f32>> = (0..pcm.info().channels)
                .filter_map(|c| pcm.channel(c).map(<[f32]>::to_vec))
                .collect();
            return checked(Audio { rate, planes });
        }
        _ => return Err(unsupported(bytes)),
    };
    let channels = usize::from(interleaved.channels);
    if !(1..=2).contains(&channels) {
        return Err(format!(
            "That file has {channels} channels. A pad takes mono or stereo."
        ));
    }
    let planes = (0..channels)
        .map(|c| {
            interleaved
                .samples
                .iter()
                .skip(c)
                .step_by(channels)
                .copied()
                .collect()
        })
        .collect();
    checked(Audio {
        rate: interleaved.rate,
        planes,
    })
}
fn checked(audio: Audio) -> Result<Audio, String> {
    if !(1..=2).contains(&audio.planes.len()) {
        return Err(format!(
            "That file has {} channels. A pad takes mono or stereo.",
            audio.planes.len()
        ));
    }
    if !(8000..=384_000).contains(&audio.rate) {
        return Err(format!(
            "That file's sample rate ({} Hz) is outside what a pad plays (8 to 384 kHz).",
            audio.rate
        ));
    }
    if audio.frames() < 2 {
        return Err("That file has no sound in it.".into());
    }
    Ok(audio)
}

/// Trim to [`MAX_SECONDS`] with a [`FADE_SECONDS`] raised-cosine fade
/// (true when it was trimmed); non-finite samples become 0.
pub fn trim(audio: &mut Audio) -> bool {
    for plane in &mut audio.planes {
        for x in plane.iter_mut().filter(|x| !x.is_finite()) {
            *x = 0.0;
        }
    }
    let rate = f64::from(audio.rate);
    let cap = (MAX_SECONDS * rate) as usize;
    if audio.frames() <= cap {
        return false;
    }
    let fade = ((FADE_SECONDS * rate) as usize).max(1);
    for plane in &mut audio.planes {
        plane.truncate(cap);
        for k in 0..fade {
            // From 1 down to 0 at the last frame.
            let t = (k + 1) as f64 / fade as f64;
            let g = 0.5 * (1.0 + (std::f64::consts::PI * t).cos());
            let i = cap - fade + k;
            plane[i] = (f64::from(plane[i]) * g) as f32;
        }
    }
    true
}

/// The store's form: a 32-bit float WAV of `audio` (mono or stereo, its
/// own rate). The same recording always makes the same bytes.
pub fn encode(audio: &Audio) -> Vec<u8> {
    let channels = audio.planes.len() as u16;
    let frames = audio.frames();
    let block = 4 * u32::from(channels);
    let data = frames as u32 * block;
    let mut out = Vec::with_capacity(44 + data as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&3u16.to_le_bytes()); // IEEE float
    out.extend_from_slice(&channels.to_le_bytes());
    out.extend_from_slice(&audio.rate.to_le_bytes());
    out.extend_from_slice(&(audio.rate * block).to_le_bytes());
    out.extend_from_slice(&(block as u16).to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data.to_le_bytes());
    for i in 0..frames {
        for plane in &audio.planes {
            out.extend_from_slice(&plane[i].to_le_bytes());
        }
    }
    out
}

/// The stored file of sample `hash` in `store`.
pub fn stored_path(store: &Path, hash: &str) -> PathBuf {
    store.join(format!("{hash}.wav"))
}

/// `audio` (planes at `audio.rate`) as a [`Pcm`] at the engine's `rate`.
pub fn to_engine(audio: &Audio, rate: u32) -> Result<Pcm, String> {
    let channels = audio.planes.len();
    let ratio = f64::from(rate) / f64::from(audio.rate);
    let planes: Vec<Vec<f32>> = if audio.rate == rate {
        audio.planes.clone()
    } else {
        let mut interleaved = Vec::with_capacity(audio.frames() * channels);
        for i in 0..audio.frames() {
            for plane in &audio.planes {
                interleaved.push(plane[i]);
            }
        }
        let out = resample_offline(&interleaved, channels, ratio);
        (0..channels)
            .map(|c| out.iter().skip(c).step_by(channels).copied().collect())
            .collect()
    };
    let mut planes = planes.into_iter();
    let left = planes.next().unwrap_or_default();
    let right = planes.next();
    Pcm::new(
        f64::from(rate),
        left.into_boxed_slice(),
        right.map(Vec::into_boxed_slice),
    )
    .map_err(|e| format!("The sample could not be prepared ({e:?})."))
}

/// Import the audio file at `path` into `store` (made if absent) and
/// prepare it at the engine's `rate`. The display name is the file's name.
pub fn import(path: &Path, store: &Path, rate: u32) -> Result<Imported, String> {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .and_then(sample_name)
        .unwrap_or_else(|| "Sample".into());
    let len = std::fs::metadata(path)
        .map_err(|_| format!("{name} can't be opened. It may have been moved or deleted."))?
        .len();
    if len > MAX_FILE_BYTES {
        return Err(format!("{name} is too large to read (over 1 GB)."));
    }
    let bytes = std::fs::read(path)
        .map_err(|_| format!("{name} can't be opened. It may have been moved or deleted."))?;
    let mut audio = decode(&bytes).map_err(|e| format!("{name}: {e}"))?;
    drop(bytes);
    let trimmed = trim(&mut audio);
    let stored = encode(&audio);
    let hash = sha256(&stored);
    let target = stored_path(store, &hash);
    let existed = target.is_file();
    if !existed {
        std::fs::create_dir_all(store)
            .and_then(|_| write_atomic(&target, &stored))
            .map_err(|e| format!("The sample could not be saved ({e})."))?;
    }
    let pcm = to_engine(&audio, rate)?;
    Ok(Imported {
        hash,
        name,
        trimmed,
        existed,
        pcm,
    })
}

/// Load stored sample `hash` from `store` at the engine's `rate`.
pub fn load(store: &Path, hash: &str, rate: u32) -> Result<Pcm, String> {
    if !valid_sample_hash(hash) {
        return Err("Not a sample.".into());
    }
    let path = stored_path(store, hash);
    let bytes = std::fs::read(&path).map_err(|_| "The sample's file is missing.".to_string())?;
    let audio = decode(&bytes)?;
    to_engine(&audio, rate)
}

/// A saved user kit.
#[derive(Clone, Debug, PartialEq)]
pub struct UserKit {
    pub id: String,
    pub name: String,
    pub sound: KitSound,
}

/// In the kits' folder: the highest number of a deleted kit.
const LAST_ID: &str = ".last-id";
/// The user kits' folder (`<data>/drum-kits`).
#[derive(Clone, Debug)]
pub struct Kits {
    dir: PathBuf,
}
/// User kit ids: `user-<n>`.
pub fn valid_user_kit(id: &str) -> bool {
    id.strip_prefix("user-")
        .is_some_and(|n| !n.is_empty() && n.len() <= 9 && n.bytes().all(|b| b.is_ascii_digit()))
}
const KIT_FORMAT: &str = "note-drum-kit";
impl Kits {
    pub fn new(dir: PathBuf) -> Self {
        Self { dir }
    }
    pub fn dir(&self) -> &Path {
        &self.dir
    }
    fn path(&self, id: &str) -> PathBuf {
        self.dir.join(format!("{id}.json"))
    }
    fn read(&self, id: &str) -> Option<UserKit> {
        let text = std::fs::read_to_string(self.path(id)).ok()?;
        let value: Value = serde_json::from_str(&text).ok()?;
        if value["format"] != KIT_FORMAT {
            return None;
        }
        Some(UserKit {
            id: id.to_owned(),
            name: value["name"]
                .as_str()
                .and_then(sanitize_name)
                .unwrap_or_else(|| "Kit".into()),
            sound: KitSound::read(&value["sound"])?,
        })
    }
    /// Every readable user kit, oldest first (unreadable files are left
    /// alone and skipped).
    pub fn list(&self) -> Vec<UserKit> {
        let mut ids: Vec<(u64, String)> = std::fs::read_dir(&self.dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| {
                let name = e.file_name().into_string().ok()?;
                let id = name.strip_suffix(".json")?;
                if !valid_user_kit(id) {
                    return None;
                }
                Some((id[5..].parse().ok()?, id.to_owned()))
            })
            .collect();
        ids.sort();
        ids.into_iter().filter_map(|(_, id)| self.read(&id)).collect()
    }
    pub fn get(&self, id: &str) -> Option<UserKit> {
        valid_user_kit(id).then(|| self.read(id))?
    }
    fn write(&self, kit: &UserKit) -> Result<(), String> {
        let value = json!({"format":KIT_FORMAT,"version":1,"name":kit.name,"sound":kit.sound});
        let text = serde_json::to_string_pretty(&value).map_err(|e| e.to_string())?;
        std::fs::create_dir_all(&self.dir)
            .and_then(|_| write_atomic(&self.path(&kit.id), text.as_bytes()))
            .map_err(|e| format!("The kit could not be saved ({e})."))
    }
    /// Save `sound` as a new kit called `name`: its id.
    pub fn save(&self, name: &str, sound: KitSound) -> Result<UserKit, String> {
        let name = sanitize_name(name).ok_or("Give the kit a name.")?;
        // Never reuse an id: past every kit, kept or deleted.
        let used = |dir: &Path| -> u64 {
            std::fs::read_dir(dir)
                .into_iter()
                .flatten()
                .flatten()
                .filter_map(|e| {
                    let name = e.file_name().into_string().ok()?;
                    name.strip_suffix(".json")?
                        .strip_prefix("user-")?
                        .parse::<u64>()
                        .ok()
                })
                .max()
                .unwrap_or(0)
        };
        let next = used(&self.dir).max(used(&self.dir.join("trash"))).max(self.last_deleted()) + 1;
        let kit = UserKit {
            id: format!("user-{next}"),
            name,
            sound,
        };
        self.write(&kit)?;
        Ok(kit)
    }
    /// Save `sound` over user kit `id`: its id, name and file stay. Stock kits are not user kits and are refused.
    pub fn update(&self, id: &str, sound: KitSound) -> Result<UserKit, String> {
        if !valid_user_kit(id) {
            return Err("Built-in kits can't be changed. Use Save kit as… to keep this as a kit of yours.".into());
        }
        let mut kit = self.get(id).ok_or("That kit is gone.")?;
        kit.sound = sound;
        self.write(&kit)?;
        Ok(kit)
    }
    pub fn rename(&self, id: &str, name: &str) -> Result<UserKit, String> {
        let mut kit = self.get(id).ok_or("That kit is gone.")?;
        kit.name = sanitize_name(name).ok_or("Give the kit a name.")?;
        self.write(&kit)?;
        Ok(kit)
    }
    /// Add a kit that came in a kit file: the kit already kept with this
    /// very sound (whatever it is called now: a kit is its sound), else a
    /// new kit called `name`, or `name 2` … when another kit has that name.
    /// Never over a kept kit. Answers the kit and whether it was there.
    pub fn adopt(&self, name: &str, sound: KitSound) -> Result<(UserKit, bool), String> {
        let name = sanitize_name(name).ok_or("Give the kit a name.")?;
        let kept = self.list();
        if let Some(kit) = kept.iter().find(|k| k.sound == sound) {
            return Ok((kit.clone(), true));
        }
        let taken = |n: &str| kept.iter().any(|k| k.name == n);
        let free = std::iter::once(name.clone())
            .chain((2..1000).map(|n| {
                let suffix = format!(" {n}");
                let room = note_core::drum_machine::MAX_NAME.saturating_sub(suffix.chars().count());
                format!("{}{suffix}", name.chars().take(room).collect::<String>().trim_end())
            }))
            .find(|n| !taken(n))
            .ok_or("You have too many kits with this name already.")?;
        Ok((self.save(&free, sound)?, false))
    }
    /// The highest number of a kit that went to the Mac's Trash.
    fn last_deleted(&self) -> u64 {
        std::fs::read_to_string(self.dir.join(LAST_ID))
            .ok()
            .and_then(|n| n.trim().parse().ok())
            .unwrap_or(0)
    }
    /// Delete kit `id`: `trash` moves its file away (songs keep their
    /// samples). Its number is written down first; when either fails the kit
    /// stays. Answers its name.
    pub fn delete(&self, id: &str, trash: impl FnOnce(&Path) -> std::io::Result<()>) -> Result<String, String> {
        let kit = self.get(id).ok_or("That kit is gone.")?;
        let number = id["user-".len()..].parse().unwrap_or(0).max(self.last_deleted());
        write_atomic(&self.dir.join(LAST_ID), number.to_string().as_bytes())
            .and_then(|()| trash(&self.path(id)))
            .map_err(|_| "macOS couldn't move the kit to the Trash. Nothing was deleted.")?;
        Ok(kit.name)
    }
}

#[cfg(test)]
mod tests;
