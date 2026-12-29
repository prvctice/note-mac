//! A separate, bounded performance history for native Recall. Playback targets
//! only Recall's voices. Neither the armed track nor its automation is edited.
use super::{bus, voice, wheel_pitch, CustomNote, Host, Result};
use note_core::{
    loop_format::{MoveLane, WheelPoint, MAX_MOVE_LANES, MAX_MOVE_POINTS, MAX_WHEEL_POINTS},
    recall::Phrase,
};
use std::collections::VecDeque;

const CENTER: u16 = 8192;
const OWNER: bus::Owner = bus::Owner::Loop(None);
// Leave room for the initial position when converting to a saved layer.
const CAP: usize = MAX_WHEEL_POINTS - 1;

#[derive(Clone, Copy)]
struct Move {
    at: f64,
    before: u16,
    bend: u16,
    pad: Option<u8>,
}

/// A knob turned outside a recording pass: `track` by its identity.
#[derive(Clone)]
struct Turn {
    at: f64,
    track: u64,
    to: String,
    before: f64,
    value: f64,
}
const TURNS: usize = MAX_MOVE_POINTS / 4;

#[derive(Default)]
pub(super) struct Wheels {
    turns: VecDeque<Turn>,
    frozen_turns: Vec<Turn>,
    recent: VecDeque<Move>,
    frozen: Vec<Move>,
    // Beat positions at 60 bpm are elapsed seconds.
    playback: Vec<WheelPoint>,
    current: Option<WheelPoint>,
}

impl Wheels {
    fn record(&mut self, movement: Move) {
        if !movement.at.is_finite() {
            return;
        }
        while self.recent.len() >= CAP
            || self
                .recent
                .front()
                .is_some_and(|m| m.at < movement.at - 180.)
        {
            self.recent.pop_front();
        }
        self.recent.push_back(movement);
    }

    pub(super) fn freeze(&mut self) {
        self.frozen.clear();
        self.frozen.extend(self.recent.iter().copied());
        // Device timestamps may arrive out of order. Preserve simultaneous
        // messages in wire order so the last position wins.
        self.frozen.sort_by(|a, b| a.at.total_cmp(&b.at));
        self.frozen_turns.clear();
        self.frozen_turns.extend(self.turns.iter().cloned());
        self.frozen_turns.sort_by(|a, b| a.at.total_cmp(&b.at));
    }

    fn turn(&mut self, turn: Turn) {
        if !turn.at.is_finite() {
            return;
        }
        while self.turns.len() >= TURNS || self.turns.front().is_some_and(|t| t.at < turn.at - 180.)
        {
            self.turns.pop_front();
        }
        self.turns.push_back(turn);
    }

    /// The movement of track `track`'s controls during `phrase`, in beats
    /// from its start, as a kept part stores it.
    pub(super) fn moves(&self, phrase: &Phrase, tempo: f64, track: Option<u64>) -> Vec<MoveLane> {
        let end = phrase.origin + phrase.seconds;
        let beat = |at: f64| (at - phrase.origin).max(0.) * (tempo / 60.);
        let turns = self
            .frozen_turns
            .iter()
            .filter(|t| Some(t.track) == track && t.at < end);
        let mut lanes: Vec<MoveLane> = Vec::new();
        for turn in turns.clone().filter(|t| t.at >= phrase.origin) {
            if lanes.len() >= MAX_MOVE_LANES || lanes.iter().any(|l| l.to == turn.to) {
                continue;
            }
            // Where the control stood as the phrase began.
            let start = self
                .frozen_turns
                .iter()
                .rfind(|t| Some(t.track) == track && t.to == turn.to && t.at < phrase.origin)
                .map_or(turn.before, |t| t.value);
            let mut points = vec![[0., start]];
            for moved in turns
                .clone()
                .filter(|t| t.at >= phrase.origin && t.to == turn.to)
            {
                let at = beat(moved.at);
                let [last_at, last] = points[points.len() - 1];
                if moved.value == last {
                    continue;
                }
                // A knob that sat still moves on in a step, not a ramp.
                if at - last_at > 0.06 * tempo / 60. {
                    points.push([at, last]);
                }
                points.push([at, moved.value]);
            }
            if points.len() > 1 {
                lanes.push(MoveLane {
                    to: turn.to.clone(),
                    points,
                });
            }
        }
        lanes
    }

