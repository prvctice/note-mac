//! The song's shared channels on the renderer (`note_dsp::mixer::shared`).
//!
//! The song keeps them (`loop_format::SongRacks::shared`). Every pump
//! compares what it wants with what was sent, so an edit, an undo, a song
//! opening and a full command queue all come to the same thing. Their racks
//! are strips like any other (rack_host.rs), and a track that sends to one
//! plays through a slot of its own ([`Host::track_apart`]), so a channel
//! hears that track alone.
use super::*;
use note_core::loop_format::{RackStrip, SharedChannel, SharedEdit};
use note_core::rack::RackState;
use note_dsp::mixer::{self as graph, SharedReadings, SharedSettings, SharedStrip, DRUM_SEND};
use std::sync::Arc;

/// A shared channel's meters.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SharedMeter {
    pub id: u32,
    pub level: note_dsp::meter::Reading,
    pub reductions_db: [f32; graph::SHARED_UNITS],
}
#[derive(Default)]
pub(super) struct SharedHost {
    /// The channels the renderer has, and their meters.
    running: Vec<(u32, Arc<SharedReadings>)>,
    /// The ones let go that the renderer still holds (they fade out): only
    /// a dropped channel gives its readings back.
    leaving: Vec<Arc<SharedReadings>>,
    /// The settings it was last sent.
    sent: SharedSettings,
    /// The channels as the page was last told of them.
    shown: Vec<SharedChannel>,
}
impl Host {
    /// The song's shared channels as it holds them now.
    pub(super) fn song_shared(&self) -> &[SharedChannel] {
        self.looping
            .as_ref()
            .filter(|l| !l.disposed)
            .and_then(|l| l.publication.as_ref()?.racks.as_ref())
            .map_or(&[], |r| &r.shared)
    }
    /// The renderer has channel `id`.
    pub(super) fn shared_runs(&self, id: u32) -> bool {
        self.shared.running.iter().any(|(have, _)| *have == id)
    }
    /// What the renderer is to play: every channel's settings with mute and
    /// solo worked out.
    fn wanted_shared(&self) -> SharedSettings {
        let mut out = SharedSettings::default();
        let channels = self.song_shared();
        let gates = self
            .looping
            .as_ref()
            .filter(|_| !channels.is_empty())
            .and_then(|l| l.core().shared_gates());
        let Some(gates) = gates else { return out };
        out.dry = gates.dry;
        for (c, gate) in channels.iter().zip(&gates.channels) {
            debug_assert_eq!(c.id, gate.id);
            let strip = note_audio_render::strip_values(&c.strip());
            out.strips.push(SharedStrip {
                gain: strip.gain,
                pan: strip.pan,
                cut: strip.cut,
                open: gate.open,
                sends: std::array::from_fn(|i| {
                    c.send(if i == DRUM_SEND { RackStrip::Drums } else { RackStrip::Track(i) })
                }),
                heard: gate.heard,
                ..SharedStrip::new(c.id)
            });
        }
        out
    }
    /// The renderer has every channel the song does, as the song has it.
    pub(super) fn shared_settled(&self) -> bool {
        let wanted = self.wanted_shared();
        self.shared.running.len() == wanted.strips.len()
            && wanted.strips.iter().all(|s| self.shared_runs(s.key))
            && self.shared.sent == wanted
    }
    pub(super) fn sync_shared(&mut self) -> Result<()> {
        if self.stopped() || (self.shared.running.is_empty() && self.shared.shown.is_empty() && self.song_shared().is_empty()) {
            return Ok(());
        }
        let song = self.song_shared();
        if song.len() != self.shared.shown.len() || !song.iter().zip(&self.shared.shown).all(|(a, b)| a.same_strip(b)) {
            self.shared.shown = song.iter().map(SharedChannel::without_rack).collect();
            self.racks.changed();
        }
        let wanted = self.wanted_shared();
        self.port.collect_retired_plans();
        self.shared.leaving.retain(|r| Arc::strong_count(r) > 1);
        // Each step waits for room in the queue; the next pump goes on.
        let gone: Vec<u32> = self
            .shared
            .running
            .iter()
            .map(|(id, _)| *id)
            .filter(|id| wanted.strips.iter().all(|s| s.key != *id))
            .collect();
        for id in gone {
            if !self.port.commands.remove_shared(id) {
                return Ok(());
            }
            self.sent += 1;
            let (gone, stay) = std::mem::take(&mut self.shared.running)
                .into_iter()
                .partition(|(have, _)| *have == id);
            self.shared.running = stay;
            self.shared.leaving.extend(gone.into_iter().map(|(_, r): (u32, _)| r));
            self.racks.forget(RackStrip::Shared(id));
        }
        for strip in &wanted.strips {
            if self.shared_runs(strip.key) {
                continue;
            }
            if self.port.commands.room() == 0 {
                return Ok(());
            }
            let channel = graph::SharedChannel::new(f64::from(self.rate), *strip)
                .map_err(|e| format!("Prepare a shared channel: {e}"))?;
            let readings = channel.readings();
            let held = self.shared.running.len() + self.shared.leaving.len();
            let room = graph::Mixer::shared_room(held + 1);
            if !self.port.commands.add_shared(Box::new(channel), room) {
                return Ok(());
            }
            self.sent += 1;
            self.shared.running.push((strip.key, readings));
        }
        if wanted != self.shared.sent && self.port.commands.shared_settings(Box::new(wanted.clone())) {
            self.sent += 1;
            self.shared.sent = wanted;
        }
        Ok(())
    }
    /// One edit of the song's shared channels from the page. The reply is
    /// the racks afterwards.
    pub(super) fn edit_shared(&mut self, edit: SharedEdit, gesture: Option<u64>) -> Result<Arc<RackState>> {
        if self.looping.is_none() {
            return Err("There is no song to add a shared channel to yet.".into());
        }
        self.loop_command(note_core::looper::Command::Shared { edit, gesture })?;
        self.racks.notice = None;
        self.racks.changed();
        self.sync_shared()?;
        self.sync_racks()?;
        // A track that starts to send, or stops, moves to or from its slot.
        if self.interactive {
            self.sync_sound()?;
        }
        Ok(self.rack_state())
    }
    /// The channels' meters, while the Mixer asks for any.
    pub(super) fn shared_meters(&self) -> Vec<SharedMeter> {
        if self.mixer_meters.is_none() {
            return Vec::new();
        }
        self.shared
            .running
            .iter()
            .map(|(id, r)| SharedMeter {
                id: *id,
                level: r.level(),
                reductions_db: r.reductions_db(),
            })
            .collect()
    }
}

#[cfg(test)]
#[path = "shared_tests.rs"]
mod tests;
