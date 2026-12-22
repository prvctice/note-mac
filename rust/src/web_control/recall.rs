//! Recall lives on the control side. The worklet only sends the same accepted
//! player edges used for recording, and sounds previews under a separate owner.
use super::{looper, Command, Op, Response, Result, WebControl};
use crate::recall::{destination, Memory, Preview, RecallAction as Action, Review};
use serde_json::{json, Value};

const STALE: &str = "The song or sound changed. Open Recall again.";

#[derive(Default)]
pub(super) struct Recall {
    pub(super) memory: Memory,
    serial: u32,
    review: Option<Review<String>>,
    preview: Option<Preview>,
}

impl WebControl {
    fn recall_track(&self) -> Option<usize> {
        destination(
            self.view.publication.as_ref()?,
            &self.view.quantize,
            &self.view.instruments,
            &self.selection,
        )
    }

    pub(super) fn interrupt_recall(&mut self, clear: bool) {
        self.stop_recall();
        self.recall.review = None;
        if clear {
            self.recall.memory.clear();
        } else {
            self.recall.memory.release();
        }
    }

    pub(super) fn recall(&mut self, action: Action, label: Option<&str>) -> Result<Value> {
        if matches!(action, Action::Forget) {
            self.interrupt_recall(true);
            return Ok(Value::Null);
        }
        if matches!(action, Action::Open) {
            if self.in_pass() {
                return Err("Finish recording before opening Recall.".into());
            }
            self.stop_recall();
            self.recall.review = None;
            self.recall.serial = self.recall.serial.wrapping_add(1);
            let review = Review::new(
                self.recall.memory.freeze(self.now),
                self.selection.clone(),
                label.unwrap_or(&self.selection).to_owned(),
                self.recall.serial,
                self.recall_track(),
                self.view.revision,
                self.tempo,
            )?;
            let view = json!(review.view);
            self.recall.review = Some(review);
            return Ok(view);
        }
        if self.recall.review.as_ref().map(|r| r.view.token) != action.token() {
            return match action {
                Action::Close { .. } | Action::Stop { .. } => Ok(Value::Null),
                _ => Err(STALE.into()),
            };
        }
        self.stop_recall();
        if matches!(action, Action::Close { .. }) {
            self.recall.review = None;
            return Ok(Value::Null);
        }
        if self.in_pass() {
            return Err("Finish recording first.".into());
        }
        let review = self.recall.review.as_mut().ok_or(STALE)?;
        match action {
            Action::Select { range, .. } => {
                review.select(range)?;
                Ok(json!(review.view))
            }
            Action::Trim { from, to, .. } => {
                review.trim(from, to)?;
                Ok(json!(review.view))
            }
            Action::Midi { .. } => {
                let bytes = review
                    .phrase
                    .midi(review.tempo, review.view.instrument.clone());
                Ok(json!({"file": "NOTE Recall.mid", "bytes": bytes}))
            }
            Action::Listen { .. } => {
                if review.choice != self.selection {
                    return Err(STALE.into());
                }
                self.recall.preview = Some(review.preview(self.now));
                self.pump_recall();
                Ok(Value::Null)
            }
            Action::Keep { .. } => {
                let track = review
                    .view
                    .track
                    .ok_or("No empty MIDI track. Save the phrase as MIDI instead.")?;
                if review.revision != self.view.revision
                    || review.tempo != self.tempo
                    || review.choice != self.selection
                {
                    return Err(STALE.into());
                }
                let command = Command::KeepPhrase {
                    region: review.region(),
                    track,
                    at: review.view.at,
                    instrument: looper::InstrumentId::from(review.choice.as_str()),
                };
                let view = json!(review.view);
                if self.recall_track() != Some(track) {
                    return Err(STALE.into());
                }
                if !matches!(self.loop_command(command)?, Response::Indexes(Some(_))) {
                    return Err(
                        "This phrase does not fit. Try a shorter range or save MIDI.".into(),
                    );
                }
                self.recall.review = None;
                Ok(view)
            }
            Action::Stop { .. } => Ok(Value::Null),
            _ => Err(STALE.into()),
        }
    }

    pub(super) fn stop_recall(&mut self) {
        if let Some(preview) = self.recall.preview.take() {
            for (midi, down) in preview.held.into_iter().enumerate() {
                if down {
                    self.ops.push(Op::RecallNote {
                        on: false,
                        midi: midi as u8,
                        velocity: 0.,
                    });
                }
            }
        }
    }

    pub(super) fn next_recall(&self) -> Option<f64> {
        let p = self.recall.preview.as_ref()?;
        Some(p.start + p.events.as_slice().first()?.0)
    }

    pub(super) fn pump_recall(&mut self) {
        let Some(p) = self.recall.preview.as_mut() else {
            return;
        };
        // Bounded work even after a background tab wakes up.
        for _ in 0..64 {
            let Some(&(at, on, midi, velocity)) = p.events.as_slice().first() else {
                break;
            };
            if p.start + at > self.now {
                return;
            }
            p.events.next();
            p.held[midi as usize] = on;
            self.ops.push(Op::RecallNote { on, midi, velocity });
        }
        if p.events.len() == 0 {
            self.stop_recall();
        }
    }
}
