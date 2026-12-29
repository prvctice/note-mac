//! Fetches are native, with fixed destinations. Only signed release metadata
//! can supply notes or authorize an install. The manifest never supplies a URL.
use super::{
    private_dir,
    quiet::{self, Gate, Halt},
    scratch, Progress, Result, Scratch,
};
use crate::legacy_id::NEW_ID;
use semver::Version;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    cell::Cell,
    fs,
    io::{ErrorKind, Read, Write},
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

pub(super) const ROOT: &str = "https://prvctice.com/note";
const ARM_ARCHIVE: &str = "NOTE-mac-arm64.zip";
const UNIVERSAL_ARCHIVE: &str = "NOTE-mac-universal.zip";
// The same release without the films the one before it already had
// (scripts/small-update.mjs).
const ARM_SMALL: &str = "NOTE-mac-arm64-small.zip";
const UNIVERSAL_SMALL: &str = "NOTE-mac-universal-small.zip";
/// An unasked update leaves this much free once every step has run.
pub(super) const RESERVE: u64 = 5_000_000_000;
/// The Developer ID team that signs every public NOTE release.
const TEAM: &str = "D3W56L223F";
// The unit tests serve the archive themselves, over plain HTTP on this Mac.
const PROTOCOL: &str = if cfg!(test) { "=http" } else { "=https" };
/// A film that an update may take from the app it replaces.
const FILMS: [&str; 3] = [".mp4", ".webm", ".mov"];
/// A download this slow for this long has stopped.
const STALLED_BYTES: &str = "1024";
const STALLED_SECONDS: &str = if cfg!(test) { "6" } else { "60" };
const UNREACHABLE: &str =
    "Couldn’t reach the NOTE release server. Check your connection and try again.";
const NOT_WRITABLE: &str = "NOTE needs write access to its application folder. Move it to your Applications folder and try again.";
const PUBLIC_KEY: &str = include_str!("../../../scripts/update-public.pem");

// Select only known file/architecture pairs. The signed manifest never
// contributes a path component to the download URL.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Package {
    AppleSilicon,
    Universal,
}

impl Package {
    fn archive(self) -> &'static str {
        match self {
            Self::AppleSilicon => ARM_ARCHIVE,
            Self::Universal => UNIVERSAL_ARCHIVE,
        }
    }

    fn small_archive(self) -> &'static str {
        match self {
            Self::AppleSilicon => ARM_SMALL,
            Self::Universal => UNIVERSAL_SMALL,
        }
    }

    fn eligible(self, host: &str) -> bool {
        host == "aarch64" || (self == Self::Universal && host == "x86_64")
    }

    pub(super) fn check_architectures(self, app: &Path) -> Result<()> {
        // codesign ships with macOS. Do not depend on the developer tools
        // or Rosetta to confirm that both slices of every component exist.
        let architectures: &[&str] = match self {
            Self::AppleSilicon => &["arm64"],
            Self::Universal => &["arm64", "x86_64"],
        };
        for name in [
            "MacOS/note-desktop",
            "MacOS/note-mcp",
            "Frameworks/libnote_mp3.dylib",
        ] {
            let path = app.join("Contents").join(name);
            if !fs::symlink_metadata(&path)?.is_file() {
                return Err("Unexpected component in the NOTE update.".into());
            }
            for arch in architectures {
                require(
                    quiet::command("/usr/bin/codesign")
                        .args(["--verify", "--strict", "--architecture", arch])
                        .arg(&path),
                    "The update lacks a valid signature for a required Mac processor.",
                )?;
            }
        }
        Ok(())
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Manifest {
    name: String,
    version: String,
    file: String,
    bytes: u64,
    sha256: String,
    architecture: String,
    #[serde(rename = "minimumMacOS")]
    minimum: String,
    #[serde(default)]
    notes: String,
    #[serde(default)]
    uncommitted_changes: bool,
    /// Read on its own: a fault here only costs the small download.
    #[serde(default)]
    small: Option<serde_json::Value>,
}
/// The second archive of a release, and the films to take from the installed
/// app. Both are named in the signed manifest.
#[derive(Clone, Debug, Deserialize)]
pub(super) struct Small {
    file: String,
    bytes: u64,
    sha256: String,
    videos: Vec<Film>,
}
/// A file under Contents/Resources that the small archive leaves out.
#[derive(Clone, Debug, Deserialize)]
pub(super) struct Film {
    path: String,
    bytes: u64,
    sha256: String,
}
fn is_sha256(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}
/// A film's place under Resources: plain names only, so it can go nowhere else.
fn film_path(path: &str) -> bool {
    path.len() <= 200
        && path.bytes().all(|b| b.is_ascii_alphanumeric() || b"/._- ".contains(&b))
        && path.split('/').all(|part| !part.is_empty() && !part.starts_with('.'))
        && FILMS.iter().any(|kind| path.ends_with(kind))
}
fn small(manifest: &Manifest, package: Package) -> Option<Small> {
    let small: Small = serde_json::from_value(manifest.small.clone()?).ok()?;
    let mut seen = std::collections::BTreeSet::new();
    (small.file == package.small_archive()
        && small.bytes > 0
        && small.bytes < manifest.bytes
        && is_sha256(&small.sha256)
        && small.sha256 != manifest.sha256
        && !small.videos.is_empty()
        && small.videos.len() <= 500
        && small.videos.iter().all(|film| {
            film_path(&film.path)
                && film.bytes > 0
                && film.bytes <= 2_000_000_000
                && is_sha256(&film.sha256)
                && seen.insert(film.path.to_ascii_lowercase())
        }))
    .then_some(small)
}
#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Check {
    #[serde(skip)]
    package: Package,
    /// The whole archive's length. `bytes` is what this Mac has to fetch.
    #[serde(skip)]
    whole: u64,
    #[serde(skip)]
    pub(super) small: Option<Small>,
    pub latest: String,
    pub available: bool,
    pub notes: String,
    pub bytes: u64,
    pub digest: String,
    pub location: String,
    /// A verifiable archive is already on this Mac.
    pub downloaded: bool,
}
pub struct Source {
    /// The release server: always NOTE's own.
    pub root: String,
    pub bundle: PathBuf,
    /// The running copy's bundle identifier. An update never changes it.
    pub id: String,
    /// Where an archive waits, in part or whole, until it is installed.
    pub downloads: PathBuf,
    /// The Library, which is copied before the switch.
    pub library: PathBuf,
    pub fixture: Option<PathBuf>,
}
/// An archive that matches the signed release.
pub(super) struct Archive {
    package: Package,
    version: String,
    digest: String,
    notes: String,
    file: PathBuf,
    /// For the small archive, the films to add from the installed app.
    films: Option<Vec<Film>>,
}
pub struct Prepared {
    pub(super) package: Package,
    pub target: PathBuf,
    pub(super) id: String,
    pub work: Scratch,
    pub version: String,
    /// The release's digest (its whole archive's) and notes.
    pub digest: String,
    pub notes: String,
}

