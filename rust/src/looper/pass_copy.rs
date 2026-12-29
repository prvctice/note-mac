//! A copy of the song as Stop would keep it, taken while a pass runs.
use super::*;

impl State {
    /// This state with nothing sounding, scheduled or undoable. Every field
    /// is named so a new one cannot be left out by accident; `sched` shares
    /// its held keys through an `Rc` and must never be carried over.
    fn silent_copy(&self) -> Self {
        let mut transport = self.transport.clone();
        if let Some(pass) = transport.pass_mut() {
            // The audio take is a file of its own, recovered on its own.
            pass.audio = None;
        }
        Self {
            meter: self.meter,
            config: self.config,
            launch: self.launch,
            rate_trim: self.rate_trim,
            live_mixer: self.live_mixer,
            layers: self.layers.clone(),
            draft: self.draft.clone(),
            input: self.input.clone(),
            sched: Schedule::default(),
            wheel_layers: vec![],
            move_layers: vec![],
            next_serial: self.next_serial,
            events: vec![],
            length: self.length,
            end_set: self.end_set,
            armed: self.armed,
            in_use: self.in_use,
            muted: self.muted.clone(),
            soloed: self.soloed.clone(),
            quant: self.quant.clone(),
            strength: self.strength.clone(),
            strength_gesture: None,
            shape_gesture: None,
            inst: self.inst.clone(),
            names: self.names.clone(),
            racks: self.racks.clone(),
            rack_gesture: None,
            ids: self.ids.clone(),
            next_track_id: self.next_track_id,
            kinds: self.kinds.clone(),
            sound: self.sound.clone(),
            clips: vec![],
            with_audio: self.with_audio,
            punch: self.punch,
            next_group: self.next_group,
            next_key: self.next_key,
            next_id: self.next_id,
            undos: vec![],
            redos: vec![],
            to_apply: vec![],
            batch: Batch::Closed,
            transport,
            beat: self.beat,
            last_time: self.last_time,
            position_time: self.position_time,
            timer: None,
            last_published: self.last_published,
            looping: self.looping,
            cycle: self.cycle,
            notes_revision: self.notes_revision,
            regions_revision: self.regions_revision,
            regions_bar: self.regions_bar,
            regions_cache: None,
            disposed: self.disposed,
            drums: self.drums.clone(),
            drum_switch: self.drum_switch,
            drum_fill: false,
            drum_gesture: None,
            drum_played: vec![],
            unsaid: None,
        }
    }
}

impl Looper {
    /// The document Stop would leave now, at the last tick (keys still down
    /// end there), for a host that keeps a recovery copy of a running MIDI
    /// pass. None when the pass has no note yet. The pass runs on untouched:
    /// this stops a copy, whose effects reach no host.
    pub fn pass_document(&self, bpm: f64, meter: f64) -> Option<Document> {
        let copy = {
            let s = self.state.borrow();
            let moved = s.pass().is_some_and(|p| !p.moves.is_empty());
            if !s.recording() || s.draft.is_empty() && s.input.items.is_empty() && !moved {
                return None;
            }
            s.silent_copy()
        };
        let now = copy.last_time;
        let copy = Self {
            state: Rc::new(RefCell::new(copy)),
        };
        let mut stop = copy.begin(Command::Stop(String::new()));
        let mut reply = None;
        loop {
            reply = Some(Ok(match stop.advance(reply) {
                Advance::Complete(_) => break,
                Advance::Failed(_) | Advance::Waiting => return None,
                Advance::Effect(Effect::Clock) => Reply::Number(now),
                Advance::Effect(Effect::Tempo) => Reply::Number(bpm),
                Advance::Effect(Effect::Meter) => Reply::Number(meter),
                Advance::Effect(Effect::CountIn) => Reply::Number(0.0),
                Advance::Effect(Effect::SetTimer(_)) => Reply::Timer(None),
                Advance::Effect(_) => Reply::Unit,
            }));
        }
        let document = copy.state.borrow().snapshot();
        document
    }
}
