//! Strip racks on the shared renderer (`note_dsp::mixer::Mixer::set_rack`):
//! a host publishes a strip's prepared rack chain in command order; the
//! old one crossfades into it and rings out before it comes back for
//! retirement (`Port::collect_retired_plans`). Parameter moves and unit
//! on/off are small controls (`MixerControl::RackParams`,
//! `MixerControl::RackEnabled`) for the layout published.
use super::*;
use note_dsp::mixer::RackPlace;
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
}
impl Renderer {
    /// Replace the rack at `place` (a `Packet::Rack`).
    pub(super) fn install_rack(
        &mut self,
        place: RackPlace,
        layout: u64,
        chain: Option<Box<note_dsp::chain::Chain>>,
    ) -> bool {
        let Some(index) = place.index() else {
            self.retire_chain(chain);
            return false;
        };
        match self.mixer.set_rack(place, chain) {
            Ok(cut) => {
                self.retire_chain(cut);
                self.rack_layouts[index] = layout;
                true
            }
            Err((_, refused)) => {
                self.retire_chain(refused);
                false
            }
        }
    }
}
