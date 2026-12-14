use super::copy_new;
use std::{fs, io, path::PathBuf, sync::Barrier, thread};

struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "note-master-publish-{}",
            note_instrument::library::unique()
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn an_existing_master_keeps_its_contents() {
    let folder = Folder::new();
    let staged = folder.0.join("staged.wav");
    let dest = folder.0.join("Song.wav");
    fs::write(&staged, b"new render").unwrap();
    fs::write(&dest, b"existing master").unwrap();

    let error = copy_new(&staged, &dest, || panic!("claimed an existing name")).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
    assert_eq!(fs::read(dest).unwrap(), b"existing master");
}

#[test]
fn concurrent_publishers_preserve_the_winners_audio() {
    let folder = Folder::new();
    let first = folder.0.join("first.wav");
    let second = folder.0.join("second.wav");
    let dest = folder.0.join("Song.wav");
    fs::write(&first, b"first mix").unwrap();
    fs::write(&second, b"second mix").unwrap();
    let start = Barrier::new(2);
    let (first_result, second_result) = thread::scope(|scope| {
        let other = scope.spawn(|| {
            start.wait();
            copy_new(&first, &dest, || Ok(()))
        });
        start.wait();
        let second_result = copy_new(&second, &dest, || Ok(()));
        (other.join().unwrap(), second_result)
    });

    let (winner, collision) = match (first_result, second_result) {
        (Ok(()), Err(error)) => (first, error),
        (Err(error), Ok(())) => (second, error),
        results => panic!("expected exactly one successful publication, got {results:?}"),
    };
    assert_eq!(collision.kind(), io::ErrorKind::AlreadyExists);
    assert_eq!(fs::read(dest).unwrap(), fs::read(winner).unwrap());
}

#[test]
fn cancellation_after_copy_frees_the_name_for_retry() {
    let folder = Folder::new();
    let staged = folder.0.join("staged.wav");
    let dest = folder.0.join("Song.wav");
    fs::write(&staged, b"verified audio").unwrap();

    let error = copy_new(&staged, &dest, || {
        assert_eq!(fs::read(&dest)?, b"verified audio");
        Err(io::ErrorKind::Interrupted.into())
    })
    .unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::Interrupted);
    assert!(!dest.exists());
    copy_new(&staged, &dest, || Ok(())).unwrap();
    assert_eq!(fs::read(dest).unwrap(), b"verified audio");
}

#[test]
fn failed_publication_leaves_a_replacement_alone() {
    let folder = Folder::new();
    let staged = folder.0.join("staged.wav");
    let replacement = folder.0.join("replacement.wav");
    let dest = folder.0.join("Song.wav");
    fs::write(&staged, b"staged mix").unwrap();
    fs::write(&replacement, b"replacement mix").unwrap();

    let error = copy_new(&staged, &dest, || {
        fs::rename(&replacement, &dest)?;
        Err(io::ErrorKind::PermissionDenied.into())
    })
    .unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
    assert_eq!(fs::read(dest).unwrap(), b"replacement mix");
}

#[test]
fn a_replaced_destination_is_never_reported_as_the_finished_master() {
    let folder = Folder::new();
    let staged = folder.0.join("staged.wav");
    let dest = folder.0.join("Song.wav");
    let replacement = folder.0.join("replacement.wav");
    fs::write(&staged, b"verified audio").unwrap();
    fs::write(&replacement, b"another export").unwrap();

    let error = copy_new(&staged, &dest, || fs::rename(&replacement, &dest)).unwrap_err();
    assert!(error.to_string().contains("replaced"));
    assert_eq!(fs::read(dest).unwrap(), b"another export");
}
