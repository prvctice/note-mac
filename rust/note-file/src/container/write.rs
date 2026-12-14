//! Writing a container: the entries in the order given, each stored, with
//! the fixed timestamp and attributes, then the central directory.
use super::*;
use crate::error::{Error, Result};
use crate::limits::{self, MAX_ENTRIES, MAX_TOTAL_BYTES};
use std::collections::BTreeSet;
use std::io::{self, Read, Write};

/// One entry to write.
pub struct Item<'a> {
    pub name: String,
    pub body: Body<'a>,
}
/// An entry's content.
pub enum Body<'a> {
    /// Small content already in memory (the manifest, the document).
    Bytes(Vec<u8>),
    /// Content read from elsewhere when it is written (a take, a sample),
    /// so it is never held in memory. Its length and CRC were measured
    /// beforehand (they go in the header first); a source that no longer
    /// gives exactly those bytes fails the write.
    Stream {
        bytes: u64,
        crc: u32,
        open: Box<dyn Fn() -> io::Result<Box<dyn Read + 'a>> + 'a>,
    },
}
impl Body<'_> {
    fn measure(&self) -> (u64, u32) {
        match self {
            Self::Bytes(bytes) => (bytes.len() as u64, crc32(bytes)),
            Self::Stream { bytes, crc, .. } => (*bytes, *crc),
        }
    }
}

struct Written {
    name: String,
    bytes: u32,
    crc: u32,
    offset: u32,
}

fn too_large(name: &str) -> Error {
    Error::refused(
        name,
        "does not fit: a NOTE file holds at most 4 GiB. Remove some takes and save again",
    )
}
fn local_header(name: &str, bytes: u32, crc: u32) -> Vec<u8> {
    let mut h = Vec::with_capacity(LOCAL_LEN + name.len());
    h.extend_from_slice(&LOCAL.to_le_bytes());
    h.extend_from_slice(&VERSION.to_le_bytes());
    h.extend_from_slice(&UTF8.to_le_bytes());
    h.extend_from_slice(&0u16.to_le_bytes()); // stored
    h.extend_from_slice(&DOS_TIME.to_le_bytes());
    h.extend_from_slice(&DOS_DATE.to_le_bytes());
    h.extend_from_slice(&crc.to_le_bytes());
    h.extend_from_slice(&bytes.to_le_bytes());
    h.extend_from_slice(&bytes.to_le_bytes());
    h.extend_from_slice(&(name.len() as u16).to_le_bytes());
    h.extend_from_slice(&0u16.to_le_bytes()); // no extra field
    h.extend_from_slice(name.as_bytes());
    h
}
fn central_header(entry: &Written) -> Vec<u8> {
    let name = entry.name.as_bytes();
    let mut h = Vec::with_capacity(CENTRAL_LEN + name.len());
    h.extend_from_slice(&CENTRAL.to_le_bytes());
    h.extend_from_slice(&MADE_BY.to_le_bytes());
    h.extend_from_slice(&VERSION.to_le_bytes());
    h.extend_from_slice(&UTF8.to_le_bytes());
    h.extend_from_slice(&0u16.to_le_bytes());
    h.extend_from_slice(&DOS_TIME.to_le_bytes());
    h.extend_from_slice(&DOS_DATE.to_le_bytes());
    h.extend_from_slice(&entry.crc.to_le_bytes());
    h.extend_from_slice(&entry.bytes.to_le_bytes());
    h.extend_from_slice(&entry.bytes.to_le_bytes());
    h.extend_from_slice(&(name.len() as u16).to_le_bytes());
    h.extend_from_slice(&0u16.to_le_bytes()); // extra
    h.extend_from_slice(&0u16.to_le_bytes()); // comment
    h.extend_from_slice(&0u16.to_le_bytes()); // disk
    h.extend_from_slice(&0u16.to_le_bytes()); // internal attributes
    h.extend_from_slice(&ATTRIBUTES.to_le_bytes());
    h.extend_from_slice(&entry.offset.to_le_bytes());
    h.extend_from_slice(name);
    h
}

