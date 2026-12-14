//! Local song control. The app publishes its private Unix socket's session
//! id under its data directory. No network listener or client-specific API.
use serde_json::Value;
use std::{
    fs,
    io::{self, BufRead, BufReader, Read, Write},
    os::unix::net::UnixStream,
    path::{Path, PathBuf},
    time::Duration,
};

pub const SESSION_FILE: &str = "agent-session";
pub const MAX_REQUEST: usize = 1 << 20;
const MAX_RESPONSE: usize = 16 << 20;

pub fn socket_path(session: &str) -> io::Result<PathBuf> {
    if session.is_empty()
        || session.len() > 48
        || !session.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-')
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Invalid NOTE session address",
        ));
    }
    // Short enough for macOS sockaddr_un even for long home or library paths.
    Ok(Path::new("/tmp")
        .join(format!("note-agent-{session}"))
        .join("song.sock"))
}
pub fn read_message(stream: &UnixStream, limit: usize) -> io::Result<Value> {
    let mut bytes = Vec::new();
    BufReader::new(stream.take((limit + 1) as u64)).read_until(b'\n', &mut bytes)?;
    if bytes.len() > limit || bytes.last() != Some(&b'\n') {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Incomplete or oversized NOTE message",
        ));
    }
    serde_json::from_slice(&bytes).map_err(io::Error::other)
}
pub fn write_message(mut stream: &UnixStream, message: &Value) -> io::Result<()> {
    let mut bytes = serde_json::to_vec(message)?;
    bytes.push(b'\n');
    stream.write_all(&bytes)
}
pub fn call(directory: &Path, tool: &str, arguments: &Value) -> Result<Value, String> {
    let absent = |e| format!("Open the matching version of NOTE to use live song controls ({e}).");
    let session = fs::read_to_string(directory.join(SESSION_FILE)).map_err(absent)?;
    let stream = UnixStream::connect(socket_path(&session).map_err(absent)?).map_err(absent)?;
    stream
        .set_read_timeout(Some(Duration::from_secs(25)))
        .map_err(absent)?;
    stream
        .set_write_timeout(Some(Duration::from_secs(5)))
        .map_err(absent)?;
    write_message(
        &stream,
        &serde_json::json!({"tool": tool, "arguments": arguments}),
    )
    .map_err(absent)?;
    // A master snapshot can include a full 16 MiB song, its preferences and
    // the receipt envelope. Other live tools return their original page size.
    let limit = if tool == "master_song_export" { MAX_RESPONSE + (1 << 20) } else { MAX_RESPONSE };
    let result = read_message(&stream, limit).map_err(|e| {
        format!(
            "NOTE did not return a complete receipt ({e}). Read the song again before retrying."
        )
    })?;
    if let Some(error) = result["error"].as_str() {
        return Err(error.into());
    }
    result
        .get("result")
        .cloned()
        .ok_or_else(|| "Invalid NOTE response.".into())
}
