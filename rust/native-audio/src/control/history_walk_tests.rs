//! A long random run of every kind of undoable change, by hand and by take:
//! each is one step, Undo to the start and Redo to the end pass through
//! exactly the same songs, and so does wandering between them.
use super::*;
use note_core::drum_machine::{LaneChange, PatternChange, StepChange, VoiceChange};
use note_core::looper::{AddedNote, NoteChange, NoteEdit, Query, Response};
use note_core::mixer::KEYS;
use note_core::rack::{RackAction, RackStrip};

const INSTRUMENTS: [&str; 3] = ["note-synth", "note-bass", "note-overtone"];

struct Dice(u64);
impl Dice {
    fn roll(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.roll() % n as u64) as usize
    }
    fn unit(&mut self) -> f64 {
        self.below(1000) as f64 / 1000.0
    }
    fn beat(&mut self) -> f64 {
        self.below(32) as f64 * 0.5
    }
    fn yes(&mut self) -> bool {
        self.below(2) == 0
    }
}

struct Walk {
    r: Rig,
    dice: Dice,
    gesture: u64,
    /// What the last change was, for a failure to name.
    did: String,
    /// It was a take with movement: that comes off before the notes do.
    moved: bool,
}
impl Walk {
    /// All that a step may change, as it is now.
    fn song(&mut self) -> String {
        let host = &mut self.r.host;
        host.settle_selection().unwrap();
        host.flush_sound_document().unwrap();
        host.adopt_stored_sound();
        let view = host.snapshot().looper.unwrap();
        let mut out = vec![
            serde_json::to_string(&*view.document).unwrap(),
            format!("{} {:?} {:?}", host.click_tempo(), view.state.cycle, view.quantize),
            format!("{}", view.state.beats),
            // The strips of the tracks there are, and the master.
            {
                let strips = host.mixer_view().strips().to_vec();
                let used = view.state.tracks_in_use.unwrap();
                format!("{:?} {:?}", &strips[..used], strips.last())
            },
            format!("{:?}", view.state.racks),
            format!("{:?}", host.sound_fields.room()),
        ];
        for t in 0..view.state.tracks_in_use.unwrap() {
            let track = &view.state.tracks[t];
            let choice = host.instrument_for(bus::Owner::Loop(Some(t as u32))).unwrap();
            let voice = if host.plays_choice(&choice) {
                Some(host.sound)
            } else {
                host.instruments.custom_sounds.get(choice.id()).copied()
            };
            out.push(format!(
                "{:?} {} {} {:?} {} {:?} {:?}",
                track.name,
                track.muted,
                track.soloed,
                track.kind,
                choice.id(),
                host.stored_track_sound(t),
                // (Kept in ms and Hz: the last digit moves.)
                voice.map(|v| {
                    [v.attack, v.release, v.brightness, v.reverb].map(|v| (v * 1e9).round())
                }),
            ));
        }
        out.join("\n")
    }
    fn block(&mut self) {
        self.r.wait(0.001);
    }
    fn tracks(&self) -> usize {
        self.r.view().state.tracks_in_use.unwrap()
    }
    fn track(&mut self) -> usize {
        let n = self.tracks();
        self.dice.below(n)
    }
    fn gesture(&mut self) -> Option<u64> {
        self.gesture += 1;
        Some(self.gesture)
    }
    fn part(&mut self) -> Option<f64> {
        let view = self.r.view();
        let parts = view.document.as_ref().as_ref().map_or(0, |d| d.layers.len());
        (parts > 0).then(|| self.dice.below(parts) as f64)
    }
    fn note(&mut self) -> Option<f64> {
        let notes = self.r.view().notes.clone();
        (!notes.is_empty()).then(|| notes[self.dice.below(notes.len())].id)?
    }
    fn loops(&mut self, command: Command) {
        self.did += &format!("{command:?} ").chars().take(120).collect::<String>();
        self.r.host.hand_loop(command).unwrap();
    }
    /// What the sound, mixer and transport controls do: a settings step.
    fn set(&mut self) {
        let track = self.track();
        let target = SoundTarget::Track(track);
        let which = self.dice.below(12);
        self.did += &format!("setting {which} on track {track} ");
        match which {
            0 => {
                let muted = self.r.view().state.tracks[track].muted;
                self.loops(Command::Mute(track as f64, !muted));
            }
            1 => {
                let soloed = self.r.view().state.tracks[track].soloed;
                self.loops(Command::Solo(track as f64, !soloed));
            }
            2 | 3 => {
                let strips = self.r.host.mixer.strips().len();
                let strip = if self.dice.below(4) == 0 { strips - 1 } else { track };
                let key = KEYS[self.dice.below(KEYS.len())];
                let key = if strip == strips - 1 { Key::Level } else { key };
                let gesture = self.gesture();
                for _ in 0..3 {
                    let value = self.dice.unit() * 2.0 - 1.0;
                    self.r.host.hand_mixer(strip, key, value, gesture).unwrap();
                }
            }
            4 => self.r.host.hand_reset_mixer(None).unwrap(),
            5 => {
                let gesture = self.gesture();
                for _ in 0..3 {
                    let bpm = 60.0 + self.dice.below(120) as f64;
                    self.r.host.hand_tempo(bpm, gesture).unwrap();
                }
            }
            6 | 7 => {
                let id = INSTRUMENTS[self.dice.below(INSTRUMENTS.len())];
                let choice = Choice::Custom(id.into());
                self.r.host.hand_instrument(Some(track), choice).unwrap();
            }
            8 => {
                let gesture = self.gesture().unwrap();
                for _ in 0..3 {
                    let values = vec![("k1".into(), self.dice.unit())];
                    self.r
                        .host
                        .hand_sound(SoundAction::Drag { target, values, gesture })
                        .unwrap();
                }
                self.r.host.hand_sound(SoundAction::LetGo { target, gesture }).unwrap();
            }
            9 => {
                // Changes with no gesture join when they are close together.
                self.r.wait(0.6);
                let character = ["worn-cassette", "clean"][self.dice.below(2)];
                let known = self.r.host.sound_snapshot().characters.iter().any(|c| c.id == character);
                self.r
                    .host
                    .hand_sound(SoundAction::Choose {
                        target,
                        field: crate::control::sound::Field::Attitude,
                        character: known.then(|| character.into()),
                    })
                    .unwrap();
            }
            10 => {
                let sound = SoundSettings {
                    release: 0.2 + self.dice.unit(),
                    reverb: self.dice.unit(),
                    ..self.r.host.sound
                };
                let gesture = self.gesture();
                self.r.host.hand_voice(sound, gesture).unwrap();
            }
            _ => {
                let on = self.dice.yes();
                let change = StripChange { mute: Some(on), ..Default::default() };
                self.r.host.hand_drum(DrumEdit::SetStrip { change }, None).unwrap();
            }
        }
    }
    fn drums(&mut self) {
        let step = self.dice.below(16) as u8;
        let voice = self.dice.below(4) as u8;
        let edit = match self.dice.below(6) {
            0..=2 => DrumEdit::Toggle { pattern: 0, voice, step },
            3 => DrumEdit::SetVoice {
                voice,
                change: VoiceChange { level: Some(-self.dice.unit() * 12.0), ..Default::default() },
            },
            4 => DrumEdit::SetSteps {
                pattern: 0,
                voice,
                steps: vec![step],
                change: StepChange { velocity: Some(self.dice.unit()), ..Default::default() },
            },
            _ if self.dice.yes() => DrumEdit::SetLane {
                pattern: 0,
                voice,
                change: LaneChange { length: Some(8 + step), ..Default::default() },
            },
            _ => DrumEdit::SetPattern {
                pattern: 0,
                change: PatternChange { swing: Some(50.0 + self.dice.below(20) as f64), ..Default::default() },
            },
        };
        self.did += &format!("{edit:?} ");
        self.r.host.hand_drum(edit, None).unwrap();
    }
    fn racks(&mut self) {
        let strip = match self.dice.below(3) {
            0 => RackStrip::Master,
            1 => RackStrip::Drums,
            _ => RackStrip::Track(self.track()),
        };
        let have = self.r.view().state.racks.clone().unwrap_or_default();
        let units = have.get(strip).map(|r| r.units.clone()).unwrap_or_default();
        let gesture = self.gesture();
        let action = match (units.first(), self.dice.below(5)) {
            (Some(u), 0) => RackAction::Remove { strip, unit: u.id.clone() },
            (Some(u), 1) => RackAction::SetOn { strip, unit: u.id.clone(), on: !u.on },
            (_, 2) => RackAction::Volume {
                strip,
                points: vec![[0.0, 1.0], [4.0, self.dice.unit()]],
                revision: self.r.view().revision,
            },
            _ if units.len() < 2 => RackAction::Add { strip, unit_type: "delay".into(), at: None },
            _ => RackAction::Clear { strip },
        };
        self.did += &format!("{action:?} ");
        // Volume needs a track with music on it.
        let _ = self.r.host.rack(action, gesture);
    }
    /// A take on the armed track: a key, sometimes a knob and a wheel.
    fn take(&mut self) {
        let track = self.track();
        self.loops(Command::Stop(String::new()));
        // (Recording a muted track unmutes it, a step of its own.)
        let place = self.r.view().state.tracks[track].clone();
        if place.muted || place.kind.is_audio() {
            return;
        }
        self.loops(Command::Arm(track as f64));
        self.block();
        self.loops(Command::Record);
        let r = &mut self.r;
        r.midi.packet(&mut r.host, &[0x90, 48, 98]).unwrap();
        r.wait(0.06);
        if self.dice.yes() {
            self.did += "(with a knob) ";
            self.moved = true;
            r.midi.packet(&mut r.host, &[0xe0, 0, 80]).unwrap();
            for value in [0.2, self.dice.unit()] {
                r.wait(0.03);
                let values = vec![("k1".into(), value)];
                let target = SoundTarget::Track(track);
                r.host.hand_sound(SoundAction::Drag { target, values, gesture: 0 }).unwrap();
            }
            r.host
                .hand_sound(SoundAction::LetGo { target: SoundTarget::Track(track), gesture: 0 })
                .unwrap();
            r.midi.packet(&mut r.host, &[0xe0, 0, 64]).unwrap();
        }
        r.wait(0.06);
        r.midi.packet(&mut r.host, &[0x80, 48, 0]).unwrap();
        r.wait(0.02);
        self.loops(Command::Stop(String::new()));
        self.block();
    }
    /// What changes the notes, parts, drums and tracks: a recorded step.
    fn edit(&mut self) {
        let (track, beat) = (self.track() as f64, self.dice.beat());
        let part = self.part();
        match (self.dice.below(24), part) {
            (0 | 1, _) => self.take(),
            (2, Some(index)) => self.loops(Command::RegionMove { index, delta: 1.0, track: None }),
            (3, Some(index)) => self.loops(Command::RegionDuplicate { index, to: None, track: None }),
            (4, Some(index)) => self.loops(Command::RegionSplit(index, beat)),
            (5, Some(index)) => self.loops(Command::RegionTrim { index, start: 0.5, end: 1.0 + beat }),
            (6, Some(index)) => self.loops(Command::RegionLoop(index, beat)),
            (7, Some(index)) => self.loops(Command::RegionDelete(index)),
            (8, Some(index)) => self.loops(Command::RegionClearMovement(index)),
            (9, Some(index)) => {
                let copy = Command::RegionsCopy(vec![index]);
                if let Response::Clip(Some(clip)) = self.r.host.loop_command(copy).unwrap() {
                    let clip = looper::PastedClip { regions: vec![], complete: Some(clip) };
                    self.loops(Command::RegionsPaste { clip: Some(clip), track: Some(track), beat: Some(beat) });
                }
            }
            (10, _) => {
                let (start, end) = (beat, beat + 4.0);
                self.loops(Command::SetCycle(Some(start), Some(end)));
            }
            (11, _) => {
                let grid = [0.0, 0.25, 0.5][self.dice.below(3)];
                self.loops(Command::Quantize(track, grid));
            }
            (12, _) if self.tracks() < 6 => {
                if self.dice.yes() {
                    self.loops(Command::AddTrack);
                } else {
                    let content = self.dice.yes();
                    self.loops(Command::DuplicateTrack { track: track as usize, content });
                }
            }
            (12 | 13, _) if self.tracks() > 1 => self.loops(Command::RemoveTrackAt(track)),
            (14, _) => self.loops(Command::RenameTrack(track, Some(format!("Part {beat}")))),
            (15, _) => {
                let kind = if self.r.view().state.tracks[track as usize].kind.is_audio() {
                    note_core::loop_format::TrackKind::Midi
                } else {
                    note_core::loop_format::TrackKind::Audio
                };
                self.loops(Command::SetKind(track, kind));
            }
            (16, _) => self.racks(),
            (17 | 18, _) => self.drums(),
            (19, _) if self.dice.below(3) == 0 => self.loops(Command::Clear),
            (19, _) => self.loops(Command::ClearTrack(track)),
            (20, _) => {
                if let Some(id) = self.note() {
                    // Never the velocity it has: that is a step too.
                    let velocity = Some(self.gesture().unwrap() as f64 / 1000.0);
                    let change = NoteChange { velocity, ..Default::default() };
                    self.loops(Command::EditNotes(vec![NoteEdit { id: Some(id), change }]));
                }
            }
            (21, _) => {
                if let Some(id) = self.note() {
                    self.loops(Command::DeleteNotes(vec![id]));
                }
            }
            (22, _) => self.loops(Command::SetLength(16.0 + beat)),
            _ => {
                let midi = Some(48.0 + self.dice.below(24) as f64);
                let note = AddedNote {
                    beat: Some(beat),
                    midi,
                    duration: Some(0.5),
                    velocity: Some(0.6),
                };
                self.loops(Command::AddNote(track, note));
            }
        }
    }
    fn can(&mut self, what: Query) -> bool {
        matches!(self.r.host.run_loop(Command::Query(what)), Ok(Response::Bool(true)))
    }
}

