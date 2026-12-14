//! A shared bank of original generated stereo tones for sample-loading tests.
//! Cache in the build output, keyed by the generator. Publish the manifest and
//! all notes together even when separate test binaries run concurrently.
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

pub fn directory() -> PathBuf {
    static BANK: OnceLock<PathBuf> = OnceLock::new();
    BANK.get_or_init(|| {
        let script = Path::new(env!("CARGO_MANIFEST_DIR"))
            .ancestors()
            .map(|dir| dir.join("tests/fixtures/piano-bank.mjs"))
            .find(|script| script.is_file())
            .expect("the test-bank generator");
        let hash = std::fs::read(&script)
            .unwrap()
            .iter()
            .fold(0xcbf29ce484222325u64, |hash, &b| {
                (hash ^ u64::from(b)).wrapping_mul(0x100000001b3)
            });
        let exe = std::env::current_exe().unwrap();
        let cache = exe
            .parent()
            .unwrap()
            .join(format!("note-test-bank-{hash:x}"));
        if !cache.is_dir() {
            let stage = cache.with_extension(std::process::id().to_string());
            let status = std::process::Command::new("node")
                .arg(script)
                .arg(&stage)
                .status()
                .unwrap();
            assert!(status.success(), "generate the test sample bank");
            if let Err(error) = std::fs::rename(&stage, &cache) {
                assert!(cache.is_dir(), "publish the test sample bank: {error}");
                std::fs::remove_dir_all(stage).unwrap();
            }
        }
        cache
    })
    .clone()
}
