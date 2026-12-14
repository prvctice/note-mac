//! The waits whose order matters, in one place. A wait that stands behind
//! another must outlast it, or it gives up while the thing it waits for is
//! still running and reports a failure that never happened. Each is built
//! from the waits it stands behind, so changing one moves the others.
use std::time::Duration;

/// The longest the loader prepares an arrangement before it gives up on it
/// (`loop_load`).
pub const LOADER_SECONDS: u64 = 30;

/// A song open's stages, in the order it runs them (`songs`, driven
/// through `session::SongEngine`): the capture of the session's revisions,
/// the save before the swap, the load, and the target's first save.
pub mod open {
    use super::*;
    /// The session answers the capture of its revisions.
    pub const CAPTURE: Duration = Duration::from_secs(5);
    /// Each of the open's two saves.
    pub const SAVE: Duration = Duration::from_secs(10);
    /// The load: the loader's own limit and a margin, so the open always
    /// reads the loader's answer rather than giving up first.
    pub const LOAD: Duration = Duration::from_secs(LOADER_SECONDS + 5);
    /// The longest a whole song open can wait on the session: every stage
    /// in turn, at its limit. Its own file moves and journal writes come on
    /// top (moments).
    pub const STAGES: Duration =
        Duration::from_secs(CAPTURE.as_secs() + SAVE.as_secs() + LOAD.as_secs() + SAVE.as_secs());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_wait_outlasts_the_waits_it_stands_behind() {
        assert!(open::LOAD > Duration::from_secs(LOADER_SECONDS));
        assert!(open::STAGES >= open::CAPTURE + open::SAVE + open::LOAD + open::SAVE);
    }
}