fn require(process: &mut Command, error: &'static str) -> Result<()> {
    if !process.output()?.status.success() {
        return Err(error.into());
    }
    Ok(())
}
/// SHA-256, a piece at a time, so an unasked update can hold between pieces.
fn digest(path: &Path, gate: &Gate) -> Result<String> {
    let mut file = fs::File::open(path)?;
    let mut hash = Sha256::new();
    let mut buffer = vec![0; 1 << 20];
    loop {
        if gate.interrupted() {
            gate.wait()?;
        }
        match file.read(&mut buffer) {
            Ok(0) => return Ok(format!("{:x}", hash.finalize())),
            Ok(n) => hash.update(&buffer[..n]),
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(e) => return Err(e.into()),
        }
    }
}
fn curl(protocol: &str) -> Command {
    let mut curl = quiet::niced("/usr/bin/curl");
    curl.args(["-q", "--fail", "--silent", "--proto", protocol]).args([
        "--connect-timeout",
        "10",
        "-H",
        "Cache-Control: no-cache",
    ]);
    curl
}
fn file_url(path: &Path) -> String {
    let path = path.to_string_lossy();
    format!("file://{}", path.replace('%', "%25").replace(' ', "%20").replace('#', "%23").replace('?', "%3F"))
}
fn percent(have: u64, bytes: u64) -> u8 {
    // Finishing the transfer still requires verification.
    (have.min(bytes) * 100 / bytes).min(99) as u8
}
fn stopped(error: std::io::Error) -> Box<dyn std::error::Error + Send + Sync> {
    if error.kind() == ErrorKind::StorageFull {
        "The disk is full. Free up some space, then update again to continue the download.".into()
    } else {
        error.into()
    }
}

// Continue the archive where the last attempt left it. curl writes to a pipe
// owned by NOTE, so it ends with NOTE and can never write to a later attempt.
fn transfer(
    url: &str,
    part: &Path,
    bytes: u64,
    gate: &Gate,
    progress: &impl Fn(Progress),
) -> Result<()> {
    let protocol = if url.starts_with("file://") {
        "=file"
    } else {
        PROTOCOL
    };
    let mut file = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(part)?;
    file.try_lock()
        .map_err(|_| "An update is already downloading.")?;
    let mut have = file.metadata()?.len();
    if have > bytes {
        file.set_len(0)?;
        have = 0;
    }
    let mut shown = percent(have, bytes);
    progress(Progress::Downloading { percent: shown });
    loop {
        if have == bytes {
            return Ok(());
        }
        // Held while NOTE sounds; the transfer then starts where it stopped.
        gate.wait()?;
        gate.network()?;
        let start = have;
        let mut child = curl(protocol)
            // Every byte that arrived is in the file when the transfer is put down.
            .arg("--no-buffer")
            .args(["--speed-limit", STALLED_BYTES])
            .args(["--speed-time", STALLED_SECONDS])
            .args(["--max-filesize", &bytes.to_string()])
            .args(["--continue-at", &start.to_string()])
            .arg(url)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let mut arriving = child.stdout.take().ok_or("Missing download.")?;
        let mut put_down = false;
        let mut copy = || -> Result<()> {
            let mut buffer = vec![0; 1 << 16];
            loop {
                if gate.interrupted() || gate.network().is_err() {
                    put_down = true;
                    return Ok(());
                }
                // A quiet server must not keep NOTE from listening.
                if !readable(&arriving) {
                    continue;
                }
                let n = match arriving.read(&mut buffer) {
                    Ok(0) => return Ok(()),
                    Ok(n) => n,
                    Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                    Err(e) => return Err(e.into()),
                };
                if have + n as u64 > bytes {
                    return Err("The release server returned an unexpected file.".into());
                }
                file.write_all(&buffer[..n]).map_err(stopped)?;
                have += n as u64;
                let now = percent(have, bytes);
                if now > shown {
                    progress(Progress::Downloading { percent: now });
                    shown = now;
                }
            }
        };
        let copied = copy();
        if copied.is_err() || put_down {
            let _ = child.kill();
        }
        let status = child.wait()?;
        copied?;
        if put_down {
            continue;
        }
        return match status.code() {
            Some(0) if have == bytes => Ok(()),
            // Complete, but not the size that was signed.
            Some(0) => {
                file.set_len(0)?;
                Err("The release server returned an unexpected file.".into())
            }
            // The server cannot continue a file. Start again from nothing.
            Some(33) if start > 0 => {
                file.set_len(0)?;
                have = 0;
                continue;
            }
            // 37: a QA copy's fixture folder lacks the file.
            Some(22 | 37) => Err(Halt::Refused("The NOTE release server couldn’t send the update. Try again later.").into()),
            _ if have > start => Err(Halt::Lost("The download stopped because the connection was lost or too slow. What arrived is kept. Update again to continue from there.").into()),
            _ => Err(Halt::Lost(UNREACHABLE).into()),
        };
    }
}

/// Wait a moment for the next bytes, or the end of them.
fn readable(pipe: &impl std::os::fd::AsRawFd) -> bool {
    let mut wanted = libc::pollfd {
        fd: pipe.as_raw_fd(),
        events: libc::POLLIN,
        revents: 0,
    };
    // SAFETY: one valid descriptor, borrowed for the length of the call.
    unsafe { libc::poll(&mut wanted, 1, 200) != 0 }
}

