//! Settings → Assistant: connects NOTE's MCP server (`note-mcp`, beside the
//! executable) to the AI assistant the person chooses, and reads back
//! whether it is connected and when an assistant last used it.
//!
//! - **Codex**: the local stdio server in the user’s Codex config, shared by
//!   the desktop app and the CLI. Existing entries and comments are preserved.
//! - **Claude Code**: `claude mcp add --scope user note -- <server>` (every
//!   session in every folder, not only the one the command ran in), run
//!   from here with the `claude` found on the PATH, the login shell's PATH
//!   or where its installers put it. An entry at user scope naming another
//!   copy of NOTE is removed first. Its state is read from Claude Code's
//!   own settings file (`~/.claude.json`, top-level `mcpServers`: the user
//!   scope); a folder's local entry does not count. No `claude` found: the
//!   page shows the same line to paste.
//! - **The Claude app**: a `note` entry (`{"command": <server>}`) merged into
//!   `~/Library/Application Support/Claude/claude_desktop_config.json`
//!   under `mcpServers`; every other key and server is kept as it was, in
//!   its order. The first write keeps the file as it was beside it
//!   (`.bak`); writes are a temporary file renamed over it. A file that is
//!   not JSON is left alone with a plain error. Made only when the Claude
//!   folder exists (the app is installed and was opened).
//! - **Any other assistant**: the standard snippet and the bare path, to
//!   copy (the page's).
//! - **Last used**: the record `note-mcp` writes on each `initialize`
//!   (`assistant-used.json` in NOTE's data folder; rust/note-mcp/src/usage.rs),
//!   with the latest skill an assistant read and when.
//!
//! Every path is passed as one argument or one JSON string, never through a
//! shell, so a space ("/Volumes/My Drive/…") is only a character.
mod codex;

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::ffi::OsStr;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

/// The server's name in every assistant's settings.
pub const NAME: &str = "note";
/// The record `note-mcp` writes in NOTE's data folder.
pub const USED_FILE: &str = "assistant-used.json";
/// The Claude app's settings file, in its folder.
pub const APP_CONFIG: &str = "claude_desktop_config.json";
/// How long one `claude mcp …` may take (its first run can be slow).
const CLAUDE_TIMEOUT: Duration = Duration::from_secs(60);
/// How long the login shell may take to say its PATH.
const SHELL_TIMEOUT: Duration = Duration::from_secs(6);

/// An assistant NOTE connects for you.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Which {
    Codex,
    ClaudeCode,
    ClaudeApp,
}

/// Where an assistant stands with this copy of NOTE.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Link {
    /// No `note` entry.
    None,
    /// A `note` entry naming this copy's server.
    Connected,
    /// A `note` entry naming another path (an older or moved copy).
    Older,
    /// The assistant is not installed (the Claude app's folder is missing).
    Missing,
    /// Another service already owns the name.
    Occupied,
    /// Its settings file cannot be read; NOTE leaves it alone.
    Unreadable,
}

