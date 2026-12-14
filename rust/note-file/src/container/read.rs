//! Reading a container: the directory is read and every rule checked when
//! the archive opens ([`Archive::open`]); an entry's CRC is checked as it
//! is read ([`Archive::read`], [`Archive::copy`]).
use super::*;
use crate::error::{Error, Result};
use crate::hash::Sha256;
use crate::limits::{self, MAX_ENTRIES, MAX_SONG_BYTES, MAX_TOTAL_BYTES};
use std::collections::BTreeSet;
use std::io::{self, Read, Seek, SeekFrom, Write};

/// Longest a directory may be: every entry with a long name and room for
/// the extra fields other tools add.
const MAX_DIRECTORY: u64 = MAX_ENTRIES as u64 * 1024;
const ZIP64_EXTRA: u16 = 0x0001;
/// Unix file types (the high bits of a mode).
const TYPE_MASK: u32 = 0o170000;
const REGULAR: u32 = 0o100000;
const LINK: u32 = 0o120000;
/// MS-DOS attribute bit: a folder.
const DOS_FOLDER: u32 = 0x10;

/// One entry as the directory describes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub bytes: u64,
    pub crc: u32,
    /// Where its local header starts.
    offset: u64,
    /// Where its content starts.
    data: u64,
}

/// An open container.
pub struct Archive<R> {
    source: R,
    entries: Vec<Entry>,
}

fn u16_at(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([b[at], b[at + 1]])
}
fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}
fn archive(reason: impl Into<String>) -> Error {
    Error::refused("archive", reason)
}
fn not_a_note_file() -> Error {
    archive("is not a NOTE file (no ZIP directory at its end)")
}
fn read_at<R: Read + Seek>(source: &mut R, at: u64, len: usize) -> Result<Vec<u8>> {
    let mut bytes = vec![0u8; len];
    source
        .seek(SeekFrom::Start(at))
        .and_then(|_| source.read_exact(&mut bytes))
        .map_err(|e| match e.kind() {
            io::ErrorKind::UnexpectedEof => archive("ends early"),
            _ => Error::io("archive", e),
        })?;
    Ok(bytes)
}
/// An extra field that announces ZIP64 (or does not parse) is refused.
fn check_extra(name: &str, extra: &[u8]) -> Result<()> {
    let mut at = 0;
    while at < extra.len() {
        if at + 4 > extra.len() {
            return Err(Error::refused(name, "has a damaged extra field"));
        }
        let (id, len) = (u16_at(extra, at), usize::from(u16_at(extra, at + 2)));
        if id == ZIP64_EXTRA {
            return Err(Error::refused(
                name,
                "uses ZIP64, which NOTE files never need",
            ));
        }
        at += 4 + len;
    }
    if at != extra.len() {
        return Err(Error::refused(name, "has a damaged extra field"));
    }
    Ok(())
}
/// The plain-name rule, refused piece by piece so the reason is clear.
fn check_name(name: &str) -> Result<()> {
    if name.contains('\\') {
        return Err(Error::refused(name, "has a backslash in its name"));
    }
    if name.starts_with('/') || name.as_bytes().get(1) == Some(&b':') {
        return Err(Error::refused(name, "has an absolute path"));
    }
    if name.split('/').any(|part| part == "..") {
        return Err(Error::refused(name, "has '..' in its path"));
    }
    if name.ends_with('/') {
        return Err(Error::refused(name, "is a folder entry"));
    }
    if limits::cap(name).is_none() {
        return Err(Error::refused(name, "is not a name a NOTE file holds"));
    }
    Ok(())
}
/// A regular file only: no links, folders or other special files.
fn check_kind(name: &str, made_by: u16, attributes: u32) -> Result<()> {
    if made_by >> 8 == 3 {
        match (attributes >> 16) & TYPE_MASK {
            0 | REGULAR => {}
            LINK => return Err(Error::refused(name, "is a symbolic link")),
            _ => return Err(Error::refused(name, "is not a regular file")),
        }
    }
    if attributes & DOS_FOLDER != 0 {
        return Err(Error::refused(name, "is a folder entry"));
    }
    Ok(())
}

