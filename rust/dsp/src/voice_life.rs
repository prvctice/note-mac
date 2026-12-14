//! One voice lifecycle, shared by the logical voice
//! ([`crate::voice_control::VoiceControl`], control thread) and the rendered
//! voice ([`crate::ModalVoice`], audio thread). Both read and write it only
//! through the transitions here, so the two copies of a voice cannot disagree
//! about what a phase allows.
//!
//! `Releasing` belongs to the logical voice alone: its release is in flight
//! until the host has applied the envelope, and goes back to `Held` if that
//! fails, so a later release still works. A rendered voice's envelope cannot
//! fail, so it goes from `Held` straight to `Released`.

/// Where one voice is in its life.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Life {
    /// Sounding with its key down: bends apply, a release starts its fade.
    #[default]
    Held,
    /// A release is in flight (logical voice only): no second release or
    /// bend starts, and it settles to `Released` or back to `Held`.
    Releasing,
    /// Fading after its release (or a stop).
    Released,
    /// Ended: its resources are gone or going. A voice cleaned while held
    /// ends without a release; it reports released as well.
    Finished,
}
impl Life {
    pub fn held(self) -> bool {
        self == Self::Held
    }
    /// Past its key-up: releasing, released or finished.
    pub fn released(self) -> bool {
        self != Self::Held
    }
    pub fn finished(self) -> bool {
        self == Self::Finished
    }
    /// A release starts (logical voice): `Some(Releasing)` from `Held`;
    /// otherwise nothing changes.
    pub fn begin_release(self) -> Option<Self> {
        self.held().then_some(Self::Releasing)
    }
    /// A release or stop has taken effect: anything not yet released or
    /// finished is released now.
    pub fn release(self) -> Self {
        match self {
            Self::Held | Self::Releasing => Self::Released,
            other => other,
        }
    }
    /// An in-flight release failed before its envelope: back to `Held`.
    /// Any other phase (a stop or clean overtook it) stays.
    pub fn undo_release(self) -> Self {
        match self {
            Self::Releasing => Self::Held,
            other => other,
        }
    }
    /// An in-flight release's envelope is applied.
    pub fn commit_release(self) -> Self {
        match self {
            Self::Releasing => Self::Released,
            other => other,
        }
    }
    pub fn finish(self) -> Self {
        Self::Finished
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_failed_release_goes_back_to_held_and_a_finished_voice_stays_finished() {
        let releasing = Life::Held.begin_release().unwrap();
        assert!(releasing.released() && !releasing.finished());
        assert_eq!(releasing.undo_release(), Life::Held);
        assert_eq!(releasing.commit_release(), Life::Released);
        assert_eq!(Life::Released.begin_release(), None);
        // A stop overtakes an in-flight release; its failure does not undo it.
        assert_eq!(releasing.release().undo_release(), Life::Released);
        assert_eq!(Life::Finished.release(), Life::Finished);
        assert!(Life::Finished.released());
        assert_eq!(Life::Held.finish(), Life::Finished);
    }
}