/// The files involved, all from one home folder (tests use a temporary one).
#[derive(Clone, Debug)]
pub struct Places {
    pub home: PathBuf,
    /// NOTE's data folder (where `note-mcp` leaves its record).
    pub support: PathBuf,
    /// Codex configuration directory (CODEX_HOME or ~/.codex).
    pub codex_dir: PathBuf,
    /// Claude Code's settings file.
    pub code_config: PathBuf,
    /// The Claude app's folder.
    pub app_dir: PathBuf,
}
impl Places {
    /// `claude_config_dir`: `$CLAUDE_CONFIG_DIR`, where Claude Code keeps
    /// its settings when it is set.
    pub fn new(home: &Path, support: &Path, claude_config_dir: Option<&Path>, codex_dir: Option<&Path>) -> Self {
        Self {
            home: home.to_path_buf(),
            codex_dir: codex_dir.map(Path::to_path_buf).unwrap_or_else(|| home.join(".codex")),
            support: support.to_path_buf(),
            code_config: claude_config_dir.unwrap_or(home).join(".claude.json"),
            app_dir: home.join("Library/Application Support/Claude"),
        }
    }
    pub fn app_config(&self) -> PathBuf {
        self.app_dir.join(APP_CONFIG)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Used {
    /// The assistant's name as people say it ("Claude Code").
    pub client: String,
    /// When, in ms since 1970.
    pub at: u64,
    /// The latest skill an assistant ran: its title; None before the first.
    pub skill: Option<String>,
    /// When it ran, in ms since 1970.
    pub skill_at: Option<u64>,
}
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CodeState {
    pub state: Link,
    /// `claude` was found, so Connect runs it; otherwise the page offers the lines.
    pub found: bool,
    /// The line that connects it by hand (with `--scope user`); None without a server.
    pub add: Option<String>,
    /// The line that disconnects it by hand.
    pub remove: String,
}
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppState {
    pub state: Link,
}
/// Settings → Assistant's answer.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Assistant {
    /// The server's path; None when this copy has none.
    pub server: Option<String>,
    pub last_used: Option<Used>,
    pub codex: AppState,
    pub claude_code: CodeState,
    pub claude_app: AppState,
    /// The standard MCP snippet for any other assistant; None without a server.
    pub snippet: Option<String>,
}

// ===== Reading

/// A JSON settings file: None when missing, Err when it is not a JSON object.
fn read_object(file: &Path) -> Result<Option<Map<String, Value>>, String> {
    let bytes = match std::fs::read(file) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("NOTE could not read {}: {e}", file.display())),
    };
    if bytes.iter().all(u8::is_ascii_whitespace) {
        return Ok(Some(Map::new()));
    }
    match serde_json::from_slice::<Value>(&bytes) {
        Ok(Value::Object(map)) => Ok(Some(map)),
        _ => Err(format!(
            "{} is not a settings file NOTE can read, so NOTE left it alone.",
            file.display()
        )),
    }
}
/// How a `note` entry in `mcpServers` stands against `server`.
fn link_of(root: &Map<String, Value>, server: Option<&Path>) -> Result<Link, ()> {
    let entry = match root.get("mcpServers") {
        None => return Ok(Link::None),
        Some(Value::Object(servers)) => servers.get(NAME),
        Some(_) => return Err(()),
    };
    let Some(entry) = entry else { return Ok(Link::None) };
    let command = entry.get("command").and_then(Value::as_str);
    let no_args = entry.get("args").is_none_or(|a| a.as_array().is_some_and(Vec::is_empty));
    let ours = server.and_then(Path::to_str);
    Ok(if ours.is_some() && command == ours && no_args { Link::Connected } else { Link::Older })
}
/// Claude Code's link at user scope (top-level `mcpServers` of its settings).
pub fn code_link(places: &Places, server: Option<&Path>) -> Link {
    match read_object(&places.code_config) {
        Ok(None) => Link::None,
        Ok(Some(root)) => link_of(&root, server).unwrap_or(Link::Unreadable),
        Err(_) => Link::Unreadable,
    }
}
/// The Claude app's link.
pub fn app_link(places: &Places, server: Option<&Path>) -> Link {
    if !places.app_dir.is_dir() {
        return Link::Missing;
    }
    match read_object(&places.app_config()) {
        Ok(None) => Link::None,
        Ok(Some(root)) => link_of(&root, server).unwrap_or(Link::Unreadable),
        Err(_) => Link::Unreadable,
    }
}
/// The name people use for a client's `clientInfo.name`.
pub fn friendly(client: &str) -> String {
    match client.trim().to_ascii_lowercase().as_str() {
        "claude-code" => "Claude Code".into(),
        "claude-ai" | "claude" | "claude desktop" => "the Claude app".into(),
        "cursor" | "cursor-vscode" => "Cursor".into(),
        "visual studio code" | "vscode" | "visual studio code - insiders" => "VS Code".into(),
        "windsurf" | "windsurf-client" => "Windsurf".into(),
        "zed" => "Zed".into(),
        "goose" => "Goose".into(),
        "cline" => "Cline".into(),
        "codex" | "codex-mcp-client" | "codex-tui" | "codex_cli_rs" => "Codex".into(),
        "gemini-cli-mcp-client" | "gemini-cli" => "Gemini CLI".into(),
        _ => client.trim().into(),
    }
}
/// The last assistant `note-mcp` recorded in `support`.
pub fn last_used(support: &Path) -> Option<Used> {
    let text = std::fs::read_to_string(support.join(USED_FILE)).ok()?;
    let v: Value = serde_json::from_str(&text).ok()?;
    let client = v.get("client")?.as_str().filter(|c| !c.trim().is_empty())?;
    let skill = &v["skill"];
    let title = skill["title"].as_str().or_else(|| skill["name"].as_str()).filter(|t| !t.trim().is_empty());
    let skill_at = skill["at"].as_u64().filter(|_| title.is_some());
    Some(Used {
        client: friendly(client),
        at: v.get("at")?.as_u64()?,
        skill: skill_at.and(title).map(str::to_owned),
        skill_at,
    })
}
/// The line that connects Claude Code by hand.
pub fn add_line(server: &Path) -> String {
    format!("claude mcp add --scope user {NAME} -- {}", crate::settings::shell_word(&server.display().to_string()))
}
pub fn remove_line() -> String {
    format!("claude mcp remove --scope user {NAME}")
}
/// The standard MCP snippet.
pub fn snippet(server: &Path) -> String {
    json!({"mcpServers": {NAME: {"command": server.display().to_string()}}}).to_string()
}
/// Everything the page shows.
pub fn status(places: &Places, server: Option<&Path>, claude: Option<&Path>) -> Assistant {
    Assistant {
        server: server.map(|s| s.display().to_string()),
        last_used: last_used(&places.support),
        codex: AppState { state: codex::status(&places.codex_dir, server) },
        claude_code: CodeState {
            state: code_link(places, server),
            found: claude.is_some(),
            add: server.map(add_line),
            remove: remove_line(),
        },
        claude_app: AppState { state: app_link(places, server) },
        snippet: server.map(snippet),
    }
}

// ===== The Claude app's settings file

