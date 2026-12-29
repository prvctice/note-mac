//! A song's automation of controls other than volume (desktop, format
//! version 10). Each lane holds the same points a volume lane does, 0 to 1
//! along its control's travel: a pan from left to right, a low cut from off
//! to its highest corner, an effect's parameter as its knob turns.
//!
//! They live with the racks ([`SongRacks::lanes`]), by [`lane_key`], and
//! go where the strip, the shared channel or the effect they name goes.
use super::*;

/// What a lane moves on its strip.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LaneControl<'a> {
    Pan,
    /// What it sends the song's room.
    Reverb,
    LowCut,
    /// What it sends a shared channel.
    Send(u32),
    /// An effect's parameter, as recorded movement names it.
    Effect { unit: &'a str, param: &'a str },
}
impl<'a> LaneControl<'a> {
    /// `pan`, `reverb`, `lowCut`, `send<id>` or `fx:<unit>.<param>`.
    pub fn parse(to: &'a str) -> Option<Self> {
        Some(match to {
            "pan" => Self::Pan,
            "reverb" => Self::Reverb,
            "lowCut" => Self::LowCut,
            _ => match rack_target(to) {
                Some((unit, param)) if valid_unit_id(unit) && valid_unit_parameter_id(param) => {
                    Self::Effect { unit, param }
                }
                Some(_) => return None,
                None => {
                    let id = to.strip_prefix("send")?;
                    // One spelling each: no sign, no leading zero.
                    Self::Send(id.parse().ok().filter(|n: &u32| *n > 0 && n.to_string() == id)?)
                }
            },
        })
    }
}
/// The place of the lane that moves `to` on `strip` in [`SongRacks::lanes`].
pub fn lane_key(strip: RackStrip, to: &str) -> String {
    format!("{}:{to}", strip.volume_key())
}

