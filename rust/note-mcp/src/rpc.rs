//! JSON-RPC 2.0 over stdio, newline-delimited (the MCP stdio transport):
//! bounded line reading, the message shapes and a shared, line-atomic
//! writer. Nothing here knows about tools.
use serde_json::{json, Value};
use std::io::{BufRead, Write};
use std::sync::{Arc, Mutex};

/// MCP protocol versions this server speaks, newest first.
pub const PROTOCOL_VERSIONS: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];
/// The version answered when a client asks for one this server does not know.
pub const LATEST: &str = PROTOCOL_VERSIONS[0];

/// Pick the version to answer `initialize` with: the client's when this
/// server speaks it, else the newest this server speaks (the client then
/// decides whether to continue).
pub fn negotiate(requested: Option<&str>) -> &'static str {
    requested
        .and_then(|r| PROTOCOL_VERSIONS.iter().find(|v| **v == r).copied())
        .unwrap_or(LATEST)
}
/// Whether `version` is at least `since` (both `YYYY-MM-DD`).
pub fn at_least(version: &str, since: &str) -> bool {
    version >= since
}

pub const PARSE_ERROR: i64 = -32700;
pub const INVALID_REQUEST: i64 = -32600;
pub const METHOD_NOT_FOUND: i64 = -32601;
pub const INVALID_PARAMS: i64 = -32602;

pub fn response(id: &Value, result: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "result": result})
}
pub fn error(id: &Value, code: i64, message: impl Into<String>) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message.into()}})
}
pub fn notification(method: &str, params: Value) -> Value {
    json!({"jsonrpc": "2.0", "method": method, "params": params})
}

/// One line read from the client.
#[derive(Debug, PartialEq)]
pub enum Line {
    Text(String),
    /// Longer than the limit; its bytes were skipped up to the newline.
    TooLong(usize),
    /// Not UTF-8.
    NotText,
    End,
}

/// Read one newline-terminated line of at most `limit` bytes. A longer
/// line is consumed and dropped (so the stream stays in step) and reported
/// as [`Line::TooLong`]; it is never held in memory whole.
pub fn read_line(reader: &mut impl BufRead, limit: usize) -> std::io::Result<Line> {
    let mut line = Vec::new();
    let mut total = 0usize;
    loop {
        let buf = match reader.fill_buf() {
            Ok(b) => b,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        };
        if buf.is_empty() {
            if total == 0 {
                return Ok(Line::End);
            }
            break;
        }
        let (chunk, done) = match buf.iter().position(|b| *b == b'\n') {
            Some(i) => (&buf[..i], Some(i + 1)),
            None => (buf, None),
        };
        total += chunk.len();
        if total <= limit {
            line.extend_from_slice(chunk);
        } else {
            line = Vec::new();
        }
        let consumed = done.unwrap_or(buf.len());
        reader.consume(consumed);
        if done.is_some() {
            break;
        }
    }
    if total > limit {
        return Ok(Line::TooLong(total));
    }
    if line.last() == Some(&b'\r') {
        line.pop();
    }
    String::from_utf8(line).map_or(Ok(Line::NotText), |s| Ok(Line::Text(s)))
}

/// Writes whole messages, one per line, from any thread.
#[derive(Clone)]
pub struct Out(Arc<Mutex<Box<dyn Write + Send>>>);
impl Out {
    pub fn new(w: impl Write + Send + 'static) -> Self {
        Self(Arc::new(Mutex::new(Box::new(w))))
    }
    pub fn send(&self, message: &Value) {
        let mut text = serde_json::to_string(message).expect("JSON value");
        text.push('\n');
        let mut w = self.0.lock().unwrap_or_else(|e| e.into_inner());
        // A closed stdout means the client went away; the reader sees the
        // end of stdin next and the server stops.
        let _ = w.write_all(text.as_bytes()).and_then(|()| w.flush());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_negotiate_down_or_answer_the_latest() {
        assert_eq!(negotiate(Some("2024-11-05")), "2024-11-05");
        assert_eq!(negotiate(Some("2025-06-18")), "2025-06-18");
        assert_eq!(negotiate(Some("2099-01-01")), LATEST);
        assert_eq!(negotiate(None), LATEST);
        assert!(at_least("2025-06-18", "2025-03-26"));
        assert!(!at_least("2024-11-05", "2025-03-26"));
    }

    #[test]
    fn long_lines_are_skipped_and_the_stream_stays_in_step() {
        let text = format!("{}\nshort\r\n\nlast", "x".repeat(100));
        let mut r = std::io::BufReader::with_capacity(7, text.as_bytes());
        assert_eq!(read_line(&mut r, 50).unwrap(), Line::TooLong(100));
        assert_eq!(read_line(&mut r, 50).unwrap(), Line::Text("short".into()));
        assert_eq!(read_line(&mut r, 50).unwrap(), Line::Text(String::new()));
        assert_eq!(read_line(&mut r, 50).unwrap(), Line::Text("last".into()));
        assert_eq!(read_line(&mut r, 50).unwrap(), Line::End);
    }
}