fn size(path: &Path) -> u64 {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return 0;
    };
    if !meta.is_dir() {
        return meta.len();
    }
    fs::read_dir(path)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| size(&e.path()))
        .sum()
}
/// Whether files on this path's disk can share their blocks.
fn apfs(path: &Path) -> bool {
    disk(path).is_ok_and(|(_, _, apfs)| apfs)
}
/// The disk a path is on, or will be, the space free on it and whether it is APFS.
pub(super) fn disk(path: &Path) -> Result<(u64, u64, bool)> {
    use std::os::unix::ffi::OsStrExt;
    let there = path
        .ancestors()
        .find(|p| p.exists())
        .ok_or("Missing folder.")?;
    let name = std::ffi::CString::new(there.as_os_str().as_bytes())?;
    // SAFETY: a zeroed statfs is valid, and the name outlives the call.
    let (free, apfs) = unsafe {
        let mut stats: libc::statfs = std::mem::zeroed();
        if libc::statfs(name.as_ptr(), &mut stats) != 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        let kind = std::ffi::CStr::from_ptr(stats.f_fstypename.as_ptr());
        (stats.f_bavail * stats.f_bsize as u64, kind.to_bytes() == b"apfs")
    };
    Ok((fs::metadata(there)?.dev(), free, apfs))
}
/// What each step of the update writes, added up for each disk it uses.
fn check_room(steps: &[(&Path, u64)]) -> Result<()> {
    let mut disks = std::collections::BTreeMap::new();
    for (path, bytes) in steps {
        let (id, free, _) = disk(path)?;
        disks.entry(id).or_insert((0, free)).0 += bytes;
    }
    for (needed, free) in disks.into_values() {
        if needed > free {
            // In tenths of a gigabyte, rounded so the two never look equal.
            let (needed, free) = (u64::div_ceil(needed, 100_000_000), free / 100_000_000);
            return Err(format!(
                "Updating needs {}.{} GB of free space, and there is {}.{} GB. Free up some space and try again.",
                needed / 10, needed % 10, free / 10, free % 10
            )
            .into());
        }
    }
    Ok(())
}

