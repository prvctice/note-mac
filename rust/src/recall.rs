//! Volatile musical memory. No audio, song, clock timer or storage access.
//! At rest the window ends at the last release, including sustain. The
//! host appends only accepted player notes. Only an explicit Recall makes a copy.
use crate::looper;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::sync::Arc;

const CAP: usize = 8192;
const HISTORY_SECONDS: f64 = 180.;
const MIN_GATE: f64 = 0.02;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub enum RecallRange {
    ThreeMinutes,
    Minute,
    #[default]
    Fifteen,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum RecallAction {
    Open,
    Select { token: u32, range: RecallRange },
    Trim { token: u32, from: f64, to: f64 },
    Take { token: u32 },
    Listen { token: u32 },
    Stop { token: u32 },
    Keep { token: u32 },
    Midi { token: u32 },
    Close { token: u32 },
    Forget,
}

/// Only a small drawing and summary leave the control owner. The page
/// cannot substitute notes or a destination for the frozen performance.
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct RecallView {
    pub token: u32,
    pub range: RecallRange,
    pub instrument: String,
    pub count: usize,
    pub from: f64,
    pub to: f64,
    pub duration: f64,
    pub alternative: bool,
    pub mixed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub wait_seconds: Option<f64>,
    pub seconds: f64,
    pub track: Option<usize>,
    pub at: f64,
    pub marks: Vec<[f64; 3]>,
}

#[derive(Clone, Copy, Debug)]
pub struct Strike {
    pub start: f64,
    pub end: f64,
    // Song beat when playing along. A free performance has no anchor.
    pub beat: f64,
    pub velocity: f32,
    pub midi: u8,
    // Index into the host's bounded history of instrument and control states.
    pub sound: u16,
}

pub struct Memory {
    notes: VecDeque<Strike>,
    held: [Option<Strike>; 128],
}
impl Default for Memory {
    fn default() -> Self {
        Self {
            notes: VecDeque::with_capacity(CAP),
            held: [None; 128],
        }
    }
}
impl Memory {
    pub fn clear(&mut self) {
        self.notes.clear();
        self.release();
    }
    /// A recording pass owns its keys, including those already down.
    pub fn release(&mut self) {
        self.held.fill(None);
    }
    pub fn event(&mut self, on: bool, midi: u8, velocity: f64, at: f64, beat: Option<f64>) {
        self.event_with_sound(on, midi, velocity, at, beat, 0);
    }
    pub fn event_with_sound(
        &mut self,
        on: bool,
        midi: u8,
        velocity: f64,
        at: f64,
        beat: Option<f64>,
        sound: u16,
    ) {
        if midi > 127 || !at.is_finite() || !velocity.is_finite() {
            return;
        }
        let slot = &mut self.held[midi as usize];
        if let Some(mut n) = slot.take() {
            n.end = at.max(n.start + MIN_GATE);
            // The time limit is also enforced when reading, since stamped
            // events may arrive slightly out of order.
            while self.notes.len() >= CAP
                || self
                    .notes
                    .front()
                    .is_some_and(|old| old.end <= n.end - HISTORY_SECONDS)
            {
                self.notes.pop_front();
            }
            self.notes.push_back(n);
        }
        if on {
            *slot = Some(Strike {
                start: at,
                end: at,
                beat: beat.unwrap_or(-1.),
                midi,
                sound,
                velocity: velocity.clamp(0., 1.) as f32,
            });
        }
    }
    /// Drop extreme, uninterrupted holds before a retired sound slot can
    /// wrap to a different instrument. Completed notes roll out at CAP.
    pub fn retire_held(&mut self, sound: u16) {
        for slot in &mut self.held {
            if slot.is_some_and(|n| n.sound == sound) {
                *slot = None;
            }
        }
    }
    pub fn freeze(&self, now: f64) -> Vec<Strike> {
        let mut notes = self
            .notes
            .iter()
            .copied()
            .chain(self.held.iter().flatten().map(|n| Strike {
                end: now.max(n.start + MIN_GATE),
                ..*n
            }))
            .collect::<Vec<_>>();
        notes.sort_by(|a, b| a.start.total_cmp(&b.start));
        if notes.len() > CAP {
            notes.drain(..notes.len() - CAP);
        }
        notes
    }
}

pub struct Phrase {
    pub notes: Vec<Strike>,
    pub origin: f64,
    pub chase_from: f64,
    pub seconds: f64,
    pub at: f64,
}
impl Phrase {
    /// Keep the first onset's relation to the backing song. Inside the
    /// phrase time stays linear, even across a loop wrap or tempo change.
    pub fn select(frozen: &[Strike], range: RecallRange) -> Option<Self> {
        let end = frozen.iter().map(|n| n.end).reduce(f64::max)?;
        let edge = end
            - match range {
                RecallRange::ThreeMinutes => HISTORY_SECONDS,
                RecallRange::Minute => 60.,
                RecallRange::Fifteen => 15.,
            };
        let mut notes: Vec<_> = frozen.iter().filter(|n| n.end > edge).copied().collect();
        let head = notes.first()?;
        let chase_from = head.start;
        let origin = head.start.max(edge);
        let at = if head.start < edge {
            0.
        } else {
            head.beat.max(0.)
        };
        for n in &mut notes {
            n.start = (n.start - origin).max(0.);
            n.end = (n.end - origin).max(n.start + MIN_GATE);
        }
        let seconds = notes.iter().map(|n| n.end).fold(0., f64::max);
        Some(Self {
            notes,
            seconds,
            at,
            origin,
            chase_from,
        })
    }
    // Trim against the complete frozen range every time. Snap leading silence
    // to the first attack so the stored beat and preview cursor stay together.
    // A held note at the left edge restarts there. Never lengthen a short note.
    fn trimmed(&self, from: f64, to: f64, tempo: f64) -> Option<Self> {
        if !from.is_finite()
            || !to.is_finite()
            || from < 0.
            || to > self.seconds + 1e-8
            || to <= from
        {
            return None;
        }
        let mut notes: Vec<_> = self
            .notes
            .iter()
            .copied()
            .filter(|n| n.end.min(to) - n.start.max(from) >= MIN_GATE - 1e-9)
            .collect();
        let head = *notes.first()?;
        let offset = head.start.max(from);
        let at = if head.beat < 0. {
            0.
        } else {
            head.beat + (offset - head.start) * tempo / 60.
        };
        for note in &mut notes {
            note.start = (note.start - offset).max(0.);
            note.end = note.end.min(to) - offset;
        }
        let seconds = notes.iter().map(|n| n.end).reduce(f64::max)?;
        Some(Self {
            notes,
            seconds,
            at,
            origin: self.origin + offset,
            chase_from: if head.start == 0. {
                self.chase_from
            } else {
                self.origin + head.start
            },
        })
    }
    fn marks(&self) -> Vec<[f64; 3]> {
        self.notes
            .iter()
            .step_by(self.notes.len().div_ceil(512))
            .map(|n| [n.start, n.end, n.midi.into()])
            .collect()
    }
    pub fn midi(&self, tempo: f64, instrument: String) -> Vec<u8> {
        self.midi_with_wheels(tempo, instrument, &[])
    }
    pub fn midi_with_wheels(
        &self,
        tempo: f64,
        instrument: String,
        wheels: &[crate::loop_format::WheelPoint],
    ) -> Vec<u8> {
        use crate::session::{midi, MidiOptions, MidiTrack, TrackEvent};
        let rate = 48000.;
        let mut events: Vec<_> = self
            .notes
            .iter()
            .map(|n| TrackEvent::On {
                f: n.start * rate,
                midi: n.midi.into(),
                vel: (f64::from(n.velocity) * 127.).round().max(1.),
                end: Some(n.end * rate),
            })
            .collect();
        let mut previous = (8192, None);
        for point in wheels {
            let f = point.beat * 60. / tempo * rate;
            if point.bend != previous.0 {
                // Session MIDI expresses pitch in semitones, with 8191
                // steps for two semitones above centre.
                let bend = (f64::from(point.bend) - 8192.) * 2. / 8191.;
                events.push(TrackEvent::Bend { f, bend });
            }
            if let Some(y) = point.pad_y.filter(|_| point.pad_y != previous.1) {
                events.push(TrackEvent::Cc {
                    f,
                    cc: 1.,
                    value: y.into(),
                });
            }
            previous = (point.bend, point.pad_y);
        }
        // Do not leave the receiving instrument bent after the final release.
        let f = self.seconds * rate;
        if previous.0 != 8192 {
            events.push(TrackEvent::Bend { f, bend: 0. });
        }
        if previous.1.is_some_and(|y| y != 0) {
            events.push(TrackEvent::Cc {
                f,
                cc: 1.,
                value: 0.,
            });
        }
        midi(&MidiOptions {
            bpm: tempo,
            rate,
            end: self.seconds * rate,
            name: "NOTE Recall".into(),
            tracks: vec![MidiTrack {
                src: "player".into(),
                name: instrument,
                channel: 0.,
                events,
                instrument: None,
                program: None,
            }],
            ..Default::default()
        })
    }
}

impl RecallAction {
    pub fn token(self) -> Option<u32> {
        match self {
            Self::Close { token }
            | Self::Trim { token, .. }
            | Self::Take { token }
            | Self::Select { token, .. }
            | Self::Keep { token }
            | Self::Stop { token }
            | Self::Listen { token }
            | Self::Midi { token } => Some(token),
            Self::Forget | Self::Open => None,
        }
    }
}

/// Prefer the armed track, then a compatible empty track, then a new one.
/// A quantized destination would change the player's timing.
pub fn destination(
    state: &looper::Publication,
    quantize: &[f64; crate::config::TRACK_COUNT],
    instruments: &[Option<String>],
    instrument: &str,
) -> Option<usize> {
    let count = state.tracks_in_use.unwrap_or(state.tracks.len());
    let suitable = |t: usize| {
        let track = &state.tracks[t];
        !track.kind.is_audio()
            && !track.muted
            && track.layers == 0
            && quantize[t] == 0.
            && instruments
                .get(t)
                .is_some_and(|id| id.as_deref().is_none_or(|id| id == instrument))
    };
    std::iter::once(state.armed)
        .chain(0..count)
        .find(|&t| t < count && suitable(t))
        .or_else(|| (count < state.tracks.len()).then_some(count))
}
/// Review freezes the performance once. Each host keeps its own instrument
/// identity (a native choice or a web suite id) until the sheet closes.
pub struct Review<C> {
    frozen: Vec<Strike>,
    pub phrase: Arc<Phrase>,
    pub view: RecallView,
    pub revision: u64,
    pub tempo: f64,
    pub choice: C,
}

pub struct Preview {
    pub events: std::vec::IntoIter<(f64, bool, u8, f32)>,
    pub start: f64,
    pub held: [bool; 128],
}

impl<C> Review<C> {
    pub fn new(
        frozen: Vec<Strike>,
        choice: C,
        instrument: String,
        token: u32,
        track: Option<usize>,
        revision: u64,
        tempo: f64,
    ) -> Result<Self, String> {
        let range = RecallRange::default();
        let phrase =
            Phrase::select(&frozen, range).ok_or("Play a few notes first, then open Recall.")?;
        let view = RecallView {
            token,
            instrument,
            track,
            range,
            count: phrase.notes.len(),
            from: 0.,
            duration: phrase.seconds,
            to: phrase.seconds,
            wait_seconds: None,
            alternative: false,
            mixed: false,
            at: phrase.at,
            seconds: phrase.seconds,
            marks: phrase.marks(),
        };
        Ok(Self {
            frozen,
            choice,
            phrase: Arc::new(phrase),
            view,
            revision,
            tempo,
        })
    }

    pub fn preview(&self, start: f64) -> Preview {
        let mut events = Vec::with_capacity(self.phrase.notes.len() * 2);
        for n in &self.phrase.notes {
            events.push((n.start, true, n.midi, n.velocity));
            events.push((n.end, false, n.midi, 0.));
        }
        // Releasing before pressing at equal times preserves retriggers.
        events.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        Preview {
            events: events.into_iter(),
            start,
            held: [false; 128],
        }
    }

    pub fn select(&mut self, range: RecallRange) -> Result<(), String> {
        let phrase = Phrase::select(&self.frozen, range).ok_or("Play a few notes first.")?;
        self.view.range = range;
        self.view.from = 0.;
        self.view.duration = phrase.seconds;
        self.view.to = phrase.seconds;
        self.view.count = phrase.notes.len();
        self.view.seconds = phrase.seconds;
        self.view.at = phrase.at;
        self.view.marks = phrase.marks();
        self.phrase = Arc::new(phrase);
        Ok(())
    }
    pub fn trim(&mut self, from: f64, to: f64) -> Result<(), String> {
        let full =
            Phrase::select(&self.frozen, self.view.range).ok_or("Play a few notes first.")?;
        let phrase = full
            .trimmed(from, to, self.tempo)
            .ok_or("Include at least one note in the selection.")?;
        self.view.from = (phrase.origin - full.origin).max(0.);
        self.view.to = (self.view.from + phrase.seconds).min(full.seconds);
        self.view.count = phrase.notes.len();
        self.view.seconds = phrase.seconds;
        self.view.at = phrase.at;
        self.phrase = Arc::new(phrase);
        Ok(())
    }
    pub fn region(&self) -> looper::ClipRegion {
        let beats = self.tempo / 60.;
        let notes = self
            .phrase
            .notes
            .iter()
            .map(|n| looper::RegionClipNote {
                beat: n.start * beats,
                duration: ((n.end - n.start) * beats).max(0.02),
                midi: n.midi.into(),
                velocity: n.velocity.into(),
                raw: None,
            })
            .collect::<Vec<_>>();
        let end = notes.iter().map(|n| n.beat + n.duration).fold(0., f64::max);
        looper::ClipRegion {
            track: 0,
            start: 0.,
            end,
            notes,
            audio: None,
            loop_end: None,
            group: None,
            take: None,
            active: None,
            wheels: vec![],
            moves: vec![],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn trim_preserves_the_original_song_anchor_and_can_be_widened() {
        let mut m = Memory::default();
        for (note, start, beat) in [(60, 10., 7.), (64, 11., 1.), (62, 13., 5.)] {
            m.event_with_sound(true, note, 0.61, start, Some(beat), 13);
            m.event(false, note, 0., start + 0.5, None);
        }
        let mut r = Review::new(m.freeze(14.), (), "Reed".into(), 7, Some(0), 1, 120.).unwrap();
        r.trim(0.8, 1.25).unwrap();
        assert_eq!(
            (r.view.at, r.view.from, r.view.to, r.view.count),
            (1., 1., 1.25, 1)
        );
        assert_eq!(
            (
                r.view.marks.len(),
                r.phrase.notes[0].midi,
                r.phrase.notes[0].sound
            ),
            (3, 64, 13)
        );
        for (a, b) in [(f64::NAN, 2.), (-1., 1.), (0., 9.), (2., 2.), (2., 2.5)] {
            assert!(r.trim(a, b).is_err());
            assert_eq!(r.view.from, 1.);
        }
        r.trim(1.25, 3.5).unwrap();
        assert_eq!((r.view.at, r.view.count), (1.5, 2));
        r.trim(0., r.view.duration).unwrap();
        assert_eq!((r.view.at, r.view.count), (7., 3));
    }
    #[test]
    fn midi_export_retains_pitch_modulation_and_centres_the_receiver() {
        let mut m = Memory::default();
        m.event(true, 61, 0.73, 1., None);
        m.event(false, 61, 0., 2., None);
        let p = Phrase::select(&m.freeze(2.), RecallRange::Fifteen).unwrap();
        let data = p.midi_with_wheels(
            120.,
            "Reed".into(),
            &[
                crate::loop_format::WheelPoint {
                    beat: 0.1,
                    bend: 0,
                    pad_y: Some(94),
                },
                crate::loop_format::WheelPoint {
                    beat: 1.,
                    bend: 16383,
                    pad_y: None,
                },
            ],
        );
        for msg in [[0xe0, 0, 0], [0xb0, 1, 94], [0xe0, 127, 127], [0xe0, 0, 64]] {
            assert!(data.windows(3).any(|v| v == msg), "{msg:?}");
        }
    }
    #[test]
    fn bounded_for_hours_and_for_bursts() {
        let mut m = Memory::default();
        assert_eq!(std::mem::size_of::<Strike>(), 32);
        let allocated = m.notes.capacity();
        for i in 0..(8 * 3600 * 12) {
            let t = i as f64 / 12.;
            m.event(true, 60, 0.7, t, None);
            m.event(false, 60, 0., t + 0.04, None);
        }
        assert_eq!(m.freeze(1e6).len(), 2160);
        for i in 0..10000 {
            m.event(true, 62, 0.5, 30000. + i as f64 / 500., None);
        }
        assert_eq!(m.notes.capacity(), allocated);
        assert_eq!(m.freeze(30020.).len(), CAP);
    }
    #[test]
    fn three_windows_share_one_frozen_performance_across_pauses() {
        let mut memory = Memory::default();
        for (i, at) in [0., 1., 121., 168., 180.].into_iter().enumerate() {
            memory.event(true, 60 + i as u8, 0.7, at, None);
            memory.event(false, 60 + i as u8, 0., at + 0.5, None);
        }
        let mut review =
            Review::new(memory.freeze(500.), (), "Keys".into(), 1, Some(0), 0, 120.).unwrap();
        assert_eq!(review.view.count, 2);
        review.select(RecallRange::Minute).unwrap();
        assert_eq!(review.view.count, 3);
        review.select(RecallRange::ThreeMinutes).unwrap();
        assert_eq!(review.view.count, 4);
        assert_eq!(review.region().end, 359.);
        assert_eq!(review.preview(0.).events.len(), 8);
    }

    #[test]
    fn pause_chord_tails_range_boundaries_and_a_held_key() {
        let mut m = Memory::default();
        for (k, a, b) in [(53, 0., 4.), (60, 1., 1.5), (66, 5., 6.), (61, 19., 20.)] {
            m.event(true, k, 0.6, a, Some(a * 2.));
            m.event(false, k, 0., b, None);
        }
        let frozen = m.freeze(900.);
        let recent = Phrase::select(&frozen, RecallRange::Fifteen).unwrap();
        assert_eq!((recent.notes.len(), recent.seconds), (2, 15.));
        assert_eq!(
            Phrase::select(&frozen, RecallRange::Minute)
                .unwrap()
                .notes
                .len(),
            4
        );
        m.event(true, 70, 0.8, 50., None);
        let held = Phrase::select(&m.freeze(51.), RecallRange::Fifteen).unwrap();
        assert_eq!(held.seconds, 1.);
        let bytes = held.midi(120., "Piano".into());
        assert!(bytes.starts_with(b"MThd"));
        // 1 s at 120 bpm and 960 PPQ = 1920 ticks (VLQ 8f 00).
        assert!(bytes
            .windows(8)
            .any(|w| w == [0x90, 70, 102, 0x8f, 0, 0x80, 70, 0]));
        m.clear();
        assert!(m.freeze(80.).is_empty());
        assert_eq!(frozen.len(), 4);
    }
}
