//! The song's automation of controls other than volume, for the renderer
//! (`note_dsp::mixer::Lane`). It goes with the volume's curves, on the same
//! clock ([`Host::sync_volume_lanes`]).
//!
//! A lane has its control: recorded movement and a hand on the knob are not
//! heard over it, and the control's own setting waits under it.
use super::*;
use note_core::loop_format::{lane_key, LaneControl, RackStrip, SongRacks};
use note_dsp::mixer::{Lane, LaneScale, LaneTarget, RackPlace, VolumeProgram, DRUM_SEND};
use note_instrument::rack::{Display, ParamInfo};

/// A parameter's travel under its knob, which its lane is drawn along: even
/// steps of its value, or of its logarithm for a time or a frequency that
/// spans more than twenty to one (`travel` in src/ui/panels/mixer-rack.ts).
pub(super) fn travel(p: &ParamInfo) -> LaneScale {
    let wide = matches!(p.display, Display::Hz | Display::Seconds | Display::Milliseconds { .. })
        && p.min > 0.0
        && p.max / p.min >= 20.0;
    if wide {
        LaneScale::Log { from: p.min, to: p.max }
    } else {
        LaneScale::Linear { from: p.min, to: p.max }
    }
}
/// Where `clock` is in the song at `frame`.
fn beat_at(clock: note_core::looper::VolumeClock, frame: f64) -> f64 {
    let b = (frame - clock.origin as f64).max(0.0) * clock.beats_per_frame;
    clock.offset + if clock.repeat > 0.0 { b % clock.repeat } else { b }
}
impl Host {
    /// The song's effects and automation, while it has any.
    pub(super) fn song_racks(&self) -> Option<&SongRacks> {
        self.looping.as_ref().filter(|l| !l.disposed)?.publication.as_ref()?.racks.as_ref()
    }
    /// The clock the lanes run on. At rest they hold their controls at the
    /// playhead, also while a key is tried there (when the volume's let go).
    pub(super) fn lane_clock(&self) -> Option<note_core::looper::VolumeClock> {
        let l = self.looping.as_ref().filter(|l| !l.disposed)?;
        l.core().volume_clock(self.rate, l.tempo, false)
    }
    /// A lane moves `to` on `strip`.
    pub(super) fn automated(&self, strip: RackStrip, to: &str) -> bool {
        self.song_racks().is_some_and(|r| !r.lanes.is_empty() && r.lanes.contains_key(&lane_key(strip, to)))
    }
    /// `strip` has the control `to` names, an effect's as its rack has it.
    pub(super) fn lane_fits(&self, strip: RackStrip, to: &str) -> bool {
        match LaneControl::parse(to) {
            Some(LaneControl::Effect { unit, param }) => self.running_param(strip, unit, param).is_some(),
            Some(LaneControl::Send(id)) => self.song_shared().iter().any(|c| c.id == id),
            Some(_) => true,
            None => false,
        }
    }
    /// What the renderer is to move, over the effects that run now.
    pub(super) fn wanted_lanes(&self) -> Vec<Lane> {
        let Some(racks) = self.song_racks().filter(|r| !r.lanes.is_empty()) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for strip in self.rack_strips() {
            for (to, points) in racks.strip_lanes(strip) {
                if let Some((target, scale, rest)) = self.lane_place(strip, to) {
                    out.push(Lane { target, scale, points: points.clone(), rest });
                }
            }
        }
        out
    }
    fn lane_place(&self, strip: RackStrip, to: &str) -> Option<(LaneTarget, LaneScale, f64)> {
        let whole = LaneScale::Linear { from: 0.0, to: 1.0 };
        let slot = match strip {
            RackStrip::Track(t) => Some(t),
            RackStrip::Drums => Some(DRUM_SEND),
            _ => None,
        };
        let target = match (LaneControl::parse(to)?, strip) {
            (LaneControl::Pan, RackStrip::Shared(id)) => LaneTarget::SharedPan(id),
            (LaneControl::Pan, _) => LaneTarget::Pan(slot?),
            (LaneControl::LowCut, RackStrip::Shared(id)) => LaneTarget::SharedLowCut(id),
            (LaneControl::LowCut, RackStrip::Master) => LaneTarget::LowCut(RackPlace::Master.index()?),
            (LaneControl::LowCut, _) => LaneTarget::LowCut(slot?),
            (LaneControl::Reverb, _) => LaneTarget::Room(slot?),
            (LaneControl::Send(key), _) => LaneTarget::Send { slot: slot?, key },
            (LaneControl::Effect { unit, param }, _) => {
                let (layout, p) = self.running_param(strip, unit, param)?;
                let target = LaneTarget::Effect { place: rack_host::place(strip), layout, index: p.index };
                return Some((target, travel(p), p.value));
            }
        };
        let scale = match target {
            LaneTarget::Pan(_) | LaneTarget::SharedPan(_) => LaneScale::Linear { from: -1.0, to: 1.0 },
            LaneTarget::LowCut(_) | LaneTarget::SharedLowCut(_) => LaneScale::LowCut,
            _ => whole,
        };
        Some((target, scale, 0.0))
    }
    /// An effect about to run starts where its lanes are now, not at its
    /// settings.
    pub(super) fn start_at_lanes(&self, strip: RackStrip, compiled: &mut note_instrument::rack::CompiledRack) {
        let Some(racks) = self.song_racks().filter(|r| !r.lanes.is_empty()) else { return };
        let Some(clock) = self.lane_clock() else { return };
        let beat = beat_at(clock, self.now() * f64::from(self.rate));
        for u in &mut compiled.units {
            for p in &mut u.params {
                let points = racks.lane(strip, &format!("fx:{}.{}", u.id, p.key));
                if !points.is_empty() {
                    let at = note_core::loop_format::volume_at(points, beat);
                    p.value = travel(p).value(f64::from(at));
                }
            }
        }
    }
    /// The shared channels' volume curves.
    pub(super) fn shared_curves(&self) -> Vec<(u32, Vec<[f64; 2]>)> {
        let Some(racks) = self.song_racks() else { return Vec::new() };
        racks
            .shared
            .iter()
            .filter_map(|c| Some((c.id, racks.volume.get(&RackStrip::Shared(c.id).volume_key())?.clone())))
            .collect()
    }
    /// The program for `clock`: the volume curves when `heard`, and the lanes.
    pub(super) fn automation(
        &self,
        clock: note_core::looper::VolumeClock,
        heard: bool,
        lanes: Vec<Lane>,
    ) -> Box<VolumeProgram> {
        let note_core::looper::VolumeClock { origin, beats_per_frame, offset, repeat } = clock;
        let mut program = VolumeProgram {
            origin,
            beats_per_frame,
            offset,
            repeat,
            glide_beats: beats_per_frame * f64::from(self.rate) * 0.008,
            lanes,
            ..Default::default()
        };
        if let Some(racks) = self.song_racks().filter(|_| heard) {
            for (i, points) in program.points.iter_mut().enumerate() {
                if let Some(curve) = racks.volume.get(&rack_host::strip_of(i).volume_key()) {
                    points.clone_from(curve);
                }
            }
            program.shared = self.shared_curves();
        }
        Box::new(program)
    }
}

#[cfg(test)]
#[path = "lane_tests.rs"]
mod tests;
