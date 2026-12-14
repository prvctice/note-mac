//! Fetches are native, with fixed destinations. Only signed release metadata
//! can supply notes or authorize an install. The manifest never supplies a URL.
use super::{private_dir, scratch, Result, Scratch};
use semver::Version;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

const ROOT: &str = "https://prvctice.com/note";
const ARM_ARCHIVE: &str = "NOTE-mac-arm64.zip";
const UNIVERSAL_ARCHIVE: &str = "NOTE-mac-universal.zip";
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
                    Command::new("/usr/bin/codesign")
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
}
#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Check {
    #[serde(skip)]
    package: Package,
    pub latest: String,
    pub available: bool,
    pub notes: String,
    pub bytes: u64,
    pub digest: String,
    pub location: String,
}
pub struct Source {
    pub bundle: PathBuf,
    pub fixture: Option<PathBuf>,
}
pub struct Prepared {
    pub(super) package: Package,
    pub(super) _lock: super::InstallLock,
    pub target: PathBuf,
    pub work: Scratch,
    pub version: String,
}

fn require(process: &mut Command, error: &'static str) -> Result<()> {
    if !process.output()?.status.success() {
        return Err(error.into());
    }
    Ok(())
}
fn digest(path: &Path) -> Result<String> {
    let mut hash = Sha256::new();
    std::io::copy(&mut fs::File::open(path)?, &mut hash)?;
    Ok(format!("{:x}", hash.finalize()))
}
fn fetch(fixture: Option<&Path>, name: &str, to: &Path, limit: u64) -> Result<()> {
    if let Some(dir) = fixture {
        fs::copy(dir.join(name.rsplit('/').next().unwrap()), to)?;
    } else {
        let large = limit > 65536;
        require(
            Command::new("/usr/bin/curl")
                .args([
                    "-q",
                    "--fail",
                    "--silent",
                    "--proto",
                    "=https",
                    "--connect-timeout",
                    "10",
                    "--max-time",
                    if large { "1200" } else { "18" },
                    "--max-filesize",
                    &limit.to_string(),
                    "-H",
                    "Cache-Control: no-cache",
                    "--output",
                ])
                .arg(to)
                .arg(format!("{ROOT}/{name}")),
            "Couldn’t reach the NOTE release server. Check your connection and try again.",
        )?;
    }
    let len = fs::metadata(to)?.len();
    if len == 0 || len > limit {
        return Err("The release server returned an unexpected file.".into());
    }
    Ok(())
}
fn verify_manifest(dir: &Path) -> Result<()> {
    let key = dir.join("public.pem");
    fs::write(&key, PUBLIC_KEY)?;
    require(
        Command::new("/usr/bin/openssl")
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
fn os(s: &str) -> Result<[u32; 3]> {
    let mut parts = [0; 3];
    for (i, n) in s.trim().split('.').enumerate() {
        *parts.get_mut(i).ok_or("Invalid macOS version.")? = n.parse()?;
    }
    Ok(parts)
}
pub fn verify_bundle(app: &Path, version: &str) -> Result<()> {
    if !fs::symlink_metadata(app)?.is_dir() {
        return Err("The update is missing NOTE.app.".into());
    }
    let plist = app.join("Contents/Info.plist");
    for (key, expected) in [
        ("CFBundleIdentifier", "com.prvctice.note"),
        ("CFBundleShortVersionString", version),
        ("CFBundleExecutable", "note-desktop"),
    ] {
        let r = Command::new("/usr/bin/plutil")
            .args(["-extract", key, "raw", "-o", "-"])
            .arg(&plist)
            .output()?;
        if !r.status.success() || String::from_utf8(r.stdout)?.trim() != expected {
            return Err("This is not the expected NOTE application.".into());
        }
    }
    require(
        Command::new("/usr/bin/codesign")
            .args(["--verify", "--all-architectures", "--deep", "--strict"])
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
impl Source {
    pub fn inspect(&self) -> Result<Check> {
        let dir = scratch(&std::env::temp_dir(), "note-feed")?;
        let json = dir.path().join("version.json");
        fetch(self.fixture.as_deref(), "version.json", &json, 65536)?;
        let m: Manifest = serde_json::from_slice(&fs::read(&json)?)?;
        let (latest, package) = validate(&m)?;
        let available = latest
            .cmp_precedence(&Version::parse(env!("CARGO_PKG_VERSION"))?)
            .is_gt();
        if available {
            fetch(
                self.fixture.as_deref(),
                "version.json.sig",
                &dir.path().join("version.json.sig"),
                2048,
            )?;
            verify_manifest(dir.path())?;
            // The previous ARM-only feed can remain live during rollout.
            // It is harmless when older, and must never install on Intel.
            if !package.eligible(std::env::consts::ARCH) {
                return Err(
                    "This update is only for Apple silicon. An Intel Mac needs a universal update."
                        .into(),
                );
            }
            let mac = Command::new("/usr/bin/sw_vers")
                .arg("-productVersion")
                .output()?;
            if !mac.status.success() || os(&String::from_utf8(mac.stdout)?)? < os(&m.minimum)? {
                return Err(
                    format!("NOTE {} needs macOS {} or later.", m.version, m.minimum).into(),
                );
            }
        }
        Ok(Check {
            package,
            latest: m.version,
            available,
            notes: if available { m.notes } else { String::new() },
            bytes: m.bytes,
            location: self.bundle.display().to_string(),
            digest: m.sha256,
        })
    }
    pub fn stage(self, version: &str, digest_wanted: &str) -> Result<Prepared> {
        let check = self.inspect()?;
        if !check.available || version != check.latest || digest_wanted != check.digest {
            return Err("The release changed. Check for updates again.".into());
        }
        let target = self.bundle;
        if target.canonicalize()? != target
            || target
                .components()
                .any(|p| p.as_os_str() == "AppTranslocation")
        {
            return Err("Move this copy of NOTE into Applications before updating.".into());
        }
        verify_bundle(&target, env!("CARGO_PKG_VERSION"))?;
        let parent = target.parent().ok_or("Missing application folder.")?;
        let lock = super::InstallLock::acquire(parent)?;
        let work=scratch(parent,".note-update").map_err(|_|"NOTE needs write access to its application folder. Move it to your Applications folder and try again.")?;
        let archive = check.package.archive();
        let file = work.path().join(archive);
        fetch(
            self.fixture.as_deref(),
            &format!("download/{archive}"),
            &file,
            check.bytes,
        )?;
        if fs::metadata(&file)?.len() != check.bytes || digest(&file)? != check.digest {
            return Err(
                "The downloaded app didn’t match the signed release. Nothing was installed.".into(),
            );
        }
        let extract = work.path().join("new");
        private_dir(&extract)?;
        require(
            Command::new("/usr/bin/ditto")
                .args(["-x", "-k"])
                .arg(&file)
                .arg(&extract),
            "Couldn’t unpack NOTE. Check free disk space.",
        )?;
        fs::remove_file(file)?;
        let app = extract.join("NOTE.app");
        if fs::read_dir(&extract)?.count() != 1 {
            return Err("Unexpected files in the NOTE release.".into());
        }
        verify_bundle(&app, version)?;
        check.package.check_architectures(&app)?;
        let r = Command::new(app.join("Contents/MacOS/note-desktop"))
            .arg("--bridge-version")
            .output()?;
        if !r.status.success()
            || !String::from_utf8(r.stdout)?.starts_with("NOTE-DESKTOP-PROTOCOL:")
        {
            return Err("The new version didn’t start. Your current version is unchanged.".into());
        }
        Ok(Prepared {
            package: check.package,
            _lock: lock,
            target,
            work,
            version: version.into(),
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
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
            bundle: PathBuf::from("NOTE.app"),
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
        assert!(source.stage("0.9.0", &"0".repeat(64)).is_err());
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
        Ok(())
    }
}
