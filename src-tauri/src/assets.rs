//! Read packaged frontend resources through Tauri's same-origin asset protocol.
//! An allowlist and canonical path check prevent traversal and symlink escapes.
use serde::Deserialize;
use std::{borrow::Cow, collections::BTreeSet, path::PathBuf};
use tauri::{
    utils::assets::{AssetKey, AssetsIter, CspHash},
    Assets, Runtime,
};

pub struct FrontendAssets {
    root: PathBuf,
    files: BTreeSet<String>,
}
#[derive(Deserialize)]
struct Manifest {
    files: Vec<Entry>,
}
#[derive(Deserialize)]
struct Entry {
    path: String,
}
impl FrontendAssets {
    pub fn open(root: PathBuf) -> Result<Self, String> {
        let root = root.canonicalize().map_err(|e| e.to_string())?;
        let manifest: Manifest = serde_json::from_slice(
            &std::fs::read(root.join("../manifest.json")).map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
        let mut files = BTreeSet::new();
        for entry in manifest.files {
            if entry.path.starts_with('/')
                || entry
                    .path
                    .split('/')
                    .any(|p| p.is_empty() || p == "." || p == ".." || p.starts_with("._"))
            {
                return Err("Invalid frontend resource path".into());
            }
            files.insert(format!("/{}", entry.path));
        }
        Ok(Self { root, files })
    }
    fn read(&self, key: &str) -> Option<Vec<u8>> {
        if !self.files.contains(key) {
            return None;
        }
        let path = self.root.join(key.strip_prefix('/')?).canonicalize().ok()?;
        if !path.starts_with(&self.root) || !path.is_file() {
            return None;
        }
        std::fs::read(path).ok()
    }
}
impl<R: Runtime> Assets<R> for FrontendAssets {
    fn get(&self, key: &AssetKey) -> Option<Cow<'_, [u8]>> {
        self.read(key.as_ref()).map(Cow::Owned)
    }
    fn iter(&self) -> Box<AssetsIter<'_>> {
        Box::new(self.files.iter().filter_map(|key| {
            self.read(key)
                .map(|bytes| (Cow::Borrowed(key.as_str()), Cow::Owned(bytes)))
        }))
    }
    fn csp_hashes(&self, _: &AssetKey) -> Box<dyn Iterator<Item = CspHash<'_>> + '_> {
        Box::new(std::iter::empty())
    }
}

pub fn frontend_root() -> PathBuf {
    let exe = std::env::current_exe();
    // A distribution bundle never needs a path back to the builder's checkout.
    // Standalone development binaries retain the local frontend fallback.
    if option_env!("NOTE_PACKAGED_ONLY").is_none()
        && !exe
            .as_ref()
            .ok()
            .and_then(|p| p.parent())
            .is_some_and(|p| p.ends_with("MacOS"))
    {
        return PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../artifacts/desktop-frontend/site");
    }
    exe.expect("Cannot locate the NOTE executable")
        .with_file_name("../Resources/frontend/site")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn serves_only_manifest_files_and_rejects_symlink_escapes() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "note-desktop-assets-{}-{unique}",
            std::process::id()
        ));
        let root = dir.join("site");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("index.html"), b"NOTE").unwrap();
        std::fs::write(dir.join("outside.js"), b"private").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(dir.join("outside.js"), root.join("escape.js")).unwrap();
        std::fs::write(
            dir.join("manifest.json"),
            br#"{"files":[{"path":"index.html"},{"path":"escape.js"}]}"#,
        )
        .unwrap();
        let assets = FrontendAssets::open(root.clone()).unwrap();
        assert_eq!(assets.read("/index.html"), Some(b"NOTE".to_vec()));
        assert_eq!(assets.read("/../outside.js"), None);
        assert_eq!(assets.read("/escape.js"), None);
        std::fs::write(
            dir.join("manifest.json"),
            br#"{"files":[{"path":"../outside.js"}]}"#,
        )
        .unwrap();
        assert!(FrontendAssets::open(root).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
