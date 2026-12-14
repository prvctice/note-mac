//! The container: a ZIP file in its plainest form, so any unzip tool can
//! open a NOTE file and NOTE needs no compression library.
//!
//! What NOTE writes ([`write`]):
//!
//! - every entry stored as it is (method 0): audio does not compress
//!   usefully, and stored entries can be copied straight out;
//! - the first entry is `mimetype` (the kind of file, in plain text, as
//!   EPUB and OpenDocument do), then `manifest.json`, then the document,
//!   then the assets sorted by name;
//! - one fixed timestamp (1980-01-01 00:00) and fixed attributes, so the
//!   same content always gives the same bytes;
//! - no 64-bit (ZIP64) extension, no data descriptors, no extra fields.
//!
//! What NOTE reads ([`Archive::open`]) is exactly that, and it refuses
//! everything else rather than trying to make sense of it: any method but
//! stored, encryption, data descriptors, ZIP64, more than
//! [`MAX_ENTRIES`](crate::limits::MAX_ENTRIES) entries or
//! [`MAX_TOTAL_BYTES`](crate::limits::MAX_TOTAL_BYTES) in all, a name that
//! is not plain (`..`, absolute, a backslash) or not one a NOTE file holds,
//! a name that appears twice (in any letter case), folders, symbolic links
//! and other special files, entries that overlap, sizes over their caps
//! ([`crate::limits::cap`]), and a CRC that does not match (checked as each
//! entry is read).
mod crc32;
mod read;
mod write;

pub use crc32::{crc32, Crc32};
pub use read::{Archive, Entry};
pub use write::{write, write_zip, Body, Item};

const LOCAL: u32 = 0x0403_4b50;
const CENTRAL: u32 = 0x0201_4b50;
const END: u32 = 0x0605_4b50;
const END64_LOCATOR: u32 = 0x0706_4b50;
const LOCAL_LEN: usize = 30;
const CENTRAL_LEN: usize = 46;
const END_LEN: usize = 22;
/// The ZIP version an entry needs: 2.0, plain stored files.
const VERSION: u16 = 20;
/// Made by: Unix (high byte 3), ZIP 2.0, so the attributes are a mode.
const MADE_BY: u16 = 0x0314;
/// Flag bit 11: names are UTF-8 (NOTE's are ASCII, a subset).
const UTF8: u16 = 0x0800;
/// 1980-01-01 00:00 in MS-DOS form (the earliest a ZIP can say).
const DOS_TIME: u16 = 0;
const DOS_DATE: u16 = (1 << 5) | 1;
/// A regular file, `rw-r--r--`, as a Unix mode in the high 16 bits.
const ATTRIBUTES: u32 = 0o100644 << 16;
/// How much of a file is copied at a time.
const CHUNK: usize = 64 * 1024;
