//! MP3 through NOTE's MP3 add-on: `libnote_mp3.dylib` (rust/note-mp3), LAME
//! behind a small C ABI. NOTE never links LAME (LGPL): the add-on ships
//! beside the app in `NOTE.app/Contents/Frameworks/`, is loaded here at the
//! first MP3 export, and may be replaced by anyone's own build of the same
//! ABI. Without it, MP3 export says so ([`MISSING`]) and every other format
//! works as before.
//!
//! Where NOTE looks: only `<the executable's folder>/../Frameworks/
//! libnote_mp3.dylib`, by its absolute path (dyld searches no other folder
//! for a path). A debug build (tests) may name another file in
//! `NOTE_MP3_DYLIB`; a release build ignores it.
//!
//! The file: 320 kbps constant bit rate, joint stereo, LAME quality 2, from
//! the bounce's float frames; its first frame is LAME's Xing/LAME tag, which
//! names the exact length and the encoder's delay and padding, so players
//! play it to the sample and gaplessly.
use super::Result;
use std::ffi::{c_char, c_void, CStr};
use std::io::{BufWriter, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// What MP3 export says when the add-on is not there.
pub const MISSING: &str =
    "MP3 export needs the MP3 add-on, which is missing from this copy of NOTE.";
/// The add-on's file name.
pub const FILE: &str = "libnote_mp3.dylib";
/// The ABI NOTE speaks (rust/note-mp3/src/lib.rs).
pub const ABI: u32 = 1;
/// The bit rate (kbps), constant.
pub const KBPS: u32 = 320;
/// Frames encoded per call.
const CHUNK: usize = 4096;

type AbiFn = unsafe extern "C" fn() -> u32;
type VersionFn = unsafe extern "C" fn() -> *const c_char;
type OpenFn = unsafe extern "C" fn(u32, u32, u32) -> *mut c_void;
type EncodeFn = unsafe extern "C" fn(*mut c_void, *const f32, *const f32, u32, *mut u8, u32) -> i32;
type FlushFn = unsafe extern "C" fn(*mut c_void, *mut u8, u32) -> i32;
type TagFn = unsafe extern "C" fn(*mut c_void, *mut u8, usize) -> usize;
type CloseFn = unsafe extern "C" fn(*mut c_void);

/// The loaded add-on: its entry points.
pub struct Mp3Addon {
    library: *mut c_void,
    version: String,
    open: OpenFn,
    encode: EncodeFn,
    flush: FlushFn,
    tag: TagFn,
    close: CloseFn,
}
// Its functions are plain C functions; each encoder handle is used by the
// one thread that holds its Mp3File.
unsafe impl Send for Mp3Addon {}
unsafe impl Sync for Mp3Addon {}

/// Where the add-on is: beside the executable, in `../Frameworks/`.
pub fn addon_path() -> Option<PathBuf> {
    #[cfg(debug_assertions)]
    if let Some(path) = std::env::var_os("NOTE_MP3_DYLIB") {
        return Some(PathBuf::from(path));
    }
    let exe = std::env::current_exe().ok()?.canonicalize().ok()?;
    Some(exe.parent()?.parent()?.join("Frameworks").join(FILE))
}

impl Mp3Addon {
    /// The app's add-on, loaded once and kept for the life of the process.
    /// A missing add-on is looked for again at the next export.
    pub fn shared() -> Result<&'static Mp3Addon> {
        static LOADED: Mutex<Option<&'static Mp3Addon>> = Mutex::new(None);
        let mut loaded = LOADED.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(addon) = *loaded {
            return Ok(addon);
        }
        let path = addon_path().ok_or(MISSING)?;
        let addon: &'static Mp3Addon = Box::leak(Box::new(Self::load(&path)?));
        *loaded = Some(addon);
        Ok(addon)
    }

    /// The add-on at `path` (absolute): [`MISSING`] when there is no file
    /// there, another error when it is not an ABI-1 MP3 add-on.
    pub fn load(path: &Path) -> Result<Self> {
        if !path.is_absolute() || !path.is_file() {
            return Err(MISSING.into());
        }
        load(path)
    }

    /// LAME's version, as the add-on reports it ("4.0").
    pub fn version(&self) -> &str {
        &self.version
    }
}