impl<R: Read + Seek> Archive<R> {
    /// Open `source` and check every rule of the container (see the
    /// module notes). Nothing is trusted until this succeeds.
    pub fn open(mut source: R) -> Result<Self> {
        let len = source
            .seek(SeekFrom::End(0))
            .map_err(|e| Error::io("archive", e))?;
        if len < END_LEN as u64 {
            return Err(not_a_note_file());
        }
        // The end record sits at the very end (a comment may follow it).
        let tail_len = len.min(END_LEN as u64 + 0xffff) as usize;
        let tail_at = len - tail_len as u64;
        let tail = read_at(&mut source, tail_at, tail_len)?;
        let end = (0..=tail_len - END_LEN)
            .rev()
            .find(|&i| {
                u32_at(&tail, i) == END
                    && i + END_LEN + usize::from(u16_at(&tail, i + 20)) == tail_len
            })
            .ok_or_else(not_a_note_file)?;
        if end >= 20 && u32_at(&tail, end - 20) == END64_LOCATOR {
            return Err(archive("uses ZIP64, which NOTE files never need"));
        }
        let e = &tail[end..];
        let (disk, directory_disk) = (u16_at(e, 4), u16_at(e, 6));
        let (here, count) = (u16_at(e, 8), u16_at(e, 10));
        let (size, at) = (u32_at(e, 12), u32_at(e, 16));
        if count == 0xffff || size == u32::MAX || at == u32::MAX {
            return Err(archive("uses ZIP64, which NOTE files never need"));
        }
        if disk != 0 || directory_disk != 0 || here != count {
            return Err(archive("spans several disks"));
        }
        let count = usize::from(count);
        if count > MAX_ENTRIES {
            return Err(archive(format!(
                "holds {count} entries; at most {MAX_ENTRIES} are read"
            )));
        }
        let (size, at) = (u64::from(size), u64::from(at));
        if size > MAX_DIRECTORY || at + size != tail_at + end as u64 {
            return Err(archive("has a damaged directory"));
        }
        let directory = read_at(&mut source, at, size as usize)?;
        let entries = Self::read_directory(&mut source, &directory, count, at)?;
        Ok(Self { source, entries })
    }
    fn read_directory(
        source: &mut R,
        directory: &[u8],
        count: usize,
        end: u64,
    ) -> Result<Vec<Entry>> {
        let mut entries: Vec<Entry> = Vec::with_capacity(count);
        let mut seen = BTreeSet::new();
        let mut total = 0u64;
        let mut p = 0usize;
        for index in 0..count {
            if p + CENTRAL_LEN > directory.len() || u32_at(directory, p) != CENTRAL {
                return Err(archive("has a damaged directory"));
            }
            let h = &directory[p..];
            let (made_by, needed, flags, method) =
                (u16_at(h, 4), u16_at(h, 6), u16_at(h, 8), u16_at(h, 10));
            let (crc, packed, bytes) = (u32_at(h, 16), u32_at(h, 20), u32_at(h, 24));
            let (name_len, extra_len, comment_len) = (
                usize::from(u16_at(h, 28)),
                usize::from(u16_at(h, 30)),
                usize::from(u16_at(h, 32)),
            );
            let (attributes, offset) = (u32_at(h, 38), u32_at(h, 42));
            let next = p + CENTRAL_LEN + name_len + extra_len + comment_len;
            if next > directory.len() {
                return Err(archive("has a damaged directory"));
            }
            let raw = &directory[p + CENTRAL_LEN..p + CENTRAL_LEN + name_len];
            let name = std::str::from_utf8(raw)
                .map_err(|_| {
                    Error::refused(
                        format!("entry {}", index + 1),
                        "has a name that is not UTF-8",
                    )
                })?
                .to_owned();
            if name.is_empty() || name.chars().any(char::is_control) {
                return Err(Error::refused(
                    format!("entry {}", index + 1),
                    "has no usable name",
                ));
            }
            if flags & 0x0041 != 0 || flags & 0x2000 != 0 {
                return Err(Error::refused(&name, "is encrypted"));
            }
            if method != 0 {
                return Err(Error::refused(
                    &name,
                    format!(
                        "is compressed (method {method}); NOTE files store every entry as it is"
                    ),
                ));
            }
            if flags & 0x0008 != 0 {
                return Err(Error::refused(
                    &name,
                    "uses a data descriptor, which NOTE files never need",
                ));
            }
            if packed == u32::MAX || bytes == u32::MAX || offset == u32::MAX {
                return Err(Error::refused(
                    &name,
                    "uses ZIP64, which NOTE files never need",
                ));
            }
            if needed > VERSION {
                return Err(Error::refused(
                    &name,
                    format!("needs ZIP version {needed}; NOTE files need 2.0"),
                ));
            }
            check_extra(
                &name,
                &h[CENTRAL_LEN + name_len..CENTRAL_LEN + name_len + extra_len],
            )?;
            check_name(&name)?;
            check_kind(&name, made_by, attributes)?;
            if packed != bytes {
                return Err(Error::refused(&name, "has two different sizes"));
            }
            let cap = limits::cap(&name).unwrap_or(0);
            if u64::from(bytes) > cap {
                return Err(Error::refused(
                    &name,
                    format!("is {bytes} bytes; at most {cap} are read"),
                ));
            }
            if !seen.insert(name.to_ascii_lowercase()) {
                return Err(Error::refused(&name, "appears twice"));
            }
            total += u64::from(bytes);
            if total > MAX_TOTAL_BYTES {
                return Err(archive("holds more than 4 GiB"));
            }
            entries.push(Entry {
                name,
                bytes: u64::from(bytes),
                crc,
                offset: u64::from(offset),
                data: 0,
            });
            p = next;
        }
        if p != directory.len() {
            return Err(archive("has a damaged directory"));
        }
        for entry in &mut entries {
            entry.data = Self::check_local(source, entry, end)?;
        }
        // No two entries may share bytes (a trick to make a small file
        // unpack into a huge one).
        let mut spans: Vec<(u64, u64, &str)> = entries
            .iter()
            .map(|e| (e.offset, e.data + e.bytes, e.name.as_str()))
            .collect();
        spans.sort();
        for pair in spans.windows(2) {
            if pair[1].0 < pair[0].1 {
                return Err(Error::refused(pair[1].2, "overlaps another entry"));
            }
        }
        if entries.first().map(|e| e.name.as_str()) != Some("mimetype") || spans[0].2 != "mimetype"
        {
            return Err(archive("does not begin with its mimetype entry"));
        }
        Ok(entries)
    }
    /// The entry's local header agrees with the directory: where its
    /// content starts.
    fn check_local(source: &mut R, entry: &Entry, end: u64) -> Result<u64> {
        let damaged = || Error::refused(&entry.name, "has a damaged header");
        if entry.offset + LOCAL_LEN as u64 > end {
            return Err(damaged());
        }
        let h = read_at(source, entry.offset, LOCAL_LEN)?;
        let (name_len, extra_len) = (u64::from(u16_at(&h, 26)), u64::from(u16_at(&h, 28)));
        if u32_at(&h, 0) != LOCAL
            || u16_at(&h, 6) & 0x0049 != 0
            || u16_at(&h, 8) != 0
            || u32_at(&h, 14) != entry.crc
            || u64::from(u32_at(&h, 18)) != entry.bytes
            || u64::from(u32_at(&h, 22)) != entry.bytes
            || name_len != entry.name.len() as u64
        {
            return Err(damaged());
        }
        let data = entry.offset + LOCAL_LEN as u64 + name_len + extra_len;
        if data + entry.bytes > end {
            return Err(damaged());
        }
        let named = read_at(
            source,
            entry.offset + LOCAL_LEN as u64,
            (name_len + extra_len) as usize,
        )?;
        if named[..name_len as usize] != *entry.name.as_bytes() {
            return Err(damaged());
        }
        check_extra(&entry.name, &named[name_len as usize..])?;
        Ok(data)
    }

