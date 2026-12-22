//! A test client: spawns the built `note-mcp` on a fresh temporary library
//! and scratch folder (never the user's), and speaks JSON-RPC over its
//! stdio.
#![allow(dead_code)]
use serde_json::{json, Value};
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

pub struct Server {
    child: Child,
    stdin: Option<ChildStdin>,
    rx: Receiver<Value>,
    /// The temporary folder holding `lib/` (the library root) and `scratch/`.
    pub dir: PathBuf,
    next: u64,
    /// Notifications received while waiting for answers.
    pub notifications: Vec<Value>,
}

pub fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("note-mcp-it-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

impl Server {
    pub fn start(name: &str, extra: &[&str]) -> Self {
        let dir = temp_dir(name);
        let mut child = Command::new(env!("CARGO_BIN_EXE_note-mcp"))
            .arg("--library")
            .arg(dir.join("lib"))
            .arg("--scratch")
            .arg(dir.join("scratch"))
            // What the server removes or replaces never goes to the Mac's
            // Trash.
            .arg("--trash")
            .arg(dir.join("trash"))
            .args(extra)
            .env_remove("NOTE_LIBRARY_DIR")
            .env_remove("NOTE_PIANO_ASSETS")
            .env_remove("NOTE_MCP_SCRATCH_DIR")
            // The last-used record goes to the test's folder, never the
            // user's support folder.
            .env("NOTE_DESKTOP_DATA_DIR", dir.join("support"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .expect("the note-mcp binary starts");
        let stdout = child.stdout.take().unwrap();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            for line in std::io::BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                let v: Value = serde_json::from_str(&line).unwrap_or_else(|e| {
                    panic!("the server wrote a line that is not JSON ({e}): {line}")
                });
                if tx.send(v).is_err() {
                    break;
                }
            }
        });
        let stdin = child.stdin.take();
        Self {
            child,
            stdin,
            rx,
            dir,
            next: 0,
            notifications: Vec::new(),
        }
    }
    pub fn lib(&self) -> PathBuf {
        self.dir.join("lib")
    }
    pub fn instruments(&self) -> PathBuf {
        self.lib().join("instruments")
    }
    /// The folder that stands in for the Mac's Trash.
    pub fn trash(&self) -> PathBuf {
        self.dir.join("trash")
    }
    pub fn send_raw(&mut self, line: &str) {
        let stdin = self.stdin.as_mut().unwrap();
        stdin.write_all(line.as_bytes()).unwrap();
        stdin.write_all(b"\n").unwrap();
        stdin.flush().unwrap();
    }
    pub fn send(&mut self, message: &Value) {
        self.send_raw(&serde_json::to_string(message).unwrap());
    }
    /// The next message from the server.
    pub fn recv(&mut self) -> Value {
        self.rx
            .recv_timeout(Duration::from_secs(600))
            .expect("the server answers within 10 minutes")
    }
    pub fn try_recv(&mut self, wait: Duration) -> Option<Value> {
        self.rx.recv_timeout(wait).ok()
    }
    pub fn next_id(&mut self) -> u64 {
        self.next += 1;
        self.next
    }
    /// Send a request and wait for its answer (notifications are kept).
    pub fn request(&mut self, method: &str, params: Value) -> Value {
        let id = self.next_id();
        self.send(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
        self.wait_for(id)
    }
    pub fn wait_for(&mut self, id: u64) -> Value {
        loop {
            let m = self.recv();
            if m.get("id") == Some(&json!(id)) {
                return m;
            }
            assert!(
                m.get("method").is_some(),
                "an answer to another request: {m}"
            );
            self.notifications.push(m);
        }
    }
    pub fn initialize(&mut self, version: &str) -> Value {
        let r = self.request(
            "initialize",
            json!({"protocolVersion": version, "capabilities": {},
                   "clientInfo": {"name": "note-mcp-tests", "version": "1"}}),
        );
        self.send(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
        r
    }
    /// Start a server and initialize it at 2025-06-18 (structured content).
    pub fn ready(name: &str, extra: &[&str]) -> Self {
        let mut s = Self::start(name, extra);
        let r = s.initialize("2025-06-18");
        assert_eq!(r["result"]["protocolVersion"], "2025-06-18");
        s
    }
    /// `tools/call`, the whole result.
    pub fn call(&mut self, name: &str, args: Value) -> Value {
        let r = self.request("tools/call", json!({"name": name, "arguments": args}));
        assert!(r.get("error").is_none(), "{name}: protocol error {r}");
        r["result"].clone()
    }
    /// A tool call that must succeed: its structured content.
    pub fn ok(&mut self, name: &str, args: Value) -> Value {
        let r = self.call(name, args);
        assert_eq!(
            r["isError"], false,
            "{name} failed: {}",
            r["content"][0]["text"]
        );
        assert_eq!(
            serde_json::from_str::<Value>(r["content"][1]["text"].as_str().unwrap()).unwrap(),
            r["structuredContent"],
            "the JSON text and the structured content agree"
        );
        r["structuredContent"].clone()
    }
    /// A tool call that must fail as a tool error: its `error` object.
    pub fn fails(&mut self, name: &str, args: Value) -> Value {
        let r = self.call(name, args);
        assert_eq!(
            r["isError"], true,
            "{name} should fail: {}",
            r["content"][0]["text"]
        );
        r["structuredContent"]["error"].clone()
    }
    /// Close stdin and wait for the server to exit.
    pub fn close(&mut self) -> std::process::ExitStatus {
        self.stdin.take();
        self.child.wait().unwrap()
    }
}
impl Drop for Server {
    fn drop(&mut self) {
        self.stdin.take();
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Every file under `dir` (relative, sorted).
pub fn files(dir: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&d) else {
            continue;
        };
        for e in entries.flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else {
                out.push(p.strip_prefix(dir).unwrap().display().to_string());
            }
        }
    }
    out.sort();
    out
}

/// A built-in's definition as a JSON value, re-identified.
pub fn builtin_as(id: &str, new_id: &str, name: &str) -> Value {
    let mut d: Value = serde_json::from_str(note_instrument::bundled(id).unwrap()).unwrap();
    d["id"] = json!(new_id);
    d["name"] = json!(name);
    d
}
