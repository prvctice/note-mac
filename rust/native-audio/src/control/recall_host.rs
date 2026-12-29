//! Control-thread Recall. Only accepted Player presses/releases enter memory.
//! Review is immutable until dismissed. Its playback has its own owner, so
//! stopping it never releases the player's keys or a running track.
use super::custom_host::CustomNote;
use super::{bus, Choice, Host, LoopSnapshot, Result};
use note_core::loop_format::TrackControls;
use note_core::looper::{self, Command, Response};
use note_core::recall::{
    Memory, Phrase, Preview, RecallAction as Action, RecallView, Review, Strike,
};
use std::collections::VecDeque;
use std::sync::Arc;

#[derive(Clone, PartialEq)]
struct Touch {
    choice: Choice,
    controls: Option<TrackControls>,
    // The identity of the track it was played on (its place may change).
    track: Option<u64>,
}

// Adjacent presses share one snapshot. Even a continuous stream of knob
// changes has a fixed limit. A retired stamp can never name a newer patch.
#[derive(Default)]
struct Sounds {
    serial: u16,
    stamps: VecDeque<(u16, Touch)>,
}
impl Sounds {
    fn lookup(&self, id: u16) -> Option<&Touch> {
        let back = self.serial.wrapping_sub(id) as usize;
        self.stamps
            .get(self.stamps.len().checked_sub(back + 1)?)
            .map(|v| &v.1)
    }
    fn push(
        &mut self,
        choice: Choice,
        controls: Option<&TrackControls>,
        track: Option<u64>,
        memory: &mut Memory,
    ) -> u16 {
        if self.stamps.len() >= 8192 {
            if let Some((id, _)) = self.stamps.pop_front() {
                memory.retire_held(id);
            }
        }
        let controls = controls.filter(|c| c.instrument == choice.id()).cloned();
        self.serial = self.serial.wrapping_add(1);
        self.stamps.push_back((
            self.serial,
            Touch {
                choice,
                controls,
                track,
            },
        ));
        self.serial
    }
}

const OWNER: bus::Owner = bus::Owner::Loop(None);
const STALE: &str = "The song or sound changed. Open Recall again.";

#[derive(Default)]
pub(super) struct Recall {
    memory: Memory,
    serial: u32,
    pub(super) review: Option<Review<Choice>>,
    pub(super) preview: Option<Preview>,
    pub(super) wheels: super::recall_wheels::Wheels,
    sounds: Sounds,
    frozen: std::collections::BTreeMap<u16, Touch>,
    controls: Option<TrackControls>,
    track: Option<u64>,
}
pub enum RecallResult {
    View(RecallView),
    Midi(
        Arc<Phrase>,
        f64,
        String,
        Vec<note_core::loop_format::WheelPoint>,
    ),
    Done,
}

fn start_pad(controls: Option<TrackControls>, y: Option<f64>) -> Option<TrackControls> {
    let mut c = controls?;
    match y {
        Some(y) => c.values.insert("pad_y".into(), y),
        None => c.values.remove("pad_y"),
    };
    (!c.values.is_empty()).then_some(c)
}

fn destination(snapshot: &LoopSnapshot, choice: &Choice) -> Option<usize> {
    note_core::recall::destination(
        &snapshot.state,
        &snapshot.quantize,
        &snapshot.instrument_ids,
        choice.id(),
    )
}