    /// Every entry, in the order they are stored.
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }
    pub fn entry(&self, name: &str) -> Option<&Entry> {
        self.entries.iter().find(|e| e.name == name)
    }
    fn find(&self, name: &str) -> Result<Entry> {
        self.entry(name)
            .cloned()
            .ok_or_else(|| Error::refused(name, "is missing"))
    }
    /// Stream entry `name` to `out`, checking its CRC: its SHA-256. (On a
    /// CRC mismatch `out` holds damaged bytes: the caller discards them.)
    pub fn copy(&mut self, name: &str, out: &mut dyn Write) -> Result<String> {
        let entry = self.find(name)?;
        self.source
            .seek(SeekFrom::Start(entry.data))
            .map_err(|e| Error::io("archive", e))?;
        let mut left = entry.bytes;
        let (mut crc, mut sha) = (Crc32::new(), Sha256::new());
        let mut buffer = vec![0u8; CHUNK];
        while left > 0 {
            let n = left.min(CHUNK as u64) as usize;
            self.source
                .read_exact(&mut buffer[..n])
                .map_err(|e| match e.kind() {
                    io::ErrorKind::UnexpectedEof => Error::refused(name, "is cut short"),
                    _ => Error::io("archive", e),
                })?;
            crc.update(&buffer[..n]);
            sha.update(&buffer[..n]);
            out.write_all(&buffer[..n])
                .map_err(|e| Error::io(name, e))?;
            left -= n as u64;
        }
        if crc.value() != entry.crc {
            return Err(Error::refused(name, "is damaged (its CRC does not match)"));
        }
        Ok(sha.finish())
    }
    /// Entry `name` in memory (documents only: at most the song's cap),
    /// CRC checked, with its SHA-256.
    pub fn read(&mut self, name: &str) -> Result<(Vec<u8>, String)> {
        let entry = self.find(name)?;
        if entry.bytes > MAX_SONG_BYTES {
            return Err(Error::refused(name, "is too large to read into memory"));
        }
        let mut bytes = Vec::with_capacity(entry.bytes as usize);
        let sha = self.copy(name, &mut bytes)?;
        Ok((bytes, sha))
    }
}
