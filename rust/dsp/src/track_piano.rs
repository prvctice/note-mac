//! Restraining two strikes of the same string is a dependency between slots.
//! Collect the connected voices before dispatch. Each component belongs to
//! one lane and replays key-up and fold operations in original sample order.
use super::{Sources, VoiceBlock};
use crate::{resonator_voice, InstrumentEngine, VoiceId};

pub(super) struct Coupling<const V: usize> {
    parent: [usize; V],
    pub member: [bool; V],
    /// Preserve the serial engine's global landing-event cap when enough
    /// simultaneous dampers could affect the cap across unrelated keys.
    pub serial_dampers: bool,
}
impl<const V: usize> Coupling<V> {
    pub fn read(engine: &InstrumentEngine<V>, end: u64) -> Self {
        let mut graph = Self {
            parent: std::array::from_fn(|i| i),
            member: [false; V],
            serial_dampers: false,
        };
        if engine.resonators.is_none() {
            return graph;
        }
        let mut sources = 0;
        let mut followers = 0;
        for (slot, item) in engine.voices.iter().enumerate() {
            let Some((_, v)) = item else { continue };
            let Some(s) = &v.resonator else { continue };
            if !v.life.finished()
                && (s.stopped_now
                    || s.landed_now
                    || (!s.stopped && v.modes[0].stop_frame < end)
                    || (!s.landed && s.follows == 0 && !engine.sustain && s.key_up < end))
            {
                sources += 1;
            }
            if s.follows == 0 {
                continue;
            }
            let Some(leader) = engine.voices.iter().position(|item| {
                item.as_ref()
                    .is_some_and(|(id, v)| id.0 == s.follows && v.resonator.is_some())
            }) else {
                continue;
            };
            if leader == slot {
                continue;
            }
            let a = graph.owner(slot);
            let b = graph.owner(leader);
            graph.parent[a] = b;
            graph.member[slot] = true;
            graph.member[leader] = true;
            followers += 1;
        }
        graph.serial_dampers =
            followers != 0 && sources != 0 && sources + followers > engine.landed.len();
        for slot in 0..V {
            graph.parent[slot] = graph.owner(slot);
        }
        graph
    }
    pub fn owner(&self, mut slot: usize) -> usize {
        while self.parent[slot] != slot {
            slot = self.parent[slot];
        }
        slot
    }
}

/// Render only voices sharing strings with another slot. Slots retain their
/// physical order, the order in which the serial renderer folds older strikes.
pub(super) fn render(voices: &mut [Option<VoiceBlock<'_>>], src: Sources<'_>, frames: usize) {
    for offset in 0..frames {
        let frame = src.start + offset as u64;
        let mut events = [(0usize, VoiceId(0), false); 16];
        let mut count = 0;
        for block in voices.iter_mut().flatten().filter(|b| b.coupled) {
            let voice = &mut *block.voice;
            let sample = voice.sample_resonator(
                block.resonator.as_deref_mut().unwrap(),
                frame,
                src.rate,
                src.sustain,
                src.render_end,
            );
            if sample.is_some() {
                if let Some(stop) = voice.resonator.as_mut().unwrap().take_landing() {
                    events[count] = (block.connection, block.id, stop);
                    count += 1;
                }
            }
            block.out[offset].sample = sample;
            block.out[offset].alive = !voice.life.finished();
            block.out[offset].error = None;
        }
        if count > 1 {
            events[..count].sort_unstable_by_key(|e| e.0);
        }
        for &(_, id, stop) in &events[..count] {
            for block in voices.iter_mut().flatten().filter(|b| b.coupled) {
                let s = block.voice.resonator.as_mut().unwrap();
                if s.follows == id.0 {
                    s.apply_damper(block.resonator.as_deref_mut().unwrap(), stop);
                }
            }
        }
        if !frame.is_multiple_of(resonator_voice::BEND_FRAMES) {
            continue;
        }
        for old in 0..voices.len() {
            let Some(b) = voices[old].as_ref().filter(|b| b.coupled) else {
                continue;
            };
            let s = b.voice.resonator.as_ref().unwrap();
            if s.follows == 0 || s.stopped || b.voice.life.finished() {
                continue;
            }
            let Some(new) = voices
                .iter()
                .position(|b| b.as_ref().is_some_and(|b| b.id.0 == s.follows && b.coupled))
            else {
                continue;
            };
            let Ok([old, new]) = voices.get_disjoint_mut([old, new]) else {
                continue;
            };
            let old = old.as_mut().unwrap();
            let new = new.as_mut().unwrap();
            if let Some(gain) = old.voice.fold_gain(new.voice, frame as f64 / src.rate) {
                if resonator_voice::Slot::absorb(
                    new.resonator.as_deref_mut().unwrap(),
                    old.resonator.as_deref_mut().unwrap(),
                    gain,
                ) {
                    old.voice.resonator.as_mut().unwrap().stopped = true;
                }
            }
        }
    }
}