    pub(super) fn pad_between(&self, from: f64, to: f64) -> bool {
        let start = self.frozen.partition_point(|m| m.at < from);
        let end = self.frozen.partition_point(|m| m.at <= to);
        self.frozen[start..end].iter().any(|m| m.pad.is_some())
    }

    pub(super) fn clear(&mut self) {
        self.recent.clear();
        self.frozen.clear();
        self.turns.clear();
        self.frozen_turns.clear();
        self.playback.clear();
        self.current = None;
    }

    pub(super) fn points(&self, phrase: &Phrase, tempo: f64) -> Vec<WheelPoint> {
        // A held attack cut by the left handle restarts at zero. Fold the
        // moves since that attack into its opening position, in wire order.
        let start = self.frozen.partition_point(|m| m.at < phrase.chase_from);
        let end = self
            .frozen
            .partition_point(|m| m.at < phrase.origin + phrase.seconds);
        let moves = &self.frozen[start..end];
        let Some(first) = moves.first() else {
            return Vec::new();
        };
        // No CC1 override until the first movement: let this phrase's
        // original instrument and pad position supply its starting tone.
        let mut points = vec![WheelPoint {
            beat: 0.,
            bend: first.before,
            pad_y: None,
        }];
        for m in moves {
            let last = points.last_mut().unwrap();
            let pad_y = m.pad.or(last.pad_y);
            if (m.bend, pad_y) == (last.bend, last.pad_y) {
                continue;
            }
            let point = WheelPoint {
                beat: (m.at - phrase.origin).max(0.) * (tempo / 60.),
                bend: m.bend,
                pad_y,
            };
            if point.beat == last.beat {
                *last = point;
            } else {
                points.push(point);
            }
        }
        if points.len() == 1 && points[0].bend == CENTER && points[0].pad_y.is_none() {
            points.clear();
        }
        points
    }

    pub(super) fn begin(&mut self, phrase: &Phrase) {
        self.playback = self.points(phrase, 60.);
        self.current = None;
    }

    pub(super) fn pad(&self) -> Option<u8> {
        self.current.and_then(|p| p.pad_y)
    }

    fn bend(&self) -> u16 {
        self.current.map_or(CENTER, |p| p.bend)
    }
}

impl Host {
    // Filtered by the same MIDI channel and assignment policy as recording.
    // An ordinary recording pass owns its gestures exclusively.
    pub(super) fn capture_midi_wheel(&mut self, before: u16, bend: u16, pad: Option<(u8, u8)>) {
        if self.loop_in_pass() {
            self.record_wheel(before, bend, pad);
        } else if self.interactive && !self.stopped() {
            let at = self.strike_at().unwrap_or_else(|| self.now());
            self.recall.wheels.record(Move {
                at,
                before,
                bend,
                pad: pad.map(|(_, value)| value),
            });
        }
    }

    /// A knob turned while nothing records: Recall keeps it with the notes.
    pub(super) fn remember_turn(
        &mut self,
        at: f64,
        track: usize,
        to: &str,
        before: f64,
        value: f64,
    ) {
        if self.loop_in_pass() || !self.interactive || self.stopped() {
            return;
        }
        let Some(track) = self
            .looping
            .as_ref()
            .and_then(|l| l.publication.as_ref())
            .and_then(|p| p.track_ids.get(track).copied())
        else {
            return;
        };
        self.recall.wheels.turn(Turn {
            at,
            track,
            to: to.to_owned(),
            before,
            value,
        });
    }

    pub(super) fn apply_recall_bend(&mut self, midi: u8) -> Result<()> {
        let bend = self.recall.wheels.bend();
        if bend != CENTER {
            if let Some(id) = self.bus.voice_at(f64::from(midi), OWNER) {
                self.voice_command(id, voice::Command::PitchBend(wheel_pitch(bend)))?;
            }
        }
        Ok(())
    }