impl Host {
    pub(super) fn remember_strike(&mut self, on: bool, midi: f64, velocity: f64, at: Option<f64>) {
        if !self.interactive || self.stopped() {
            return;
        }
        let time = at.unwrap_or_else(|| self.now());
        let beat = if on { self.playing_beat_at(time) } else { None };
        let tag = if on {
            let armed = self.armed_track();
            let track = self
                .looping
                .as_ref()
                .and_then(|l| l.publication.as_ref())
                .and_then(|p| p.track_ids.get(armed).copied());
            let controls = self.sound_fields.track_controls(armed);
            let existing = self.recall.sounds.stamps.back().map(|(_, t)| t);
            if existing.is_some_and(|v| {
                self.plays_choice(&v.choice)
                    && v.track == track
                    && v.controls.as_ref() == controls.filter(|c| c.instrument == v.choice.id())
            }) {
                self.recall.sounds.serial
            } else {
                let chosen = self.selected_choice();
                self.recall
                    .sounds
                    .push(chosen, controls, track, &mut self.recall.memory)
            }
        } else {
            0
        };
        self.recall
            .memory
            .event_with_sound(on, midi as u8, velocity, time, beat, tag);
    }
    pub(super) fn interrupt_recall(&mut self, clear: bool) -> Result<()> {
        self.stop_recall()?;
        self.recall.review = None;
        self.recall.frozen.clear();
        self.recall.controls = None;
        if clear {
            self.recall.sounds = Sounds::default();
            self.recall.wheels.clear();
            self.recall.memory.clear()
        } else {
            self.recall.memory.release()
        }
        Ok(())
    }
    fn describe_recall(&mut self, recent: bool) -> Result<RecallResult> {
        let r = self.recall.review.as_mut().ok_or(STALE)?;
        let stamps = &self.recall.frozen;
        let wheels = &self.recall.wheels;
        let touch = |note: &Strike| stamps.get(&note.sound).ok_or(STALE);
        // One instrument is one phrase, as it is for Record: its knobs, pad
        // and wheels may move between the notes.
        let changes = |phrase: &Phrase| {
            let mut last = None;
            for pair in phrase.notes.windows(2) {
                if touch(&pair[0])?.choice != touch(&pair[1])?.choice {
                    last = Some(pair[1].start);
                }
            }
            Ok::<_, String>(last)
        };
        // Earlier instruments remain visible in the same score for trimming.
        if recent {
            if let Some(start) = changes(&r.phrase)? {
                r.trim(start, r.view.duration)?;
            }
        }
        let mixed = changes(&r.phrase)?.is_some();
        let (first, last) = (&r.phrase.notes[0], r.phrase.notes.last().ok_or(STALE)?);
        let choice = touch(first)?.choice.clone();
        // The phrase keeps the sound of its last strike. Knob movement inside
        // it was never captured and is not replayed.
        let mut controls = touch(last)?.controls.clone();
        let track = touch(last)?.track;
        if wheels.pad_between(r.phrase.origin + first.start, r.phrase.origin + last.start) {
            // The mod wheel's path is kept with the phrase and replays from
            // here, so the pad starts at the height the first note had.
            let start = touch(first)?.controls.as_ref();
            controls = start_pad(controls, start.and_then(|c| c.values.get("pad_y").copied()));
        }
        let snap = self
            .looping
            .as_ref()
            .and_then(|l| l.snapshot.as_ref())
            .ok_or(STALE)?;
        // A left trim can shift a held pickup across the loop seam.
        let cycle = snap.state.cycle;
        let first_beat = r.phrase.notes[0].beat;
        if snap.state.r#loop
            && cycle.end > cycle.start
            && first_beat >= cycle.start
            && first_beat < cycle.end
            && r.view.at >= cycle.end
        {
            r.view.at = cycle.start + (r.view.at - cycle.start).rem_euclid(cycle.end - cycle.start);
        }
        let mut target = destination(snap, &choice);
        let mut alternative = false;
        if !mixed && target.is_none() {
            if let Some(doc) = snap.document.as_ref().as_ref() {
                let id = looper::InstrumentId::from(choice.id());
                if r.view.at + r.region().end <= doc.length {
                    target = std::iter::once(snap.state.armed)
                        .chain(0..snap.state.tracks.len())
                        .find(|&track| doc.can_keep_alternative(track, &id, controls.as_ref()));
                    alternative = target.is_some();
                }
            }
        }
        let label = if mixed {
            "Multiple sounds".to_string()
        } else {
            self.choice_name(&choice)
        };
        let r = self.recall.review.as_mut().unwrap();
        r.choice = choice;
        r.view.instrument = label;
        r.view.track = if mixed { None } else { target };
        r.view.alternative = alternative;
        self.recall.controls = controls;
        self.recall.track = track;
        r.view.mixed = mixed;
        let view = r.view.clone();
        Ok(RecallResult::View(view))
    }
    pub(super) fn recall_controls(&self) -> Option<Option<&TrackControls>> {
        self.recall
            .preview
            .as_ref()
            .map(|_| self.recall.controls.as_ref())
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
            let mut frozen = self.recall.memory.freeze(self.now());
            frozen.retain(|n| self.recall.sounds.lookup(n.sound).is_some());
            self.recall.wheels.freeze();
            self.recall.frozen.clear();
            for n in &frozen {
                if let Some(s) = self.recall.sounds.lookup(n.sound) {
                    self.recall
                        .frozen
                        .entry(n.sound)
                        .or_insert_with(|| s.clone());
                }
            }
            self.recall.serial = self.recall.serial.wrapping_add(1);
            let review = Review::new(
                frozen,
                choice.clone(),
                self.choice_name(&choice),
                self.recall.serial,
                destination(snapshot, &choice),
                snapshot.revision,
                snapshot.tempo,
            )?;
            self.recall.review = Some(review);
            return self.describe_recall(true);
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
            self.recall.frozen.clear();
            self.recall.controls = None;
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
                self.describe_recall(false)
            }
            Action::Trim { from, to, .. } => {
                review.trim(from, to)?;
                self.describe_recall(false)
            }
            Action::Midi { .. } => Ok(RecallResult::Midi(
                review.phrase.clone(),
                review.tempo,
                review.view.instrument.clone(),
                self.recall.wheels.points(&review.phrase, review.tempo),
            )),
            Action::Listen { .. } => {
                if review.view.mixed {
                    return Err("Select a passage played on one instrument.".into());
                }
                let choice = review.choice.clone();
                if let Choice::Custom(id) = &choice {
                    self.pin_instrument(id)?;
                    if !matches!(
                        self.custom_note(&choice),
                        CustomNote::Playable(_) | CustomNote::Previous(_)
                    ) {
                        return Err(
                            "This instrument is still loading or unavailable. Try Listen again."
                                .into(),
                        );
                    }
                }
                self.prepare_live_audition(1.)?;
                let now = self.now();
                let review = self.recall.review.as_ref().ok_or(STALE)?;
                let mut view = review.view.clone();
                // A phrase played to the backing enters at its original beat
                // on the next lap. Free playing always starts immediately.
                let mut delay = 0.;
                if review.phrase.notes[0].beat >= 0. {
                    if let (Some(beat), Some(s)) = (
                        self.playing_beat_at(now),
                        self.looping.as_ref().and_then(|l| l.snapshot.as_ref()),
                    ) {
                        let c = s.state.cycle;
                        let at = view.at;
                        if c.end > c.start
                            && at >= c.start
                            && at < c.end
                            && s.tempo == review.tempo
                            && (at >= beat || s.state.r#loop)
                        {
                            let advance = if beat <= at {
                                at - beat
                            } else {
                                c.end - beat + at - c.start
                            };
                            if advance > 0. {
                                delay = advance * 60. / review.tempo;
                            }
                        }
                    }
                }
                self.recall.wheels.begin(&review.phrase);
                self.recall.preview = Some(review.preview(now + delay));
                view.wait_seconds = Some(delay);
                Ok(RecallResult::View(view))
            }
            Action::Keep { .. } | Action::Take { .. } => {
                if review.view.mixed
                    || review.view.alternative != matches!(action, Action::Take { .. })
                {
                    return Err(STALE.into());
                }
                let view = review.view.clone();
                let track = view
                    .track
                    .ok_or("No compatible MIDI track. Save the phrase as MIDI instead.")?;
                let choice = review.choice.clone();
                if matches!(&choice,Choice::Custom(id) if !self.installed(id)) {
                    return Err(
                        "This instrument is no longer installed. Save the phrase as MIDI instead."
                            .into(),
                    );
                }
                let review = self.recall.review.as_ref().ok_or(STALE)?;
                let source = self.looping.as_ref().and_then(|l| {
                    let ids = &l.publication.as_ref()?.track_ids;
                    ids.iter().position(|id| Some(*id) == self.recall.track)
                });
                let command = Command::KeepPerformance {
                    source,
                    track,
                    region: review.region(),
                    at: view.at,
                    instrument: looper::InstrumentId::from(review.choice.id()),
                    controls: self.recall.controls.clone(),
                    wheels: self.recall.wheels.points(&review.phrase, review.tempo),
                    moves: self.recall.wheels.moves(
                        &review.phrase,
                        review.tempo,
                        self.recall.track,
                    ),
                    alternative: view.alternative,
                };
                self.flush_sound_document()?;
                let review = self.recall.review.as_ref().ok_or(STALE)?;
                let s = self
                    .looping
                    .as_ref()
                    .and_then(|l| l.snapshot.as_ref())
                    .ok_or(STALE)?;
                if s.revision != review.revision
                    || s.tempo != review.tempo
                    || (!view.alternative && destination(s, &review.choice) != Some(track))
                {
                    return Err(STALE.into());
                }
                if !matches!(self.loop_command(command)?, Response::Indexes(Some(_))) {
                    return Err(
                        "This phrase does not fit. Try a shorter range or save MIDI.".into(),
                    );
                }
                self.recall.review = None;
                self.recall.frozen.clear();
                self.recall.controls = None;
                Ok(RecallResult::View(view))
            }
            _ => unreachable!(),
        }
    }
    pub(super) fn stop_recall(&mut self) -> Result<()> {
        if let Some(p) = self.recall.preview.as_ref() {
            let held = p.held;
            for (midi, on) in held.into_iter().enumerate() {
                if on {
                    self.bus_command(bus::Command::Off {
                        midi: midi as f64,
                        at: None,
                        owner: OWNER,
                    })?
                }
            }
        }
        self.recall.preview = None;
        Ok(())
    }
    pub(super) fn pump_recall(&mut self) -> Result<()> {
        if self.recall.preview.is_none() {
            return Ok(());
        }
        let now = self.now();
        if self.recall.review.is_none() {
            return self.stop_recall();
        }
        if self.recall.preview.as_ref().is_some_and(|p| now < p.start) {
            return Ok(());
        }
        self.pump_recall_wheels(now)?;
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
                self.apply_recall_bend(midi)?;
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
        assert!(full.alternative);
        let target = full.track.unwrap();
        let token = full.token;
        let before = h.snapshot().looper.unwrap().revision;
        assert!(h.recall(Action::Keep { token }).is_err());
        assert_eq!(h.snapshot().looper.unwrap().revision, before);
        assert!(matches!(
            h.recall(Action::Midi { token }),
            Ok(RecallResult::Midi(..))
        ));
        h.recall(Action::Take { token }).unwrap();
        let kept = h.snapshot().looper.unwrap();
        assert_eq!(kept.takes[target][0].takes.len(), 2);
        assert_eq!(
            kept.takes[target][0]
                .takes
                .iter()
                .filter(|take| take.active)
                .count(),
            1
        );
        h.loop_command(Command::Undo).unwrap();
        assert!(h.snapshot().looper.unwrap().takes[target].is_empty());
        h.loop_command(Command::Clear).unwrap();
        assert!(h.recall(Action::Open).is_err());
    }
    #[test]
    fn recall_remembers_the_sound_before_a_switch_and_keeps_trimmed_notes() {
        use crate::control::Instrument;
        let (mut h, mut r) = rig();
        let original = h.selected_choice();
        play(&mut h, &mut r, 60);
        let next = if original == Choice::Builtin(Instrument::Wurlitzer) {
            Instrument::Glass
        } else {
            Instrument::Wurlitzer
        };
        h.select_instrument(next).unwrap();
        step(&mut h, &mut r, 20);
        let next = h.selected_choice();
        assert_ne!(original, next);
        let v = open(&mut h);
        assert_eq!(v.instrument, h.choice_name(&original));
        let token = v.token;
        h.recall(Action::Listen { token }).unwrap();
        step(&mut h, &mut r, 3);
        assert_eq!(h.instrument_for(OWNER).unwrap(), original);
        assert_eq!(h.selected_choice(), next);
        h.recall(Action::Stop { token }).unwrap();
        assert_eq!(h.selected_choice(), next);
        h.recall(Action::Close { token }).unwrap();
        play(&mut h, &mut r, 64);
        let v = open(&mut h);
        assert_eq!(v.instrument, h.choice_name(&next));
        assert_eq!(v.count, 1);
        assert_eq!(v.marks.len(), 2);
        let token = v.token;
        let RecallResult::View(first) = h
            .recall(Action::Trim {
                token,
                from: 0.,
                to: 0.1,
            })
            .unwrap()
        else {
            panic!()
        };
        assert_eq!(first.instrument, h.choice_name(&original));
        assert_eq!(first.count, 1);
        let track = first.track.unwrap();
        h.recall(Action::Keep { token }).unwrap();
        let after = h.snapshot().looper.unwrap();
        assert_eq!(after.instrument_ids[track].as_deref(), Some(original.id()));
        let layer = &after.document.as_ref().as_ref().unwrap().layers[0];
        assert_eq!(layer.notes[0].midi, 60.);
        assert!((layer.notes[0].duration - 0.2).abs() < 0.001);
    }
    #[test]
    fn moving_a_knob_keeps_one_phrase_with_the_sound_of_its_last_strike() {
        let (mut h, mut r) = reed_rig();
        for (pitch, x) in [(52, 0.2), (59, 0.84)] {
            h.set_track_controls(0, &[("pad_x".to_string(), x)])
                .unwrap();
            play(&mut h, &mut r, pitch);
        }
        let v = open(&mut h);
        assert_eq!((v.count, v.mixed, v.track), (2, false, Some(0)));
        assert_eq!(h.recall.controls.as_ref().unwrap().values["pad_x"], 0.84);
        let token = v.token;
        h.recall(Action::Trim {
            token,
            from: 0.,
            to: 0.12,
        })
        .unwrap();
        assert_eq!(h.recall.controls.as_ref().unwrap().values["pad_x"], 0.2);
        h.recall(Action::Keep { token }).unwrap();
        let state = h.snapshot().looper.unwrap();
        let doc = state.document.as_ref().as_ref().unwrap();
        let track = doc.layers[0].track as usize;
        assert_eq!(
            doc.sound.as_ref().unwrap().tracks[track]
                .controls
                .as_ref()
                .unwrap()
                .values["pad_x"],
            0.2
        );
        assert_eq!(doc.layers[0].notes[0].midi, 52.);
    }
    #[test]
    fn a_new_track_carries_the_character_of_the_track_the_phrase_was_played_on() {
        use crate::control::sound::{Field, SoundAction, SoundTarget};
        use crate::control::Instrument;
        let (mut h, mut r) = rig();
        h.set_library_characters(note_instrument::signature_characters())
            .unwrap();
        h.select_instrument(Instrument::Rhodes).unwrap();
        let target = SoundTarget::Track(0);
        let field = Field::Attitude;
        let character = Some("worn-cassette".into());
        h.sound(SoundAction::Choose {
            target,
            field,
            character,
        })
        .unwrap();
        step(&mut h, &mut r, 30);
        play(&mut h, &mut r, 60);
        let token = open(&mut h).token;
        h.recall(Action::Keep { token }).unwrap();
        h.recall(Action::Forget).unwrap();
        play(&mut h, &mut r, 64);
        // Another track, with another instrument and no character, is armed
        // by the time the phrase is kept.
        h.loop_command(Command::AddTrack).unwrap();
        h.loop_command(Command::Arm(1.)).unwrap();
        h.select_instrument(Instrument::Wurlitzer).unwrap();
        step(&mut h, &mut r, 30);
        h.flush_sound_document().unwrap();
        let sounds = |h: &Host| {
            let song = h.snapshot().looper.unwrap();
            let doc = song.document.as_ref().as_ref().unwrap().clone();
            (doc.tracks, doc.sound.unwrap().tracks)
        };
        let before = sounds(&h);
        let v = open(&mut h);
        assert_eq!(v.track, Some(2));
        h.recall(Action::Keep { token: v.token }).unwrap();
        step(&mut h, &mut r, 30);
        let after = sounds(&h);
        assert!(after.1[0].attitude.is_some());
        assert_eq!(after.1[2].attitude, after.1[0].attitude);
        assert_eq!(after.1[1].attitude, None);
        // A copy: moving one leaves the other where it was.
        h.sound(SoundAction::Axes {
            target: SoundTarget::Track(2),
            field,
            x: 0.9,
            y: 0.5,
        })
        .unwrap();
        h.flush_sound_document().unwrap();
        assert_eq!(sounds(&h).1[0].attitude, after.1[0].attitude);
        h.loop_command(Command::Undo).unwrap();
        step(&mut h, &mut r, 30);
        assert_eq!(sounds(&h), before);
    }
    #[test]
    fn a_wheel_phrase_starts_at_the_first_pad_height_with_the_last_knobs() {
        let (mut h, mut r) = reed_rig();
        h.set_track_controls(0, &[("pad_y".into(), 0.3)]).unwrap();
        let mut midi = crate::control::MidiPlayer::default();
        midi.set_minilab(true);
        for (key, knob, wheel) in [(60, 0.2, 96), (64, 0.9, 30)] {
            h.set_track_controls(0, &[("k1".into(), knob)]).unwrap();
            midi.packet(&mut h, &[0x90, key, 90]).unwrap();
            step(&mut h, &mut r, 10);
            midi.packet(&mut h, &[0xb0, 1, wheel]).unwrap();
            step(&mut h, &mut r, 10);
            midi.packet(&mut h, &[0x80, key, 0]).unwrap();
            step(&mut h, &mut r, 2);
        }
        let v = open(&mut h);
        assert_eq!((v.count, v.mixed), (2, false));
        h.recall(Action::Keep { token: v.token }).unwrap();
        let song = h.snapshot().looper.unwrap();
        let doc = song.document.as_ref().as_ref().unwrap();
        let kept = &doc.sound.as_ref().unwrap().tracks[0].controls;
        let kept = &kept.as_ref().unwrap().values;
        assert_eq!((kept["pad_y"], kept["k1"]), (0.3, 0.9));
        let pads = doc.layers[0].wheels.iter().map(|p| p.pad_y);
        // Wheel 96 and 30, lifting from the setting of 0.3.
        assert_eq!(pads.collect::<Vec<_>>(), [None, Some(105), Some(59)]);
    }
    fn reed_rig() -> (Host, Renderer) {
        let (mut h, mut r) = rig();
        let reed = "note-reed-71";
        h.put_instrument(reed, note_instrument::suite(reed).unwrap())
            .unwrap();
        step(&mut h, &mut r, 20);
        h.select_instrument(Choice::Custom(reed.into())).unwrap();
        step(&mut h, &mut r, 25);
        (h, r)
    }
    #[test]
    fn recall_matches_record_for_a_phrase_with_moving_knobs_overlap_a_restrike_and_a_rest() {
        fn perform(record: bool) -> (Vec<note_core::loop_format::LoopNote>, TrackControls) {
            let (mut h, mut r) = reed_rig();
            // The pad and a knob move between the strikes, some while an
            // earlier key is still down.
            let mut turn = 0.1;
            let mut knob = |h: &mut Host| {
                turn += 0.17;
                h.set_track_controls(0, &[("k1".into(), turn), ("pad_x".into(), 1. - turn)])
                    .unwrap();
            };
            if record {
                h.loop_command(Command::Record).unwrap();
            }
            h.player_on_normalized(60, 0.31).unwrap();
            step(&mut h, &mut r, 19);
            knob(&mut h);
            h.player_on_normalized(67, 0.78).unwrap();
            step(&mut h, &mut r, 11);
            h.player_off(60).unwrap();
            step(&mut h, &mut r, 6);
            knob(&mut h);
            h.player_on_normalized(60, 0.58).unwrap();
            step(&mut h, &mut r, 23);
            h.player_off(67).unwrap();
            step(&mut h, &mut r, 18);
            h.player_off(60).unwrap();
            step(&mut h, &mut r, 70);
            knob(&mut h);
            h.player_on_normalized(63, 0.24).unwrap();
            step(&mut h, &mut r, 49);
            h.player_off(63).unwrap();
            step(&mut h, &mut r, 5);
            if record {
                h.loop_command(Command::Stop(String::new())).unwrap();
            } else {
                let view = open(&mut h);
                assert_eq!((view.count, view.mixed), (4, false));
                h.recall(Action::Keep { token: view.token }).unwrap();
            }
            h.flush_sound_document().unwrap();
            let saved = h
                .snapshot()
                .looper
                .unwrap()
                .document
                .as_ref()
                .clone()
                .unwrap();
            h.loop_command(Command::Load(saved, String::new())).unwrap();
            let view = h.snapshot().looper.unwrap();
            let doc = view.document.as_ref().as_ref().unwrap();
            assert_eq!(doc.layers.len(), 1);
            let sound = &doc.sound.as_ref().unwrap().tracks[0];
            (doc.layers[0].notes.clone(), sound.controls.clone().unwrap())
        }
        let (reference, recorded_sound) = perform(true);
        let (recalled, recalled_sound) = perform(false);
        assert_eq!(recorded_sound, recalled_sound);
        assert_eq!(reference.len(), 4);
        assert_eq!(reference.len(), recalled.len());
        // At 120 BPM and 48 kHz a beat lasts 24,000 frames.
        let frame = 1.0 / 24000.0;
        for (a, b) in reference.iter().zip(&recalled) {
            assert_eq!(a.midi, b.midi);
            assert!((a.velocity - b.velocity).abs() < 1e-6, "{a:?} vs {b:?}");
            assert!((a.beat - b.beat).abs() < frame, "{a:?} vs {b:?}");
            assert!((a.duration - b.duration).abs() < frame, "{a:?} vs {b:?}");
        }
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
            Ok(RecallResult::Midi(_, 120., _, _))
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
