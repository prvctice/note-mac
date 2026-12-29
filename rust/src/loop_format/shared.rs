//! A song's shared effect channels (desktop, format version 10): strips with
//! a rack and no instrument that any track and the drums can send to. They
//! live with the racks ([`SongRacks::shared`]) and share their history.
use super::*;
use crate::mixer::{Key, Strip};

/// The version of a song with a shared channel, or automation of more than
/// volume: an older build would play it without them.
pub const SHARED_VERSION: u8 = super::EDITING_VERSION;

/// One shared channel. Its level is in dB and its low cut in Hz, as every
/// strip's are ([`Key::range`]).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct SharedChannel {
    /// Its own for as long as the song has it; never 0.
    pub id: u32,
    pub name: String,
    #[serde(default, skip_serializing_if = "is_zero")]
    #[cfg_attr(feature = "typescript", ts(optional, as = "Option<f64>"))]
    pub level: f64,
    #[serde(default, skip_serializing_if = "is_zero")]
    #[cfg_attr(feature = "typescript", ts(optional, as = "Option<f64>"))]
    pub pan: f64,
    #[serde(default, rename = "lowCut", skip_serializing_if = "is_zero")]
    #[cfg_attr(feature = "typescript", ts(optional, as = "Option<f64>"))]
    pub low_cut: f64,
    #[serde(default, skip_serializing_if = "is_false")]
    #[cfg_attr(feature = "typescript", ts(optional, as = "Option<bool>"))]
    pub mute: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    #[cfg_attr(feature = "typescript", ts(optional, as = "Option<bool>"))]
    pub solo: bool,
    /// What each strip sends it, 0 to 1, by [`RackStrip::volume_key`]. A
    /// strip that sends nothing is not here.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    #[cfg_attr(feature = "typescript", ts(type = "Record<string, number>", optional))]
    pub sends: BTreeMap<String, f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub rack: Option<Rack>,
}
fn is_zero(v: &f64) -> bool {
    *v == 0.0
}
impl SharedChannel {
    pub fn send(&self, strip: RackStrip) -> f64 {
        self.sends.get(&strip.volume_key()).copied().unwrap_or(0.0)
    }
    /// The same but for the effects.
    pub fn same_strip(&self, o: &Self) -> bool {
        (self.id, self.mute, self.solo) == (o.id, o.mute, o.solo)
            && (self.level, self.pan, self.low_cut) == (o.level, o.pan, o.low_cut)
            && self.name == o.name
            && self.sends == o.sends
    }
    /// Everything but its effects.
    pub fn without_rack(&self) -> Self {
        Self { name: self.name.clone(), sends: self.sends.clone(), rack: None, ..*self }
    }
    /// The strips `tracks` tracks and the drums send from.
    fn sender(key: &str, tracks: usize) -> bool {
        key == "drums" || (0..tracks).any(|t| key == RackStrip::Track(t).volume_key())
    }
    fn valid(&self, tracks: usize) -> bool {
        let within = |v: f64, key: Key| {
            let (low, high) = key.range();
            (low..=high).contains(&v)
        };
        self.id > 0
            && track_name(&self.name).as_ref() == Some(&self.name)
            && within(self.level, Key::Level)
            && within(self.pan, Key::Pan)
            && within(self.low_cut, Key::LowCut)
            && self.rack.as_ref().is_none_or(Rack::valid)
            && self
                .sends
                .iter()
                .all(|(k, v)| Self::sender(k, tracks) && (0.0..=1.0).contains(v))
    }
    /// The fader, pan and low cut as a strip has them.
    pub fn strip(&self) -> Strip {
        Strip {
            level: self.level,
            pan: Some(self.pan),
            low_cut: self.low_cut,
            ..Strip::defaults(false)
        }
    }
}

/// Which of a shared channel's own controls an edit sets.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub enum SharedControl {
    Level,
    Pan,
    LowCut,
}
/// One edit of the song's shared channels.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase", deny_unknown_fields)]
pub enum SharedEdit {
    /// A new channel after the others, "Shared N", that nothing sends to.
    Add,
    Remove { id: u32 },
    /// An empty name is refused.
    Rename { id: u32, name: String },
    Set { id: u32, control: SharedControl, value: f64 },
    Mute { id: u32, on: bool },
    Solo { id: u32, on: bool },
    /// What a track or the drums send it.
    Send { id: u32, strip: RackStrip, value: f64 },
}
impl SharedEdit {
    /// Mute and solo, like a track's, are not steps to undo.
    pub fn undoable(&self) -> bool {
        !matches!(self, Self::Mute { .. } | Self::Solo { .. })
    }
}