/// Edits a JSON settings file: `change` gets its top-level object and says
/// whether it changed anything. Missing: made from `{}` when `create`, else
/// refused. Not a JSON object: refused, the file untouched. The first write
/// keeps the file as it was at `<name>.bak`; a write is a temporary file
/// in the same folder renamed over it (a link is followed to its file).
fn edit(
    file: &Path,
    create: bool,
    change: impl FnOnce(&mut Map<String, Value>) -> Result<bool, String>,
) -> Result<bool, String> {
    let target = std::fs::canonicalize(file).unwrap_or_else(|_| file.to_path_buf());
    let original = match std::fs::read(&target) {
        Ok(bytes) => Some(bytes),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(format!("NOTE could not read {}: {e}", file.display())),
    };
    let mut root = match &original {
        None if create => Map::new(),
        None => return Err(format!("{} is not there.", file.display())),
        Some(_) => read_object(&target)?.unwrap_or_default(),
    };
    if !change(&mut root)? {
        return Ok(false);
    }
    let name = target.file_name().and_then(OsStr::to_str).unwrap_or(APP_CONFIG).to_string();
    let dir = target.parent().ok_or("That settings file has no folder.")?;
    if let Some(bytes) = &original {
        let bak = dir.join(format!("{name}.bak"));
        if !bak.exists() {
            std::fs::write(&bak, bytes).map_err(|e| format!("NOTE could not keep a copy of {}: {e}", file.display()))?;
        }
    }
    let mut text = serde_json::to_string_pretty(&Value::Object(root)).map_err(|e| e.to_string())?;
    if original.as_ref().is_none_or(|b| b.ends_with(b"\n")) {
        text.push('\n');
    }
    let temp = dir.join(format!(".{name}.note-{}", std::process::id()));
    let written = (|| {
        use std::io::Write;
        let mut f = std::fs::File::create(&temp)?;
        f.write_all(text.as_bytes())?;
        f.sync_all()?;
        if let Ok(meta) = std::fs::metadata(&target) {
            std::fs::set_permissions(&temp, meta.permissions())?;
        }
        std::fs::rename(&temp, &target)
    })();
    if let Err(e) = written {
        let _ = std::fs::remove_file(&temp);
        return Err(format!("NOTE could not write {}: {e}", file.display()));
    }
    Ok(true)
}
const NOT_SERVERS: &str = "Its \"mcpServers\" is not a list of servers, so NOTE left the file alone.";
/// Adds (or points at this copy) the Claude app's `note` entry.
pub fn app_connect(places: &Places, server: &Path) -> Result<(), String> {
    if !places.app_dir.is_dir() {
        return Err("The Claude app is not on this Mac yet. Install it, open it once, then press Connect again.".into());
    }
    let want = json!({"command": server.display().to_string()});
    edit(&places.app_config(), true, |root| {
        let servers = root.entry("mcpServers").or_insert_with(|| Value::Object(Map::new()));
        let Value::Object(servers) = servers else { return Err(NOT_SERVERS.into()) };
        if servers.get(NAME) == Some(&want) {
            return Ok(false);
        }
        servers.insert(NAME.into(), want);
        Ok(true)
    })
    .map_err(|e| format!("The Claude app was not connected. {e}"))
    .map(drop)
}
/// Takes the Claude app's `note` entry out (nothing else).
pub fn app_disconnect(places: &Places) -> Result<(), String> {
    let file = places.app_config();
    if !file.exists() {
        return Ok(());
    }
    edit(&file, false, |root| match root.get_mut("mcpServers") {
        None => Ok(false),
        Some(Value::Object(servers)) => Ok(servers.shift_remove(NAME).is_some()),
        Some(_) => Err(NOT_SERVERS.into()),
    })
    .map_err(|e| format!("The Claude app was not disconnected. {e}"))
    .map(drop)
}

// ===== Claude Code: finding `claude` and running it

