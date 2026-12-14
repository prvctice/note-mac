//! Native MIDI export. The control owner admits a revision; this ordinary worker
//! encodes that immutable snapshot and atomically publishes the chosen file.
use crate::session::{Command, Handle};
use note_native_audio::control::{Host, Instrument, LoopSnapshot};
use std::{
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    thread::{self, JoinHandle},
    time::Duration,
};

pub type Prepared = Result<LoopSnapshot, String>;
pub fn prepare(host: &Host, revision: u64) -> Prepared {
    let view = host.snapshot().looper.ok_or("No arrangement is open.")?;
    if !available(&view) {
        return Err("Stop recording and record some notes before exporting MIDI.".into());
    }
    if view.revision != revision {
        return Err("The arrangement changed. Please export again.".into());
    }
    Ok(view)
}
pub fn available(view: &LoopSnapshot) -> bool {
    matches!(
        view.state.state,
        note_core::looper::Mode::Paused | note_core::looper::Mode::Playing
    ) && view.state.beats > 0.0
        && (view
            .notes
            .iter()
            .any(|n| n.active != Some(false) && n.draft != Some(true) && n.open != Some(true))
            // A song's drums export as its channel-10 track.
            || view
                .document
                .as_ref()
                .as_ref()
                .is_some_and(|d| d.drums.is_some()))
}
pub struct Job(Option<JoinHandle<Result<PathBuf, String>>>);
impl Job {
    pub fn start(handle: &Handle, revision: u64, path: PathBuf) -> Result<Self, String> {
        let (reply, receiver) = mpsc::sync_channel(1);
        handle.request_export(Command::ExportMidi { revision, reply })?;
        thread::Builder::new()
            .name("note-midi-export".into())
            .spawn(move || {
                let view = receiver
                    .recv_timeout(Duration::from_secs(3))
                    .map_err(|_| {
                        "The native session did not acknowledge the export. Please retry."
                            .to_owned()
                    })??;
                write_snapshot(&view, &path)?;
                Ok(path)
            })
            .map(|worker| Self(Some(worker)))
            .map_err(|e| e.to_string())
    }
    pub fn poll(&mut self) -> Option<Result<PathBuf, String>> {
        self.0.as_ref().filter(|w| w.is_finished())?;
        Some(
            self.0
                .take()
                .unwrap()
                .join()
                .unwrap_or_else(|_| Err("The MIDI export worker stopped unexpectedly.".into())),
        )
    }
}
impl Drop for Job {
    fn drop(&mut self) {
        if let Some(worker) = self.0.take() {
            let _ = worker.join();
        }
    }
}
pub fn write_snapshot(view: &LoopSnapshot, path: &Path) -> Result<(), String> {
    // A MIDI track for each track the song uses.
    let instruments = view
        .instruments
        .iter()
        .take(view.state.tracks_in_use.unwrap_or(usize::MAX))
        .map(|i| i.unwrap_or(Instrument::Glass).id())
        .collect::<Vec<_>>();
    // It ends on the bar line after the music, not at the timeline's end.
    let bytes = note_core::session::arrangement_midi(
        view.tempo,
        note_native_audio::bounce::midi_end(view, None),
        &view.notes,
        &instruments,
    )?;
    publish(path, &bytes)
}
pub fn publish(path: &Path, bytes: &[u8]) -> Result<(), String> {
    match fs::symlink_metadata(path) {
        Ok(m) if !m.is_file() || m.file_type().is_symlink() => {
            return Err("Choose a regular MIDI file destination.".into())
        }
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.to_string()),
        _ => {}
    }
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let parent = path
        .parent()
        .ok_or("The export destination has no directory.")?;
    let temp = parent.join(format!(
        ".note-midi-{}-{}.tmp",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(&temp).map_err(|e| e.to_string())?;
    let result = file.write_all(bytes).and_then(|_| file.sync_all());
    drop(file);
    let result = result.and_then(|_| fs::rename(&temp, path));
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result.map_err(|e| format!("MIDI was not exported: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use note_core::looper::Command as LoopCommand;
    fn owner() -> (note_native_audio::render::Renderer, Host) {
        let (renderer, port) = note_native_audio::render::Renderer::new(48000).unwrap();
        let mut host = Host::interactive(port, 48000, None).unwrap();
        let doc = note_core::loop_format::sanitize(
            &serde_json::json!({"version":2,"length":8,
            "instruments":["glass","vibraphone"], "layers":[
                {"track":0,"notes":[{"id":1,"midi":60,"beat":1.25,"duration":0.5,"velocity":0.7}]},
                {"track":1,"notes":[{"id":2,"midi":67,"beat":6,"duration":1,"velocity":0.6}]}
            ]}),
            2,
        )
        .unwrap();
        host.loop_command(LoopCommand::Load(doc.into(), String::new()))
            .unwrap();
        (renderer, host)
    }
    #[test]
    fn export_acknowledges_one_revision_and_returns_a_real_file_without_changing_music() {
        let (_renderer, mut host) = owner();
        let before = host.snapshot().looper.unwrap();
        let (handle, commands) = Handle::for_test(1);
        let dir = std::env::temp_dir().join(format!("note-export-worker-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("parts.mid");
        let mut job = Job::start(&handle, before.revision, path.clone()).unwrap();
        let Command::ExportMidi { revision, reply } = commands.recv().unwrap() else {
            panic!("expected export request");
        };
        reply.send(prepare(&host, revision)).unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(3);
        loop {
            if let Some(result) = job.poll() {
                assert_eq!(result.unwrap(), path);
                break;
            }
            assert!(std::time::Instant::now() < deadline);
            thread::sleep(Duration::from_millis(5));
        }
        let midi = fs::read(&path).unwrap();
        let imported = note_core::midi_import::parse(&midi).unwrap();
        assert_eq!(imported.score.events.len(), 4);
        assert_eq!(host.snapshot().looper.unwrap().revision, before.revision);
        host.loop_command(LoopCommand::Mute(0.0, true)).unwrap();
        assert!(prepare(&host, before.revision).is_err());
        let current = host.snapshot().looper.unwrap();
        assert!(prepare(&host, current.revision).is_ok());
        host.loop_command(LoopCommand::Record).unwrap();
        assert!(prepare(&host, host.snapshot().looper.unwrap().revision).is_err());
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn failed_export_preserves_destination_and_does_not_leave_staging_files() {
        let dir = std::env::temp_dir().join(format!("note-export-test-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("arrangement.mid");
        publish(&path, b"first").unwrap();
        publish(&path, b"second").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"second");
        assert!(publish(&dir, b"must not replace directory").is_err());
        #[cfg(unix)]
        {
            let link = dir.join("link.mid");
            std::os::unix::fs::symlink(&path, &link).unwrap();
            assert!(publish(&link, b"must not replace linked file").is_err());
            assert_eq!(fs::read(&path).unwrap(), b"second");
        }
        assert!(!fs::read_dir(&dir).unwrap().any(|f| f
            .unwrap()
            .file_name()
            .to_string_lossy()
            .ends_with(".tmp")));
        fs::remove_dir_all(dir).unwrap();
    }
}
