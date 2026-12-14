//! Control-thread Recall. Only accepted Player presses/releases enter memory.
//! Review is immutable until dismissed. Its playback has its own owner, so
//! stopping it never releases the player's keys or a running track.
use super::{bus, Choice, Host, LoopSnapshot, Result};
use note_core::looper::{self, Command, Response};
use note_core::recall::{Memory, Phrase, Preview, RecallAction as Action, RecallView, Review};
use std::sync::Arc;

const OWNER: bus::Owner = bus::Owner::Loop(None);
const STALE: &str = "The song or sound changed. Open Recall again.";

#[derive(Default)]
pub(super) struct Recall {
    memory: Memory,
    serial: u32,
    review: Option<Review<Choice>>,
    preview: Option<Preview>,
}
pub enum RecallResult {
    View(RecallView),
    Midi(Arc<Phrase>, f64, String),
    Done,
}

fn destination(snapshot: &LoopSnapshot, choice: &Choice) -> Option<usize> {
    note_core::recall::destination(
        &snapshot.state, &snapshot.quantize, &snapshot.instrument_ids, choice.id(),
    )
}

impl Host {
    pub(super) fn remember_strike(&mut self, on: bool, midi: f64, velocity: f64, at: Option<f64>) {
        if !self.interactive || self.stopped() {
            return;
        }
        let time = at.unwrap_or_else(|| self.now());
        let beat = if on { self.playing_beat_at(time) } else { None };
        self.recall
            .memory
            .event(on, midi as u8, velocity, time, beat);
    }
    pub(super) fn interrupt_recall(&mut self, clear: bool) -> Result<()> {
        self.stop_recall()?;
        self.recall.review = None;
        if clear {
            self.recall.memory.clear()
        } else {
            self.recall.memory.release()
        }
        Ok(())
    }
    pub fn recall(&mut self, action: Action) -> Result<RecallResult> {
        if !self.interactive || self.stopped() {
            return Err("The music session is closed.".into());
        }
        if matches!(action, Action::Forget) {
            self.interrupt_recall(true)?;
            return Ok(RecallResult::Done);
        }
        if let Action::Open = action {
            if self.loop_in_pass() {
                return Err("Finish recording before opening Recall.".into());
            }
            self.stop_recall()?;
            self.recall.review = None;
            self.flush_sound_document()?;
            self.settle_selection()?;
            let snapshot = self
                .looping
                .as_ref()
                .and_then(|l| l.snapshot.as_ref())
                .ok_or("No open song.")?;
            let choice = self.selected_choice();
            let frozen = self.recall.memory.freeze(self.now());
            self.recall.serial = self.recall.serial.wrapping_add(1);
            let review = Review::new(
                frozen, choice.clone(), self.choice_name(&choice), self.recall.serial,
                destination(snapshot, &choice), snapshot.revision, snapshot.tempo,
            )?;
            let view = review.view.clone();
            self.recall.review = Some(review);
            return Ok(RecallResult::View(view));
        }
        let token = action.token().ok_or(STALE)?;
        if !self
            .recall
            .review
            .as_ref()
            .is_some_and(|r| r.view.token == token)
        {
            if matches!(action, Action::Close { .. } | Action::Stop { .. }) {
                return Ok(RecallResult::Done);
            }
            return Err(STALE.into());
        }
        self.stop_recall()?;
        if matches!(action, Action::Close { .. }) {
            self.recall.review = None;
            return Ok(RecallResult::Done);
        }
        if self.loop_in_pass() {
            return Err("Finish recording first.".into());
        }
        let review = self.recall.review.as_mut().unwrap();
        match action {
            Action::Stop { .. } => Ok(RecallResult::Done),
            Action::Select { range, .. } => {
                review.select(range)?;
                Ok(RecallResult::View(review.view.clone()))
            }
            Action::Midi { .. } => Ok(RecallResult::Midi(
                review.phrase.clone(),
                review.tempo,
                review.view.instrument.clone(),
            )),
            Action::Listen { .. } => {
                let review = self.recall.review.as_ref().unwrap();
                if !self.plays_choice(&review.choice) {
                    return Err(STALE.into());
                }
                self.recall.preview = Some(review.preview(self.now()));
                self.prepare_live_audition(1.)?;
                Ok(RecallResult::Done)
            }
            Action::Keep { .. } => {
                let track = review
                    .view
                    .track
                    .ok_or("No empty MIDI track. Save the phrase as MIDI instead.")?;
                let view = review.view.clone();
                let command = Command::KeepPhrase {
                    track,
                    region: review.region(),
                    at: view.at,
                    instrument: looper::InstrumentId::from(review.choice.id()),
                };
                self.flush_sound_document()?;
                let review = self.recall.review.as_ref().unwrap();
                let s = self
                    .looping
                    .as_ref()
                    .and_then(|l| l.snapshot.as_ref())
                    .ok_or(STALE)?;
                if s.revision != review.revision
                    || s.tempo != review.tempo
                    || !self.plays_choice(&review.choice)
                    || destination(s, &review.choice) != Some(track)
                {
                    return Err(STALE.into());
                }
                if !matches!(self.loop_command(command)?, Response::Indexes(Some(_))) {
                    return Err(
                        "This phrase does not fit. Try a shorter range or save MIDI.".into(),
                    );
                }
                self.recall.review = None;
                Ok(RecallResult::View(view))
            }
            _ => unreachable!(),
        }
    }
    pub(super) fn stop_recall(&mut self) -> Result<()> {
        if let Some(p) = self.recall.preview.take() {
            for (midi, on) in p.held.into_iter().enumerate() {
                if on {
                    self.bus_command(bus::Command::Off {
                        midi: midi as f64,
                        at: None,
                        owner: OWNER,
                    })?
                }
            }
        }
        Ok(())
    }
    pub(super) fn pump_recall(&mut self) -> Result<()> {
        if self.recall.preview.is_none() {
            return Ok(());
        }
        let now = self.now();
        if self
            .recall
            .review
            .as_ref()
            .is_none_or(|r| !self.plays_choice(&r.choice))
        {
            return self.stop_recall();
        }
        // Cap work per control turn, even after wake or a pathological burst.
        for _ in 0..64 {
            let p = self.recall.preview.as_mut().unwrap();
            let Some(&(at, on, midi, velocity)) = p.events.as_slice().first() else {
                return self.stop_recall();
            };
            if p.start + at > now {
                break;
            }
            p.events.next();
            if on && !self.voice_capacity_available() {
                return self.stop_recall();
            }
            self.recall.preview.as_mut().unwrap().held[midi as usize] = on;
            if on {
                self.bus_command(bus::Command::On(bus::Note {
                    midi: midi.into(),
                    velocity: velocity.into(),
                    owner: OWNER,
                    voice: None,
                    x: None,
                    y: None,
                }))?;
            } else {
                self.bus_command(bus::Command::Off {
                    midi: midi.into(),
                    at: None,
                    owner: OWNER,
                })?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::Renderer;

    fn rig() -> (Host, Renderer) {
        let (r, port) = Renderer::new(48000).unwrap();
        let mut h = Host::interactive(port, 48000, None).unwrap();
        h.set_count_in(0).unwrap();
        h.set_loop_tempo(120.).unwrap();
        (h, r)
    }
    fn step(h: &mut Host, r: &mut Renderer, blocks: usize) -> f32 {
        let mut block = [0f32; 512];
        let mut peak = 0f32;
        for _ in 0..blocks {
            r.output(&mut block, 2, true);
            h.pump(h.now()).unwrap();
            peak = block.iter().fold(peak, |peak, v| peak.max(v.abs()));
        }
        peak
    }
    fn play(h: &mut Host, r: &mut Renderer, n: u8) {
        h.positioned_on(n, 0.47, None, None).unwrap();
        step(h, r, 30);
        h.player_off(n).unwrap();
        step(h, r, 2);
    }
    fn open(h: &mut Host) -> RecallView {
        let RecallResult::View(view) = h.recall(Action::Open).unwrap() else {
            panic!()
        };
        view
    }
    #[test]
    fn recall_keep_undo_redo_reload() {
        let (mut h, mut r) = rig();
        assert!(h.recall(Action::Open).is_err());
        play(&mut h, &mut r, 60);
        play(&mut h, &mut r, 64);
        let v = open(&mut h);
        assert_eq!((v.count, v.track, v.at), (2, Some(0), 0.));
        let token = v.token;
        h.recall(Action::Keep { token }).unwrap();
        assert!(h.recall(Action::Keep { token }).is_err());
        let after = h.snapshot().looper.unwrap();
        let saved = after.document.as_ref().clone().unwrap();
        assert_eq!(saved.layers.len(), 1);
        let notes = &saved.layers[0].notes;
        assert_eq!(notes.len(), 2);
        assert!((notes[0].duration - 0.32).abs() < 0.001);
        assert!((notes[0].velocity - 0.47).abs() < 0.001);
        assert_eq!(notes[1].midi, 64.);
        assert!(after.can_undo);
        h.loop_command(Command::Undo).unwrap();
        assert_eq!(h.snapshot().looper.unwrap().notes.len(), 0);
        h.loop_command(Command::Redo).unwrap();
        assert_eq!(h.snapshot().looper.unwrap().notes.len(), 2);
        let next = open(&mut h);
        assert_eq!(next.track, Some(1));
        h.recall(Action::Keep { token: next.token }).unwrap();
        let second = h.snapshot().looper.unwrap();
        assert_eq!(second.notes.len(), 4);
        assert_eq!(second.instrument_ids[0], second.instrument_ids[1]);
        h.loop_command(Command::Undo).unwrap();
        assert_eq!(h.snapshot().looper.unwrap().notes.len(), 2);
        h.loop_command(Command::Load(saved, String::new())).unwrap();
        assert_eq!(h.snapshot().looper.unwrap().notes.len(), 2);
        assert!(h.recall(Action::Open).is_err());
    }
    #[test]
    fn recall_listen_is_audible_and_does_not_capture_itself() {
        let (mut h, mut r) = rig();
        play(&mut h, &mut r, 60);
        let v = open(&mut h);
        let token = v.token;
        let before = h.snapshot().looper.unwrap().revision;
        step(&mut h, &mut r, 500);
        h.recall(Action::Listen { token }).unwrap();
        assert!(step(&mut h, &mut r, 40) > 0.0001);
        assert!(h.recall.preview.is_none());
        assert_eq!(h.snapshot().looper.unwrap().revision, before);
        assert_eq!(open(&mut h).count, 1);
        assert!(h.recall(Action::Keep { token }).is_err());
        let token = open(&mut h).token;
        h.recall(Action::Listen { token }).unwrap();
        step(&mut h, &mut r, 3);
        h.player_on_normalized(60, 0.6).unwrap();
        h.recall(Action::Close { token }).unwrap();
        step(&mut h, &mut r, 16);
        h.player_off(60).unwrap();
        assert_eq!(open(&mut h).count, 2);
        assert!(open(&mut h).seconds > 0.07);
        h.recall(Action::Forget).unwrap();
        assert!(h.recall(Action::Open).is_err());
    }
    #[test]
    fn recall_anchors_to_live_playback_and_never_replaces_a_full_track() {
        let (mut h, mut r) = rig();
        play(&mut h, &mut r, 60);
        let token = open(&mut h).token;
        h.recall(Action::Keep { token }).unwrap();
        h.recall(Action::Forget).unwrap();
        h.loop_command(Command::Play).unwrap();
        step(&mut h, &mut r, 55);
        let Response::Number(at) = h.run_loop(Command::Query(looper::Query::Position)).unwrap()
        else {
            panic!()
        };
        assert!(at > 0.);
        play(&mut h, &mut r, 65);
        h.loop_command(Command::Stop(String::new())).unwrap();
        let v = open(&mut h);
        assert_eq!(v.count, 1);
        assert!((v.at - at).abs() < 1e-6, "{} vs {at}", v.at);
        for track in 1..note_core::config::TRACK_COUNT {
            let v = open(&mut h);
            assert_eq!(v.track, Some(track));
            h.recall(Action::Keep { token: v.token }).unwrap();
        }
        let full = open(&mut h);
        assert_eq!(full.track, None);
        let token = full.token;
        let before = h.snapshot().looper.unwrap().revision;
        assert!(h.recall(Action::Keep { token }).is_err());
        assert_eq!(h.snapshot().looper.unwrap().revision, before);
        assert!(matches!(
            h.recall(Action::Midi { token }),
            Ok(RecallResult::Midi(..))
        ));
        h.loop_command(Command::Clear).unwrap();
        assert!(h.recall(Action::Open).is_err());
    }
    #[test]
    fn recall_stale_selection_and_regular_recording() {
        let (mut h, mut r) = rig();
        play(&mut h, &mut r, 60);
        let token = open(&mut h).token;
        h.set_loop_tempo(95.).unwrap();
        assert!(h.recall(Action::Keep { token }).is_err());
        assert!(matches!(
            h.recall(Action::Midi { token }),
            Ok(RecallResult::Midi(_, 120., _))
        ));
        let token = open(&mut h).token;
        h.recall(Action::Listen { token }).unwrap();
        step(&mut h, &mut r, 3);
        h.loop_command(Command::Record).unwrap();
        assert!(h.recall.preview.is_none());
        play(&mut h, &mut r, 66);
        assert!(h.recall(Action::Open).is_err());
        h.loop_command(Command::Stop(String::new())).unwrap();
        assert_eq!(h.snapshot().looper.unwrap().notes.len(), 1);
        assert!(h.recall(Action::Keep { token }).is_err());
        let v = open(&mut h);
        assert_eq!(v.count, 1);
        assert_eq!(v.marks[0][2], 60.);
    }
}
