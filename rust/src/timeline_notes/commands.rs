//! Internal note clipboard and command decisions. Looper remains the document
//! writer; hosts execute these plans through its existing editing/batch methods.
use super::*;
use crate::looper::{AddedNote, Clip, ClipNote};

pub(super) enum Clipboard {
    Notes(edit::NoteClip),
    Regions(Clip),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoteCommand {
    Copy,
    Paste,
    Duplicate,
    Delete,
    SelectAll,
    Left,
    Right,
    Up,
    Down,
    Cycle,
    Split,
    Deselect,
    /// The selection's velocity a step louder or softer (⌥↑ ⌥↓; big: ⇧).
    Louder,
    Softer,
    /// The selection's velocity set to one value (the Menu's Velocity…):
    /// `CommandInput::value`, in the editor's 1–127 steps.
    Velocity,
}
impl NoteCommand {
    pub const ALL: [Self; 15] = [
        Self::Copy,
        Self::Paste,
        Self::Duplicate,
        Self::Delete,
        Self::SelectAll,
        Self::Left,
        Self::Right,
        Self::Up,
        Self::Down,
        Self::Cycle,
        Self::Split,
        Self::Deselect,
        Self::Louder,
        Self::Softer,
        Self::Velocity,
    ];
}
/// Velocity as the editor speaks it: 1–127 steps of a 0–1 note velocity.
pub const VELOCITY_STEPS: f64 = 127.0;
/// One ⌥↑/⌥↓ step, and one with ⇧, in velocity steps.
pub const VELOCITY_NUDGE: [f64; 2] = [8.0, 24.0];
/// A note velocity moved by `steps` (of 127), kept audible: 1/127 to 1.
pub fn velocity_by(velocity: f64, steps: f64) -> f64 {
    let v = if velocity.is_finite() { velocity } else { 0.7 };
    (((v * VELOCITY_STEPS).round() + steps).clamp(1.0, VELOCITY_STEPS)) / VELOCITY_STEPS
}
/// A typed velocity (1–127 steps, rounded and kept audible) as a 0–1 note
/// velocity; None for a value that is not a number.
pub fn velocity_at(steps: f64) -> Option<f64> {
    steps
        .is_finite()
        .then(|| steps.round().clamp(1.0, VELOCITY_STEPS) / VELOCITY_STEPS)
}
#[derive(Clone, Copy, Debug)]
pub struct CommandInput {
    pub context: Context,
    pub play: f64,
    pub meter: f64,
    /// Region/track context supplied by the host; note context comes from Rust IDs.
    pub track: Option<usize>,
    pub armed: usize,
    pub big: bool,
    /// The view's zoom: the editing grid (`timeline_edit::grid_step`) that
    /// paste, split and nudges land on. The selected part comes from the
    /// parts the editor observed.
    pub pixels_per_beat: f64,
    /// The value a command sets (Velocity: 1–127 steps); NaN for none.
    pub value: f64,
}
impl CommandInput {
    /// The shared editing grid at this zoom and meter.
    pub fn grid(&self) -> f64 {
        self.context.zoom_grid(self.pixels_per_beat, self.meter)
    }
    /// The playhead on the grid: where a paste lands and a split cuts.
    pub fn snapped_play(&self) -> f64 {
        edit::snap_beat(self.play, self.grid(), &[], 0.0, false)
    }
    /// Where a split of `part` cuts: the playhead on the grid, or on the
    /// part's edge when it is that near (then there is nothing to cut).
    pub fn split_at(&self, part: RegionBounds) -> f64 {
        let magnet = edit::MAGNET_PX / self.pixels_per_beat;
        edit::snap_beat(
            self.play,
            self.grid(),
            &[part.start, part.extent()],
            magnet,
            false,
        )
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommandStatus {
    Unavailable,
    Done,
    Copied(usize),
    NoRoom,
}
#[derive(Clone, Debug)]
pub enum NoteAction {
    Edit(Vec<NoteEdit>),
    Delete(Vec<f64>),
    Place {
        track: usize,
        at: f64,
        notes: Vec<ClipNote>,
        /// Empty loops need their full reach after the first addition, before the rest.
        initialize_length: Option<f64>,
    },
    RegionMove {
        layer: usize,
        delta: f64,
        track: Option<usize>,
    },
    RegionLoop {
        layer: usize,
        times: f64,
    },
    RegionCopy {
        layer: usize,
    },
    RegionPaste {
        clip: Clip,
        track: usize,
        at: f64,
    },
    RegionDuplicate {
        layer: usize,
    },
    /// Copy a whole part directly to a drag destination in one undo step.
    RegionDuplicateAt {
        layer: usize,
        track: usize,
        at: f64,
    },
    RegionDelete {
        layer: usize,
    },
    /// Trim an audio part to `[start, end]` (desktop audio tracks).
    AudioShape {
        layer: usize,
        gain: Option<f64>,
        fade_in: Option<f64>,
        fade_out: Option<f64>,
        gesture: Option<u64>,
    },
    Section {
        op: crate::looper::SectionOp,
        to: Option<f64>,
    },
    RegionTrim {
        layer: usize,
        start: f64,
        end: f64,
    },
    RegionSplit {
        layer: usize,
        at: f64,
    },
    ClearTrack {
        track: usize,
    },
    Length {
        length: f64,
    },
    Locate {
        at: f64,
    },
    ChooseTake {
        group: f64,
        take: f64,
    },
    /// Remove one take of a take group (the takes menu; never planned here).
    DeleteTake {
        group: f64,
        take: f64,
    },
    Cycle {
        start: f64,
        end: f64,
    },
}
impl NoteAction {
    /// Absolute additions use the same shared offset primitive as Timeline Edit.
    pub fn additions(&self) -> Vec<AddedNote> {
        match self {
            Self::Place { at, notes, .. } => notes
                .iter()
                .map(|n| AddedNote {
                    beat: Some(edit::offset(*at, n.beat, false)),
                    midi: Some(n.midi),
                    duration: Some(n.duration),
                    velocity: Some(n.velocity),
                })
                .collect(),
            _ => Vec::new(),
        }
    }
    pub fn count(&self) -> usize {
        match self {
            Self::Edit(n) => n.len(),
            Self::Delete(n) => n.len(),
            Self::Place { notes, .. } => notes.len(),
            _ => 0,
        }
    }
}
#[derive(Clone, Debug)]
pub struct CommandPlan {
    pub revision: u64,
    pub status: CommandStatus,
    pub action: Option<NoteAction>,
}
impl NoteEditor {
    pub fn clipboard_len(&self) -> usize {
        match &self.clipboard {
            Some(Clipboard::Notes(c)) => c.notes.len(),
            Some(Clipboard::Regions(c)) => c.note_count(),
            None => 0,
        }
    }
    pub fn clipboard_kind(&self) -> u8 {
        match self.clipboard {
            Some(Clipboard::Notes(_)) => 1,
            Some(Clipboard::Regions(_)) => 2,
            None => 0,
        }
    }
    /// The document reader supplies an owned snapshot. Invalid or stale replies
    /// leave the previous clipboard intact, including a previously copied note.
    pub fn accept_region_clip(&mut self, revision: u64, clip: Clip) -> bool {
        if self.seen_revision != Some(revision) || !clip.valid(crate::config::TRACK_COUNT) {
            return false;
        }
        self.clipboard = Some(Clipboard::Regions(clip));
        true
    }
    pub fn clear_clipboard(&mut self) {
        self.clipboard = None;
    }
    pub fn command_available(
        &self,
        command: NoteCommand,
        notes: &[DrawnNote],
        _length: f64,
    ) -> bool {
        match command {
            NoteCommand::Paste => self.clipboard.is_some(),
            NoteCommand::SelectAll => notes.iter().any(editable),
            NoteCommand::Split => false,
            NoteCommand::Deselect => !self.selected.is_empty() || self.region_layer().is_some(),
            _ => {
                !self.selected.is_empty()
                    && notes
                        .iter()
                        .any(|n| editable(n) && n.id.is_some_and(|id| self.selected(id)))
            }
        }
    }
    /// The selected part, notes or audio, as last observed.
    fn command_region(&self, _notes: &[DrawnNote], _input: CommandInput) -> Option<RegionBounds> {
        self.selected_part()
    }
    /// Whether `command` changes nothing in the song: it selects, or copies
    /// the selected notes to the editor's own clipboard. A part's copy is not
    /// one: the host's engine answers it in its edit lane, as it does an edit.
    pub fn command_reads_only(&self, command: NoteCommand) -> bool {
        match command {
            NoteCommand::SelectAll | NoteCommand::Deselect => true,
            NoteCommand::Copy => !self.selected.is_empty(),
            _ => false,
        }
    }
    pub fn editor_available(
        &self,
        command: NoteCommand,
        notes: &[DrawnNote],
        input: CommandInput,
    ) -> bool {
        !self.interacting() && !self.committing() && self.editor_applies(command, notes, input)
    }
    /// Whether `command` applies to the selection, whatever gesture is under
    /// way: a key pressed while an edit commits waits its turn only if it
    /// applies (it is planned again when its turn comes).
    pub fn editor_applies(
        &self,
        command: NoteCommand,
        notes: &[DrawnNote],
        input: CommandInput,
    ) -> bool {
        if command == NoteCommand::Paste {
            return self.clipboard.is_some();
        }
        if command == NoteCommand::Deselect {
            return !self.selected.is_empty()
                || self.region_layer().is_some()
                || input.track.is_some();
        }
        if command == NoteCommand::SelectAll || !self.selected.is_empty() {
            return self.command_available(command, notes, input.context.length);
        }
        if let Some(r) = self.command_region(notes, input) {
            return match command {
                NoteCommand::Copy
                | NoteCommand::Duplicate
                | NoteCommand::Delete
                | NoteCommand::Cycle => true,
                NoteCommand::Split => {
                    let at = input.split_at(r);
                    at.is_finite() && at > r.start + edit::EPS && at < r.extent() - edit::EPS
                }
                // ← → nudge the part a grid step (⇧: a bar).
                NoteCommand::Left => r.movement_limits_min() < -edit::EPS,
                NoteCommand::Right => r.movement_limits_max() > edit::EPS,
                _ => false,
            };
        }
        self.region_layer().is_none()
            && command == NoteCommand::Delete
            && input
                .track
                .is_some_and(|t| notes.iter().any(|n| n.track == t))
    }
    pub fn note_command(
        &mut self,
        command: NoteCommand,
        notes: &[DrawnNote],
        input: CommandInput,
    ) -> CommandPlan {
        let context = input.context;
        self.synchronize(notes, context.revision);
        let mut result = CommandPlan {
            revision: context.revision,
            status: CommandStatus::Unavailable,
            action: None,
        };
        if self.interacting()
            || self.committing()
            || !context.length.is_finite()
            || context.length < 0.0
            || !context.quantize.into_iter().all(|q| GRID.contains(&q))
            || !self.editor_available(command, notes, input)
        {
            return result;
        }
        if command == NoteCommand::Deselect {
            self.clear();
            result.status = CommandStatus::Done;
            return result;
        }
        let valid_meter = input.meter.is_finite()
            && (1.0..=16.0).contains(&input.meter)
            && input.meter.fract() == 0.0;
        if command == NoteCommand::Paste {
            if let Some(Clipboard::Regions(clip)) = &self.clipboard {
                if !valid_meter || !input.play.is_finite() {
                    return result;
                }
                let track = self
                    .ids()
                    .next()
                    .and_then(|id| notes.iter().find(|n| n.id == Some(id)))
                    .map(|n| n.track)
                    .or_else(|| self.command_region(notes, input).map(|r| r.track))
                    .or(input.track)
                    .unwrap_or(input.armed)
                    .min(crate::config::TRACK_COUNT - 1);
                result.status = CommandStatus::Done;
                result.action = Some(NoteAction::RegionPaste {
                    clip: clip.clone(),
                    track,
                    at: edit::clamp(input.snapped_play(), 0.0, context.length),
                });
                return result;
            }
        }
        if self.selected.is_empty()
            && command != NoteCommand::SelectAll
            && command != NoteCommand::Paste
        {
            if let Some(r) = self.command_region(notes, input) {
                result.action = match command {
                    NoteCommand::Copy => Some(NoteAction::RegionCopy { layer: r.layer }),
                    NoteCommand::Duplicate => Some(NoteAction::RegionDuplicate { layer: r.layer }),
                    NoteCommand::Delete => Some(NoteAction::RegionDelete { layer: r.layer }),
                    NoteCommand::Split => Some(NoteAction::RegionSplit {
                        layer: r.layer,
                        at: input.split_at(r),
                    }),
                    NoteCommand::Left | NoteCommand::Right => {
                        let step = if input.big { input.meter } else { input.grid() };
                        let step = if command == NoteCommand::Left {
                            -step
                        } else {
                            step
                        };
                        let delta = step.clamp(r.movement_limits_min(), r.movement_limits_max());
                        (delta.abs() > 1e-9).then_some(NoteAction::RegionMove {
                            layer: r.layer,
                            delta,
                            track: None,
                        })
                    }
                    NoteCommand::Cycle if valid_meter => {
                        let (Outcome::Range(range), _) = typed_plan(
                            Command::CycleBars {
                                a: r.start,
                                b: r.end,
                                bar: input.meter,
                            },
                            &[],
                            None,
                            context,
                        ) else {
                            unreachable!()
                        };
                        Some(NoteAction::Cycle {
                            start: range.start,
                            end: range.end,
                        })
                    }
                    _ => None,
                };
            } else if command == NoteCommand::Delete {
                result.action = input.track.map(|track| NoteAction::ClearTrack { track });
            }
            if result.action.is_some() {
                result.status = CommandStatus::Done;
            }
            return result;
        }
        let available: BTreeMap<_, _> = notes
            .iter()
            .filter(|n| editable(n))
            .filter_map(|n| n.id.map(|id| (id.to_bits(), n)))
            .collect();
        let selected = self
            .order
            .iter()
            .filter_map(|id| available.get(id).map(|n| (**n).clone()))
            .collect::<Vec<_>>();
        let scope = selected
            .first()
            .map(|n| n.track)
            .or_else(|| {
                self.region_layer()
                    .and_then(|layer| notes.iter().find(|n| editable(n) && n.layer == layer))
                    .map(|n| n.track)
            })
            .or(input.track);
        let track = edit::lane(
            scope.unwrap_or(input.armed) as f64,
            crate::config::TRACK_COUNT,
        ) as usize;
        result.status = CommandStatus::Done;
        let clip = || {
            let (Outcome::Clip(c), _) = typed_plan(Command::Clip, &selected, None, context) else {
                unreachable!()
            };
            c
        };
        let grid = || context.note_grid(track, input.pixels_per_beat);
        result.action = match command {
            NoteCommand::Copy => {
                let c = clip();
                result.status = CommandStatus::Copied(c.notes.len());
                self.clipboard = Some(Clipboard::Notes(c));
                None
            }
            NoteCommand::SelectAll => {
                let ids = notes
                    .iter()
                    .filter(|n| editable(n) && scope.is_none_or(|t| n.track == t))
                    .filter_map(|n| n.id)
                    .collect::<Vec<_>>();
                self.select(notes, ids);
                None
            }
            NoteCommand::Delete => Some(NoteAction::Delete(
                selected.iter().filter_map(|n| n.id).collect(),
            )),
            NoteCommand::Paste => {
                if !input.play.is_finite()
                    || !input.meter.is_finite()
                    || !(1.0..=16.0).contains(&input.meter)
                    || input.meter.fract() != 0.0
                {
                    result.status = CommandStatus::Unavailable;
                    None
                } else {
                    let g = grid();
                    let at = edit::clamp(
                        edit::round(input.play / g) * g,
                        0.0,
                        (context.length - g).max(0.0),
                    );
                    let Some(Clipboard::Notes(c)) = self.clipboard.as_ref() else {
                        unreachable!()
                    };
                    let initialize_length = (context.length == 0.0).then(|| {
                        crate::loop_format::bar_length(c.span, input.meter).min(
                            (crate::loop_format::MAX_BEATS / input.meter).floor() * input.meter,
                        )
                    });
                    let limit = initialize_length.unwrap_or(context.length);
                    if at + c.span > limit + 1e-9 {
                        result.status = CommandStatus::NoRoom;
                        None
                    } else {
                        Some(NoteAction::Place {
                            track,
                            at,
                            notes: c.notes.clone(),
                            initialize_length,
                        })
                    }
                }
            }
            NoteCommand::Duplicate => {
                let c = clip();
                let g = grid();
                let at = c.from.unwrap() + g.max((c.span / g - 1e-9).ceil() * g);
                if at >= context.length || at + c.span > context.length + 1e-9 {
                    result.status = CommandStatus::NoRoom;
                    None
                } else {
                    Some(NoteAction::Place {
                        track,
                        at,
                        notes: c.notes,
                        initialize_length: None,
                    })
                }
            }
            NoteCommand::Cycle => {
                if !input.meter.is_finite() || input.meter <= 0.0 {
                    result.status = CommandStatus::Unavailable;
                    None
                } else {
                    let c = clip();
                    let a = c.from.unwrap();
                    let (Outcome::Range(r), _) = typed_plan(
                        Command::CycleBars {
                            a,
                            b: a + c.span,
                            bar: input.meter,
                        },
                        &selected,
                        None,
                        context,
                    ) else {
                        unreachable!()
                    };
                    Some(NoteAction::Cycle {
                        start: r.start,
                        end: r.end,
                    })
                }
            }
            NoteCommand::Split | NoteCommand::Deselect => None,
            NoteCommand::Louder | NoteCommand::Softer | NoteCommand::Velocity => {
                let step = VELOCITY_NUDGE[input.big as usize]
                    * if command == NoteCommand::Louder {
                        1.0
                    } else {
                        -1.0
                    };
                let set = velocity_at(input.value);
                let edits: Vec<NoteEdit> = selected
                    .iter()
                    .filter_map(|n| {
                        let v = if command == NoteCommand::Velocity {
                            set?
                        } else {
                            velocity_by(n.velocity, step)
                        };
                        ((v - n.velocity).abs() > 1e-9).then(|| NoteEdit {
                            id: n.id,
                            change: NoteChange {
                                velocity: Some(v),
                                ..NoteChange::default()
                            },
                        })
                    })
                    .collect();
                if edits.is_empty() {
                    result.status = CommandStatus::Unavailable;
                    None
                } else {
                    Some(NoteAction::Edit(edits))
                }
            }
            // ← → move the selected notes along the shared zoom grid (the
            // one parts, trims and drags land on), or a quantized track's
            // own grid; ⇧ moves a bar, as it moves a part.
            NoteCommand::Left | NoteCommand::Right => {
                let quantize = selected
                    .first()
                    .and_then(|n| context.quantize.get(n.track).copied())
                    .unwrap_or(0.0);
                let step = if input.big && valid_meter {
                    input.meter
                } else if quantize > 0.0 {
                    quantize
                } else {
                    input.grid()
                };
                let beat = if command == NoteCommand::Left {
                    -step
                } else {
                    step
                };
                let (_, edits) = typed_plan(
                    Command::Move(edit::Movement { beat, pitch: 0.0 }),
                    &selected,
                    None,
                    context,
                );
                if edits.is_empty() {
                    result.status = CommandStatus::Unavailable;
                    None
                } else {
                    Some(NoteAction::Edit(edits))
                }
            }
            direction => {
                let key = match direction {
                    NoteCommand::Left => "ArrowLeft",
                    NoteCommand::Right => "ArrowRight",
                    NoteCommand::Up => "ArrowUp",
                    NoteCommand::Down => "ArrowDown",
                    _ => unreachable!(),
                };
                let (_, edits) = typed_plan(
                    Command::Nudge {
                        key: key.into(),
                        big: input.big,
                    },
                    &selected,
                    None,
                    context,
                );
                if edits.is_empty() {
                    result.status = CommandStatus::Unavailable;
                    None
                } else {
                    Some(NoteAction::Edit(edits))
                }
            }
        };
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn note(id: f64, track: usize, beat: f64, midi: f64) -> DrawnNote {
        DrawnNote {
            id: Some(id),
            track,
            layer: track,
            beat,
            midi,
            duration: 0.5,
            velocity: 0.7,
            raw: None,
            active: None,
            open: None,
            draft: None,
            group: None,
            take: None,
        }
    }
    fn input() -> CommandInput {
        CommandInput {
            context: Context {
                revision: 1,
                length: 8.0,
                looping: true,
                quantize: std::array::from_fn(|i| if i == 0 { 0.5 } else { 0.0 }),
                strength: [1.0; crate::config::TRACK_COUNT],
                snap_step: 0.0,
                bar: 4.0,
                beat: 1.0,
            },
            play: 0.86,
            meter: 4.0,
            track: None,
            armed: 0,
            big: false,
            pixels_per_beat: 100.0,
            value: f64::NAN,
        }
    }
    #[test]
    fn part_commands_act_on_audio_parts_and_land_on_the_grid() {
        let mut e = NoteEditor::default();
        e.synchronize(&[], 1);
        let audio = RegionBounds {
            layer: 0,
            key: 5,
            track: 1,
            start: 1.37,
            end: 5.37,
            loop_end: None,
            audio: true,
            inactive: false,
            live: false,
            move_limits: None,
            reach: None,
            bar: 4.0,
            repeat_limit: None,
        };
        e.observe_parts([audio]);
        // An audio part has no notes, and still selects and edits.
        assert!(e.select_region(0));
        let at = |play: f64, big: bool| CommandInput {
            play,
            big,
            context: Context {
                revision: 1,
                ..input().context
            },
            ..input()
        };
        for command in [
            NoteCommand::Copy,
            NoteCommand::Duplicate,
            NoteCommand::Delete,
            NoteCommand::Split,
            NoteCommand::Left,
            NoteCommand::Right,
        ] {
            assert!(
                e.editor_available(command, &[], at(3.1, false)),
                "{command:?}"
            );
        }
        // Split cuts at the playhead on the grid (a sixteenth at 100 px a beat).
        assert!(matches!(
            e.note_command(NoteCommand::Split, &[], at(3.1, false))
                .action,
            Some(NoteAction::RegionSplit { layer: 0, at: 3.0 })
        ));
        // ← → nudge a grid step, ⇧ a bar, never before the song.
        assert!(matches!(
            e.note_command(NoteCommand::Right, &[], at(0.0, false))
                .action,
            Some(NoteAction::RegionMove {
                layer: 0,
                delta: 0.25,
                track: None
            })
        ));
        assert!(matches!(
            e.note_command(NoteCommand::Left, &[], at(0.0, true)).action,
            Some(NoteAction::RegionMove {
                layer: 0,
                delta: -1.37,
                track: None
            })
        ));
        assert!(matches!(
            e.note_command(NoteCommand::Delete, &[], at(0.0, false))
                .action,
            Some(NoteAction::RegionDelete { layer: 0 })
        ));
        // A copied audio part pastes at the playhead on the grid.
        let clip = Clip {
            kind: "note-regions".into(),
            version: 2,
            regions: vec![crate::looper::ClipRegion {
                track: 1,
                start: 0.0,
                end: 4.0,
                notes: vec![],
                audio: Some(crate::loop_format::AudioClip::new("take-3", -0.5)),
                loop_end: None,
                group: None,
                take: None,
                active: None,
                wheels: vec![],
                moves: vec![],
            }],
        };
        assert!(e.accept_region_clip(1, clip));
        assert!(matches!(
            e.note_command(NoteCommand::Paste, &[], at(6.3, false))
                .action,
            Some(NoteAction::RegionPaste {
                track: 1,
                at: 6.25,
                ..
            })
        ));
        // A part copied from a song's later tracks (Track 4, the last the
        // engine has) is as good a copy as one from Track 1; past them, none.
        let on = |track: usize| {
            let mut c = clip_on_track_one();
            c.regions[0].track = track;
            c
        };
        let last = crate::config::TRACK_COUNT - 1;
        assert!(e.accept_region_clip(1, on(last)));
        assert!(!e.accept_region_clip(1, on(last + 1)));
    }
    fn clip_on_track_one() -> Clip {
        Clip {
            kind: "note-regions".into(),
            version: 2,
            regions: vec![crate::looper::ClipRegion {
                track: 0,
                start: 0.0,
                end: 4.0,
                notes: vec![crate::looper::RegionClipNote {
                    beat: 0.0,
                    duration: 1.0,
                    midi: 60.0,
                    velocity: 0.7,
                    raw: None,
                }],
                audio: None,
                loop_end: None,
                group: None,
                take: None,
                active: None,
                wheels: vec![],
                moves: vec![],
            }],
        }
    }
    #[test]
    fn louder_and_softer_step_the_selection_velocity_and_stop_at_the_ends() {
        let mut data = [note(1.0, 0, 0.25, 60.0), note(2.0, 0, 1.0, 64.0)];
        data[1].velocity = 1.0;
        let mut e = NoteEditor::default();
        e.select(&data, [1.0, 2.0]);
        let plan = e.note_command(NoteCommand::Louder, &data, input());
        let Some(NoteAction::Edit(edits)) = plan.action else {
            panic!("louder")
        };
        // 0.7 is 89 of 127, so 97; the note already at 127 has nothing to do.
        assert_eq!(edits.len(), 1);
        assert_eq!(edits[0].id, Some(1.0));
        assert_eq!(edits[0].change.velocity, Some(97.0 / 127.0));
        assert!(edits[0].change.beat.is_none() && edits[0].change.midi.is_none());
        let plan = e.note_command(
            NoteCommand::Softer,
            &data,
            CommandInput {
                big: true,
                ..input()
            },
        );
        let Some(NoteAction::Edit(edits)) = plan.action else {
            panic!("softer")
        };
        assert_eq!(edits[0].change.velocity, Some(65.0 / 127.0));
        assert_eq!(edits[1].change.velocity, Some(103.0 / 127.0));
        assert_eq!(velocity_by(0.01, -24.0), 1.0 / 127.0);
        // Nothing selected: nothing to do.
        e.clear();
        assert!(!e.editor_available(NoteCommand::Louder, &data, input()));
    }
    #[test]
    fn velocity_sets_the_selection_to_one_value_on_every_track_and_holds_to_1_127() {
        // Two tracks' notes in one selection: one value for all; only velocity changes.
        let data = [
            note(1.0, 0, 0.25, 60.0),
            note(2.0, 1, 1.0, 64.0),
            note(3.0, 3, 2.0, 67.0),
        ];
        let mut e = NoteEditor::default();
        e.select(&data, [1.0, 2.0, 3.0]);
        let at = |value: f64| CommandInput { value, ..input() };
        let plan = e.note_command(NoteCommand::Velocity, &data, at(40.0));
        let Some(NoteAction::Edit(edits)) = plan.action else {
            panic!("velocity")
        };
        assert_eq!(edits.len(), 3);
        for edit in &edits {
            assert_eq!(edit.change.velocity, Some(40.0 / 127.0));
            assert!(
                edit.change.beat.is_none()
                    && edit.change.midi.is_none()
                    && edit.change.duration.is_none()
            );
        }
        // Typed values round and hold to 1–127; a note already there has nothing to do.
        assert_eq!(velocity_at(0.0), Some(1.0 / 127.0));
        assert_eq!(velocity_at(-5.0), Some(1.0 / 127.0));
        assert_eq!(velocity_at(300.0), Some(1.0));
        assert_eq!(velocity_at(88.6), Some(89.0 / 127.0));
        assert_eq!(velocity_at(f64::NAN), None);
        let plan = e.note_command(NoteCommand::Velocity, &data, at(500.0));
        let Some(NoteAction::Edit(edits)) = plan.action else {
            panic!("velocity 127")
        };
        assert!(edits.iter().all(|x| x.change.velocity == Some(1.0)));
        // Every note already at the value: nothing to do (as for a value that is no number).
        let mut there = data.clone();
        for n in &mut there {
            n.velocity = 40.0 / 127.0;
        }
        let plan = e.note_command(NoteCommand::Velocity, &there, at(40.2));
        assert_eq!(plan.status, CommandStatus::Unavailable);
        assert!(plan.action.is_none());
        assert_eq!(
            e.note_command(NoteCommand::Velocity, &data, at(f64::NAN))
                .status,
            CommandStatus::Unavailable
        );
        // It applies to a note selection only.
        e.clear();
        assert!(!e.editor_available(NoteCommand::Velocity, &data, at(40.0)));
    }
    #[test]
    fn clipboard_is_ordered_relative_data_and_duplicate_does_not_replace_it() {
        let data = [note(1.0, 0, 0.25, 60.0), note(2.0, 1, 1.0, 64.0)];
        let mut e = NoteEditor::default();
        e.select(&data, [2.0, 1.0]);
        assert_eq!(
            e.note_command(NoteCommand::Copy, &data, input()).status,
            CommandStatus::Copied(2)
        );
        assert_eq!(e.clipboard_len(), 2);
        let plan = e.note_command(NoteCommand::Duplicate, &data, input());
        let Some(NoteAction::Place {
            track, at, notes, ..
        }) = plan.action
        else {
            panic!("duplicate placement")
        };
        assert_eq!(track, 1);
        assert_eq!(at, 1.5);
        assert_eq!(notes[0].beat, 0.75);
        assert_eq!(notes[1].beat, 0.0);
        e.select(&data, [1.0]);
        e.note_command(NoteCommand::Duplicate, &data, input());
        assert_eq!(e.clipboard_len(), 2);
        e.clear();
        let plan = e.note_command(NoteCommand::Paste, &[], input());
        let Some(
            action @ NoteAction::Place {
                track: 0, at: 1.0, ..
            },
        ) = plan.action
        else {
            panic!("paste into armed track without source notes")
        };
        let adds = action.additions();
        assert_eq!(adds.len(), 2);
        assert_eq!(adds[0].beat, Some(1.75));
        assert_eq!(adds[1].beat, Some(1.0));
        assert_eq!(adds[0].midi, Some(64.0));
        assert_eq!(adds[0].duration, Some(0.5));
        assert_eq!(adds[0].velocity, Some(0.7));
    }
    #[test]
    fn empty_paste_covers_the_whole_phrase_and_full_loops_reject_partial_placement() {
        let data = [note(1.0, 0, 0.0, 60.0), note(2.0, 0, 9.0, 64.0)];
        let mut e = NoteEditor::default();
        e.select(&data, [1.0, 2.0]);
        e.note_command(
            NoteCommand::Copy,
            &data,
            CommandInput {
                context: Context {
                    length: 12.0,
                    ..input().context
                },
                ..input()
            },
        );
        let empty = CommandInput {
            context: Context {
                revision: 2,
                length: 0.0,
                ..input().context
            },
            ..input()
        };
        let plan = e.note_command(NoteCommand::Paste, &[], empty);
        assert!(matches!(
            plan.action,
            Some(NoteAction::Place {
                at: 0.0,
                initialize_length: Some(12.0),
                ..
            })
        ));
        assert_eq!(e.clipboard_len(), 2);
        let plan = e.note_command(NoteCommand::Paste, &[], input());
        assert_eq!(plan.status, CommandStatus::NoRoom);
        assert!(plan.action.is_none());
        let mut capacity = input();
        capacity.context.length = 12.0;
        capacity.play = 2.75;
        let plan = e.note_command(NoteCommand::Paste, &[], capacity);
        assert_eq!(plan.status, CommandStatus::NoRoom);
        assert_eq!(e.clipboard_len(), 2);
    }
    #[test]
    fn nudge_uses_the_first_selected_grid_and_clamps_the_whole_group() {
        let data = [note(1.0, 0, 0.0, 60.0), note(2.0, 1, 1.0, 64.0)];
        let mut e = NoteEditor::default();
        e.select(&data, [2.0, 1.0]);
        assert_eq!(
            e.note_command(NoteCommand::Left, &data, input()).status,
            CommandStatus::Unavailable
        );
        let plan = e.note_command(NoteCommand::Right, &data, input());
        let Some(NoteAction::Edit(edits)) = plan.action else {
            panic!("nudge edits")
        };
        assert_eq!(edits.len(), 2);
        assert_eq!(edits[0].id, Some(2.0));
        assert_eq!(edits[0].change.beat, Some(1.25));
        assert_eq!(edits[1].change.beat, Some(0.25));
        let plan = e.note_command(
            NoteCommand::Up,
            &data,
            CommandInput {
                big: true,
                ..input()
            },
        );
        let Some(NoteAction::Edit(edits)) = plan.action else {
            panic!("octave edits")
        };
        assert_eq!(edits[0].change.midi, Some(76.0));
        assert_eq!(edits[1].change.midi, Some(72.0));
    }
    #[test]
    fn note_nudges_follow_the_zoom_grid_unless_the_track_is_quantized() {
        let data = [note(1.0, 0, 1.0, 60.0), note(2.0, 1, 1.0, 64.0)];
        let beat = |plan: CommandPlan| {
            let Some(NoteAction::Edit(edits)) = plan.action else {
                panic!("nudge edits")
            };
            edits[0].change.beat.unwrap()
        };
        let zoomed_out = CommandInput {
            pixels_per_beat: 25.0,
            ..input()
        };
        let mut e = NoteEditor::default();
        // Track 2 is not quantized: an eighth at 25 px a beat, as parts move.
        e.select(&data, [2.0]);
        assert_eq!(
            beat(e.note_command(NoteCommand::Right, &data, zoomed_out)),
            1.5
        );
        assert_eq!(
            beat(e.note_command(NoteCommand::Left, &data, input())),
            0.75
        );
        // ⇧ moves a bar.
        let big = CommandInput {
            big: true,
            ..input()
        };
        assert_eq!(beat(e.note_command(NoteCommand::Right, &data, big)), 5.0);
        // Track 1 quantizes to an eighth: its own grid at any zoom.
        e.select(&data, [1.0]);
        assert_eq!(
            beat(e.note_command(NoteCommand::Right, &data, input())),
            1.5
        );
        assert_eq!(
            beat(e.note_command(NoteCommand::Right, &data, zoomed_out)),
            1.5
        );
    }
    #[test]
    fn scope_select_all_and_no_room_do_not_mutate_notes_or_clipboard() {
        let data = [note(1.0, 0, 0.0, 60.0), note(2.0, 1, 1.0, 64.0)];
        let mut e = NoteEditor::default();
        assert_eq!(
            e.note_command(NoteCommand::SelectAll, &data, input())
                .status,
            CommandStatus::Done
        );
        assert_eq!(e.ids().collect::<Vec<_>>(), vec![1.0, 2.0]);
        e.clear();
        e.note_command(
            NoteCommand::SelectAll,
            &data,
            CommandInput {
                track: Some(1),
                ..input()
            },
        );
        assert_eq!(e.ids().collect::<Vec<_>>(), vec![2.0]);
        e.note_command(NoteCommand::Copy, &data, input());
        let mut limited = input();
        limited.context.length = 1.25;
        assert_eq!(
            e.note_command(NoteCommand::Duplicate, &data, limited)
                .status,
            CommandStatus::NoRoom
        );
        assert_eq!(e.clipboard_len(), 1);
        assert_eq!(e.ids().collect::<Vec<_>>(), vec![2.0]);
        let range = e.note_command(NoteCommand::Cycle, &data, input());
        assert!(matches!(
            range.action,
            Some(NoteAction::Cycle {
                start: 0.0,
                end: 4.0
            })
        ));
        e.clear_clipboard();
        assert!(!e.command_available(NoteCommand::Paste, &data, 8.0));
    }
}