/// `now` is `then`, or where they first differ.
fn same(now: &str, then: &str, what: &str) {
    let Some(at) = (0..now.len().max(then.len()))
        .find(|&i| now.as_bytes().get(i) != then.as_bytes().get(i))
    else {
        return;
    };
    let near = |s: &str| {
        let bytes = s.as_bytes();
        let from = at.saturating_sub(200).min(bytes.len());
        String::from_utf8_lossy(&bytes[from..(at + 200).min(bytes.len())]).into_owned()
    };
    panic!("{what}\n now: {}\nthen: {}", near(now), near(then));
}

#[test]
fn a_random_run_of_every_edit_undoes_to_the_start_and_redoes_to_the_end() {
    for seed in 1..=3 {
        println!("seed {seed}");
        walk(0x6e6f_7465_2d75_6e64 ^ (seed << 40));
    }
}

/// One run: 190 steps made, undone, redone and wandered through.
fn walk(seed: u64) {
    let mut r = Rig::new();
    let overtone = note_instrument::suite("note-overtone").unwrap();
    r.host.put_instrument("note-overtone", overtone).unwrap();
    let mut w = Walk {
        r,
        dice: Dice(seed),
        gesture: 1,
        did: String::new(),
        moved: false,
    };
    // Each played once, so each has its own sound to compare.
    for id in INSTRUMENTS {
        w.r.host.select_instrument(Choice::Custom(id.into())).unwrap();
        w.block();
    }
    let mut songs = vec![w.song()];
    let mut dids = vec![];
    let mut made = [0, 0];
    // The history keeps a hundred steps of each kind.
    while made.iter().sum::<usize>() < 190 {
        let kind = match made {
            [_, settings] if settings >= 95 => 0,
            [recorded, _] if recorded >= 95 => 1,
            _ => w.dice.below(2),
        };
        w.did.clear();
        w.moved = false;
        if kind == 0 {
            w.edit();
        } else {
            w.set();
        }
        w.block();
        let (now, did) = (w.song(), std::mem::take(&mut w.did));
        let changed = songs.last() != Some(&now);
        if changed && w.moved {
            w.loops(Command::Undo);
            songs.push(w.song());
            dids.push(did.clone());
            w.loops(Command::Redo);
            made[kind] += 1;
        }
        if changed {
            songs.push(now);
            dids.push(did.clone());
            made[kind] += 1;
        }
        // One step for what changed something, and none for what did not.
        let steps = songs.len();
        w.loops(Command::Undo);
        let last = &dids[dids.len().saturating_sub(3)..];
        same(&w.song(), &songs[steps.max(2) - 2], &format!("undone at once: {did}, after {last:?}"));
        w.loops(Command::Redo);
        same(&w.song(), &songs[steps - 1], &format!("redone at once: {did}"));
    }
    assert!(!w.can(Query::CanRedo));
    let last = songs.len() - 1;
    for (i, song) in songs.iter().enumerate().rev().skip(1) {
        w.loops(Command::Undo);
        same(&w.song(), song, &format!("undone to {i} of {last}, before {}", dids[i]));
    }
    assert!(!w.can(Query::CanUndo), "nothing is left at the start");
    w.loops(Command::Undo);
    same(&w.song(), &songs[0], "and Undo there does nothing");
    for (i, song) in songs.iter().enumerate().skip(1) {
        w.loops(Command::Redo);
        same(&w.song(), song, &format!("redone to {i} of {last}, with {}", dids[i - 1]));
    }
    assert!(!w.can(Query::CanRedo), "nothing is left at the end");
    // To and fro, while it plays.
    w.loops(Command::Play);
    let mut at = last;
    for _ in 0..100 {
        if at == last || (at > 0 && w.dice.below(3) > 0) {
            w.loops(Command::Undo);
            at -= 1;
        } else {
            w.loops(Command::Redo);
            at += 1;
        }
        w.block();
        same(&w.song(), &songs[at], &format!("at {at} of {last}"));
    }
    assert_eq!(w.r.host.port.shared.fault.load(Ordering::Acquire), 0);
}
