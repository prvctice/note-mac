//! The MCP server: a reader thread takes lines from stdin, answers `ping`
//! and records cancellations at once, and queues everything else for one
//! executor thread, which runs requests in order (so library writes never
//! race) and keeps long work in worker processes.
//!
//! It offers every tool, and one MCP prompt per skill (note_core::skills;
//! Claude apps show them as slash commands). The executor looks at the
//! skills about once a second and says when that list changed.
use crate::config::Config;
use crate::error::ToolError;
use crate::library::Library;
use crate::rpc::{self, Line, Out};
use crate::schema;
use crate::scratch::Scratch;
use crate::tools::{self, Ctx, Output, Tool};
use crate::util::base64_encode;
use note_core::skills::{self, Skill};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;

const INSTRUCTIONS: &str = include_str!("instructions.md");

/// Requests the client has cancelled, and the one running now.
#[derive(Default)]
struct Cancels {
    running: Mutex<Option<(String, Arc<AtomicBool>)>>,
    cancelled: Mutex<HashSet<String>>,
}
impl Cancels {
    fn cancel(&self, id: &Value) {
        let key = id.to_string();
        if let Some((running, flag)) = &*self.running.lock().unwrap_or_else(|e| e.into_inner()) {
            if *running == key {
                flag.store(true, Ordering::Release);
                return;
            }
        }
        let mut set = self.cancelled.lock().unwrap_or_else(|e| e.into_inner());
        if set.len() < 1024 {
            set.insert(key);
        }
    }
    /// Start `id`: its flag, or `None` when it was cancelled while queued.
    fn start(&self, id: &Value) -> Option<Arc<AtomicBool>> {
        let key = id.to_string();
        if self
            .cancelled
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&key)
        {
            return None;
        }
        let flag = Arc::new(AtomicBool::new(false));
        *self.running.lock().unwrap_or_else(|e| e.into_inner()) = Some((key, flag.clone()));
        Some(flag)
    }
    fn finish(&self) {
        *self.running.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
}

struct Executor {
    config: Config,
    library: Library,
    scratch: Scratch,
    tools: Vec<Tool>,
    protocol: &'static str,
    /// The skills the client was last told of (after `initialized`).
    announced_skills: Option<Vec<[String; 3]>>,
    out: Out,
    cancels: Arc<Cancels>,
}

fn is_request(m: &Value) -> bool {
    m.get("id")
        .is_some_and(|id| id.is_string() || id.is_number())
}

impl Executor {
    /// Every skill (none without a support folder).
    fn skills() -> Vec<Skill> {
        crate::usage::support_dir().map(|dir| skills::list(&dir)).unwrap_or_else(skills::built_in)
    }
    /// What a prompt list shows of the skills.
    fn skill_marks() -> Vec<[String; 3]> {
        Self::skills().into_iter().map(|s| [s.name, s.title, s.description]).collect()
    }

    fn notify_skills_changed(&mut self) {
        if let Some(announced) = &mut self.announced_skills {
            let current = Self::skill_marks();
            if *announced != current {
                *announced = current;
                self.out.send(&rpc::notification("notifications/prompts/list_changed", json!({})));
            }
        }
    }

    fn prompts(&self) -> Value {
        let titled = rpc::at_least(self.protocol, "2025-06-18");
        json!({"prompts": Self::skills().iter().map(|s| {
            let mut p = json!({"name": s.name, "description": s.description, "arguments": []});
            if titled {
                p["title"] = json!(s.title);
            }
            p
        }).collect::<Vec<_>>()})
    }

    /// A skill as a user message (`prompts/get`); records its run.
    fn prompt(&self, id: &Value, params: &Value) -> Value {
        let Some(name) = params.get("name").and_then(Value::as_str) else {
            return rpc::error(id, rpc::INVALID_PARAMS, "prompts/get needs a prompt name");
        };
        let found = crate::usage::support_dir()
            .ok_or_else(|| "NOTE could not find its support folder.".to_string())
            .and_then(|dir| skills::find(&dir, name));
        match found {
            Ok(skill) => {
                crate::usage::note_skill(&skill.name, &skill.title);
                let text = format!(
                    "Use NOTE's skill “{}” for this job: follow its steps with NOTE's tools.\n\n{}\n\n{}",
                    skill.title, skill.description, skill.body
                );
                rpc::response(id, json!({
                    "description": skill.description,
                    "messages": [{"role": "user", "content": {"type": "text", "text": text}}],
                }))
            }
            Err(message) => rpc::error(id, rpc::INVALID_PARAMS, format!("unknown prompt: {name}. {message}")),
        }
    }