// A fixture, which only QA copies read, may be signed with its own key.
fn verify_manifest(dir: &Path, fixture: Option<&Path>) -> Result<()> {
    let key = dir.join("public.pem");
    match fixture.map(|from| from.join("public.pem")) {
        Some(own) if own.exists() => drop(fs::copy(own, &key)?),
        _ => fs::write(&key, PUBLIC_KEY)?,
    }
    require(
        quiet::command("/usr/bin/openssl")
            .args(["dgst", "-sha256", "-verify"])
            .arg(key)
            .arg("-signature")
            .arg(dir.join("version.json.sig"))
            .arg(dir.join("version.json")),
        "NOTE couldn’t verify the publisher of this update. Nothing was installed.",
    )
}
fn validate(manifest: &Manifest) -> Result<(Version, Package)> {
    let v = Version::parse(&manifest.version)?;
    let package = match (manifest.architecture.as_str(), manifest.file.as_str()) {
        ("arm64", ARM_ARCHIVE) => Package::AppleSilicon,
        ("universal", UNIVERSAL_ARCHIVE) => Package::Universal,
        _ => return Err("Unknown NOTE release type.".into()),
    };
    if manifest.name != "NOTE"
        || manifest.bytes == 0
        || manifest.bytes > 2_000_000_000
        || manifest.sha256.len() != 64
        || !manifest.sha256.bytes().all(|b| b.is_ascii_hexdigit())
        || manifest.uncommitted_changes
        || manifest.notes.chars().count() > 1200
        || !v.pre.is_empty()
        || !v.build.is_empty()
    {
        return Err("This is not a supported NOTE release.".into());
    }
    Ok((v, package))
}
/// Refuse a version this Mac cannot open. Finder would, once it is installed.
fn fits(version: &str, minimum: &str, mac: &str) -> Result<()> {
    if os(mac)? < os(minimum)? {
        return Err(format!(
            "NOTE {version} needs macOS {minimum} or later, and this Mac has macOS {}. Your current version keeps working.",
            mac.trim()
        )
        .into());
    }
    Ok(())
}
fn this_mac() -> Result<String> {
    let mac = Command::new("/usr/bin/sw_vers")
        .arg("-productVersion")
        .output()?;
    if !mac.status.success() {
        return Err("Couldn’t read the macOS version.".into());
    }
    Ok(String::from_utf8(mac.stdout)?)
}
fn os(s: &str) -> Result<[u32; 3]> {
    let mut parts = [0; 3];
    for (i, n) in s.trim().split('.').enumerate() {
        *parts.get_mut(i).ok_or("Invalid macOS version.")? = n.parse()?;
    }
    Ok(parts)
}
/// The copy an update replaces: NOTE, and undamaged. Someone's own build counts.
pub(super) fn verify_installed(app: &Path, version: &str, id: &str) -> Result<()> {
    verify(app, version, id, &format!("identifier \"{id}\""))
}
/// The copy an update installs: also signed by NOTE's developer, not merely by
/// someone. A QA copy only ever installs its own kind.
pub(super) fn verify_bundle(app: &Path, version: &str, id: &str) -> Result<()> {
    let mut signer = format!("identifier \"{id}\"");
    if id == NEW_ID {
        signer += &format!(" and anchor apple generic and certificate 1[field.1.2.840.113635.100.6.2.6] exists and certificate leaf[field.1.2.840.113635.100.6.1.13] exists and certificate leaf[subject.OU] = \"{TEAM}\"");
    }
    verify(app, version, id, &signer)
}
fn verify(app: &Path, version: &str, id: &str, signer: &str) -> Result<()> {
    if !fs::symlink_metadata(app)?.is_dir() {
        return Err("The update is missing NOTE.app.".into());
    }
    let plist = app.join("Contents/Info.plist");
    let value = |key: &str| -> Result<String> {
        let r = quiet::command("/usr/bin/plutil")
            .args(["-extract", key, "raw", "-o", "-"])
            .arg(&plist)
            .output()?;
        if !r.status.success() {
            return Err("This is not the expected NOTE application.".into());
        }
        Ok(String::from_utf8(r.stdout)?.trim().into())
    };
    for (key, expected) in [
        ("CFBundleIdentifier", id),
        ("CFBundleShortVersionString", version),
        ("CFBundleExecutable", "note-desktop"),
    ] {
        if value(key)? != expected {
            return Err("This is not the expected NOTE application.".into());
        }
    }
    // The app's own answer, whatever the release said.
    fits(version, &value("LSMinimumSystemVersion")?, &this_mac()?)?;
    require(
        quiet::command("/usr/bin/codesign")
            .args(["--verify", "--all-architectures", "--deep", "--strict"])
            .arg(format!("-R={signer}"))
            .arg(app),
        "The app failed its signature check. No changes were made.",
    )?;
    let marker: serde_json::Value =
        serde_json::from_slice(&fs::read(app.join("Contents/Resources/release.json"))?)?;
    if marker["version"] != version {
        return Err("Unexpected release marker.".into());
    }
    Ok(())
}
/// Remove the archives this folder holds, except those to keep.
pub(super) fn clear_downloads(folder: &Path, keep: impl Fn(&str, &str) -> bool) -> Result<()> {
    if !fs::symlink_metadata(folder).is_ok_and(|f| f.is_dir()) {
        return Ok(());
    }
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let name = entry.file_name();
        let release = name
            .to_str()
            .and_then(|n| n.strip_prefix("NOTE-"))
            .and_then(|n| n.strip_suffix(".zip").or_else(|| n.strip_suffix(".part")))
            .and_then(|n| n.rsplit_once('-'))
            .filter(|(_, d)| d.len() == 64 && d.bytes().all(|b| b.is_ascii_hexdigit()));
        if entry.file_type()?.is_file() && release.is_some_and(|(v, d)| !keep(v, d)) {
            fs::remove_file(entry.path())?;
        }
    }
    Ok(())
}
/// The path to a film under an app's Resources, through real folders only.
/// With `make`, the folders that are not there yet are created.
fn film_in(app: &Path, path: &str, make: bool) -> Result<PathBuf> {
    let mut at = app.to_path_buf();
    let mut parts = ["Contents", "Resources"]
        .into_iter()
        .chain(path.split('/'))
        .peekable();
    while let Some(part) = parts.next() {
        if !fs::symlink_metadata(&at)?.is_dir() {
            return Err("Unexpected folder in NOTE.".into());
        }
        at.push(part);
        if make && parts.peek().is_some() && fs::symlink_metadata(&at).is_err() {
            fs::create_dir(&at)?;
        }
    }
    Ok(at)
}
/// Every film to reuse is here, at the length the release expects.
fn has_films(app: &Path, films: &[Film]) -> bool {
    films.iter().all(|film| {
        film_in(app, &film.path, false).is_ok_and(|at| {
            fs::symlink_metadata(at).is_ok_and(|m| m.is_file() && m.len() == film.bytes)
        })
    })
}
/// Share the file's blocks (APFS), so a film costs no space and no copying.
fn clone(from: &Path, to: &Path) -> Result<()> {
    use std::{ffi::CString, os::unix::ffi::OsStrExt};
    const CLONE_NOFOLLOW: u32 = 1;
    let name = |p: &Path| CString::new(p.as_os_str().as_bytes());
    let (a, b) = (name(from)?, name(to)?);
    // SAFETY: two owned NUL-terminated names remain alive through the call.
    if unsafe { libc::clonefile(a.as_ptr(), b.as_ptr(), CLONE_NOFOLLOW) } != 0 {
        fs::copy(from, to)?;
    }
    Ok(())
}
/// Add the installed app's films to an unpacked small archive. Each copy is
/// checked against the signed list; codesign then checks the finished app.
fn assemble(app: &Path, installed: &Path, films: &[Film], gate: &Gate) -> Result<()> {
    for film in films {
        gate.wait()?;
        let from = film_in(installed, &film.path, false)?;
        if !fs::symlink_metadata(&from)?.is_file() {
            return Err("A film is missing from this copy of NOTE.".into());
        }
        let to = film_in(app, &film.path, true)?;
        if fs::symlink_metadata(&to).is_ok() {
            return Err("Unexpected files in the NOTE release.".into());
        }
        clone(&from, &to)?;
        if fs::symlink_metadata(&to)?.len() != film.bytes || digest(&to, gate)? != film.sha256 {
            return Err("A film in this copy of NOTE differs from the release.".into());
        }
    }
    Ok(())
}
impl Check {
    /// The small archive's digest, when the release has one.
    pub(super) fn small_digest(&self) -> Option<&str> {
        self.small.as_ref().map(|s| s.sha256.as_str())
    }
}
impl Source {
    /// Named by the signed release, so a download only ever continues as itself.
    fn archive(&self, version: &str, digest: &str) -> PathBuf {
        self.downloads.join(format!("NOTE-{version}-{digest}.zip"))
    }
    pub fn inspect(&self) -> Result<Check> {
        let dir = scratch(&std::env::temp_dir(), "note-feed")?;
        let json = dir.path().join("version.json");
        self.fetch("version.json", &json, 65536)?;
        let m: Manifest = serde_json::from_slice(&fs::read(&json)?)?;
        let (latest, package) = validate(&m)?;
        let available = latest
            .cmp_precedence(&Version::parse(env!("CARGO_PKG_VERSION"))?)
            .is_gt();
        if available {
            self.fetch("version.json.sig", &dir.path().join("version.json.sig"), 2048)?;
            verify_manifest(dir.path(), self.fixture.as_deref())?;
            // The previous ARM-only feed can remain live during rollout.
            // It is harmless when older, and must never install on Intel.
            if !package.eligible(std::env::consts::ARCH) {
                return Err(
                    "This update is only for Apple silicon. An Intel Mac needs a universal update."
                        .into(),
                );
            }
            fits(&m.version, &m.minimum, &this_mac()?)?;
        }
        let small = small(&m, package).filter(|_| available);
        let kept = |digest: &str, bytes| {
            fs::symlink_metadata(self.archive(&m.version, digest))
                .is_ok_and(|file| file.is_file() && file.len() == bytes)
        };
        let whole = available && kept(&m.sha256, m.bytes);
        let usable = small
            .as_ref()
            .filter(|s| !whole && has_films(&self.bundle, &s.videos));
        let downloaded = whole || usable.is_some_and(|s| kept(&s.sha256, s.bytes));
        let bytes = usable.map_or(m.bytes, |s| s.bytes);
        Ok(Check {
            package,
            whole: m.bytes,
            downloaded,
            bytes,
            small,
            latest: m.version,
            available,
            notes: if available { m.notes } else { String::new() },
            location: self.bundle.display().to_string(),
            digest: m.sha256,
        })
    }
    fn fetch(&self, name: &str, to: &Path, limit: u64) -> Result<()> {
        let (url, protocol) = match &self.fixture {
            Some(dir) => (file_url(&dir.join(name)), "=file"),
            None => (format!("{}/{name}", self.root), PROTOCOL),
        };
        require(
            curl(protocol)
                .args(["--max-time", "18", "--max-filesize", &limit.to_string()])
                .arg("--output")
                .arg(to)
                .arg(url),
            UNREACHABLE,
        )
        .map_err(|_| Halt::Lost(UNREACHABLE))?;
        let len = fs::metadata(to)?.len();
        if len == 0 || len > limit {
            return Err("The release server returned an unexpected file.".into());
        }
        Ok(())
    }

