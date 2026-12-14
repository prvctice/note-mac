//! Look inside NOTE files from the command line.
//!
//! ```text
//! note-file inspect <file>               the manifest and every entry
//! note-file verify <file>                read every byte: CRCs and SHA-256s
//! note-file unpack <file> --into <dir>   write each entry under <dir> (an empty or new folder)
//! ```
use note_file::{inspect, inspect_instrument, inspect_kit, Error, SongFile};
use std::fs::{self, File, OpenOptions};
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const USAGE: &str = "usage: note-file inspect <file> | verify <file> | unpack <file> --into <dir>";

fn open(path: &Path) -> Result<SongFile<BufReader<File>>, String> {
    let file = File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    // A song file, else an instrument file (`.noteinstrument`) or a kit
    // file (`.notekit`), by its name.
    let is = |kind: note_file::Kind| {
        path.extension()
            .is_some_and(|e| e.eq_ignore_ascii_case(kind.extension()))
    };
    let reader = BufReader::new(file);
    if is(note_file::Kind::Instrument) {
        inspect_instrument(reader)
    } else if is(note_file::Kind::Kit) {
        inspect_kit(reader)
    } else {
        inspect(reader)
    }
    .map_err(|e: Error| e.to_string())
}

fn show(path: &Path) -> Result<(), String> {
    let song = open(path)?;
    let m = &song.manifest;
    println!("{}", path.display());
    println!(
        "  kind      {} (document version {})",
        m.kind.name(),
        m.document_version
    );
    println!("  title     {}", m.title);
    println!("  made by   {} {}", m.app.name, m.app.version);
    println!("  entries");
    for (name, bytes) in song.entries() {
        let asset = m.assets.iter().find(|a| a.path == name);
        let about = asset.map_or(String::new(), |a| {
            format!(
                "  {}{}",
                a.role.name(),
                a.id.as_deref()
                    .map(|id| format!(" {id}"))
                    .unwrap_or_default()
            )
        });
        println!("    {bytes:>10}  {name}{about}");
    }
    Ok(())
}

fn verify(path: &Path) -> Result<(), String> {
    let mut song = open(path)?;
    let checked = song.verify().map_err(|e| e.to_string())?;
    println!("{}: intact ({checked} assets checked)", path.display());
    Ok(())
}

fn unpack(path: &Path, into: &Path) -> Result<(), String> {
    let mut song = open(path)?;
    for (name, _) in song.entries() {
        // Every name passed the plain-name rule: it stays inside `into`.
        let target = into.join(&name);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
        }
        let mut out = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&target)
            .map_err(|e| format!("{}: {e}", target.display()))?;
        song.copy(&name, &mut out).map_err(|e| e.to_string())?;
    }
    println!("{}: unpacked into {}", path.display(), into.display());
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["inspect", file] => show(Path::new(file)),
        ["verify", file] => verify(Path::new(file)),
        ["unpack", file, "--into", dir] => unpack(Path::new(file), &PathBuf::from(dir)),
        _ => Err(USAGE.into()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}
