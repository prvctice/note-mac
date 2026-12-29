//! The song's shared channels in the looper: their edits, and what mute and
//! solo do to them.
use super::*;
use crate::config::TRACK_COUNT;
use loop_format::SharedEdit;

/// Every track, then the drums: the strips that send to shared channels.
pub const SENDERS: usize = TRACK_COUNT + 1;
/// What mute and solo leave open around the shared channels.
///
/// A soloed strip keeps what it sends, so it is heard with its shared
/// effects. A soloed shared channel is heard with everything sent to it, and
/// the strips' own sound is closed.
#[derive(Clone, Debug, PartialEq)]
pub struct SharedGates {
    /// Whether each strip's own sound is heard, beside its mute gate.
    pub dry: [bool; SENDERS],
    pub channels: Vec<SharedGate>,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SharedGate {
    pub id: u32,
    /// The channel itself is heard.
    pub open: bool,
    /// Whether each strip's send to it is heard.
    pub heard: [bool; SENDERS],
}
impl State {
    fn shared_gates(&self) -> Option<SharedGates> {
        if self.racks.shared.is_empty() {
            return None;
        }
        let drums = self.drums.as_ref().map(|d| &d.strip);
        let soloed: [bool; SENDERS] = std::array::from_fn(|i| {
            if i < TRACK_COUNT { self.soloed.get(i) == Some(&true) } else { drums.is_some_and(|d| d.solo) }
        });
        let strips = soloed.contains(&true);
        let shared = self.racks.shared_solo();
        Some(SharedGates {
            dry: soloed.map(|on| !shared || on),
            channels: self
                .racks
                .shared
                .iter()
                .map(|c| SharedGate {
                    id: c.id,
                    open: !c.mute && (strips || !shared || c.solo),
                    heard: soloed.map(|on| (!strips && !shared) || on || c.solo),
                })
                .collect(),
        })
    }
}
impl Looper {
    /// What mute and solo leave open around the shared channels; `None`
    /// while the song has none.
    pub fn shared_gates(&self) -> Option<SharedGates> {
        self.state.borrow().shared_gates()
    }
}
impl Worker {
    pub(super) async fn edit_shared(&self, edit: SharedEdit, gesture: Option<u64>) -> Result<bool> {
        let solo = matches!(edit, SharedEdit::Solo { .. });
        {
            let mut s = self.state.borrow_mut();
            let tracks = s.tracks_in_use();
            let mut next = s.racks.clone();
            if !next.edit_shared(&edit, tracks) {
                return Ok(false);
            }
            if edit.undoable() {
                s.remember_rack(gesture);
            }
            s.racks = next;
            if solo && !s.live_mixer {
                s.rebuild();
            }
        }
        if solo && !self.state.borrow().live_mixer && self.state.borrow().running() {
            self.sync_held(None, None).await?;
        }
        self.publish(String::new()).await?;
        if self.state.borrow().has_content() {
            self.changed_notice().await?;
        }
        Ok(true)
    }
}
