//! Settings' native questions (`desktop_settings {version, request}`; the
//! client is src/desktop/settings.ts): the audio outputs and the open
//! output's readings, the two folders NOTE keeps (shown in Finder by id: a
//! path never crosses from the page), whether the MCP server ships beside
//! the app and the command that registers it, the assistants it is
//! connected to (Settings → Assistant: connect, disconnect, last used;
//! src/assistant.rs), whether the MP3 add-on is there (Settings → Export
//! offers MP3 only then), and the app's version, with whether this copy is a
//! release build (the page checks for updates only then).
//!
//! Any window may ask: Settings pops out like any panel. Ableton Link is a
//! session-only choice. Choosing an output stays `selectOutput` (desktop_command).
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// The folders a page may ask to see in Finder, by id.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Folder {
    /// The instrument library's instruments (`NOTE_LIBRARY_DIR` or the app's
    /// data folder, then `instruments`).
    Instruments,
    /// The songs (the app's data folder, then `songs`).
    Songs,
    /// The file the last song export wrote, selected in its folder (the
    /// Export screen's Show in Finder).
    Export,
}

/// Every request is a struct variant, even with no fields: serde ignores
/// unknown fields beside the tag of a unit variant.
#[derive(Debug, Deserialize)]
#[serde(tag = "action", rename_all = "camelCase", deny_unknown_fields)]
pub enum Request {
    Outputs {},
    LinkStatus {},
    SetLinkAudio { enabled: bool },
    SetMidiOut { enabled: bool },
    SetLink {
        enabled: bool,
        #[serde(rename = "syncStartStop")]
        sync_start_stop: bool,
    },
    Reveal { folder: Folder },
    Paths {},
    Mcp {},
    About {},
    Exports {},
    /// Settings → Assistant: the server, each assistant's link, last used.
    Assistant {},
    /// Connects an assistant to this copy's server (then the new state).
    Connect { assistant: crate::assistant::Which },
    /// Takes NOTE out of an assistant (then the new state).
    Disconnect { assistant: crate::assistant::Which },
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Device {
    pub id: String,
    pub name: String,
    pub system_default: bool,
}
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Reading {
    pub name: String,
    pub sample_rate: u32,
    /// The callback size in use (what the device hands NOTE's callback);
    /// None before the first callback of a device at its own default.
    pub buffer_frames: Option<u32>,
}
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Outputs {
    pub devices: Vec<Device>,
    /// None: NOTE follows the system default.
    pub selected: Option<String>,
    /// None while no output is open.
    pub current: Option<Reading>,
}
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Paths {
    pub instruments: String,
    pub songs: String,
}
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Mcp {
    pub installed: bool,
    pub path: Option<String>,
    pub command: Option<String>,
}
/// What this copy of NOTE can export beyond what is built in.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Exports {
    /// The MP3 add-on (NOTE.app/Contents/Frameworks/libnote_mp3.dylib) loads.
    pub mp3: bool,
}
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct About {
    pub name: String,
    pub version: String,
    /// A release build (`release_build`): the page then checks for updates
    /// once a day (src/ui/update-notice.ts). Development, QA and test builds
    /// never do.
    pub release: bool,
}

/// The file a release bundle carries to say it is one:
/// `scripts/package-desktop.mjs --release` writes
/// NOTE.app/Contents/Resources/release.json, `{"version": "<x.y.z>"}`, and
/// every other bundle goes without it.
pub const RELEASE_FILE: &str = "release.json";
/// This copy is a release build: its executable is in a bundle's
/// Contents/MacOS, and the bundle's release file names the version it runs
/// as. A development run (`cargo run`, no bundle), a development or QA
/// bundle, or a release file left from another version: not a release.
pub fn release_build(exe_dir: Option<&Path>, version: &str) -> bool {
    let Some(dir) = exe_dir.filter(|dir| dir.file_name().is_some_and(|name| name == "MacOS")) else {
        return false;
    };
    std::fs::read(dir.join("../Resources").join(RELEASE_FILE))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
        .is_some_and(|file| file["version"].as_str() == Some(version))
}