    /// Bring a release's archive onto this Mac, or find it here from last
    /// time: the small one if this copy of NOTE has the films, unless `whole`.
    pub(super) fn download(
        &self,
        version: &str,
        digest_wanted: &str,
        whole: bool,
        // Set when the small archive is the one being tried.
        tried_small: &Cell<bool>,
        gate: &Gate,
        progress: impl Fn(Progress),
    ) -> Result<Archive> {
        gate.wait()?;
        let check = self.inspect()?;
        if !check.available || version != check.latest || digest_wanted != check.digest {
            return Err("The release changed. Check for updates again.".into());
        }
        let target = &self.bundle;
        if &target.canonicalize()? != target
            || target
                .components()
                .any(|p| p.as_os_str() == "AppTranslocation")
        {
            return Err("Move this copy of NOTE into Applications before updating.".into());
        }
        let parent = target.parent().ok_or("Missing application folder.")?;
        scratch(parent, super::STAGING).map_err(|_| NOT_WRITABLE)?;

        fs::create_dir_all(self.downloads.parent().ok_or("Missing cache folder.")?)?;
        private_dir(&self.downloads)?;
        let complete = |file: &Path, bytes| {
            fs::symlink_metadata(file).is_ok_and(|f| f.is_file() && f.len() == bytes)
        };
        let small = check.small.as_ref().filter(|s| {
            !whole
                && !complete(&self.archive(version, &check.digest), check.whole)
                && has_films(target, &s.videos)
        });
        tried_small.set(small.is_some());
        let (name, bytes, sha256) = match small {
            Some(s) => (check.package.small_archive(), s.bytes, s.sha256.as_str()),
            None => (check.package.archive(), check.whole, check.digest.as_str()),
        };
        let file = self.archive(version, sha256);
        let part = file.with_extension("part");
        // Only ever one download.
        clear_downloads(&self.downloads, |v, d| (v, d) == (version, sha256))?;
        let downloaded = complete(&file, bytes);
        let have = if downloaded {
            bytes
        } else {
            size(&part).min(bytes)
        };
        // Unpacked. The reused films take space only where they cannot be shared.
        let unpacked = match small {
            Some(s) if !apfs(parent) => bytes * 3 + s.videos.iter().map(|f| f.bytes).sum::<u64>(),
            Some(_) => bytes * 3,
            None => bytes + bytes / 3,
        };
        let reserve = gate.reserve();
        check_room(&[
            (&self.downloads, bytes - have),
            (parent, unpacked + reserve),
            (&self.library, size(&self.library) + size(target)), // the backups
        ])?;
        if !downloaded {
            gate.network()?;
        }
        gate.wait()?;
        verify_installed(target, env!("CARGO_PKG_VERSION"), &self.id)?;
        let arrived = if downloaded { &file } else { &part };
        if !downloaded {
            let url = match &self.fixture {
                Some(dir) => file_url(&dir.join(name)),
                None => format!("{}/download/{name}", self.root),
            };
            transfer(&url, &part, bytes, gate, &progress)?;
        }
        progress(Progress::Verifying);
        if fs::metadata(arrived)?.len() != bytes || digest(arrived, gate)? != sha256 {
            fs::remove_file(arrived)?;
            return Err(
                "The downloaded app didn’t match the signed release. Nothing was installed.".into(),
            );
        }
        fs::rename(arrived, &file)?;
        Ok(Archive {
            package: check.package,
            version: version.into(),
            digest: check.digest.clone(),
            notes: check.notes.clone(),
            file,
            films: small.map(|s| s.videos.clone()),
        })
    }

    /// Unpack the app beside the one it will replace, and prove it is NOTE.
    pub(super) fn stage(&self, archive: &Archive, gate: &Gate) -> Result<Prepared> {
        let Archive {
            package,
            version,
            digest,
            notes,
            file,
            films,
        } = archive;
        let target = self.bundle.clone();
        let parent = target.parent().ok_or("Missing application folder.")?;
        gate.wait()?;
        // Held while unpacking; taken again to switch.
        let _lock = super::InstallLock::acquire(parent)?;
        let work = scratch(parent, super::STAGING).map_err(|_| NOT_WRITABLE)?;
        let extract = work.path().join("new");
        private_dir(&extract)?;
        require(
            quiet::command("/usr/bin/ditto")
                .args(["-x", "-k"])
                .arg(file)
                .arg(&extract),
            "Couldn’t unpack NOTE. Check free disk space.",
        )?;
        let app = extract.join("NOTE.app");
        if fs::read_dir(&extract)?.count() != 1 {
            return Err("Unexpected files in the NOTE release.".into());
        }
        if let Some(films) = films {
            assemble(&app, &target, films, gate)?;
        }
        gate.wait()?;
        verify_bundle(&app, version, &self.id)?;
        package.check_architectures(&app)?;
        let r = quiet::command(&app.join("Contents/MacOS/note-desktop").to_string_lossy())
            .arg("--bridge-version")
            .output()?;
        if !r.status.success()
            || !String::from_utf8(r.stdout)?.starts_with("NOTE-DESKTOP-PROTOCOL:")
        {
            return Err("The new version didn’t start. Your current version is unchanged.".into());
        }
        Ok(Prepared {
            package: *package,
            target,
            id: self.id.clone(),
            work,
            version: version.clone(),
            digest: digest.clone(),
            notes: notes.clone(),
        })
    }