    /// Answer one message; `None` for notifications and cancelled requests.
    fn handle(&mut self, message: &Value) -> Option<Value> {
        let id = message.get("id").cloned().unwrap_or(Value::Null);
        let method = message.get("method").and_then(Value::as_str);
        if message.get("jsonrpc").and_then(Value::as_str) != Some("2.0")
            || method.is_none()
            || !(id.is_null() || id.is_string() || id.is_number())
        {
            // A response to a request of ours (we send none) is ignored.
            if message.get("result").is_some() || message.get("error").is_some() {
                return None;
            }
            return Some(rpc::error(
                &id,
                rpc::INVALID_REQUEST,
                "not a JSON-RPC 2.0 request (needs \"jsonrpc\": \"2.0\", a method and a string or number id)",
            ));
        }
        let method = method.unwrap();
        let params = message.get("params").cloned().unwrap_or(json!({}));
        if !is_request(message) {
            if method == "notifications/initialized" {
                self.announced_skills = Some(Self::skill_marks());
            }
            // Notifications: initialized, cancelled (handled by the
            // reader), roots and anything else need no answer.
            return None;
        }
        Some(match method {
            "initialize" => {
                let requested = params.get("protocolVersion").and_then(Value::as_str);
                self.protocol = rpc::negotiate(requested);
                // The proof Settings → Assistant shows: who connected, when.
                crate::usage::note(&params);
                self.announced_skills = None;
                rpc::response(
                    &id,
                    json!({
                        "protocolVersion": self.protocol,
                        "capabilities": {"tools": {"listChanged": false}, "prompts": {"listChanged": true}},
                        "serverInfo": {
                            "name": "note-mcp",
                            "title": "NOTE instruments",
                            "version": env!("CARGO_PKG_VERSION"),
                        },
                        "instructions": self.instructions(),
                    }),
                )
            }
            "ping" => rpc::response(&id, json!({})),
            "tools/list" => rpc::response(&id, json!({"tools": self.tools.iter().map(Tool::describe).collect::<Vec<_>>()})),
            "prompts/list" => rpc::response(&id, self.prompts()),
            "prompts/get" => self.prompt(&id, &params),
            "tools/call" => match self.call(&id, &params) {
                Some(Ok(result)) => rpc::response(&id, result),
                Some(Err((code, m))) => rpc::error(&id, code, m),
                None => return None,
            },
            other => rpc::error(
                &id,
                rpc::METHOD_NOT_FOUND,
                format!("method not found: {other} (this server offers tools and prompts)"),
            ),
        })
    }

    fn instructions(&self) -> String {
        let list = Self::skills()
            .iter()
            .map(|s| format!("- {} (`{}`): {}", s.title, s.name, s.description))
            .collect::<Vec<_>>()
            .join("\n");
        format!(
            "{INSTRUCTIONS}\n## The skills now\n\n{list}\n\nThis server's library: {} (instruments/ and \
             characters/). Renders go to {}.",
            self.library.root.display(),
            self.scratch.dir.display()
        )
    }

    fn call(&mut self, id: &Value, params: &Value) -> Option<Result<Value, (i64, String)>> {
        let Some(name) = params.get("name").and_then(Value::as_str) else {
            return Some(Err((
                rpc::INVALID_PARAMS,
                "tools/call needs a tool name".into(),
            )));
        };
        let Some(index) = self.tools.iter().position(|t| t.name == name) else {
            return Some(Err((
                rpc::INVALID_PARAMS,
                format!("unknown tool: {name} (tools/list gives the available tools)"),
            )));
        };
        let args = params.get("arguments").cloned().unwrap_or(json!({}));
        if !args.is_object() {
            return Some(Err((
                rpc::INVALID_PARAMS,
                "tools/call arguments must be an object".into(),
            )));
        }
        let token = params
            .get("_meta")
            .and_then(|m| m.get("progressToken"))
            .filter(|t| t.is_string() || t.is_number())
            .cloned();
        let cancel = self.cancels.start(id)?;
        let tool = &self.tools[index];
        let outcome = match schema::check(&tool.input_schema(), &args) {
            Err((path, message)) => Err(ToolError::at("arguments", path, message)),
            Ok(()) => {
                let out = self.out.clone();
                let protocol = self.protocol;
                let mut count = 0u64;
                let mut progress = |message: &str| {
                    let Some(token) = &token else { return };
                    count += 1;
                    let mut p = json!({"progressToken": token, "progress": count});
                    if rpc::at_least(protocol, "2025-03-26") {
                        p["message"] = json!(message);
                    }
                    out.send(&rpc::notification("notifications/progress", p));
                };
                if tool.long {
                    progress("started");
                }
                let mut ctx = Ctx {
                    config: &self.config,
                    library: &self.library,
                    scratch: &self.scratch,
                    protocol: self.protocol,
                    cancel: &cancel,
                    progress: &mut progress,
                };
                let run = tool.run;
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(&mut ctx, &args)))
                    .unwrap_or_else(|p| {
                        let what = p
                            .downcast_ref::<String>()
                            .cloned()
                            .or_else(|| p.downcast_ref::<&str>().map(|s| (*s).to_owned()))
                            .unwrap_or_else(|| "a panic".into());
                        Err(ToolError::new(format!("internal error: {what}")))
                    })
            }
        };
        self.cancels.finish();
        if cancel.load(Ordering::Acquire) {
            // The client gave up on this request; it expects no answer.
            return None;
        }
        Some(Ok(match outcome {
            Ok(output) => self.result(output),
            Err(e) => self.failure(&e),
        }))
    }

    fn result(&self, output: Output) -> Value {
        let mut content = vec![
            json!({"type": "text", "text": output.summary}),
            json!({"type": "text", "text": serde_json::to_string(&output.data).expect("JSON value")}),
        ];
        if let Some(path) = &output.audio {
            if let Ok(bytes) = std::fs::read(path) {
                content.push(json!({"type": "audio", "mimeType": "audio/wav", "data": base64_encode(&bytes)}));
            }
        }
        let mut r = json!({"content": content, "isError": false});
        if rpc::at_least(self.protocol, "2025-06-18") {
            r["structuredContent"] = output.data;
        }
        r
    }

    fn failure(&self, e: &ToolError) -> Value {
        let data = e.to_json();
        let mut r = json!({
            "content": [
                {"type": "text", "text": e.text()},
                {"type": "text", "text": serde_json::to_string(&data).expect("JSON value")},
            ],
            "isError": true,
        });
        if rpc::at_least(self.protocol, "2025-06-18") {
            r["structuredContent"] = data;
        }
        r
    }
}