/// The MCP server's file name beside the app's executable
/// (`package-desktop.mjs --with-mcp`: NOTE.app/Contents/MacOS/note-mcp).
pub const MCP_FILE: &str = "note-mcp";

/// Where a folder is, from the app's data folder.
pub fn folder(data_dir: &Path, folder: Folder) -> PathBuf {
    match folder {
        Folder::Instruments => note_native_audio::library::Paths::resolve(data_dir).instruments,
        Folder::Songs => data_dir.join(note_native_window::songs::DIR),
        // Not a folder of NOTE's: the last export's file (songs::State).
        Folder::Export => data_dir.to_path_buf(),
    }
}
/// A path to show: the home folder as `~`.
pub fn display(path: &Path, home: Option<&Path>) -> String {
    match home.and_then(|home| path.strip_prefix(home).ok()) {
        Some(rest) if rest.as_os_str().is_empty() => "~".into(),
        Some(rest) => format!("~/{}", rest.display()),
        None => path.display().to_string(),
    }
}
/// A word a POSIX shell reads back as itself: as it is when it holds only
/// safe characters, else in single quotes.
pub fn shell_word(word: &str) -> String {
    let safe = !word.is_empty()
        && word
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "_@%+=:,./-".contains(c));
    if safe {
        word.into()
    } else {
        format!("'{}'", word.replace('\'', r"'\''"))
    }
}
/// The MCP server's file beside the executable in `exe_dir`, if it is there.
pub fn server(exe_dir: Option<&Path>) -> Option<PathBuf> {
    exe_dir.map(|dir| dir.join(MCP_FILE)).filter(|p| p.is_file())
}
/// The MCP server beside the executable in `exe_dir`, if it is there, and
/// the line that registers it with Claude Code for every folder.
pub fn mcp(exe_dir: Option<&Path>) -> Mcp {
    let found = server(exe_dir);
    Mcp {
        installed: found.is_some(),
        command: found.as_deref().map(crate::assistant::add_line),
        path: found.map(|p| p.display().to_string()),
    }
}
/// Where the assistant files are, for this app's data folder.
fn places(data_dir: &Path) -> Result<crate::assistant::Places, String> {
    let home = home().ok_or("NOTE could not find your home folder.")?;
    let config = std::env::var_os("CLAUDE_CONFIG_DIR").filter(|d| !d.is_empty()).map(PathBuf::from);
    let codex = std::env::var_os("CODEX_HOME").filter(|d| !d.is_empty()).map(PathBuf::from);
    Ok(crate::assistant::Places::new(&home, data_dir, config.as_deref(), codex.as_deref()))
}
/// The outputs, from the system's list and the session's output state.
pub fn outputs(
    devices: Vec<note_native_audio::device::OutputDevice>,
    output: Option<&note_native_audio::device::OutputStatus>,
) -> Outputs {
    Outputs {
        devices: devices
            .into_iter()
            .map(|d| Device { id: d.id, name: d.name, system_default: d.system_default })
            .collect(),
        selected: output.and_then(|o| o.selected.clone()),
        current: output.filter(|o| o.available).map(|o| Reading {
            name: o.info.name.clone(),
            sample_rate: o.info.sample_rate,
            buffer_frames: o.info.buffer_frames,
        }),
    }
}

fn home() -> Option<PathBuf> {
    std::env::var_os("HOME").filter(|h| !h.is_empty()).map(PathBuf::from)
}