    /// Download and unpack. Anything wrong with the small route falls back to
    /// the whole archive; a lost connection or a stop does not.
    pub(super) fn prepare(
        &self,
        version: &str,
        digest_wanted: &str,
        gate: &Gate,
        progress: impl Fn(Progress),
    ) -> Result<Prepared> {
        let mut whole = false;
        loop {
            let small = Cell::new(false);
            let tried = self
                .download(version, digest_wanted, whole, &small, gate, &progress)
                .and_then(|archive| self.stage(&archive, gate));
            let error = match tried {
                Ok(ready) => return Ok(ready),
                Err(error) => error,
            };
            let halted = error.downcast_ref::<Halt>();
            // The small file may be the one the server does not have.
            let refused = matches!(halted, Some(Halt::Refused(_)));
            if !small.get() || !(refused || halted.is_none()) {
                return Err(error);
            }
            note_native_audio::report!("NOTE is downloading the whole update instead. {error}");
            whole = true;
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicBool;
    /// Answers one request per step: what to send, and how it goes wrong.
    enum Answer {
        /// The bytes from the offset asked for, cut off or held open after `n`.
        Cut(usize),
        Hold(usize),
        Rest,
        /// A server that always sends the whole file.
        Whole,
        Error,
    }
    fn serve(archive: &'static [u8], answers: Vec<Answer>) -> Result<(String, std::thread::JoinHandle<Vec<Option<usize>>>)> {
        use std::{io::BufRead, net::TcpListener, time::Duration};
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let url = format!("http://{}/NOTE.zip", listener.local_addr()?);
        let server = std::thread::spawn(move || {
            let mut asked = vec![];
            for answer in answers {
                let (mut stream, _) = listener.accept().unwrap();
                let mut from = None;
                for line in std::io::BufReader::new(stream.try_clone().unwrap()).lines() {
                    let line = line.unwrap().to_lowercase();
                    if let Some(range) = line.strip_prefix("range: bytes=") {
                        from = range.trim_end_matches('-').parse::<usize>().ok();
                    }
                    if line.is_empty() {
                        break;
                    }
                }
                asked.push(from);
                let start = from.unwrap_or(0);
                let mut send = |status: &str, body: &[u8], n: usize| {
                    write!(stream, "HTTP/1.1 {status}\r\nContent-Length: {}\r\n", body.len()).unwrap();
                    if status.starts_with("206") {
                        write!(stream, "Content-Range: bytes {start}-{}/{}\r\n", archive.len() - 1, archive.len()).unwrap();
                    }
                    write!(stream, "Connection: close\r\n\r\n").unwrap();
                    let _ = stream.write_all(&body[..n]);
                };
                let rest = &archive[start..];
                let status = if from.is_some() { "206 Partial Content" } else { "200 OK" };
                match answer {
                    Answer::Cut(n) => send(status, rest, n),
                    Answer::Rest => send(status, rest, rest.len()),
                    Answer::Whole => send("200 OK", archive, archive.len()),
                    Answer::Error => send("503 Busy", b"", 0),
                    Answer::Hold(n) => {
                        send(status, rest, n);
                        // Held open for longer than the stall limit, off to
                        // the side so the next request is answered at once.
                        std::thread::spawn(move || {
                            std::thread::sleep(Duration::from_secs(20));
                            drop(stream);
                        });
                    }
                }
            }
            asked
        });
        Ok((url, server))
    }

    #[test]
    fn an_interrupted_download_says_why_and_continues_where_it_stopped() -> Result<()> {
        use std::sync::Mutex;
        let dir = scratch(&std::env::temp_dir(), "note-transfer-test")?;
        let part = dir.path().join("NOTE.part");
        let archive: &'static [u8] = Vec::leak((0..400_000u32).map(|n| (n % 251) as u8).collect());
        let bytes = archive.len() as u64;
        let seen = Mutex::new(vec![]);
        let once = |url: &str| -> std::result::Result<(), String> {
            transfer(url, &part, bytes, &Gate::new(&AtomicBool::new(false), None), &|step| {
                let Progress::Downloading { percent } = step else {
                    panic!("only the download reports bytes");
                };
                seen.lock().unwrap().push(percent);
            })
            .map_err(|e| e.to_string())
        };
        // A helper another test is just starting holds the lock for a moment.
        let run = |url: &str| {
            for _ in 0..50 {
                match once(url) {
                    Err(e) if e.contains("already downloading") => std::thread::sleep(std::time::Duration::from_millis(20)),
                    result => return result,
                }
            }
            once(url)
        };
        let have = || fs::metadata(&part).unwrap().len();
        let (url, server) = serve(
            archive,
            vec![Answer::Cut(100_000), Answer::Error, Answer::Hold(60_000), Answer::Rest],
        )?;
        let lost = run(&url).unwrap_err();
        assert!(lost.contains("lost or too slow") && lost.contains("kept"), "{lost}");
        assert_eq!(have(), 100_000);
        let busy = run(&url).unwrap_err();
        assert!(busy.contains("Try again later"), "{busy}");
        assert_eq!(have(), 100_000);
        // A connection that stays open and sends nothing is given up.
        assert!(run(&url).unwrap_err().contains("too slow"));
        assert_eq!(have(), 160_000);
        run(&url)?;
        assert_eq!(server.join().unwrap(), [None, Some(100_000), Some(100_000), Some(160_000)]);
        assert_eq!(fs::read(&part)?, archive);
        let percents = std::mem::take(&mut *seen.lock().unwrap());
        assert!(percents.is_sorted() && percents[0] == 0 && percents.contains(&40), "{percents:?}");
        assert_eq!(percents.last(), Some(&99), "the last step is verification");
        run(&url)?; // Complete: the server, gone by now, is not asked.

        // No server, and one that cannot continue a file.
        fs::OpenOptions::new().write(true).open(&part)?.set_len(1000)?;
        assert_eq!(run(&url).unwrap_err(), UNREACHABLE);
        assert_eq!(have(), 1000);
        let (url, server) = serve(archive, vec![Answer::Whole, Answer::Whole])?;
        run(&url)?;
        assert_eq!(server.join().unwrap(), [Some(1000), None]);
        assert_eq!(fs::read(&part)?, archive);
        // More than was signed is never kept as the archive.
        let (url, server) = serve(archive, vec![Answer::Whole])?;
        let short = dir.path().join("short.part");
        assert!(transfer(&url, &short, 1000, &Gate::new(&AtomicBool::new(false), None), &|_| {}).is_err());
        assert!(fs::metadata(&short)?.len() <= 1000);
        server.join().unwrap();
        // One download at a time, even from two copies of NOTE.
        let held = fs::File::open(&part)?;
        held.lock()?;
        assert!(run(&url).unwrap_err().contains("already downloading"));
        Ok(())
    }

    #[test]
    fn a_download_stops_while_sound_plays_and_continues_after_it_or_after_a_quit() -> Result<()> {
        use crate::update::quiet::Listen;
        use std::{cell::RefCell, sync::atomic::Ordering, time::{Duration, Instant}};
        let dir = scratch(&std::env::temp_dir(), "note-pause-test")?;
        let part = dir.path().join("NOTE.part");
        let archive: &'static [u8] = Vec::leak((0..400_000u32).map(|n| (n % 251) as u8).collect());
        let bytes = archive.len() as u64;
        let have = || fs::metadata(&part).map_or(0, |m| m.len());

        // The song plays once 100,000 bytes are in, for a moment.
        let (url, server) = serve(archive, vec![Answer::Hold(100_000), Answer::Rest])?;
        let played = Cell::new(None::<Instant>);
        // When the gate last heard it, and when it let the work carry on.
        let (heard, resumed) = (Cell::new(None::<Instant>), Cell::new(None::<Instant>));
        let busy = || {
            if have() < 100_000 {
                return false;
            }
            let since = played.get().unwrap_or_else(Instant::now);
            played.set(Some(since));
            let sounding = since.elapsed() < Duration::from_millis(300);
            if sounding {
                heard.set(Some(Instant::now()));
            }
            sounding
        };
        let held = RefCell::new(vec![]);
        let note = |h: bool| {
            if !h {
                resumed.set(Some(Instant::now()));
            }
            held.borrow_mut().push(h)
        };
        let cancel = AtomicBool::new(false);
        let calm = Duration::from_millis(100);
        let listen = Listen { busy: &busy, metered: &|| Some(false), calm, reserve: 0, held: &note };
        transfer(&url, &part, bytes, &Gate::new(&cancel, Some(listen)), &|_| {})?;
        assert_eq!(*held.borrow(), [true, false]);
        // Measured from what the gate heard, not from a clock of the test's own:
        // a slow machine listens late and hears the sound end early.
        let resumed = resumed.get().unwrap();
        assert!(resumed.duration_since(played.get().unwrap()) >= Duration::from_millis(300), "held while it sounded");
        assert!(resumed.duration_since(heard.get().unwrap()) >= calm, "held for the calm after it");
        assert_eq!(server.join().unwrap(), [None, Some(100_000)]);
        assert_eq!(fs::read(&part)?, archive);

        // NOTE quits mid-download; the next run continues from there.
        fs::remove_file(&part)?;
        let (url, server) = serve(archive, vec![Answer::Hold(100_000), Answer::Rest])?;
        let quit = || {
            if have() >= 100_000 {
                cancel.store(true, Ordering::SeqCst);
            }
            false
        };
        let listen = Listen { busy: &quit, metered: &|| Some(false), calm, reserve: 0, held: &|_| {} };
        let stopped = transfer(&url, &part, bytes, &Gate::new(&cancel, Some(listen)), &|_| {}).unwrap_err();
        assert!(matches!(stopped.downcast_ref(), Some(Halt::Cancelled)), "{stopped}");
        assert_eq!(have(), 100_000);
        cancel.store(false, Ordering::SeqCst);
        transfer(&url, &part, bytes, &Gate::new(&cancel, None), &|_| {})?;
        assert_eq!(server.join().unwrap(), [None, Some(100_000)]);
        assert_eq!(fs::read(&part)?, archive);

        // A network that turns metered part way stops it, keeping what came.
        fs::remove_file(&part)?;
        let (url, server) = serve(archive, vec![Answer::Hold(100_000)])?;
        let turned = || Some(have() >= 100_000);
        let listen = Listen { busy: &|| false, metered: &turned, calm, reserve: 0, held: &|_| {} };
        let stopped = transfer(&url, &part, bytes, &Gate::new(&cancel, Some(listen)), &|_| {}).unwrap_err();
        assert!(matches!(stopped.downcast_ref(), Some(Halt::Metered)), "{stopped}");
        assert_eq!(have(), 100_000);
        server.join().unwrap();
        Ok(())
    }

    /// NOTE 0.9.30 (commit 6158702) reads the same version.json. These are its
    /// field list, limits and rules, copied from its feed.rs: they must keep
    /// accepting what is published, or those copies never update.
    #[test]
    fn note_0_9_30_still_accepts_the_published_manifest() -> Result<()> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Old {
            name: String,
            version: String,
            file: String,
            bytes: u64,
            sha256: String,
            architecture: String,
            #[serde(rename = "minimumMacOS")]
            minimum: String,
            #[serde(default)]
            notes: String,
            #[serde(default)]
            uncommitted_changes: bool,
        }
        const OLD_VERSION_LIMIT: usize = 65536;
        // The longest a release can be: what scripts/small-update.mjs adds is
        // held under 48 KiB.
        let videos: Vec<_> = (0..180)
            .map(|n| serde_json::json!({"path": format!("frontend/site/scenes/signal/assets/collection/c{n:03}-1.mp4"), "bytes": 20_000_000, "sha256": "a".repeat(64)}))
            .collect();
        let published = serde_json::to_string_pretty(&serde_json::json!({
            "notes": "n".repeat(650), "name": "NOTE", "version": "0.9.31", "date": "2026-12-22T00:00:00.000Z", "minimumMacOS": "13.3",
            "architecture": "universal", "file": "NOTE-mac-universal.zip", "bytes": 850_000_000, "sha256": "b".repeat(64),
            "signature": "Developer ID Application", "commit": "c".repeat(40), "notarized": true,
            "small": {"file": UNIVERSAL_SMALL, "bytes": 200_000_000, "sha256": "d".repeat(64), "videos": videos},
        }))?;
        assert!(published.len() < OLD_VERSION_LIMIT, "{} bytes", published.len());
        let old: Old = serde_json::from_str(&published)?;
        assert_eq!((old.name.as_str(), old.file.as_str(), old.architecture.as_str()), ("NOTE", "NOTE-mac-universal.zip", "universal"));
        assert_eq!((old.version.as_str(), old.minimum.as_str()), ("0.9.31", "13.3"));
        assert!(old.bytes > 0 && old.bytes <= 2_000_000_000 && old.sha256.len() == 64 && !old.uncommitted_changes && old.notes.chars().count() <= 1200);
        // Today's reader takes the small section from the same text.
        let new: Manifest = serde_json::from_str(&published)?;
        assert_eq!(small(&new, Package::Universal).unwrap().videos.len(), 180);
        assert_eq!(Package::Universal.archive(), "NOTE-mac-universal.zip");
        Ok(())
    }

    #[test]
    fn an_update_without_room_for_every_step_says_how_much_it_needs() -> Result<()> {
        let dir = scratch(&std::env::temp_dir(), "note-room-test")?;
        let (_, free, _) = disk(&dir.path().join("not/made/yet"))?;
        check_room(&[(dir.path(), free / 3), (dir.path(), free / 3)])?;
        let short = check_room(&[(dir.path(), free / 3 * 2), (dir.path(), free / 3 * 2)])
            .unwrap_err()
            .to_string();
        assert!(short.contains("GB of free space") && short.contains("try again"), "{short}");
        Ok(())
    }

    #[test]
    fn release_matrix_and_fixed_paths() -> Result<()> {
        for (name, archive, intel) in [
            ("universal", UNIVERSAL_ARCHIVE, true),
            ("arm64", ARM_ARCHIVE, false),
        ] {
            let mut manifest: Manifest = serde_json::from_value(serde_json::json!({
                "version": "99.0.0", "file": archive, "bytes": 100, "sha256": "f".repeat(64),
                "name": "NOTE", "architecture": name, "minimumMacOS": "11.0"
            }))?;
            let (_, package) = validate(&manifest)?;
            assert_eq!(package.archive(), archive);
            assert!(package.eligible("aarch64"));
            assert_eq!(package.eligible("x86_64"), intel);
            assert!(!package.eligible("i386"));
            manifest.file = if intel {
                ARM_ARCHIVE
            } else {
                UNIVERSAL_ARCHIVE
            }
            .into();
            assert!(validate(&manifest).is_err());
        }
        Ok(())
    }

    #[test]
    fn reject_malformed_or_untrusted_updates() -> Result<()> {
        let root = scratch(&std::env::temp_dir(), "note-manifest-test")?;
        let mut m = serde_json::json!({"version":"99.0.0","file":ARM_ARCHIVE,"bytes":1,"sha256":"0".repeat(64),
   "name":"NOTE","architecture":"arm64","minimumMacOS":"11.0"});
        fs::write(root.path().join("version.json"), m.to_string())?;
        fs::write(root.path().join("version.json.sig"), "forged")?;
        let source = Source {
            root: ROOT.into(),
            bundle: PathBuf::from("NOTE.app"),
            id: NEW_ID.into(),
            downloads: root.path().join("Downloads"),
            library: root.path().join("NOTE"),
            fixture: Some(root.path().to_owned()),
        };
        assert!(source
            .inspect()
            .unwrap_err()
            .to_string()
            .contains("publisher"));
        m["architecture"] = "universal".into();
        m["file"] = UNIVERSAL_ARCHIVE.into();
        fs::write(root.path().join("version.json"), m.to_string())?;
        assert!(source
            .inspect()
            .unwrap_err()
            .to_string()
            .contains("publisher"));
        m["version"] = "0.9.0".into();
        fs::write(root.path().join("version.json"), m.to_string())?;
        assert!(!source.inspect()?.available);
        m["architecture"] = "arm64".into();
        m["file"] = ARM_ARCHIVE.into();
        fs::write(root.path().join("version.json"), m.to_string())?;
        assert!(!source.inspect()?.available);
        assert!(source
            .download("0.9.0", &"0".repeat(64), false, &Cell::new(false), &Gate::new(&AtomicBool::new(false), None), |_| panic!("invalid offer"))
            .is_err());
        for (field, value) in [
            ("file", "../NOTE.zip"),
            ("version", "99.0.1-dev"),
            ("sha256", "x"),
            ("architecture", "other"),
        ] {
            let mut bad = m.clone();
            bad[field] = value.into();
            assert!(validate(&serde_json::from_value(bad)?).is_err());
        }
        assert!(os("13.10.1")? > os("13.9")?);
        fits("0.9.31", "13.3", "13.3\n")?;
        fits("0.9.31", "13.3", "26.1.2\n")?;
        let old = fits("0.9.31", "13.3", "13.2.1\n").unwrap_err().to_string();
        assert!(old.contains("NOTE 0.9.31 needs macOS 13.3") && old.contains("has macOS 13.2.1."), "{old}");
        assert!(fits("0.9.31", "13.3", "12.7.6").is_err() && fits("0.9.31", "13.3", "unknown").is_err());
        Ok(())
    }
}