impl SongRacks {
    pub fn channel(&self, id: u32) -> Option<&SharedChannel> {
        self.shared.iter().find(|c| c.id == id)
    }
    pub fn channel_mut(&mut self, id: u32) -> Option<&mut SharedChannel> {
        self.shared.iter_mut().find(|c| c.id == id)
    }
    /// A shared channel is soloed.
    pub fn shared_solo(&self) -> bool {
        self.shared.iter().any(|c| c.solo)
    }
    /// The first "Shared N" no channel has.
    fn free_name(&self) -> String {
        (1..)
            .map(|n| format!("Shared {n}"))
            .find(|name| self.shared.iter().all(|c| c.name != *name))
            .expect("a free name")
    }
    /// Make `edit`; false (and nothing changed) when it changes nothing or
    /// names what is not there. `tracks`: the tracks in use.
    pub fn edit_shared(&mut self, edit: &SharedEdit, tracks: usize) -> bool {
        let clamp = |value: f64, (low, high): (f64, f64)| value.clamp(low, high);
        match *edit {
            SharedEdit::Add => {
                let id = self.shared.iter().map(|c| c.id).max().unwrap_or(0);
                let Some(id) = id.checked_add(1) else {
                    return false;
                };
                let name = self.free_name();
                self.shared.push(SharedChannel {
                    id,
                    name,
                    level: 0.0,
                    pan: 0.0,
                    low_cut: 0.0,
                    mute: false,
                    solo: false,
                    sends: BTreeMap::new(),
                    rack: None,
                });
                true
            }
            SharedEdit::Remove { id } => {
                let before = self.shared.len();
                self.shared.retain(|c| c.id != id);
                self.volume.remove(&RackStrip::Shared(id).volume_key());
                self.drop_shared_lanes(id);
                self.shared.len() != before
            }
            SharedEdit::Rename { id, ref name } => {
                let (Some(name), Some(c)) = (track_name(name), self.channel_mut(id)) else {
                    return false;
                };
                std::mem::replace(&mut c.name, name.clone()) != name
            }
            SharedEdit::Set { id, control, value } => {
                let Some(c) = self.channel_mut(id).filter(|_| value.is_finite()) else {
                    return false;
                };
                let (to, key) = match control {
                    SharedControl::Level => (&mut c.level, Key::Level),
                    SharedControl::Pan => (&mut c.pan, Key::Pan),
                    SharedControl::LowCut => (&mut c.low_cut, Key::LowCut),
                };
                let value = clamp(value, key.range());
                // Below its lowest corner the low cut is off.
                let value = if key == Key::LowCut && value < crate::mixer::LOW_CUT.0 { 0.0 } else { value };
                std::mem::replace(to, value) != value
            }
            SharedEdit::Mute { id, on } => self
                .channel_mut(id)
                .is_some_and(|c| std::mem::replace(&mut c.mute, on) != on),
            SharedEdit::Solo { id, on } => self
                .channel_mut(id)
                .is_some_and(|c| std::mem::replace(&mut c.solo, on) != on),
            SharedEdit::Send { id, strip, value } => {
                let key = strip.volume_key();
                let Some(c) = self
                    .channel_mut(id)
                    .filter(|_| value.is_finite() && SharedChannel::sender(&key, tracks))
                else {
                    return false;
                };
                let value = clamp(value, (0.0, 1.0));
                let was = if value > 0.0 { c.sends.insert(key, value) } else { c.sends.remove(&key) };
                was.unwrap_or(0.0) != value
            }
        }
    }
    /// Track `from` is copied to the empty track `to`: what it sends too.
    pub fn copy_sends(&mut self, from: usize, to: usize) {
        for c in &mut self.shared {
            if let Some(&v) = c.sends.get(&RackStrip::Track(from).volume_key()) {
                c.sends.insert(RackStrip::Track(to).volume_key(), v);
            }
        }
    }
    pub fn clear_sends(&mut self, track: usize) {
        for c in &mut self.shared {
            c.sends.remove(&RackStrip::Track(track).volume_key());
        }
    }
    /// Track `k` of `n` goes and the later ones move up one place.
    pub fn shift_sends(&mut self, k: usize, n: usize) {
        for c in &mut self.shared {
            shift_keys(&mut c.sends, k, n);
        }
    }
    /// Put the mutes and solos of `now` on the channels both have: undo
    /// leaves them as they are.
    pub fn keep_shared_mutes(&mut self, now: &Self) {
        for c in &mut self.shared {
            if let Some(kept) = now.channel(c.id) {
                (c.mute, c.solo) = (kept.mute, kept.solo);
            }
        }
    }
    /// Read the stored channels one by one: a damaged one is left out (and
    /// `false` answered), the rest stay.
    pub(super) fn read_shared(value: Option<&Value>, tracks: usize) -> (Vec<SharedChannel>, bool) {
        let mut out: Vec<SharedChannel> = Vec::new();
        let Some(value) = value.filter(|v| !v.is_null()) else {
            return (out, true);
        };
        let Some(list) = value.as_array() else {
            return (out, false);
        };
        for c in list {
            match SharedChannel::deserialize(c) {
                Ok(mut c) if c.valid(tracks) && out.iter().all(|o| o.id != c.id) => {
                    c.rack = c.rack.filter(|r| !r.units.is_empty());
                    c.sends.retain(|_, v| *v > 0.0);
                    out.push(c);
                }
                _ => {}
            }
        }
        let intact = out.len() == list.len();
        (out, intact)
    }
}
/// What is kept by track key moves up one place from `k` on, `k`'s own
/// gone, in a song of `n` tracks.
pub(crate) fn shift_keys<T>(map: &mut BTreeMap<String, T>, k: usize, n: usize) {
    for t in k..n {
        let key = RackStrip::Track(t).volume_key();
        map.remove(&key);
        if let Some(v) = map.remove(&RackStrip::Track(t + 1).volume_key()) {
            map.insert(key, v);
        }
    }
}

#[cfg(test)]
#[path = "shared_tests.rs"]
mod tests;
