//! The scratch folder: renders (`renders/<hash>.wav`, named by the call's
//! content so the same call writes the same file) and the fitter's
//! working folders (`work/`). Old renders go after a day, and the oldest
//! go first whenever the folder passes its size cap.
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

#[derive(Clone, Debug)]
pub struct Scratch {
    pub dir: PathBuf,
    cap: u64,
    age: Duration,
}
impl Scratch {
    pub fn new(dir: &Path, cap: u64, age: Duration) -> Self {
        Self {
            dir: dir.to_path_buf(),
            cap,
            age,
        }
    }
    pub fn renders(&self) -> std::io::Result<PathBuf> {
        let d = self.dir.join("renders");
        std::fs::create_dir_all(&d)?;
        Ok(d)
    }
    pub fn work(&self) -> std::io::Result<PathBuf> {
        let d = self.dir.join("work");
        std::fs::create_dir_all(&d)?;
        Ok(d)
    }
    /// Remove renders older than the age limit, then the oldest until the
    /// folder is `reserve` bytes under its cap. Returns how many went.
    pub fn prune(&self, reserve: u64) -> usize {
        let Ok(entries) = std::fs::read_dir(self.dir.join("renders")) else {
            return 0;
        };
        let now = SystemTime::now();
        let mut files: Vec<(SystemTime, u64, PathBuf)> = entries
            .flatten()
            .filter_map(|e| {
                let m = e.metadata().ok()?;
                m.is_file()
                    .then(|| (m.modified().unwrap_or(now), m.len(), e.path()))
            })
            .collect();
        files.sort();
        let mut removed = 0;
        let mut total: u64 = files.iter().map(|f| f.1).sum();
        for (modified, len, path) in files {
            let old = now.duration_since(modified).unwrap_or_default() > self.age;
            let over = total.saturating_add(reserve) > self.cap;
            if (old || over) && std::fs::remove_file(&path).is_ok() {
                total -= len;
                removed += 1;
            }
        }
        removed
    }
    /// Remove work folders a killed server left behind (fits clean up
    /// after themselves; another server's may still be in use, so only
    /// those an hour old go).
    pub fn clean_work(&self) {
        crate::util::remove_stale(&self.dir.join("work"), Duration::from_secs(3600));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_oldest_renders_go_past_the_cap() {
        let dir = std::env::temp_dir().join(format!("note-mcp-scratch-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let s = Scratch::new(&dir, 250, Duration::from_secs(3600));
        let r = s.renders().unwrap();
        for i in 0..4 {
            std::fs::write(r.join(format!("{i}.wav")), [0u8; 100]).unwrap();
            let t = SystemTime::now() - Duration::from_secs(100 - i * 10);
            std::fs::File::options()
                .write(true)
                .open(r.join(format!("{i}.wav")))
                .unwrap()
                .set_modified(t)
                .unwrap();
        }
        assert_eq!(s.prune(0), 2);
        assert!(!r.join("0.wav").exists() && !r.join("1.wav").exists());
        assert!(r.join("2.wav").exists() && r.join("3.wav").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
