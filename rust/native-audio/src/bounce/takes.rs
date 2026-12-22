//! The song's takes in a bounce: which it plays, which are missing, and a
//! private folder of links the bounce host reads them from.
use super::Result;
use crate::audio_follow::{self, Plan};
use crate::control::audio_tracks::{take_path, TakeState};
use crate::control::Host;
use note_core::looper;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// The takes the bounce host's song plays (as it loaded the document).
pub(super) fn playing_takes(host: &Host) -> Vec<String> {
    host.snapshot()
        .looper
        .and_then(|l| l.document.as_ref().clone())
        .map(|d| take_ids(&d))
        .unwrap_or_default()
}
/// The takes the song plays that are missing.
pub(super) fn missing_takes(host: &Host) -> Vec<String> {
    let Some(audio) = host.audio_snapshot() else {
        return Vec::new();
    };
    playing_takes(host)
        .into_iter()
        .filter(|id| {
            audio
                .takes
                .iter()
                .any(|t| &t.id == id && t.state == TakeState::Missing)
        })
        .collect()
}
fn take_ids(document: &looper::Document) -> Vec<String> {
    let mut ids: Vec<String> = document
        .layers
        .iter()
        .filter(|l| l.active != Some(false))
        .filter_map(|l| l.audio.as_ref().map(|a| a.id.clone()))
        .collect();
    ids.sort();
    ids.dedup();
    ids
}

/// A private folder of links to the song's takes and their sidecars: the
/// bounce host reads its takes there, so it never recovers, numbers or
/// writes anything in the folder the live session records into. A take
/// whose file is gone gets no link: it is missing there too, and plays as
/// silence. A song whose takes follow a tempo not their own has the
/// session's own folder of versions: one the song has already played is not
/// made again, and one made here is there for the song. Removed when dropped
/// (the links, never what they name).
pub(super) struct Links {
    pub(super) dir: PathBuf,
}
impl Links {
    pub(super) fn new(source: &Path, document: &looper::Document, tempo: f64) -> Result<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let dir = std::env::temp_dir().join(format!(
            "note-bounce-takes-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&dir).map_err(|e| format!("Bounce take folder: {e}"))?;
        let links = Self { dir };
        let mut ids: Vec<&str> = document
            .layers
            .iter()
            .filter_map(|l| l.audio.as_ref().map(|a| a.id.as_str()))
            .collect();
        ids.sort_unstable();
        ids.dedup();
        for id in ids {
            let wav = take_path(source, id);
            if !wav.is_file() {
                continue;
            }
            for file in [wav, wav_sidecar(source, id)] {
                if file.exists() {
                    let name = file.file_name().ok_or("Invalid take file.")?;
                    link(&file, &links.dir.join(name))
                        .map_err(|e| format!("Bounce take {id}: {e}"))?;
                }
            }
        }
        let stretched = document.layers.iter().filter_map(|l| l.audio.as_ref()).any(|clip| {
            let take = audio_follow::source_of(source, &clip.id);
            !Plan::new(&clip.id, &take, clip.tempo, tempo).sound.is_own()
        });
        // Without the link, versions are made in this folder and go with it.
        let versions = audio_follow::folder(source);
        if stretched && fs::create_dir_all(&versions).is_ok() {
            let _ = link(&versions, &audio_follow::folder(&links.dir));
        }
        Ok(links)
    }
}
impl Drop for Links {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}
fn wav_sidecar(dir: &Path, id: &str) -> PathBuf {
    dir.join(format!("{id}.json"))
}
#[cfg(unix)]
pub(super) fn link(from: &Path, to: &Path) -> std::io::Result<()> {
    std::os::unix::fs::symlink(from, to)
}
#[cfg(not(unix))]
pub(super) fn link(from: &Path, to: &Path) -> std::io::Result<()> {
    fs::copy(from, to).map(|_| ())
}