/// Copy a stream's `expected` bytes to `out`, checking length and CRC.
fn copy_stream(
    name: &str,
    source: &mut dyn Read,
    out: &mut dyn Write,
    expected: (u64, u32),
) -> Result<()> {
    let mut crc = Crc32::new();
    let mut copied = 0u64;
    let mut buffer = vec![0u8; CHUNK];
    loop {
        let n = match source.read(&mut buffer) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(Error::io(name, e)),
        };
        copied += n as u64;
        if copied > expected.0 {
            break;
        }
        crc.update(&buffer[..n]);
        out.write_all(&buffer[..n])
            .map_err(|e| Error::io(name, e))?;
    }
    if (copied, crc.value()) != expected {
        return Err(Error::io(
            name,
            "changed while the file was being written; save again",
        ));
    }
    Ok(())
}

/// Write `items` to `out` as a container, in the order given (the first
/// must be `mimetype`). Returns the bytes written.
pub fn write(out: &mut dyn Write, items: &[Item]) -> Result<u64> {
    if items.first().map(|i| i.name.as_str()) != Some("mimetype") {
        return Err(Error::refused(
            "archive",
            "must begin with its mimetype entry",
        ));
    }
    write_entries(out, items, limits::cap)
}

/// A stored ZIP for interchange formats such as DAWproject. Entries have
/// plain relative names and the same checked, bounded ZIP32 representation
/// as a NOTE archive, without the NOTE-specific manifest or media whitelist.
pub fn write_zip(out: &mut dyn Write, items: &[Item]) -> Result<u64> {
    write_entries(out, items, |name| {
        limits::plain_name(name).then_some(MAX_TOTAL_BYTES)
    })
}

fn write_entries(
    out: &mut dyn Write,
    items: &[Item],
    cap_for: impl Fn(&str) -> Option<u64>,
) -> Result<u64> {
    if items.len() > MAX_ENTRIES {
        return Err(Error::refused(
            "archive",
            format!(
                "would hold {} entries; at most {MAX_ENTRIES} fit",
                items.len()
            ),
        ));
    }
    let mut names = BTreeSet::new();
    let mut written: Vec<Written> = Vec::with_capacity(items.len());
    let mut offset = 0u64;
    for item in items {
        let name = item.name.as_str();
        let (bytes, crc) = item.body.measure();
        let cap =
            cap_for(name).ok_or_else(|| Error::refused(name, "is not a name a NOTE file holds"))?;
        if bytes > cap {
            return Err(Error::refused(
                name,
                format!("is {bytes} bytes; at most {cap} fit"),
            ));
        }
        if !names.insert(name.to_ascii_lowercase()) {
            return Err(Error::refused(name, "appears twice"));
        }
        let header = local_header(name, bytes as u32, crc);
        let end = offset + header.len() as u64 + bytes;
        if end > MAX_TOTAL_BYTES {
            return Err(too_large(name));
        }
        out.write_all(&header).map_err(|e| Error::io(name, e))?;
        match &item.body {
            Body::Bytes(data) => out.write_all(data).map_err(|e| Error::io(name, e))?,
            Body::Stream { open, .. } => {
                let mut source = open().map_err(|e| Error::io(name, e))?;
                copy_stream(name, &mut source, out, (bytes, crc))?;
            }
        }
        written.push(Written {
            name: name.to_owned(),
            bytes: bytes as u32,
            crc,
            offset: offset as u32,
        });
        offset = end;
    }
    let directory: Vec<u8> = written.iter().flat_map(central_header).collect();
    if offset + directory.len() as u64 + END_LEN as u64 > MAX_TOTAL_BYTES {
        return Err(too_large("archive"));
    }
    let mut end = Vec::with_capacity(END_LEN);
    end.extend_from_slice(&END.to_le_bytes());
    end.extend_from_slice(&0u16.to_le_bytes());
    end.extend_from_slice(&0u16.to_le_bytes());
    end.extend_from_slice(&(written.len() as u16).to_le_bytes());
    end.extend_from_slice(&(written.len() as u16).to_le_bytes());
    end.extend_from_slice(&(directory.len() as u32).to_le_bytes());
    end.extend_from_slice(&(offset as u32).to_le_bytes());
    end.extend_from_slice(&0u16.to_le_bytes());
    out.write_all(&directory)
        .and_then(|_| out.write_all(&end))
        .map_err(|e| Error::io("archive", e))?;
    Ok(offset + directory.len() as u64 + END_LEN as u64)
}