/// Where Claude Code's installers put `claude`, beside the PATH: its own
/// installer, npm's global folders, Homebrew, Volta, Bun, pnpm and nvm's
/// node versions (newest first).
pub fn known_dirs(home: &Path) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = [
        ".local/bin",
        ".claude/local",
        ".npm-global/bin",
        ".npm/bin",
        ".volta/bin",
        ".bun/bin",
        "Library/pnpm",
        ".yarn/bin",
        ".asdf/shims",
        ".local/share/mise/shims",
    ]
    .iter()
    .map(|d| home.join(d))
    .collect();
    dirs.extend(["/opt/homebrew/bin", "/usr/local/bin"].map(PathBuf::from));
    if let Ok(read) = std::fs::read_dir(home.join(".nvm/versions/node")) {
        let mut nodes: Vec<PathBuf> = read.flatten().map(|e| e.path().join("bin")).collect();
        nodes.sort_by(|a, b| b.cmp(a));
        dirs.extend(nodes);
    }
    dirs
}
fn executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}
/// The first executable `claude` in `dirs`.
pub fn find_claude<'a>(dirs: impl IntoIterator<Item = &'a Path>) -> Option<PathBuf> {
    dirs.into_iter().map(|d| d.join("claude")).find(|p| executable(p))
}
fn split_path(path: Option<&OsStr>) -> Vec<PathBuf> {
    path.map(|p| std::env::split_paths(p).filter(|d| d.is_absolute()).collect()).unwrap_or_default()
}
/// The login shell's PATH (what Terminal has; an app opened from the Dock
/// gets only the system's), asked once per run; None when it cannot say.
fn shell_path() -> Option<&'static OsStr> {
    static PATH: OnceLock<Option<std::ffi::OsString>> = OnceLock::new();
    PATH.get_or_init(|| {
        let shell = std::env::var_os("SHELL").map(PathBuf::from).filter(|s| s.is_absolute() && executable(s));
        ask_shell(&shell.unwrap_or_else(|| PathBuf::from("/bin/zsh")))
    })
    .as_deref()
}
const MARK: &str = "__NOTE_PATH__";
/// Asks `shell` (as a login, interactive shell, as Terminal starts it) for
/// its PATH between two marks, so whatever its start-up files print is
/// skipped.
pub fn ask_shell(shell: &Path) -> Option<std::ffi::OsString> {
    let mut command = Command::new(shell);
    command.args(["-ilc", &format!("printf '\\n{MARK}%s{MARK}\\n' \"$PATH\"")]);
    let out = run(&mut command, SHELL_TIMEOUT).ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    let start = text.find(MARK)? + MARK.len();
    let end = start + text[start..].find(MARK)?;
    Some(text[start..end].into()).filter(|p: &std::ffi::OsString| !p.is_empty())
}
/// `claude`, from the PATH this app has and where installers put it; then
/// from the login shell's PATH.
pub fn locate_claude(home: &Path) -> Option<PathBuf> {
    let mut dirs = split_path(std::env::var_os("PATH").as_deref());
    dirs.extend(known_dirs(home));
    find_claude(dirs.iter().map(PathBuf::as_path)).or_else(|| {
        let shell = split_path(shell_path());
        find_claude(shell.iter().map(PathBuf::as_path))
    })
}
/// The PATH `claude` runs with: its own folder first (an npm install's
/// `node` is beside it), then the login shell's, this app's and the
/// system's.
pub fn run_path(claude: &Path, shell: Option<&OsStr>, own: Option<&OsStr>) -> std::ffi::OsString {
    let mut dirs: Vec<PathBuf> = claude.parent().map(Path::to_path_buf).into_iter().collect();
    dirs.extend(split_path(shell));
    dirs.extend(split_path(own));
    dirs.extend(["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin", "/bin", "/usr/sbin", "/sbin"].map(PathBuf::from));
    let mut seen = std::collections::HashSet::new();
    dirs.retain(|d| seen.insert(d.clone()));
    std::env::join_paths(dirs).unwrap_or_default()
}

/// What a finished command said.
pub struct Ran {
    pub success: bool,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}