/// Shows the folder in Finder (made first when missing, as an empty
/// library has none yet).
fn reveal(path: &Path) -> Result<(), String> {
    std::fs::create_dir_all(path).map_err(|e| format!("NOTE could not make that folder: {e}"))?;
    show(path, "Finder could not show that folder.")
}
/// Selects `path` in its Finder window.
pub(crate) fn show(path: &Path, refused: &str) -> Result<(), String> {
    let status = std::process::Command::new("/usr/bin/open")
        .arg("-R")
        .arg(path)
        .status()
        .map_err(|e| format!("Finder could not be asked: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(refused.into())
    }
}

#[tauri::command]
pub async fn desktop_settings(
    version: u32,
    request: Request,
    app: tauri::AppHandle,
    state: tauri::State<'_, crate::Desktop>,
    songs: tauri::State<'_, crate::songs::State>,
) -> Result<serde_json::Value, String> {
    if version != note_desktop_protocol::VERSION {
        return Err("Unsupported NOTE desktop bridge version".into());
    }
    match request {
        Request::LinkStatus {} | Request::SetLink { .. }
        | Request::SetLinkAudio { .. } | Request::SetMidiOut { .. } => {
            use note_native_window::session::LinkSetting;
            let config = match request {
                Request::SetLink { enabled, sync_start_stop } => LinkSetting::Clock { enabled, sync_start_stop },
                Request::SetLinkAudio { enabled } => LinkSetting::Audio(enabled),
                Request::SetMidiOut { enabled } => LinkSetting::Midi(enabled),
                _ => LinkSetting::Status,
            };
            let reply = state.handle.request_link(config)?;
            tauri::async_runtime::spawn_blocking(move || {
                reply
                    .recv_timeout(std::time::Duration::from_secs(5))
                    .map_err(|_| "The music session did not respond. Try again.".to_owned())?
            })
            .await
            .map_err(|e| e.to_string())?
        }
        Request::Outputs {} => {
            let devices = tauri::async_runtime::spawn_blocking(note_native_audio::device::output_devices)
                .await
                .map_err(|e| e.to_string())??;
            let output = state.handle.snapshot().output;
            Ok(json(outputs(devices, output.as_ref())))
        }
        Request::Reveal { folder: Folder::Export } => {
            let path = songs
                .exports.last()
                // A file, or a stems folder.
                .filter(|p| p.is_file() || p.is_dir())
                .ok_or("That export is no longer there. Export the song again to make it.")?;
            tauri::async_runtime::spawn_blocking(move || show(&path, "Finder could not show that file."))
                .await
                .map_err(|e| e.to_string())??;
            Ok(serde_json::Value::Null)
        }
        Request::Reveal { folder: which } => {
            let path = folder(&state.data_dir, which);
            tauri::async_runtime::spawn_blocking(move || reveal(&path))
                .await
                .map_err(|e| e.to_string())??;
            Ok(serde_json::Value::Null)
        }
        Request::Paths {} => {
            let home = home();
            let shown = |f| display(&folder(&state.data_dir, f), home.as_deref());
            Ok(json(Paths { instruments: shown(Folder::Instruments), songs: shown(Folder::Songs) }))
        }
        Request::Mcp {} => {
            let exe = std::env::current_exe().ok();
            Ok(json(mcp(exe.as_deref().and_then(Path::parent))))
        }
        Request::Assistant {} | Request::Connect { .. } | Request::Disconnect { .. } => {
            let places = places(&state.data_dir)?;
            let exe = std::env::current_exe().ok();
            let found = server(exe.as_deref().and_then(Path::parent));
            tauri::async_runtime::spawn_blocking(move || {
                use crate::assistant;
                let changed = match request {
                    Request::Connect { assistant: which } => assistant::change(which, true, &places, found.as_deref()),
                    Request::Disconnect { assistant: which } => assistant::change(which, false, &places, found.as_deref()),
                    _ => Ok(()),
                };
                changed.map(|()| json(assistant::status(&places, found.as_deref(), assistant::locate_claude(&places.home).as_deref())))
            })
            .await
            .map_err(|e| e.to_string())?
        }
        Request::Exports {} => {
            let mp3 = tauri::async_runtime::spawn_blocking(|| note_native_audio::bounce::Mp3Addon::shared().is_ok())
                .await
                .map_err(|e| e.to_string())?;
            Ok(json(Exports { mp3 }))
        }
        Request::About {} => {
            let package = app.package_info();
            let version = package.version.to_string();
            let exe = std::env::current_exe().ok();
            let release = release_build(exe.as_deref().and_then(Path::parent), &version);
            Ok(json(About { name: package.name.clone(), version, release }))
        }
    }
}

/// An answer as JSON (one return type for the command's answers).
fn json(answer: impl Serialize) -> serde_json::Value {
    serde_json::to_value(answer).unwrap_or(serde_json::Value::Null)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn requests_are_strict_and_folders_are_ids() {
        let parse = |v: serde_json::Value| serde_json::from_value::<Request>(v);
        assert!(matches!(parse(json!({"action": "outputs"})).unwrap(), Request::Outputs {}));
        assert!(matches!(parse(json!({"action": "linkStatus"})).unwrap(), Request::LinkStatus {}));
        assert!(matches!(parse(json!({"action":"setLinkAudio","enabled":true})).unwrap(), Request::SetLinkAudio {enabled:true}));
        assert!(matches!(parse(json!({"action":"setMidiOut","enabled":false})).unwrap(), Request::SetMidiOut {enabled:false}));
        for action in ["setLinkAudio", "setMidiOut"] {
            assert!(parse(json!({"action":action})).is_err());
            assert!(parse(json!({"action":action,"enabled":1})).is_err());
            assert!(parse(json!({"action":action,"enabled":true,"port":"arbitrary"})).is_err());
        }
        assert!(matches!(
            parse(json!({"action": "setLink", "enabled": true, "syncStartStop": false})).unwrap(),
            Request::SetLink { enabled: true, sync_start_stop: false }
        ));
        assert!(matches!(parse(json!({"action": "paths"})).unwrap(), Request::Paths {}));
        assert!(matches!(parse(json!({"action": "mcp"})).unwrap(), Request::Mcp {}));
        assert!(matches!(parse(json!({"action": "about"})).unwrap(), Request::About {}));
        assert!(matches!(parse(json!({"action": "exports"})).unwrap(), Request::Exports {}));
        assert!(matches!(parse(json!({"action": "assistant"})).unwrap(), Request::Assistant {}));
        use crate::assistant::Which;
        assert!(matches!(
            parse(json!({"action": "connect", "assistant": "claudeCode"})).unwrap(),
            Request::Connect { assistant: Which::ClaudeCode }
        ));
        assert!(matches!(
            parse(json!({"action": "disconnect", "assistant": "claudeApp"})).unwrap(),
            Request::Disconnect { assistant: Which::ClaudeApp }
        ));
        assert!(matches!(
            parse(json!({"action": "reveal", "folder": "songs"})).unwrap(),
            Request::Reveal { folder: Folder::Songs }
        ));
        assert!(matches!(
            parse(json!({"action": "reveal", "folder": "instruments"})).unwrap(),
            Request::Reveal { folder: Folder::Instruments }
        ));
        // The last export's file, by id too (its path never crosses from the page).
        assert!(matches!(
            parse(json!({"action": "reveal", "folder": "export"})).unwrap(),
            Request::Reveal { folder: Folder::Export }
        ));
        // Only the ids: never a path, another folder, or a path beside the id.
        for bad in [
            json!({"action": "linkStatus", "enabled": true}),
            json!({"action": "setLink", "enabled": true}),
            json!({"action": "setLink", "enabled": 1, "syncStartStop": false}),
            json!({"action": "setLink", "enabled": true, "syncStartStop": false, "tempo": 120}),
            json!({"action": "reveal", "folder": "/etc"}),
            json!({"action": "reveal", "folder": "../songs"}),
            json!({"action": "reveal", "folder": "characters"}),
            json!({"action": "reveal", "folder": "Songs"}),
            json!({"action": "reveal"}),
            json!({"action": "reveal", "folder": "songs", "path": "/"}),
            json!({"action": "outputs", "extra": 1}),
            json!({"action": "paths", "folder": "/"}),
            json!({"action": "mcp", "path": "/bin/sh"}),
            json!({"action": "exports", "mp3": true}),
            // An assistant by id only: never a path or a file to write.
            json!({"action": "connect"}),
            json!({"action": "connect", "assistant": "cursor"}),
            json!({"action": "connect", "assistant": "claudeApp", "path": "/bin/sh"}),
            json!({"action": "disconnect", "assistant": "ClaudeCode"}),
            json!({"action": "assistant", "file": "/etc/hosts"}),
            // The access switches are gone: every tool is on once an assistant is connected.
            json!({"action": "assistantCapabilities"}),
            json!({"action": "setAssistantCapability", "capability": "drums", "enabled": false}),
            json!({"action": "open"}),
            json!({}),
        ] {
            assert!(parse(bad.clone()).is_err(), "{bad}");
        }
    }

    #[test]
    fn folders_live_under_the_data_folder() {
        let data = Path::new("/Users/you/Library/Application Support/NOTE");
        assert_eq!(folder(data, Folder::Songs), data.join("songs"));
        if std::env::var_os(note_native_audio::library::ENV_DIR).is_none() {
            assert_eq!(folder(data, Folder::Instruments), data.join("instruments"));
        }
    }

    #[test]
    fn paths_show_home_as_a_tilde() {
        let home = Path::new("/Users/you");
        assert_eq!(
            display(Path::new("/Users/you/Library/Application Support/NOTE/songs"), Some(home)),
            "~/Library/Application Support/NOTE/songs"
        );
        assert_eq!(display(Path::new("/Users/you"), Some(home)), "~");
        // Only whole components: /Users/yours is not under /Users/you.
        assert_eq!(display(Path::new("/Users/yours/x"), Some(home)), "/Users/yours/x");
        assert_eq!(display(Path::new("/Volumes/Music/NOTE"), Some(home)), "/Volumes/Music/NOTE");
        assert_eq!(display(Path::new("/Volumes/Music/NOTE"), None), "/Volumes/Music/NOTE");
    }

    #[test]
    fn the_setup_command_names_the_server_beside_the_app() {
        assert_eq!(shell_word("/Applications/NOTE.app/Contents/MacOS/note-mcp"), "/Applications/NOTE.app/Contents/MacOS/note-mcp");
        assert_eq!(shell_word("/Volumes/My Drive/NOTE.app/note-mcp"), "'/Volumes/My Drive/NOTE.app/note-mcp'");
        assert_eq!(shell_word("/tmp/it's/note-mcp"), r"'/tmp/it'\''s/note-mcp'");
        assert_eq!(shell_word("/tmp/$(rm)/note-mcp"), "'/tmp/$(rm)/note-mcp'");

        let dir = std::env::temp_dir().join(format!("note-settings-mcp {}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // Not bundled: nothing to paste.
        assert_eq!(mcp(Some(&dir)), Mcp { installed: false, path: None, command: None });
        assert_eq!(mcp(None), Mcp { installed: false, path: None, command: None });
        // A folder of that name is not the server.
        std::fs::create_dir_all(dir.join(MCP_FILE)).unwrap();
        assert!(!mcp(Some(&dir)).installed);
        std::fs::remove_dir(dir.join(MCP_FILE)).unwrap();
        // Bundled (--with-mcp): its path, quoted for the shell.
        std::fs::write(dir.join(MCP_FILE), b"").unwrap();
        let found = mcp(Some(&dir));
        let path = dir.join(MCP_FILE).display().to_string();
        assert!(found.installed);
        assert_eq!(found.path.as_deref(), Some(path.as_str()));
        // At user scope: every Claude Code session, not only the folder it was pasted in.
        assert_eq!(found.command, Some(format!("claude mcp add --scope user note -- '{path}'")));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn answers_have_the_clients_shapes() {
        use note_native_audio::device::{OutputDevice, OutputInfo, OutputStatus};
        let devices = || {
            vec![
                OutputDevice { id: "a".into(), name: "Speakers".into(), system_default: true },
                OutputDevice { id: "b".into(), name: "Studio".into(), system_default: false },
            ]
        };
        let status = OutputStatus {
            info: OutputInfo {
                name: "Studio".into(),
                sample_rate: 48_000,
                channels: 2,
                sample_format: "F32".into(),
                buffer_frames: Some(256),
                buffer_requested: Some(256),
            },
            selected: Some("b".into()),
            available: true,
            error: None,
            notice: None,
            route_changes: 0,
            realtime_warnings: 0,
            overloads: 0,
            callback_share: 0.0,
            error_kind: None,
            changing: false,
            buffer: 256,
        };
        assert_eq!(
            serde_json::to_value(outputs(devices(), Some(&status))).unwrap(),
            json!({
                "devices": [
                    {"id": "a", "name": "Speakers", "systemDefault": true},
                    {"id": "b", "name": "Studio", "systemDefault": false},
                ],
                "selected": "b",
                "current": {"name": "Studio", "sampleRate": 48000, "bufferFrames": 256},
            })
        );
        // No output open: no readings; no session output state: the default.
        let closed = OutputStatus { available: false, selected: None, ..status.clone() };
        let value = serde_json::to_value(outputs(devices(), Some(&closed))).unwrap();
        assert_eq!((value["selected"].clone(), value["current"].clone()), (json!(null), json!(null)));
        assert_eq!(serde_json::to_value(outputs(vec![], None)).unwrap(), json!({"devices": [], "selected": null, "current": null}));
        // The device's own buffer: null, never a guess.
        let own = OutputStatus { info: OutputInfo { buffer_frames: None, ..status.info.clone() }, ..status };
        assert_eq!(serde_json::to_value(outputs(devices(), Some(&own))).unwrap()["current"]["bufferFrames"], json!(null));

        assert_eq!(
            serde_json::to_value(Paths { instruments: "~/i".into(), songs: "~/s".into() }).unwrap(),
            json!({"instruments": "~/i", "songs": "~/s"})
        );
        assert_eq!(
            serde_json::to_value(Mcp { installed: true, path: Some("/x/note-mcp".into()), command: Some("claude mcp add note -- /x/note-mcp".into()) }).unwrap(),
            json!({"installed": true, "path": "/x/note-mcp", "command": "claude mcp add note -- /x/note-mcp"})
        );
        assert_eq!(serde_json::to_value(Exports { mp3: false }).unwrap(), json!({"mp3": false}));
        assert_eq!(
            serde_json::to_value(About { name: "NOTE".into(), version: "0.1.0".into(), release: false }).unwrap(),
            json!({"name": "NOTE", "version": "0.1.0", "release": false})
        );
    }

    #[test]
    fn only_a_bundle_whose_release_file_names_its_version_is_a_release() {
        let unique = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("note-release-build-{}-{unique}", std::process::id()));
        let macos = dir.join("NOTE.app/Contents/MacOS");
        let resources = dir.join("NOTE.app/Contents/Resources");
        std::fs::create_dir_all(&macos).unwrap();
        std::fs::create_dir_all(&resources).unwrap();
        let file = resources.join(RELEASE_FILE);
        // A development or QA bundle: no release file.
        assert!(!release_build(Some(&macos), "0.9.0"));
        std::fs::write(&file, br#"{"version": "0.9.0"}"#).unwrap();
        assert!(release_build(Some(&macos), "0.9.0"));
        // Another version's file, a broken file, no executable folder, or not in a bundle's MacOS: not a release.
        assert!(!release_build(Some(&macos), "0.9.1"));
        assert!(!release_build(None, "0.9.0"));
        assert!(!release_build(Some(&dir.join("NOTE.app/Contents")), "0.9.0"));
        std::fs::write(&file, b"{version").unwrap();
        assert!(!release_build(Some(&macos), "0.9.0"));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