#[cfg(unix)]
fn load(path: &Path) -> Result<Mp3Addon> {
    use std::os::unix::ffi::OsStrExt;
    let broken =
        |why: String| format!("The MP3 add-on in this copy of NOTE could not be loaded ({why}).");
    let name =
        std::ffi::CString::new(path.as_os_str().as_bytes()).map_err(|e| broken(e.to_string()))?;
    // An absolute path: dyld opens that file and searches nowhere else.
    let library = unsafe { libc::dlopen(name.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL) };
    if library.is_null() {
        let why = unsafe { libc::dlerror() };
        let why = if why.is_null() {
            "unknown".into()
        } else {
            unsafe { CStr::from_ptr(why) }
                .to_string_lossy()
                .into_owned()
        };
        return Err(broken(why));
    }
    let symbol = |name: &CStr| -> Result<*mut c_void> {
        let found = unsafe { libc::dlsym(library, name.as_ptr()) };
        if found.is_null() {
            Err(broken(format!("it has no {}", name.to_string_lossy())))
        } else {
            Ok(found)
        }
    };
    let made = (|| -> Result<Mp3Addon> {
        let abi: AbiFn =
            unsafe { std::mem::transmute::<*mut c_void, AbiFn>(symbol(c"note_mp3_abi")?) };
        let found = unsafe { abi() };
        if found != ABI {
            return Err(broken(format!("it speaks ABI {found}, NOTE speaks {ABI}")));
        }
        let version: VersionFn =
            unsafe { std::mem::transmute::<*mut c_void, VersionFn>(symbol(c"note_mp3_version")?) };
        let version = unsafe { version() };
        let version = if version.is_null() {
            String::new()
        } else {
            unsafe { CStr::from_ptr(version) }
                .to_string_lossy()
                .into_owned()
        };
        unsafe {
            Ok(Mp3Addon {
                library,
                version,
                open: std::mem::transmute::<*mut c_void, OpenFn>(symbol(c"note_mp3_open")?),
                encode: std::mem::transmute::<*mut c_void, EncodeFn>(symbol(
                    c"note_mp3_encode_float",
                )?),
                flush: std::mem::transmute::<*mut c_void, FlushFn>(symbol(c"note_mp3_flush")?),
                tag: std::mem::transmute::<*mut c_void, TagFn>(symbol(c"note_mp3_lametag")?),
                close: std::mem::transmute::<*mut c_void, CloseFn>(symbol(c"note_mp3_close")?),
            })
        }
    })();
    if made.is_err() {
        unsafe { libc::dlclose(library) };
    }
    made
}
#[cfg(not(unix))]
fn load(_: &Path) -> Result<Mp3Addon> {
    Err(MISSING.into())
}

impl Drop for Mp3Addon {
    fn drop(&mut self) {
        #[cfg(unix)]
        unsafe {
            libc::dlclose(self.library)
        };
    }
}

/// One LAME encoder in the add-on, closed when dropped.
struct Encoder<'a> {
    addon: &'a Mp3Addon,
    handle: *mut c_void,
}
impl Drop for Encoder<'_> {
    fn drop(&mut self) {
        unsafe { (self.addon.close)(self.handle) };
    }
}

/// A stereo MP3 written as the frames arrive; the tag frame patched in at
/// the end.
pub struct Mp3File<'a, W: Write + Seek> {
    encoder: Encoder<'a>,
    out: BufWriter<W>,
    left: Vec<f32>,
    right: Vec<f32>,
    bytes: Vec<u8>,
}
// The encoder handle is used only by the thread that holds the file.
unsafe impl<W: Write + Seek + Send> Send for Mp3File<'_, W> {}

/// Room for `frames` frames' MP3 (LAME's own bound: 1.25 × frames + 7200).
fn room(frames: usize) -> usize {
    frames + frames / 4 + 7200
}
fn failed(code: i32) -> String {
    format!("The MP3 encoder stopped (error {code}).")
}

impl<'a, W: Write + Seek> Mp3File<'a, W> {
    pub fn new(addon: &'a Mp3Addon, out: W, rate: u32) -> Result<Self> {
        let handle = unsafe { (addon.open)(rate, 2, KBPS) };
        if handle.is_null() {
            return Err(format!("The MP3 encoder refused a {rate} Hz song."));
        }
        Ok(Self {
            encoder: Encoder { addon, handle },
            out: BufWriter::with_capacity(1 << 20, out),
            left: Vec::with_capacity(CHUNK),
            right: Vec::with_capacity(CHUNK),
            bytes: vec![0; room(CHUNK)],
        })
    }
    pub fn write(&mut self, frames: &[[f32; 2]]) -> Result<()> {
        let Encoder { addon, handle } = self.encoder;
        for chunk in frames.chunks(CHUNK) {
            self.left.clear();
            self.right.clear();
            for [l, r] in chunk {
                self.left.push(*l);
                self.right.push(*r);
            }
            let n = unsafe {
                (addon.encode)(
                    handle,
                    self.left.as_ptr(),
                    self.right.as_ptr(),
                    chunk.len() as u32,
                    self.bytes.as_mut_ptr(),
                    self.bytes.len() as u32,
                )
            };
            if n < 0 {
                return Err(failed(n));
            }
            self.out
                .write_all(&self.bytes[..n as usize])
                .map_err(|e| e.to_string())?;
        }
        Ok(())
    }
    /// The last frames, then the Xing/LAME tag over the first frame (which
    /// the encoder reserved, the same size); the writer back, flushed.
    pub fn finish(mut self) -> Result<W> {
        let Encoder { addon, handle } = self.encoder;
        let n = unsafe { (addon.flush)(handle, self.bytes.as_mut_ptr(), self.bytes.len() as u32) };
        if n < 0 {
            return Err(failed(n));
        }
        self.out
            .write_all(&self.bytes[..n as usize])
            .map_err(|e| e.to_string())?;
        let size = unsafe { (addon.tag)(handle, std::ptr::null_mut(), 0) };
        let mut tag = vec![0u8; size];
        if size == 0 || unsafe { (addon.tag)(handle, tag.as_mut_ptr(), size) } != size {
            return Err("The MP3 encoder did not write the file's length.".into());
        }
        let Self { out, .. } = self;
        let mut out = out.into_inner().map_err(|e| e.to_string())?;
        out.seek(SeekFrom::Start(0)).map_err(|e| e.to_string())?;
        out.write_all(&tag).map_err(|e| e.to_string())?;
        out.seek(SeekFrom::End(0)).map_err(|e| e.to_string())?;
        Ok(out)
    }
}