impl SongRacks {
    /// Every automation lane, of whatever it moves: what carries the song's
    /// time (section moves) reaches them all here.
    pub fn lanes_mut(&mut self) -> impl Iterator<Item = &mut Vec<[f64; 2]>> {
        self.volume.values_mut().chain(self.lanes.values_mut())
    }
    /// The lane that moves `to` on `strip`; empty when there is none.
    pub fn lane(&self, strip: RackStrip, to: &str) -> &[[f64; 2]] {
        self.lanes.get(&lane_key(strip, to)).map_or(&[], Vec::as_slice)
    }
    /// The lanes of `strip`: what each moves, and its points.
    pub fn strip_lanes(&self, strip: RackStrip) -> impl Iterator<Item = (&str, &Vec<[f64; 2]>)> {
        let of = strip.volume_key();
        self.lanes.iter().filter_map(move |(key, points)| {
            let (on, to) = key.split_once(':')?;
            (on == of).then_some((to, points))
        })
    }
    /// `strip` has the control `to` names.
    pub fn has_control(&self, strip: RackStrip, to: &str) -> bool {
        let sends = matches!(strip, RackStrip::Track(_) | RackStrip::Drums);
        if matches!(strip, RackStrip::Shared(id) if self.channel(id).is_none()) {
            return false;
        }
        match LaneControl::parse(to) {
            Some(LaneControl::Pan) => strip != RackStrip::Master,
            Some(LaneControl::LowCut) => true,
            Some(LaneControl::Reverb) => sends,
            Some(LaneControl::Send(id)) => sends && self.channel(id).is_some(),
            Some(LaneControl::Effect { unit, .. }) => {
                self.get(strip).is_some_and(|r| r.units.iter().any(|u| u.id == unit))
            }
            None => false,
        }
    }
    /// `strip` sends shared channel `id` something at some time.
    pub fn sends(&self, strip: RackStrip, id: u32) -> bool {
        match self.lane(strip, &format!("send{id}")) {
            [] => self.channel(id).is_some_and(|c| c.send(strip) > 0.0),
            points => points.iter().any(|p| p[1] > 0.0),
        }
    }
    /// Put `points` on the lane (none: no lane). False when nothing changes
    /// or the strip has no such control.
    pub fn set_lane(&mut self, strip: RackStrip, to: &str, points: Vec<[f64; 2]>) -> bool {
        if !self.has_control(strip, to) || !valid_volume(&points) || self.lane(strip, to) == points {
            return false;
        }
        let key = lane_key(strip, to);
        if points.is_empty() {
            self.lanes.remove(&key);
        } else {
            self.lanes.insert(key, points);
        }
        true
    }
    /// The lanes left over by an edit go: `was` is the strip's rack before.
    /// An effect put in another's place takes nothing over.
    pub(super) fn drop_effect_lanes(&mut self, strip: RackStrip, was: Option<&Rack>) {
        if self.lanes.is_empty() {
            return;
        }
        let kind = |rack: Option<&Rack>, id: &str| {
            Some(rack?.units.iter().find(|u| u.id == id)?.kind.clone())
        };
        let now = self.get(strip);
        let gone: Vec<String> = self
            .strip_lanes(strip)
            .filter_map(|(to, _)| rack_target(to).map(|(unit, _)| (to, unit)))
            .filter(|(_, unit)| {
                let here = kind(now, unit);
                here.is_none() || here != kind(was, unit)
            })
            .map(|(to, _)| lane_key(strip, to))
            .collect();
        for key in gone {
            self.lanes.remove(&key);
        }
    }
    /// A shared channel went: its own lanes and every send's to it.
    pub(super) fn drop_shared_lanes(&mut self, id: u32) {
        let (on, send) = (RackStrip::Shared(id).volume_key(), format!("send{id}"));
        self.lanes.retain(|key, _| {
            key.split_once(':').is_some_and(|(strip, to)| strip != on && to != send)
        });
    }
    /// Track `from` is copied to the empty track `to` with its music.
    pub fn copy_lanes(&mut self, from: usize, to: usize) {
        let (from, to) = (RackStrip::Track(from), RackStrip::Track(to));
        let copies: Vec<_> = self
            .strip_lanes(from)
            .map(|(what, points)| (lane_key(to, what), points.clone()))
            .collect();
        self.lanes.extend(copies);
    }
    pub fn clear_lanes(&mut self, strip: RackStrip) {
        let of = strip.volume_key();
        self.lanes.retain(|key, _| key.split_once(':').is_none_or(|(on, _)| on != of));
    }
    /// Track `k` goes and the later ones move up one place.
    pub fn shift_lanes(&mut self, k: usize) {
        self.lanes = std::mem::take(&mut self.lanes)
            .into_iter()
            .filter_map(|(key, points)| {
                let (on, to) = key.split_once(':')?;
                Some(match on.strip_prefix("track").and_then(|t| t.parse::<usize>().ok()) {
                    Some(t) if t == k => return None,
                    Some(t) if t > k => (lane_key(RackStrip::Track(t - 1), to), points),
                    _ => (key, points),
                })
            })
            .collect();
    }
    /// Read the stored lanes one by one: a damaged one, or one for what the
    /// song does not have, is left out (and `false` answered).
    pub(super) fn read_lanes(&mut self, value: Option<&Value>, tracks: usize) -> bool {
        let Some(value) = value.filter(|v| !v.is_null()) else {
            return true;
        };
        let mut intact = value.is_object();
        let strips: Vec<RackStrip> = (0..tracks)
            .map(RackStrip::Track)
            .chain([RackStrip::Drums, RackStrip::Master])
            .chain(self.shared.iter().map(|c| RackStrip::Shared(c.id)))
            .collect();
        for (key, lane) in value.as_object().into_iter().flatten() {
            let named = key.split_once(':').and_then(|(on, to)| {
                let strip = strips.iter().find(|s| s.volume_key() == on)?;
                self.has_control(*strip, to).then_some(())
            });
            let points = lane
                .as_array()
                .filter(|points| named.is_some() && points.len() <= 512)
                .and_then(|_| Vec::<[f64; 2]>::deserialize(lane).ok())
                .filter(|points| valid_volume(points));
            match points {
                Some(points) if points.is_empty() => {}
                Some(points) => {
                    self.lanes.insert(key.clone(), points);
                }
                None => intact = false,
            }
        }
        intact
    }
}

#[cfg(test)]
#[path = "lanes_tests.rs"]
mod tests;