/// Runs a command with no input, collecting its output, killed after `limit`.
fn run(command: &mut Command, limit: Duration) -> Result<Ran, String> {
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    let drain = |mut pipe: Box<dyn Read + Send>| {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = pipe.read_to_end(&mut buf);
            buf
        })
    };
    let out = drain(Box::new(child.stdout.take().expect("piped")));
    let err = drain(Box::new(child.stderr.take().expect("piped")));
    let deadline = Instant::now() + limit;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(25)),
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("it did not finish in time".into());
            }
            Err(e) => return Err(e.to_string()),
        }
    };
    Ok(Ran { success: status.success(), stdout: out.join().unwrap_or_default(), stderr: err.join().unwrap_or_default() })
}
/// The last thing a failed command said, in one short line.
fn said(ran: &Ran) -> String {
    let text = String::from_utf8_lossy(if ran.stderr.iter().any(|b| !b.is_ascii_whitespace()) { &ran.stderr } else { &ran.stdout }).to_string();
    let line = text.lines().map(str::trim).rfind(|l| !l.is_empty()).unwrap_or("no reason given");
    line.chars().take(200).collect()
}
/// Runs `claude` with `args` from the home folder.
fn claude(claude: &Path, places: &Places, path: &OsStr, args: &[&OsStr]) -> Result<(), String> {
    let mut command = Command::new(claude);
    command.args(args).current_dir(&places.home).env("HOME", &places.home).env("PATH", path);
    let ran = run(&mut command, CLAUDE_TIMEOUT).map_err(|e| format!("NOTE could not start it: {e}."))?;
    if ran.success {
        Ok(())
    } else {
        Err(format!("It said: {}", said(&ran)))
    }
}
/// Connects Claude Code at user scope: an entry naming another copy goes
/// first, then `claude mcp add --scope user note -- <server>`; read back.
pub fn code_connect(claude_at: &Path, places: &Places, server: &Path, path: &OsStr) -> Result<(), String> {
    connect_code(claude_at, places, server, path).map_err(|e| format!("Claude Code was not connected. {e}"))
}
fn connect_code(claude_at: &Path, places: &Places, server: &Path, path: &OsStr) -> Result<(), String> {
    let (scope, user, name) = (OsStr::new("--scope"), OsStr::new("user"), OsStr::new(NAME));
    match code_link(places, Some(server)) {
        Link::Connected => return Ok(()),
        Link::Older => claude(claude_at, places, path, &[OsStr::new("mcp"), OsStr::new("remove"), scope, user, name])?,
        _ => {}
    }
    claude(
        claude_at,
        places,
        path,
        &[OsStr::new("mcp"), OsStr::new("add"), scope, user, name, OsStr::new("--"), server.as_os_str()],
    )?;
    match code_link(places, Some(server)) {
        Link::Connected => Ok(()),
        _ => Err("It finished, but NOTE is not in its settings. Try Connect again.".into()),
    }
}
/// Takes Claude Code's user-scope `note` out (a folder's own entry stays).
pub fn code_disconnect(claude_at: &Path, places: &Places, path: &OsStr) -> Result<(), String> {
    if code_link(places, None) == Link::None {
        return Ok(());
    }
    let args = ["mcp", "remove", "--scope", "user", NAME].map(OsStr::new);
    claude(claude_at, places, path, &args).map_err(|e| format!("Claude Code was not disconnected. {e}"))?;
    match code_link(places, None) {
        Link::None => Ok(()),
        _ => Err("Claude Code was not disconnected. It finished, but NOTE is still in its settings. Try Disconnect again.".into()),
    }
}
/// Connects or disconnects `which` for this copy's `server`.
pub fn change(which: Which, connect: bool, places: &Places, server: Option<&Path>) -> Result<(), String> {
    match which {
        Which::Codex => codex::change(&places.codex_dir, if connect { Some(server.ok_or(NO_SERVER)?) } else { None }),
        Which::ClaudeApp if connect => app_connect(places, server.ok_or(NO_SERVER)?),
        Which::ClaudeApp => app_disconnect(places),
        Which::ClaudeCode => {
            let found = locate_claude(&places.home).ok_or("Claude Code was not found on this Mac. Copy the line instead and paste it in Terminal.")?;
            let path = run_path(&found, shell_path(), std::env::var_os("PATH").as_deref());
            if connect {
                code_connect(&found, places, server.ok_or(NO_SERVER)?, &path)
            } else {
                code_disconnect(&found, places, &path)
            }
        }
    }
}
const NO_SERVER: &str = "This copy of NOTE has no bundled MCP server.";

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    /// A temporary home with a space in its path.
    pub(super) fn home(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("note assistant {name} {}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }
    fn places(home: &Path) -> Places {
        Places::new(home, &home.join("Library/Application Support/NOTE"), None, None)
    }
    pub(super) const SERVER: &str = "/Volumes/My Drive/NOTE.app/Contents/MacOS/note-mcp";
    const OLD: &str = "/Applications/NOTE.app/Contents/MacOS/note-mcp";

    #[test]
    fn the_claude_app_keeps_every_other_server_and_key_in_order() {
        let h = home("merge");
        let p = places(&h);
        std::fs::create_dir_all(&p.app_dir).unwrap();
        let before = "{\n  \"globalShortcut\": \"Alt+Space\",\n  \"mcpServers\": {\n    \"fal\": {\"command\": \"npx\", \"args\": [\"-y\", \"fal\"], \"env\": {\"KEY\": \"x\"}},\n    \"zeta\": {\"command\": \"/z\"}\n  },\n  \"theme\": {\"dark\": true, \"n\": 1.25}\n}\n";
        std::fs::write(p.app_config(), before).unwrap();
        assert_eq!(app_link(&p, Some(Path::new(SERVER))), Link::None);
        app_connect(&p, Path::new(SERVER)).unwrap();
        let after: Value = serde_json::from_str(&std::fs::read_to_string(p.app_config()).unwrap()).unwrap();
        let old: Value = serde_json::from_str(before).unwrap();
        // Everything that was there is there, in its order; note is added last.
        assert_eq!(after.as_object().unwrap().keys().collect::<Vec<_>>(), ["globalShortcut", "mcpServers", "theme"]);
        assert_eq!(after["mcpServers"].as_object().unwrap().keys().collect::<Vec<_>>(), ["fal", "zeta", "note"]);
        assert_eq!(after["mcpServers"]["fal"], old["mcpServers"]["fal"]);
        assert_eq!(after["mcpServers"]["zeta"], old["mcpServers"]["zeta"]);
        assert_eq!(after["theme"], old["theme"]);
        assert_eq!(after["globalShortcut"], old["globalShortcut"]);
        assert_eq!(after["mcpServers"]["note"], json!({"command": SERVER}), "the path with its space as one string");
        assert_eq!(app_link(&p, Some(Path::new(SERVER))), Link::Connected);
        // The file as it was, beside it, once.
        let bak = p.app_dir.join("claude_desktop_config.json.bak");
        assert_eq!(std::fs::read_to_string(&bak).unwrap(), before);
        // Connecting again writes nothing.
        let written = std::fs::read(p.app_config()).unwrap();
        app_connect(&p, Path::new(SERVER)).unwrap();
        assert_eq!(std::fs::read(p.app_config()).unwrap(), written);
        // No temporary file left.
        let mut names: Vec<_> = std::fs::read_dir(&p.app_dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        names.sort();
        assert_eq!(names, ["claude_desktop_config.json", "claude_desktop_config.json.bak"]);
        std::fs::remove_dir_all(&h).unwrap();
    }

    #[test]
    fn an_older_copy_is_replaced_and_disconnect_takes_only_note() {
        let h = home("replace");
        let p = places(&h);
        std::fs::create_dir_all(&p.app_dir).unwrap();
        let before = json!({"mcpServers": {"a": {"command": "/a"}, "note": {"command": OLD, "args": ["--x"]}, "b": {"command": "/b"}}});
        std::fs::write(p.app_config(), serde_json::to_string(&before).unwrap()).unwrap();
        assert_eq!(app_link(&p, Some(Path::new(SERVER))), Link::Older, "another copy's path");
        app_connect(&p, Path::new(SERVER)).unwrap();
        let after: Value = serde_json::from_str(&std::fs::read_to_string(p.app_config()).unwrap()).unwrap();
        assert_eq!(after["mcpServers"].as_object().unwrap().keys().collect::<Vec<_>>(), ["a", "note", "b"], "in its place");
        assert_eq!(after["mcpServers"]["note"], json!({"command": SERVER}));
        assert_eq!(app_link(&p, Some(Path::new(SERVER))), Link::Connected);
        // The .bak is the first file, never a later one.
        app_disconnect(&p).unwrap();
        let bak: Value = serde_json::from_str(&std::fs::read_to_string(p.app_dir.join("claude_desktop_config.json.bak")).unwrap()).unwrap();
        assert_eq!(bak, before);
        let after: Value = serde_json::from_str(&std::fs::read_to_string(p.app_config()).unwrap()).unwrap();
        assert_eq!(after, json!({"mcpServers": {"a": {"command": "/a"}, "b": {"command": "/b"}}}), "only note goes, the order kept");
        assert_eq!(app_link(&p, Some(Path::new(SERVER))), Link::None);
        // Nothing to take out: nothing written.
        let written = std::fs::read(p.app_config()).unwrap();
        app_disconnect(&p).unwrap();
        assert_eq!(std::fs::read(p.app_config()).unwrap(), written);
        std::fs::remove_dir_all(&h).unwrap();
    }

    #[test]
    fn a_missing_file_is_made_only_when_the_claude_folder_is_there() {
        let h = home("missing");
        let p = places(&h);
        assert_eq!(app_link(&p, Some(Path::new(SERVER))), Link::Missing);
        let e = app_connect(&p, Path::new(SERVER)).unwrap_err();
        assert!(e.contains("not on this Mac"), "{e}");
        assert!(!p.app_dir.exists(), "no Claude folder made");
        app_disconnect(&p).unwrap();
        std::fs::create_dir_all(&p.app_dir).unwrap();
        assert_eq!(app_link(&p, Some(Path::new(SERVER))), Link::None);
        app_connect(&p, Path::new(SERVER)).unwrap();
        let made: Value = serde_json::from_str(&std::fs::read_to_string(p.app_config()).unwrap()).unwrap();
        assert_eq!(made, json!({"mcpServers": {"note": {"command": SERVER}}}));
        assert!(!p.app_dir.join("claude_desktop_config.json.bak").exists(), "nothing was there to keep");
        // An empty file is an empty one, not a broken one.
        std::fs::write(p.app_config(), "  \n").unwrap();
        assert_eq!(app_link(&p, Some(Path::new(SERVER))), Link::None);
        std::fs::remove_dir_all(&h).unwrap();
    }

    #[test]
    fn a_malformed_file_is_left_untouched_with_a_plain_error() {
        let h = home("malformed");
        let p = places(&h);
        std::fs::create_dir_all(&p.app_dir).unwrap();
        for broken in ["{\"mcpServers\": {\"a\": 1,}", "[1, 2]", "{\"mcpServers\": [\"note\"]}"] {
            std::fs::write(p.app_config(), broken).unwrap();
            assert_eq!(app_link(&p, Some(Path::new(SERVER))), Link::Unreadable, "{broken}");
            let e = app_connect(&p, Path::new(SERVER)).unwrap_err();
            assert!(e.starts_with("The Claude app was not connected.") && e.contains("left"), "{e}");
            let e = app_disconnect(&p).unwrap_err();
            assert!(e.contains("left"), "{e}");
            assert_eq!(std::fs::read_to_string(p.app_config()).unwrap(), broken, "untouched");
            assert!(!p.app_dir.join("claude_desktop_config.json.bak").exists(), "no copy: nothing was written");
        }
        std::fs::remove_dir_all(&h).unwrap();
    }

    #[test]
    fn claude_code_is_read_at_user_scope_only() {
        let h = home("code");
        let p = places(&h);
        let server = Path::new(SERVER);
        assert_eq!(code_link(&p, Some(server)), Link::None, "no settings file");
        // A folder's local entry (what pasting the old line made) is not user scope.
        std::fs::write(&p.code_config, json!({"mcpServers": {"fal": {}}, "projects": {"/Users/you": {"mcpServers": {"note": {"type": "stdio", "command": SERVER, "args": [], "env": {}}}}}}).to_string()).unwrap();
        assert_eq!(code_link(&p, Some(server)), Link::None);
        std::fs::write(&p.code_config, json!({"mcpServers": {"note": {"type": "stdio", "command": SERVER, "args": [], "env": {}}}}).to_string()).unwrap();
        assert_eq!(code_link(&p, Some(server)), Link::Connected);
        assert_eq!(code_link(&p, Some(Path::new(OLD))), Link::Older, "moved: an older copy");
        std::fs::write(&p.code_config, "{not json").unwrap();
        assert_eq!(code_link(&p, Some(server)), Link::Unreadable);
        // CLAUDE_CONFIG_DIR moves the file.
        let moved = Places::new(&h, &p.support, Some(&h.join("cfg dir")), None);
        assert_eq!(moved.code_config, h.join("cfg dir/.claude.json"));
        std::fs::remove_dir_all(&h).unwrap();
    }

    /// A fake `claude` in a folder with a space: logs each call's arguments
    /// (one bracketed word each) and edits the settings file as the real
    /// one does.
    fn fake_claude(h: &Path) -> PathBuf {
        let bin = h.join("bin dir");
        std::fs::create_dir_all(&bin).unwrap();
        let claude = bin.join("claude");
        std::fs::write(
            &claude,
            "#!/bin/sh\nfor a in \"$@\"; do printf '[%s]' \"$a\" >> \"$HOME/claude.log\"; done; echo >> \"$HOME/claude.log\"\n\
             case \"$2\" in\n\
               add) printf '{\"mcpServers\":{\"note\":{\"type\":\"stdio\",\"command\":\"%s\",\"args\":[],\"env\":{}}},\"numStartups\":3}' \"$7\" > \"$HOME/.claude.json\" ;;\n\
               remove) [ -e \"$HOME/fail-remove\" ] && { echo 'No MCP server found with name: note' >&2; exit 1; }; printf '{\"mcpServers\":{},\"numStartups\":3}' > \"$HOME/.claude.json\" ;;\n\
             esac\n",
        )
        .unwrap();
        std::fs::set_permissions(&claude, std::fs::Permissions::from_mode(0o755)).unwrap();
        claude
    }
    fn log(h: &Path) -> Vec<String> {
        std::fs::read_to_string(h.join("claude.log")).unwrap_or_default().lines().map(String::from).collect()
    }

    #[test]
    fn claude_code_connects_at_user_scope_with_the_path_as_one_word() {
        let h = home("cli");
        let p = places(&h);
        let claude = fake_claude(&h);
        let path = run_path(&claude, None, None);
        code_connect(&claude, &p, Path::new(SERVER), &path).unwrap();
        assert_eq!(log(&h), [format!("[mcp][add][--scope][user][note][--][{SERVER}]")], "user scope; the path one argument, its space kept");
        assert_eq!(code_link(&p, Some(Path::new(SERVER))), Link::Connected);
        // Connected already: nothing run.
        code_connect(&claude, &p, Path::new(SERVER), &path).unwrap();
        assert_eq!(log(&h).len(), 1);
        // Another copy at user scope: removed first, then added.
        code_connect(&claude, &p, Path::new(OLD), &path).unwrap();
        assert_eq!(log(&h)[1..], ["[mcp][remove][--scope][user][note]".to_string(), format!("[mcp][add][--scope][user][note][--][{OLD}]")]);
        assert_eq!(code_link(&p, Some(Path::new(OLD))), Link::Connected);
        // Disconnect: the user-scope entry only.
        code_disconnect(&claude, &p, &path).unwrap();
        assert_eq!(log(&h).last().unwrap(), "[mcp][remove][--scope][user][note]");
        assert_eq!(code_link(&p, None), Link::None);
        code_disconnect(&claude, &p, &path).unwrap();
        assert_eq!(log(&h).len(), 4, "nothing to take out: nothing run");
        // What it says when it refuses comes back in a plain line.
        code_connect(&claude, &p, Path::new(SERVER), &path).unwrap();
        std::fs::write(h.join("fail-remove"), "").unwrap();
        let e = code_disconnect(&claude, &p, &path).unwrap_err();
        assert_eq!(e, "Claude Code was not disconnected. It said: No MCP server found with name: note");
        std::fs::remove_dir_all(&h).unwrap();
    }

    #[test]
    fn claude_is_found_where_installers_put_it() {
        let h = home("find");
        assert_eq!(find_claude(known_dirs(&h).iter().map(PathBuf::as_path)), None);
        // Not executable: not it.
        let local = h.join(".local/bin");
        std::fs::create_dir_all(&local).unwrap();
        std::fs::write(local.join("claude"), "x").unwrap();
        assert_eq!(find_claude(known_dirs(&h).iter().map(PathBuf::as_path)), None);
        std::fs::set_permissions(local.join("claude"), std::fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(find_claude(known_dirs(&h).iter().map(PathBuf::as_path)), Some(local.join("claude")));
        // nvm: the newest node's first.
        std::fs::remove_file(local.join("claude")).unwrap();
        for v in ["v18.2.0", "v22.1.0"] {
            let bin = h.join(".nvm/versions/node").join(v).join("bin");
            std::fs::create_dir_all(&bin).unwrap();
            std::fs::write(bin.join("claude"), "x").unwrap();
            std::fs::set_permissions(bin.join("claude"), std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        assert_eq!(find_claude(known_dirs(&h).iter().map(PathBuf::as_path)), Some(h.join(".nvm/versions/node/v22.1.0/bin/claude")));
        // It runs with its own folder first, then the shell's and the app's PATH, each once.
        let claude = h.join(".nvm/versions/node/v22.1.0/bin/claude");
        let path = run_path(&claude, Some(OsStr::new("/opt/homebrew/bin:/Users/x/bin")), Some(OsStr::new("/usr/bin:/bin")));
        let dirs: Vec<PathBuf> = std::env::split_paths(&path).collect();
        assert_eq!(dirs[0], h.join(".nvm/versions/node/v22.1.0/bin"));
        assert_eq!(dirs[1..4], [PathBuf::from("/opt/homebrew/bin"), PathBuf::from("/Users/x/bin"), PathBuf::from("/usr/bin")]);
        assert_eq!(dirs.iter().filter(|d| **d == Path::new("/usr/bin")).count(), 1);
        std::fs::remove_dir_all(&h).unwrap();
    }

    #[test]
    fn the_login_shell_says_its_path_between_the_marks() {
        let h = home("shell");
        let shell = h.join("fake shell");
        // A shell whose start-up prints noise before and after.
        std::fs::write(&shell, "#!/bin/sh\necho 'Welcome!'\nPATH='/a b/bin:/c' /bin/sh -c \"$2\"\necho bye\n").unwrap();
        std::fs::set_permissions(&shell, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(ask_shell(&shell), Some("/a b/bin:/c".into()));
        assert_eq!(ask_shell(&h.join("no such shell")), None);
        std::fs::remove_dir_all(&h).unwrap();
    }

    #[test]
    fn the_page_gets_lines_snippet_and_last_used() {
        let h = home("status");
        let p = places(&h);
        let server = Path::new(SERVER);
        let s = status(&p, Some(server), None);
        assert_eq!(s.server.as_deref(), Some(SERVER));
        assert_eq!(s.last_used, None);
        assert!(!s.claude_code.found);
        assert_eq!(s.claude_code.add.as_deref(), Some("claude mcp add --scope user note -- '/Volumes/My Drive/NOTE.app/Contents/MacOS/note-mcp'"));
        assert_eq!(s.claude_code.remove, "claude mcp remove --scope user note");
        assert_eq!(s.claude_app.state, Link::Missing);
        let snippet: Value = serde_json::from_str(s.snippet.as_deref().unwrap()).unwrap();
        assert_eq!(snippet, json!({"mcpServers": {"note": {"command": SERVER}}}));
        // No server in this copy: nothing to copy.
        let none = status(&p, None, None);
        assert_eq!((none.server, none.snippet, none.claude_code.add), (None, None, None));
        // The record note-mcp leaves, named as people say it.
        std::fs::create_dir_all(&p.support).unwrap();
        std::fs::write(p.support.join(USED_FILE), json!({"client": "claude-code", "version": "2", "at": 1_731_590_000_000u64}).to_string()).unwrap();
        assert_eq!(status(&p, Some(server), None).last_used, Some(Used { client: "Claude Code".into(), at: 1_731_590_000_000, skill: None, skill_at: None }));
        // With the latest skill run (note-mcp's get_skill or a skill's prompt).
        std::fs::write(p.support.join(USED_FILE), json!({"client": "claude-code", "at": 7, "skill": {"name": "master-my-song", "title": "Master my song", "at": 9}}).to_string()).unwrap();
        assert_eq!(
            serde_json::to_value(status(&p, Some(server), None)).unwrap()["lastUsed"],
            json!({"client": "Claude Code", "at": 7, "skill": "Master my song", "skillAt": 9})
        );
        std::fs::write(p.support.join(USED_FILE), json!({"client": "claude-ai", "at": 5}).to_string()).unwrap();
        assert_eq!(last_used(&p.support).unwrap().client, "the Claude app");
        std::fs::write(p.support.join(USED_FILE), json!({"client": "my-agent", "at": 5}).to_string()).unwrap();
        assert_eq!(last_used(&p.support).unwrap().client, "my-agent");
        std::fs::write(p.support.join(USED_FILE), "{").unwrap();
        assert_eq!(last_used(&p.support), None);
        assert_eq!(
            serde_json::to_value(status(&p, Some(server), Some(Path::new("/x/claude")))).unwrap()["claudeCode"],
            json!({"state": "none", "found": true, "add": "claude mcp add --scope user note -- '/Volumes/My Drive/NOTE.app/Contents/MacOS/note-mcp'", "remove": "claude mcp remove --scope user note"})
        );
        std::fs::remove_dir_all(&h).unwrap();
    }
}