    pub(super) fn pump_recall_wheels(&mut self, now: f64) -> Result<()> {
        let Some(preview) = &self.recall.preview else {
            return Ok(());
        };
        let elapsed = now - preview.start;
        let wheels = &mut self.recall.wheels;
        // Chase once even after sleep, never flood the render queue with
        // every past controller event.
        let past = wheels
            .playback
            .partition_point(|p| p.beat <= elapsed + 1e-9);
        if past == 0 {
            return Ok(());
        }
        let next = wheels.playback[past - 1];
        let bend_changed = wheels.bend() != next.bend;
        let pad_changed = wheels.pad() != next.pad_y;
        wheels.current = Some(next);
        if !bend_changed && !pad_changed {
            return Ok(());
        }
        let held = preview.held;
        if bend_changed {
            // Mono legato can assign several keys to one voice.
            let mut sent = [0u32; 128];
            let mut count = 0;
            for (key, on) in held.into_iter().enumerate() {
                if !on {
                    continue;
                }
                if let Some(id) = self.bus.voice_at(key as f64, OWNER) {
                    if !sent[..count].contains(&id) {
                        self.voice_command(id, voice::Command::PitchBend(wheel_pitch(next.bend)))?;
                        sent[count] = id;
                        count += 1;
                    }
                }
            }
        }
        if pad_changed && held.contains(&true) {
            if let Some(review) = &self.recall.review {
                if let CustomNote::Playable(c) = self.custom_note(&review.choice) {
                    let controls = self.custom_controls(&c.id, &c.compiled, OWNER);
                    // Recall plays on the backing destination, separate from
                    // all six tracks. Never update the track-wide wheel state.
                    self.port
                        .commands
                        .live(c.slot, crate::render::TRACKS as usize, controls)
                        .map_err(|_| "Control queue full while playing Recall.".to_owned())?;
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        control::{Choice, MidiPlayer, RecallResult},
        render::{Renderer, BLOCK},
    };
    use note_core::recall::RecallAction as Action;

    #[test]
    fn only_the_selected_gestures_are_kept_even_while_the_player_keeps_playing() {
        let mut w = Wheels::default();
        let phrase = Phrase {
            origin: 3.,
            chase_from: 3.,
            seconds: 2.,
            at: 7.,
            notes: vec![],
        };
        let motion = |at, bend, pad| Move {
            at,
            before: CENTER,
            bend,
            pad,
        };
        w.record(motion(2., 0, Some(120)));
        w.record(motion(5., 16383, Some(0)));
        w.freeze();
        assert!(w.points(&phrase, 120.).is_empty());
        w.record(motion(4., 0, None));
        w.record(motion(3.5, 16383, None));
        w.record(motion(3.5, 16383, Some(60)));
        w.freeze();
        w.record(motion(3.75, 0, Some(99)));
        let p = w.points(&phrase, 120.);
        assert_eq!(p.len(), 3);
        assert_eq!((p[0].beat, p[0].bend, p[0].pad_y), (0., CENTER, None));
        assert_eq!((p[1].beat, p[1].bend, p[1].pad_y), (1., 16383, Some(60)));
        assert_eq!((p[2].beat, p[2].bend, p[2].pad_y), (2., 0, Some(60)));
        w.clear();
        assert!(w.points(&phrase, 120.).is_empty());
        w.freeze();
        assert!(w.points(&phrase, 120.).is_empty());
        for i in 0..CAP + 10 {
            w.record(motion(i as f64 / 1000., (i % 16384) as u16, None));
        }
        assert_eq!(w.recent.len(), CAP);
    }

    #[test]
    fn trimmed_held_note_starts_with_its_own_last_wheel_positions() {
        use note_core::recall::{Memory, Review};
        let mut notes = Memory::default();
        notes.event(true, 60, 0.75, 3., None);
        notes.event(false, 60, 0., 6., None);
        let mut review =
            Review::new(notes.freeze(6.), (), "Synth".into(), 1, None, 0, 120.).unwrap();
        review.trim(1., 2.).unwrap();
        let mut w = Wheels::default();
        let motion = |at, bend, pad| Move {
            at,
            before: CENTER,
            bend,
            pad,
        };
        w.record(motion(2.9, 0, Some(42))); // Before the retained note
        w.record(motion(3.2, 16383, None));
        w.record(motion(3.4, CENTER, None));
        w.freeze();
        assert!(w.points(&review.phrase, 120.).is_empty());
        w.record(motion(3.6, CENTER, Some(88)));
        w.record(motion(3.8, 12000, None));
        w.record(motion(4.5, CENTER, None));
        w.record(motion(5., 0, Some(21))); // At the right edge
        w.freeze();
        let points = w.points(&review.phrase, 120.);
        assert_eq!(points.len(), 2);
        assert_eq!(
            (points[0].beat, points[0].bend, points[0].pad_y),
            (0., 12000, Some(88))
        );
        assert_eq!(
            (points[1].beat, points[1].bend, points[1].pad_y),
            (1., CENTER, Some(88))
        );
    }

    fn run(h: &mut Host, r: &mut Renderer, blocks: usize) {
        for _ in 0..blocks {
            r.output(&mut [0f32; BLOCK * 2], 2, false);
            h.pump(h.now()).unwrap();
            assert!(h.port.shared.fault().is_none());
        }
    }

    #[test]
    fn preview_bends_its_own_note_and_leaves_player_and_song_controls_unchanged() {
        let (mut r, port) = Renderer::new(48000).unwrap();
        let mut h = Host::interactive(port, 48000, None).unwrap();
        let synth = "note-synth";
        h.put_instrument(synth, note_instrument::suite(synth).unwrap())
            .unwrap();
        run(&mut h, &mut r, 20);
        h.select_instrument(Choice::Custom(synth.into())).unwrap();
        run(&mut h, &mut r, 25);
        let mut m = MidiPlayer::default();
        m.set_minilab(true);
        m.packet(&mut h, &[0x90, 60, 90]).unwrap();
        run(&mut h, &mut r, 20);
        m.packet(&mut h, &[0xe0, 127, 127, 0xb0, 1, 111]).unwrap();
        run(&mut h, &mut r, 40);
        m.packet(&mut h, &[0xe0, 0, 64, 0xb0, 1, 30]).unwrap();
        run(&mut h, &mut r, 40);
        m.packet(&mut h, &[0x80, 60, 0]).unwrap();
        run(&mut h, &mut r, 5);
        let RecallResult::View(view) = h.recall(Action::Open).unwrap() else {
            panic!()
        };
        let token = view.token;
        let before = h.track_player_controls(h.armed_track()).unwrap();
        let revision = h.snapshot().looper.unwrap().revision;
        h.recall(Action::Listen { token }).unwrap();
        run(&mut h, &mut r, 8);
        h.positioned_on(60, 0.7, None, None).unwrap();
        let player = h.bus.voice_at(60., bus::Owner::Player).unwrap();
        let p_bend = h.voices.get(player).unwrap().state().pitch_bend;
        run(&mut h, &mut r, 25);
        let audition = h.bus.voice_at(60., OWNER).unwrap();
        assert_ne!(audition, player);
        assert_eq!(h.voices.get(audition).unwrap().state().pitch_bend, Some(2.));
        // The height wheel 111 reached from the instrument's own setting.
        assert_eq!(h.recall.wheels.pad(), Some(117));
        assert_eq!(h.voices.get(player).unwrap().state().pitch_bend, p_bend);
        assert!(h.wheels.iter().all(Option::is_none));
        run(&mut h, &mut r, 40);
        assert_eq!(h.voices.get(audition).unwrap().state().pitch_bend, Some(0.));
        assert_eq!(h.recall.wheels.pad(), Some(64));
        h.recall(Action::Stop { token }).unwrap();
        assert!(h.bus.voice_at(60., OWNER).is_none());
        assert_eq!(h.bus.voice_at(60., bus::Owner::Player), Some(player));
        assert_eq!(h.track_player_controls(h.armed_track()).unwrap(), before);
        assert_eq!(h.snapshot().looper.unwrap().revision, revision);
        h.player_off(60).unwrap();
        h.recall(Action::Keep { token }).unwrap();
        let song = h.snapshot().looper.unwrap();
        let layer = &song.document.as_ref().as_ref().unwrap().layers[0];
        assert_eq!(layer.notes.len(), 1);
        assert_eq!(
            layer
                .wheels
                .iter()
                .map(|p| (p.bend, p.pad_y))
                .collect::<Vec<_>>(),
            [(CENTER, None), (16383, Some(117)), (CENTER, Some(64))]
        );
    }
}
