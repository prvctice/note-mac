//! Codex desktop and CLI share a TOML config. Preserve other servers, NOTE's
//! optional per-server settings, and the document's formatting.
use super::{Link, NAME};
use crate::settings::MCP_FILE;
use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use toml_edit::{value, DocumentMut, InlineTable, Item, Table};

fn read(path: &Path) -> Result<(Option<String>, DocumentMut), String> {
    match fs::read_to_string(path) {
        Ok(original) => {
            let doc = original.parse().map_err(|_| "Codex config.toml could not be parsed.".to_owned())?;
            Ok((Some(original), doc))
        }
        Err(e) if e.kind() == ErrorKind::NotFound => Ok((None, DocumentMut::new())),
        Err(e) => Err(format!("Could not read Codex config.toml: {e}")),
    }
}

fn link(doc: &DocumentMut, server: Option<&Path>) -> Link {
    let Some(servers) = doc.get("mcp_servers") else { return Link::None };
    let Some(servers) = servers.as_table_like() else { return Link::Unreadable };
    let Some(entry) = servers.get(NAME) else { return Link::None };
    let Some(entry) = entry.as_table_like() else { return Link::Occupied };
    let Some(command) = entry.get("command").and_then(Item::as_str) else {
        return Link::Occupied;
    };
    if entry.contains_key("url") || Path::new(command).file_name() != Some(MCP_FILE.as_ref()) {
        return Link::Occupied;
    }
    if entry.get("enabled").and_then(Item::as_bool) == Some(false) {
        return Link::None;
    }
    if Some(Path::new(command)) == server {
        Link::Connected
    } else {
        Link::Older
    }
}

pub(super) fn status(dir: &Path, server: Option<&Path>) -> Link {
    if !dir.exists() {
        return Link::Missing;
    }
    read(&dir.join("config.toml")).map_or(Link::Unreadable, |(_, doc)| link(&doc, server))
}

pub(super) fn change(dir: &Path, server: Option<&Path>) -> Result<(), String> {
    static EDIT: Mutex<()> = Mutex::new(());
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let _guard = EDIT.lock().map_err(|_| "Could not edit Codex settings.")?;
    if !dir.is_dir() {
        return Err("Open Codex once to create its settings folder.".into());
    }
    let file = dir.join("config.toml");
    let target = fs::canonicalize(&file).unwrap_or(file);
    let (original, mut doc) = read(&target)?;
    let state = link(&doc, server);
    match state {
        Link::Occupied => return Err("Another MCP service is named note in Codex. Register NOTE under a different name using its server path.".into()),
        Link::Unreadable => return Err("The MCP servers in Codex config.toml must be a table.".into()),
        Link::Connected if server.is_some() => return Ok(()),
        _ => {}
    }
    if let Some(server) = server {
        let command = server.to_str().ok_or("Codex needs a UTF-8 server path.")?;
        let servers = doc.entry("mcp_servers").or_insert_with(|| Item::Table(Table::new()));
        let inline = servers.is_inline_table();
        let servers = servers.as_table_like_mut().ok_or("Invalid Codex MCP servers table.")?;
        let entry = servers
            .entry(NAME)
            .or_insert_with(|| if inline { value(InlineTable::new()) } else { Item::Table(Table::new()) });
        let entry = entry.as_table_like_mut().ok_or("Invalid Codex MCP entry.")?;
        entry.insert("command", value(command));
        if entry.get("enabled").and_then(Item::as_bool) == Some(false) {
            entry.insert("enabled", value(true));
        }
    } else {
        let Some(servers) = doc.get_mut("mcp_servers").and_then(Item::as_table_like_mut) else {
            return Ok(());
        };
        if servers.remove(NAME).is_none() {
            return Ok(());
        }
    }

    let tmp = target.with_file_name(format!(".note-codex-{}-{}.tmp", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    let mut f = OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(&tmp)
        .map_err(|e| e.to_string())?;
    let result = (|| -> std::io::Result<()> {
        f.write_all(doc.to_string().as_bytes())?;
        if let Some(before) = &original {
            if fs::read_to_string(&target)? != *before {
                return Err(std::io::Error::other("Codex settings changed during the update. Try again."));
            }
            f.set_permissions(fs::metadata(&target)?.permissions())?;
            f.sync_all()?;
            fs::rename(&tmp, &target)
        } else {
            f.sync_all()?;
            // A concurrent first-time setup wins; never overwrite its configuration.
            fs::hard_link(&tmp, &target)
        }
    })();
    let _ = fs::remove_file(&tmp);
    result.map_err(|e| format!("Could not save Codex config.toml: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assistant::tests::{home, SERVER};

    #[test]
    fn connect_update_and_remove_preserve_existing_codex_config() {
        let dir = home("codex-config");
        let config = dir.join("config.toml");
        let original = "# Other settings\nmodel = 'test'\n\n[mcp_servers.other]\ncommand = '/bin/true'\n";
        fs::write(&config, original).unwrap();
        let server = Path::new(SERVER);
        assert_eq!(status(&dir, Some(server)), Link::None);
        change(&dir, Some(server)).unwrap();
        assert_eq!(status(&dir, Some(server)), Link::Connected);
        let connected = fs::read_to_string(&config).unwrap();
        assert!(connected.contains(original));
        change(&dir, Some(server)).unwrap();
        assert_eq!(fs::read_to_string(&config).unwrap(), connected);
        let customized = connected.replace(SERVER, "/older/note-mcp") + "enabled = false\ntool_timeout_sec = 45\n";
        fs::write(&config, customized).unwrap();
        change(&dir, Some(server)).unwrap();
        let (_, doc) = read(&config).unwrap();
        assert_eq!(doc["mcp_servers"][NAME]["enabled"].as_bool(), Some(true));
        assert_eq!(doc["mcp_servers"][NAME]["tool_timeout_sec"].as_integer(), Some(45));
        change(&dir, None).unwrap();
        assert_eq!(status(&dir, Some(server)), Link::None);
        assert!(fs::read_to_string(&config).unwrap().contains(original));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn codex_conflicts_are_preserved_and_absent_config_can_be_created() {
        let dir = home("codex-create");
        let config = dir.join("config.toml");
        let server = Path::new(SERVER);
        change(&dir, Some(server)).unwrap();
        assert_eq!(status(&dir, Some(server)), Link::Connected);
        fs::write(&config, "mcp_servers = { other = { command = '/bin/true' } }\n").unwrap();
        change(&dir, Some(server)).unwrap();
        assert_eq!(status(&dir, Some(server)), Link::Connected);
        assert_eq!(read(&config).unwrap().1["mcp_servers"]["other"]["command"].as_str(), Some("/bin/true"));
        for (text, state) in [
            ("not [valid TOML", Link::Unreadable),
            ("[mcp_servers.note]\nurl = 'https://example.invalid'\n", Link::Occupied),
            ("[mcp_servers.note]\ncommand = '/some/unrelated-agent'\n", Link::Occupied),
        ] {
            fs::write(&config, text).unwrap();
            assert_eq!(status(&dir, Some(server)), state);
            assert!(change(&dir, Some(server)).is_err());
            assert!(change(&dir, None).is_err());
            assert_eq!(fs::read_to_string(&config).unwrap(), text);
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
}
