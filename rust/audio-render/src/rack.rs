//! Strip racks on the shared renderer (`note_dsp::mixer::Mixer::set_rack`):
//! a host publishes a strip's prepared rack chain in command order; the
//! old one crossfades into it and rings out before it comes back for
//! retirement (`Port::collect_retired_plans`). Parameter moves and unit
//! on/off are small controls (`MixerControl::RackParams`,
//! `MixerControl::RackEnabled`) for the layout published.
use super::*;
use note_dsp::mixer::{RackPlace, SharedChannel, SharedRoom, SharedSettings};
use note_instrument::live::Retired;
impl CommandPort {
    /// Publish the rack at `place` as `layout` (`None`: no rack). A full
    /// queue hands the chain back. Acknowledged as `Ack::Mixer { control:
    /// MixerControl::Rack .. }`.
    pub fn set_rack(
        &mut self,
        place: RackPlace,
        layout: u64,
        chain: Option<Box<note_dsp::chain::Chain>>,
    ) -> Result<(), Option<Box<note_dsp::chain::Chain>>> {
        match self.queue.push(Packet::Rack(place, layout, chain)) {
            Ok(()) => Ok(()),
            Err(rtrb::PushError::Full(Packet::Rack(_, _, chain))) => Err(chain),
            Err(_) => unreachable!("rack packet identity"),
        }
    }
    /// Take a prepared shared channel in; `room` is storage for it and every
    /// channel there is (`Mixer::shared_room`). False when the queue is full
    /// (nothing changed). It listens from the next frame on.
    pub fn add_shared(&mut self, channel: Box<SharedChannel>, room: SharedRoom) -> bool {
        self.queue.push(Packet::AddShared(channel, room)).is_ok()
    }
    /// Let shared channel `key` fade out and go. False when the queue is
    /// full.
    pub fn remove_shared(&mut self, key: u32) -> bool {
        self.queue.push(Packet::RemoveShared(key)).is_ok()
    }
    /// Every shared channel's level, pan, low cut and sends. False when the
    /// queue is full.
    pub fn shared_settings(&mut self, settings: Box<SharedSettings>) -> bool {
        self.queue.push(Packet::Shared(settings)).is_ok()
    }
}
impl Renderer {
    pub(super) fn add_shared(&mut self, channel: Box<SharedChannel>, room: SharedRoom) {
        let (old, refused) = self.mixer.add_shared(channel, room);
        self.hand_back(Retired::SharedRoom(old));
        if let Some(channel) = refused {
            self.hand_back(Retired::SharedChannel(channel));
            self.shared.fail(Fault::Rejected);
        }
    }
    pub(super) fn set_shared(&mut self, settings: Box<SharedSettings>) {
        if self
            .mixer
            .set_shared(&settings, note_core::mixer::RAMP)
            .is_err()
        {
            self.shared.fail(Fault::Rejected);
        }
        self.hand_back(Retired::SharedSettings(settings));
    }
    /// The rack published as `layout` is the one running at `place`.
    pub(super) fn rack_runs(&self, place: RackPlace, layout: u64) -> bool {
        self.mixer.rack(place).is_some() && self.mixer.rack_layout(place) == Some(layout)
    }
    /// Replace the rack at `place` (a `Packet::Rack`).
    pub(super) fn install_rack(
        &mut self,
        place: RackPlace,
        layout: u64,
        chain: Option<Box<note_dsp::chain::Chain>>,
    ) -> bool {
        match self.mixer.set_rack(place, chain) {
            Ok(cut) => {
                self.retire_chain(cut);
                self.mixer.set_rack_layout(place, layout);
                true
            }
            Err((_, refused)) => {
                self.retire_chain(refused);
                false
            }
        }
    }
}