enum Job {
    One(Value),
    Batch(Vec<Value>),
}

pub fn run(config: Config) -> i32 {
    let out = Out::new(std::io::stdout());
    let cancels = Arc::new(Cancels::default());
    let library = Library::new(&config.root, config.limits.json_bytes, config.trash.clone());
    library.clean_staging();
    let scratch = Scratch::new(
        &config.scratch,
        config.limits.scratch_bytes,
        config.limits.scratch_age,
    );
    scratch.clean_work();
    scratch.prune(0);
    let limit = config.limits.message_bytes;
    let mut executor = Executor {
        config,
        library,
        scratch,
        tools: tools::all(),
        protocol: rpc::LATEST,
        announced_skills: None,
        out: out.clone(),
        cancels: cancels.clone(),
    };
    let (tx, rx) = mpsc::channel::<Job>();
    let worker = std::thread::Builder::new()
        .name("note-mcp-executor".into())
        .spawn(move || {
            loop {
                let job = match rx.recv_timeout(Duration::from_secs(1)) {
                    Ok(job) => job,
                    Err(mpsc::RecvTimeoutError::Timeout) => {
                        executor.notify_skills_changed();
                        continue;
                    }
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                };
                executor.notify_skills_changed();
                match job {
                    Job::One(m) => {
                        if let Some(r) = executor.handle(&m) {
                            executor.out.send(&r);
                        }
                    }
                    Job::Batch(list) => {
                        let answers: Vec<Value> =
                            list.iter().filter_map(|m| executor.handle(m)).collect();
                        if !answers.is_empty() {
                            executor.out.send(&Value::Array(answers));
                        }
                    }
                }
            }
        })
        .expect("executor thread");
    let stdin = std::io::stdin();
    let mut reader = std::io::BufReader::with_capacity(1 << 16, stdin.lock());
    loop {
        let line = match rpc::read_line(&mut reader, limit) {
            Ok(l) => l,
            Err(e) => {
                eprintln!("note-mcp: reading stdin: {e}");
                break;
            }
        };
        let text = match line {
            Line::End => break,
            Line::TooLong(n) => {
                out.send(&rpc::error(
                    &Value::Null,
                    rpc::INVALID_REQUEST,
                    format!(
                        "message of {n} bytes is over the {limit}-byte limit; send large files \
                         by path"
                    ),
                ));
                continue;
            }
            Line::NotText => {
                out.send(&rpc::error(
                    &Value::Null,
                    rpc::PARSE_ERROR,
                    "message is not UTF-8",
                ));
                continue;
            }
            Line::Text(t) => t,
        };
        if text.trim().is_empty() {
            continue;
        }
        let message: Value = match serde_json::from_str(&text) {
            Ok(v) => v,
            Err(e) => {
                out.send(&rpc::error(
                    &Value::Null,
                    rpc::PARSE_ERROR,
                    format!("not valid JSON: {e}"),
                ));
                continue;
            }
        };
        let job = match message {
            Value::Array(list) if list.is_empty() => {
                out.send(&rpc::error(
                    &Value::Null,
                    rpc::INVALID_REQUEST,
                    "empty batch",
                ));
                continue;
            }
            Value::Array(list) => {
                for m in &list {
                    if m.get("method").and_then(Value::as_str) == Some("notifications/cancelled") {
                        cancels.cancel(&m["params"]["requestId"]);
                    }
                }
                Job::Batch(list)
            }
            m => {
                match m.get("method").and_then(Value::as_str) {
                    Some("notifications/cancelled") => {
                        cancels.cancel(&m["params"]["requestId"]);
                        continue;
                    }
                    // Answered at once, even while a long call runs.
                    Some("ping") if is_request(&m) => {
                        out.send(&rpc::response(&m["id"], json!({})));
                        continue;
                    }
                    _ => {}
                }
                Job::One(m)
            }
        };
        if tx.send(job).is_err() {
            break;
        }
    }
    // The client closed stdin: finish what was asked, then stop.
    drop(tx);
    let _ = worker.join();
    0
}
