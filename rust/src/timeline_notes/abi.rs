//! Numeric browser bridge. The shared NoteEditor remains the only gesture and
//! selection authority; these copied packets contain no borrowed host objects.
use super::*;
use std::{cell::RefCell, ptr};

const TRACKS: usize = crate::config::TRACK_COUNT;
const CONTEXT_HEADER: usize = 2 * TRACKS + 10;
const LIMIT: usize = crate::loop_format::MAX_NOTES;
const ROW: usize = 9;
/// A part as the host observes it: layer, key, track, start, end, loop end
/// (NaN: none), flags (1 audio, 2 an inactive take, 4 being recorded), the
/// move limits (low, high; NaN NaN: none), reach (NaN: none), bar and the
/// repeat limit (NaN: none).
const PART_ROW: usize = 12;
/// Parts a song can list (one per layer).
const PARTS: usize = 4096;
const HEADER: usize = 15;
/// The region packet's header (see `refresh`).
const REGION_HEADER: usize = 19;
const ACTION_HEADER: usize = 12;
const MAX_CLIP_BYTES: usize = 32 * 1024 * 1024;
/// What the host lets the timeline do now: the context packet's access slot
/// (0, 1, 2). The one rule every gesture and command below reads.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Access {
    /// 0: the looper takes no edits at all; a press only selects (the host's).
    None,
    /// 1: every gesture and command.
    Edit,
    /// 2: the engine takes no edit now (a pass runs): what changes nothing in
    /// the song stays, a marquee and the commands that only select or copy
    /// notes (`NoteEditor::command_reads_only`); every edit waits.
    Select,
}
impl Access {
    fn read(v: f64) -> Result<Self, ()> {
        Ok([Self::None, Self::Edit, Self::Select][count(v, 2)?])
    }
}
struct Bridge {
    editor: NoteEditor,
    notes: Vec<DrawnNote>,
    context: Context,
    access: Access,
    input: Vec<f64>,
    output: Vec<f64>,
    commit: Vec<NoteEdit>,
    plan: Option<CommandPlan>,
    action_output: Vec<f64>,
    region_output: Vec<f64>,
    command_input: Option<CommandInput>,
    clip_input: Vec<u8>,
    clip_output: Vec<u8>,
    range_output: Vec<f64>,
}
impl Default for Bridge {
    fn default() -> Self {
        let mut b = Self {
            editor: NoteEditor::default(),
            notes: Vec::new(),
            context: Context {
                revision: 0,
                length: 0.0,
                looping: true,
                quantize: [0.0; TRACKS],
                strength: [1.0; TRACKS],
                snap_step: 0.0,
                bar: 4.0,
                beat: 1.0,
            },
            access: Access::None,
            input: Vec::new(),
            output: Vec::new(),
            commit: Vec::new(),
            plan: None,
            action_output: Vec::new(),
            region_output: Vec::new(),
            command_input: None,
            clip_input: Vec::new(),
            clip_output: Vec::new(),
            range_output: Vec::new(),
        };
        b.refresh();
        b
    }
}
fn count(v: f64, max: usize) -> Result<usize, ()> {
    if v.is_finite() && v >= 0.0 && v.fract() == 0.0 && v <= max as f64 {
        Ok(v as usize)
    } else {
        Err(())
    }
}
fn region_limits(values: &[f64]) -> Result<Option<[f64; 2]>, ()> {
    if values.len() != 2 {
        return Err(());
    }
    if values.iter().all(|v| v.is_nan()) {
        return Ok(None);
    }
    if !values.iter().all(|v| v.is_finite()) || values[0] > 0.0 || values[1] < 0.0 {
        return Err(());
    }
    Ok(Some([values[0], values[1]]))
}
fn optional(v: f64) -> Option<f64> {
    (!v.is_nan()).then_some(v)
}
fn part(row: &[f64; PART_ROW]) -> Result<RegionBounds, ()> {
    let flags = count(row[6], 7)?;
    let key = row[1];
    if !key.is_finite() || key < 0.0 || key.fract() != 0.0 || key > 9_007_199_254_740_991.0 {
        return Err(());
    }
    if row[5].is_infinite() || row[9].is_infinite() {
        return Err(());
    }
    Ok(RegionBounds {
        layer: count(row[0], LIMIT)?,
        key: key as u64,
        track: count(row[2], TRACKS - 1)?,
        start: row[3],
        end: row[4],
        loop_end: optional(row[5]),
        audio: flags & 1 != 0,
        inactive: flags & 2 != 0,
        live: flags & 4 != 0,
        move_limits: region_limits(&row[7..9])?,
        reach: optional(row[9]),
        bar: row[10],
        repeat_limit: if row[11].is_nan() {
            None
        } else {
            Some(count(row[11], crate::looper::MAX_REGION_REPEATS)?)
        },
    })
}
impl Bridge {
    /// Every edit is taken now.
    fn edits(&self) -> bool {
        self.access == Access::Edit
    }
    /// Whether the access lets `command` run: every command with edits, only
    /// the ones that change nothing in the song while the timeline selects.
    fn allows(&self, command: NoteCommand) -> bool {
        match self.access {
            Access::None => false,
            Access::Edit => true,
            Access::Select => self.editor.command_reads_only(command),
        }
    }
    fn observe(&mut self) -> Result<(), ()> {
        if self.input.len() < CONTEXT_HEADER {
            return Err(());
        }
        let p = &self.input;
        if !p[0].is_finite() || p[0] < 0.0 || !p[2..2 + TRACKS].iter().all(|q| GRID.contains(q)) {
            return Err(());
        }
        let length = p[0];
        let looping = count(p[1], 1)? == 1;
        let quantize = std::array::from_fn(|i| p[2 + i]);
        let strength =
            std::array::from_fn(|i| crate::loop_format::clean_strength(p[2 + TRACKS + i]));
        let snap_step = p[2 + 2 * TRACKS];
        if !(snap_step == 0.0 || GRID.contains(&snap_step)) {
            return Err(());
        }
        let access = Access::read(p[3 + 2 * TRACKS])?;
        let replace = count(p[4 + 2 * TRACKS], 1)? == 1;
        let size = count(p[5 + 2 * TRACKS], LIMIT)?;
        let external_revision = if p[6 + 2 * TRACKS].is_nan() {
            None
        } else {
            let revision = p[6 + 2 * TRACKS];
            if !revision.is_finite()
                || revision < 0.0
                || revision.fract() != 0.0
                || revision > 9_007_199_254_740_991.0
            {
                return Err(());
            }
            Some(revision as u64)
        };
        let bar = p[7 + 2 * TRACKS];
        let beat = p[8 + 2 * TRACKS];
        let parts = count(p[9 + 2 * TRACKS], PARTS)?;
        let notes_end = CONTEXT_HEADER + if replace { size * ROW } else { 0 };
        if !(bar.is_finite() && (1.0..=16.0).contains(&bar) && (bar * 2.0).fract() == 0.0 && [0.5, 1.0, 1.5].contains(&beat))
            || (!replace && size != 0)
            || p.len() != notes_end + parts * PART_ROW
        {
            return Err(());
        }
        let parts = p[notes_end..]
            .as_chunks::<PART_ROW>()
            .0
            .iter()
            .map(part)
            .collect::<Result<Vec<_>, ()>>()?;
        let notes = if replace {
            let mut notes = Vec::with_capacity(size);
            for n in p[CONTEXT_HEADER..notes_end].as_chunks::<ROW>().0 {
                let flags = count(n[8], 31)?;
                if !n[..8].iter().all(|v| v.is_finite()) {
                    return Err(());
                }
                let id = if flags & 8 != 0 {
                    Some(if n[0] == 0.0 { 0.0 } else { n[0] })
                } else {
                    None
                };
                notes.push(DrawnNote {
                    id,
                    beat: n[1],
                    midi: n[2],
                    duration: n[3],
                    velocity: n[4],
                    track: edit::lane(n[5], TRACKS) as usize,
                    layer: count(n[6], LIMIT)?,
                    raw: (flags & 16 != 0).then_some(n[7]),
                    active: (flags & 4 != 0).then_some(false),
                    open: (flags & 1 != 0).then_some(true),
                    draft: (flags & 2 != 0).then_some(true),
                    group: None,
                    take: None,
                });
            }
            Some(notes)
        } else {
            None
        };
        let changed = notes.as_ref().is_some_and(|n| *n != self.notes)
            || length != self.context.length
            || looping != self.context.looping
            || quantize != self.context.quantize
            || strength != self.context.strength
            || external_revision.is_some_and(|revision| revision != self.context.revision);
        if changed {
            let revision = external_revision.map(Ok).unwrap_or_else(|| {
                self.context
                    .revision
                    .checked_add(1)
                    .filter(|v| *v <= 9_007_199_254_740_991)
                    .ok_or(())
            })?;
            if let Some(notes) = notes {
                self.notes = notes;
            }
            self.context = Context {
                revision,
                length,
                looping,
                quantize,
                strength,
                bar,
                beat,
                snap_step,
            };
            self.editor.synchronize(&self.notes, revision);
        }
        // The meter is no document change: a gesture keeps the grid it began
        // with, and one whose part's bar changed is dropped as its part is.
        self.context.bar = bar;
        self.context.beat = beat;
        self.context.snap_step = snap_step;
        self.editor.observe_parts(parts);
        self.access = access;
        self.editor.synchronize(&self.notes, self.context.revision);
        match access {
            Access::None => {
                self.editor.cancel();
            }
            Access::Select => {
                self.editor.cancel_edits();
            }
            Access::Edit => {}
        }
        Ok(())
    }
    /// [command, play, meter, track (-1 none), armed, big, pixels per beat]
    /// and, for a command that sets a value (Velocity), the value.
    fn read_command_input(&self) -> Result<CommandInput, ()> {
        let p = &self.input;
        if p.len() != 7 && p.len() != 8 {
            return Err(());
        }
        Ok(CommandInput {
            context: self.context,
            play: p[1],
            meter: p[2],
            track: if p[3] == -1.0 {
                None
            } else {
                Some(count(p[3], TRACKS - 1)?)
            },
            armed: count(p[4], TRACKS - 1)?,
            big: count(p[5], 1)? == 1,
            pixels_per_beat: p[6],
            value: p.get(7).copied().unwrap_or(f64::NAN),
        })
    }
    fn range_context(&self, p: &[f64]) -> Result<RangeContext, ()> {
        if p.len() != 5 {
            return Err(());
        }
        Ok(RangeContext {
            revision: self.context.revision,
            length: self.context.length,
            looping: self.context.looping,
            meter: p[0],
            cycle: if count(p[1], 1)? == 1 {
                Some([p[2], p[3]])
            } else {
                None
            },
            enabled: count(p[4], 1)? == 1 && self.edits(),
        })
    }
    fn command(&mut self, op: u32) -> Result<(), ()> {
        self.commit.clear();
        self.plan = None;
        match op {
            1 => self.observe()?,
            2 => {
                let Some((&size, ids)) = self.input.split_first() else {
                    return Err(());
                };
                if count(size, LIMIT)? != ids.len() || !ids.iter().all(|v| v.is_finite()) {
                    return Err(());
                }
                self.editor.select(
                    &self.notes,
                    ids.iter().map(|v| if *v == 0.0 { 0.0 } else { *v }),
                );
            }
            3 => {
                if self.input.len() != 8 {
                    return Err(());
                }
                if self.edits() {
                    let p = &self.input;
                    let id = if p[0] == 0.0 { 0.0 } else { p[0] };
                    let begin = Begin {
                        point: [p[1], p[2]],
                        scale: [p[3], p[4]],
                        resize: count(p[5], 1)? == 1,
                        context: self.context,
                    };
                    let extend = count(p[6], 1)? == 1;
                    if count(p[7], 1)? == 1 && !extend {
                        self.editor.press_velocity(&self.notes, id, begin);
                    } else {
                        self.editor.press(&self.notes, id, begin, extend);
                    }
                }
            }
            4 => {
                if self.input.len() != 3 {
                    return Err(());
                }
                self.editor.motion(
                    [self.input[0], self.input[1]],
                    count(self.input[2], 1)? == 1,
                );
            }
            5 => {
                if self.edits() {
                    if let Some(commit) = self.editor.finish() {
                        self.commit = commit.edits;
                    }
                } else {
                    self.editor.cancel();
                }
            }
            6 => {
                self.editor.cancel();
            }
            7 => self.editor.clear(),
            8 => self.editor.settle(),
            9 => {
                if self.input.len() != 3 {
                    return Err(());
                }
                let extend = count(self.input[2], 1)? == 1;
                if self.access != Access::None {
                    self.editor.begin_marquee(
                        &self.notes,
                        self.context.revision,
                        [self.input[0], self.input[1]],
                        extend,
                    );
                }
            }
            10 => {
                if self.input.len() < 3 {
                    return Err(());
                }
                let size = count(self.input[2], LIMIT)?;
                if self.input.len() != 3 + size * 5 {
                    return Err(());
                }
                let mut boxes = Vec::with_capacity(size);
                for row in self.input[3..].as_chunks::<5>().0 {
                    if !row.iter().all(|v| v.is_finite()) || row[3] < 0.0 || row[4] < 0.0 {
                        return Err(());
                    }
                    boxes.push(NoteBox {
                        id: if row[0] == 0.0 { 0.0 } else { row[0] },
                        rect: [row[1], row[2], row[3], row[4]],
                    });
                }
                self.editor
                    .marquee_motion(&self.notes, &boxes, [self.input[0], self.input[1]]);
            }
            11 => {
                self.editor.finish_marquee();
            }
            12 => {
                let input = self.read_command_input()?;
                let command = NoteCommand::ALL[count(self.input[0], NoteCommand::ALL.len() - 1)?];
                self.command_input = Some(input);
                if self.allows(command) {
                    self.plan = Some(self.editor.note_command(command, &self.notes, input));
                }
            }
            13 => self.editor.clear_clipboard(),
            14 => {
                if self.input.len() != 1 {
                    return Err(());
                }
                let layer = count(self.input[0], LIMIT)?;
                self.editor.select_region(layer);
            }
            15 => {
                // [layer, x, y, pixels per beat, gesture (0 move, 1 loop,
                // 2 trim start, 3 trim end), trim low, trim high (NaN NaN:
                // the song)].
                if self.input.len() != 7 {
                    return Err(());
                }
                let p = &self.input;
                let limits = match (optional(p[5]), optional(p[6])) {
                    (None, None) => None,
                    (Some(lo), Some(hi)) => Some([lo, hi]),
                    _ => return Err(()),
                };
                let begin = RegionBegin {
                    point: [p[1], p[2]],
                    pixels_per_beat: p[3],
                    gesture: RegionGesture::ALL[count(p[4], 3)?],
                    limits,
                    context: self.context,
                };
                if self.edits() {
                    self.editor.press_region(count(p[0], LIMIT)?, begin);
                }
            }
            16 => {
                if self.input.len() != 4 {
                    return Err(());
                }
                let p = &self.input;
                let track = if p[2] == -1.0 {
                    None
                } else {
                    Some(count(p[2], TRACKS - 1)?)
                };
                self.editor
                    .region_motion([p[0], p[1]], track, count(p[3], 1)? == 1);
            }
            17 | 18 => {
                if self.edits() {
                    self.plan = self.editor.finish_region_drag(op == 18);
                } else {
                    self.editor.cancel();
                }
            }
            19 => self.command_input = Some(self.read_command_input()?),
            20 => {
                if self.input.len() != 1 {
                    return Err(());
                }
                let clip = serde_json::from_slice::<serde_json::Value>(&self.clip_input)
                    .ok()
                    .and_then(|v| crate::looper::Clip::from_value(&v, TRACKS));
                self.clip_input.clear();
                // A part's copy changes nothing: its answer is taken whenever
                // the timeline selects.
                let accepted = self.access != Access::None
                    && self.input[0] == self.context.revision as f64
                    && clip
                        .is_some_and(|c| self.editor.accept_region_clip(self.context.revision, c));
                self.plan = Some(CommandPlan {
                    revision: self.context.revision,
                    status: if accepted {
                        CommandStatus::Copied(self.editor.clipboard_len())
                    } else {
                        CommandStatus::Unavailable
                    },
                    action: None,
                });
            }

            21 => self.editor.observe_range(self.range_context(&self.input)?),
            22 => {
                if self.input.len() != 9 {
                    return Err(());
                }
                let p = &self.input;
                let begin = RangeBegin {
                    kind: RangeKind::ALL[count(p[0], 4)?],
                    x: p[1],
                    beat: p[2],
                    pixels_per_beat: p[3],
                    context: self.range_context(&p[4..])?,
                };
                self.editor.press_range(begin);
            }
            23 => {
                if self.input.len() != 2 {
                    return Err(());
                }
                self.editor.range_motion(self.input[0], self.input[1]);
            }
            24 => self.plan = self.editor.finish_range(),
            25 => {
                if self.input.len() != 7 {
                    return Err(());
                }
                // A locate is no edit: the host's own rule says whether the
                // ruler moves the playhead (during an overdub it does, while
                // the editor takes no edits).
                let mut context = self.range_context(&self.input[2..])?;
                context.enabled = count(self.input[6], 1)? == 1;
                self.plan = self
                    .editor
                    .locate_plan(context, self.input[0], self.input[1]);
            }
            // [revision]: the host sends a key or menu command's plan; the
            // editor commits until op 8 settles it.
            26 => {
                if self.input.len() != 1 {
                    return Err(());
                }
                let revision = count(self.input[0], usize::MAX)? as u64;
                self.editor.submit(revision);
            }
            _ => return Err(()),
        }
        self.refresh();
        Ok(())
    }
    fn refresh_action(&mut self) {
        // [1]: a bit per command available now, then (shifted by the
        // command count) a bit per command that applies to the selection
        // whatever gesture is under way.
        let input = self.command_input.unwrap_or(CommandInput {
            context: self.context,
            play: 0.0,
            meter: 4.0,
            track: None,
            armed: 0,
            big: false,
            pixels_per_beat: f64::NAN,
            value: f64::NAN,
        });
        let applies_shift = NoteCommand::ALL.len();
        let mut offered = 0.0;
        for (i, c) in NoteCommand::ALL.into_iter().enumerate() {
            if self.allows(c) && self.editor.editor_available(c, &self.notes, input) {
                offered += (1u32 << i) as f64;
            }
            if self.allows(c) && self.editor.editor_applies(c, &self.notes, input) {
                offered += (1u32 << (applies_shift + i)) as f64;
            }
        }
        let out = &mut self.action_output;
        out.clear();
        out.resize(ACTION_HEADER, 0.0);
        out[0] = self.editor.clipboard_len() as f64;
        out[11] = self.editor.clipboard_kind() as f64;
        out[1] = offered;
        out[10] = f64::NAN;
        self.clip_output.clear();
        let Some(plan) = &self.plan else {
            return;
        };
        out[3] = match plan.status {
            CommandStatus::Unavailable => 0.0,
            CommandStatus::Done => 1.0,
            CommandStatus::Copied(_) => 2.0,
            CommandStatus::NoRoom => 3.0,
        };
        out[4] = plan.revision as f64;
        let Some(action) = &plan.action else {
            return;
        };
        out[7] = action.count() as f64;
        match action {
            NoteAction::Edit(edits) => {
                out[2] = 1.0;
                for e in edits {
                    out.extend(edit_row(e));
                }
            }
            NoteAction::Delete(ids) => {
                out[2] = 2.0;
                out.extend(ids);
            }
            NoteAction::Place {
                track,
                at,
                notes,
                initialize_length,
            } => {
                out[2] = 3.0;
                out[5] = *track as f64;
                out[6] = *at;
                out[10] = initialize_length.unwrap_or(f64::NAN);
                for n in notes {
                    out.extend([n.beat, n.midi, n.duration, n.velocity]);
                }
            }
            NoteAction::RegionMove {
                layer,
                delta,
                track,
            } => {
                out[2] = 5.0;
                out[5] = track.map_or(-1.0, |t| t as f64);
                out[6] = *delta;
                out[8] = *layer as f64;
            }
            NoteAction::RegionLoop { layer, times } => {
                out[2] = 6.0;
                out[6] = *times;
                out[8] = *layer as f64;
            }
            NoteAction::Cycle { start, end } => {
                out[2] = 4.0;
                out[8] = *start;
                out[9] = *end;
            }
            NoteAction::RegionCopy { layer } => {
                out[2] = 7.0;
                out[8] = *layer as f64;
            }
            NoteAction::RegionPaste { clip, track, at } => {
                out[2] = 8.0;
                out[5] = *track as f64;
                out[6] = *at;
                self.clip_output = serde_json::to_vec(clip).unwrap();
            }
            NoteAction::RegionDuplicate { layer } => {
                out[2] = 9.0;
                out[8] = *layer as f64;
            }
            NoteAction::RegionDuplicateAt { layer, track, at } => {
                out[2] = 18.0;
                out[8] = *layer as f64;
                out[5] = *track as f64;
                out[6] = *at;
            }
            NoteAction::RegionDelete { layer } => {
                out[2] = 10.0;
                out[8] = *layer as f64;
            }
            NoteAction::RegionSplit { layer, at } => {
                out[2] = 11.0;
                out[8] = *layer as f64;
                out[6] = *at;
            }
            NoteAction::ClearTrack { track } => {
                out[2] = 12.0;
                out[5] = *track as f64;
            }
            NoteAction::Length { length } => {
                out[2] = 13.0;
                out[6] = *length;
            }
            NoteAction::Locate { at } => {
                out[2] = 14.0;
                out[6] = *at;
            }
            NoteAction::ChooseTake { group, take } => {
                out[2] = 15.0;
                out[8] = *group;
                out[9] = *take;
            }
            // Audio parts are a desktop capability; the browser editor never
            // plans a trim.
            // The page makes these itself; no gesture plans one.
            NoteAction::Section { .. } => out[2] = 20.0,
            NoteAction::RegionTrim { layer, start, end } => {
                out[2] = 16.0;
                out[8] = *layer as f64;
                out[6] = *start;
                out[9] = *end;
            }
            // The page sends this itself (its fade handles and menu).
            NoteAction::AudioShape { .. } => out[2] = 19.0,
            // The takes menu sends this itself; no gesture or key plans it.
            NoteAction::DeleteTake { group, take } => {
                out[2] = 17.0;
                out[8] = *group;
                out[9] = *take;
            }
        }
    }
    fn refresh(&mut self) {
        self.refresh_action();
        self.range_output.clear();
        self.range_output.resize(8, 0.0);
        self.range_output[0] = self.editor.range_dragging() as u8 as f64;
        self.range_output[1] = self.editor.range_pending() as u8 as f64;
        if let Some(p) = self.editor.range_preview() {
            self.range_output[2..].copy_from_slice(&[
                p.kind as u8 as f64,
                p.moved as u8 as f64,
                p.start,
                p.end,
                p.length,
                p.revision as f64,
            ]);
        }
        // The region packet: selection layer (-1 none), dragging, pending,
        // then the preview: source layer, track, start, end, delta, target
        // track, times, moved, gesture (0 move, 1 loop, 2 trim start, 3 trim
        // end), revision, length, note count, trim start, trim end, grid;
        // then the selection's key (-1 none); then the note rows (id, beat,
        // midi, duration, track, copy).
        self.region_output.clear();
        self.region_output.resize(REGION_HEADER, 0.0);
        self.region_output[0] = self.editor.region_layer().map_or(-1.0, |l| l as f64);
        self.region_output[1] = self.editor.region_dragging() as u8 as f64;
        self.region_output[2] = self.editor.region_pending() as u8 as f64;
        self.region_output[18] = self.editor.region_key().map_or(-1.0, |k| k as f64);
        if let Some(p) = self.editor.region_preview() {
            let gesture = RegionGesture::ALL
                .iter()
                .position(|g| *g == p.gesture)
                .unwrap();
            self.region_output[3..14].copy_from_slice(&[
                p.source.layer as f64,
                p.source.track as f64,
                p.source.start,
                p.source.end,
                p.delta,
                p.track as f64,
                p.times,
                p.moved as u8 as f64,
                gesture as f64,
                p.revision as f64,
                p.length,
            ]);
            self.region_output[15..18].copy_from_slice(&[p.trim[0], p.trim[1], p.grid]);
            for n in &self.notes {
                for (copy, n) in self.editor.region_note_copies(n) {
                    self.region_output.extend([
                        n.id.unwrap(),
                        n.beat,
                        n.midi,
                        n.duration,
                        n.track as f64,
                        copy as f64,
                    ]);
                    self.region_output[14] += 1.0;
                }
            }
        }

        self.output.clear();
        self.output.resize(HEADER, 0.0);
        let drag = self.editor.note_drag();
        self.output[0] = self.editor.dragging() as u8 as f64;
        self.output[1] = drag.is_some_and(|d| d.moved) as u8 as f64;
        self.output[2] = drag.and_then(|d| d.anchor.id).unwrap_or(f64::NAN);
        // 1 a resize, 2 a velocity drag.
        self.output[3] = if self.editor.velocity_drag() {
            2.0
        } else {
            drag.is_some_and(|d| d.begin.resize) as u8 as f64
        };
        // 1: a note drag awaits its answer; 2: anything awaits its answer.
        self.output[4] = f64::from(
            u8::from(self.editor.note_pending()) | u8::from(self.editor.committing()) << 1,
        );
        self.output[5] = self.editor.selected.len() as f64;
        self.output[7] = self.commit.len() as f64;
        self.output[8] = self.context.revision as f64;
        if let Some(marquee) = self.editor.marquee() {
            self.output[9] = 1.0;
            self.output[10] = marquee.moved as u8 as f64;
            self.output[11..15].copy_from_slice(&[
                marquee.from[0],
                marquee.from[1],
                marquee.to[0],
                marquee.to[1],
            ]);
        }
        self.output.extend(self.editor.ids());
        if let Some(drag) = drag {
            for note in &drag.notes {
                if note
                    .id
                    .is_some_and(|id| drag.changes.contains_key(&id.to_bits()))
                {
                    let n = self.editor.preview(note);
                    self.output
                        .extend([n.id.unwrap(), n.beat, n.midi, n.duration, n.velocity]);
                    self.output[6] += 1.0;
                }
            }
        }
        for e in &self.commit {
            self.output.extend(edit_row(e));
        }
    }
}
/// An edit as six numbers: id, beat, midi, duration, velocity, then flags for
/// the fields present (1 beat, 2 midi, 4 duration, 8 velocity).
fn edit_row(e: &NoteEdit) -> [f64; 6] {
    let c = e.change;
    let flags = u8::from(c.beat.is_some())
        | (u8::from(c.midi.is_some()) * 2)
        | (u8::from(c.duration.is_some()) * 4)
        | (u8::from(c.velocity.is_some()) * 8);
    [
        e.id.unwrap(),
        c.beat.unwrap_or(0.0),
        c.midi.unwrap_or(0.0),
        c.duration.unwrap_or(0.0),
        c.velocity.unwrap_or(0.0),
        flags.into(),
    ]
}
#[derive(Default)]
struct Registry {
    next: u32,
    states: BTreeMap<u32, Bridge>,
}
thread_local! {static STATES:RefCell<Registry>=RefCell::new(Registry::default());}
#[no_mangle]
pub extern "C" fn note_timeline_notes_version() -> u32 {
    5
}
#[no_mangle]
pub extern "C" fn note_timeline_notes_commands_version() -> u32 {
    6
}
#[no_mangle]
pub extern "C" fn note_timeline_notes_ranges_version() -> u32 {
    1
}
#[no_mangle]
pub extern "C" fn note_timeline_notes_range_output(id: u32) -> *const f64 {
    STATES.with(|r| {
        r.borrow()
            .states
            .get(&id)
            .map_or(ptr::null(), |b| b.range_output.as_ptr())
    })
}
#[no_mangle]
pub extern "C" fn note_timeline_notes_range_output_len(id: u32) -> u32 {
    STATES.with(|r| {
        r.borrow()
            .states
            .get(&id)
            .map_or(0, |b| b.range_output.len() as u32)
    })
}
#[no_mangle]
pub extern "C" fn note_timeline_notes_clip_input(id: u32, len: u32) -> *mut u8 {
    STATES.with(|r| {
        let mut r = r.borrow_mut();
        let Some(b) = r.states.get_mut(&id) else {
            return ptr::null_mut();
        };
        let len = len as usize;
        if len > MAX_CLIP_BYTES
            || b.clip_input
                .try_reserve(len.saturating_sub(b.clip_input.len()))
                .is_err()
        {
            return ptr::null_mut();
        }
        b.clip_input.resize(len, 0);
        b.clip_input.as_mut_ptr()
    })
}
#[no_mangle]
pub extern "C" fn note_timeline_notes_clip_output(id: u32) -> *const u8 {
    STATES.with(|r| {
        r.borrow()
            .states
            .get(&id)
            .map_or(ptr::null(), |b| b.clip_output.as_ptr())
    })
}
#[no_mangle]
pub extern "C" fn note_timeline_notes_clip_output_len(id: u32) -> u32 {
    STATES.with(|r| {
        r.borrow()
            .states
            .get(&id)
            .map_or(0, |b| b.clip_output.len() as u32)
    })
}
#[no_mangle]
pub extern "C" fn note_timeline_notes_action_output(id: u32) -> *const f64 {
    STATES.with(|r| {
        r.borrow()
            .states
            .get(&id)
            .map_or(ptr::null(), |b| b.action_output.as_ptr())
    })
}
#[no_mangle]
pub extern "C" fn note_timeline_notes_action_output_len(id: u32) -> u32 {
    STATES.with(|r| {
        r.borrow()
            .states
            .get(&id)
            .map_or(0, |b| b.action_output.len() as u32)
    })
}
#[no_mangle]
pub extern "C" fn note_timeline_notes_regions_version() -> u32 {
    6
}
#[no_mangle]
pub extern "C" fn note_timeline_notes_region_output(id: u32) -> *const f64 {
    STATES.with(|r| {
        r.borrow()
            .states
            .get(&id)
            .map_or(ptr::null(), |b| b.region_output.as_ptr())
    })
}
#[no_mangle]
pub extern "C" fn note_timeline_notes_region_output_len(id: u32) -> u32 {
    STATES.with(|r| {
        r.borrow()
            .states
            .get(&id)
            .map_or(0, |b| b.region_output.len() as u32)
    })
}
#[no_mangle]
pub extern "C" fn note_timeline_notes_new() -> u32 {
    STATES.with(|r| {
        let mut r = r.borrow_mut();
        let Some(id) = r.next.checked_add(1) else {
            return 0;
        };
        r.next = id;
        r.states.insert(id, Bridge::default());
        id
    })
}
#[no_mangle]
pub extern "C" fn note_timeline_notes_free(id: u32) -> u32 {
    STATES.with(|r| r.borrow_mut().states.remove(&id).is_some() as u32)
}
#[no_mangle]
pub extern "C" fn note_timeline_notes_live() -> u32 {
    STATES.with(|r| r.borrow().states.len() as u32)
}
#[no_mangle]
pub extern "C" fn note_timeline_notes_input(id: u32, len: u32) -> *mut f64 {
    STATES.with(|r| {
        let mut r = r.borrow_mut();
        let Some(b) = r.states.get_mut(&id) else {
            return ptr::null_mut();
        };
        let len = len as usize;
        if len > LIMIT * ROW + PARTS * PART_ROW + 32
            || b.input
                .try_reserve(len.saturating_sub(b.input.len()))
                .is_err()
        {
            return ptr::null_mut();
        }
        b.input.resize(len, 0.0);
        b.input.as_mut_ptr()
    })
}
#[no_mangle]
pub extern "C" fn note_timeline_notes_command(id: u32, op: u32) -> u32 {
    STATES.with(|r| {
        r.borrow_mut()
            .states
            .get_mut(&id)
            .is_some_and(|b| b.command(op).is_ok()) as u32
    })
}
#[no_mangle]
pub extern "C" fn note_timeline_notes_output(id: u32) -> *const f64 {
    STATES.with(|r| {
        r.borrow()
            .states
            .get(&id)
            .map_or(ptr::null(), |b| b.output.as_ptr())
    })
}
#[no_mangle]
pub extern "C" fn note_timeline_notes_output_len(id: u32) -> u32 {
    STATES.with(|r| {
        r.borrow()
            .states
            .get(&id)
            .map_or(0, |b| b.output.len() as u32)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn packet(first_grid: f64, fields: &[f64]) -> Vec<f64> {
        let mut input = vec![4.0, 1.0, first_grid];
        input.resize(2 + TRACKS, 0.0);
        // Every track's quantize strength.
        input.resize(2 + 2 * TRACKS, 1.0);
        // No chosen snap grid.
        input.push(0.0);
        input.extend_from_slice(fields);
        input
    }
    fn fixture() -> Bridge {
        let mut b = Bridge {
            input: packet(0.0, &[
                1.0,
                1.0,
                2.0,
                f64::NAN,
                4.0,
                1.0,
                0.0,
                1.0,
                0.0,
                60.0,
                0.4,
                0.7,
                0.0,
                0.0,
                0.0,
                8.0,
                2.0,
                1.0,
                64.0,
                0.4,
                0.8,
                1.0,
                1.0,
                0.0,
                8.0,
            ]),
            ..Bridge::default()
        };
        b.command(1).unwrap();
        b
    }
    #[test]
    fn marquee_packets_are_atomic_and_disable_restores_the_base_selection() {
        let mut b = fixture();
        b.input = vec![1.0, 2.0];
        b.command(2).unwrap();
        b.input = vec![0.0, 0.0, 1.0];
        b.command(9).unwrap();
        assert_eq!(b.output[9], 1.0);
        b.input = vec![
            60.0, 60.0, 2.0, 2.0, 50.0, 40.0, 10.0, 10.0, 1.0, 10.0, 10.0, 20.0, 10.0,
        ];
        b.command(10).unwrap();
        assert_eq!(b.editor.ids().collect::<Vec<_>>(), vec![2.0, 1.0]);
        assert_eq!(&b.output[9..15], &[1.0, 1.0, 0.0, 0.0, 60.0, 60.0]);
        let before = b.output.clone();
        b.input = vec![70.0, 70.0, 1.0, 1.0, 10.0, 10.0, -1.0, 10.0];
        assert!(b.command(10).is_err());
        assert!(b
            .output
            .iter()
            .zip(&before)
            .all(|(a, b)| a == b || (a.is_nan() && b.is_nan())));
        b.input = packet(0.0, &[0.0, 0.0, 0.0, f64::NAN, 4.0, 1.0, 0.0]);
        b.command(1).unwrap();
        assert_eq!(b.output[9], 0.0);
        assert_eq!(b.editor.ids().collect::<Vec<_>>(), vec![2.0]);
        b.command(11).unwrap();
        assert_eq!(b.editor.ids().collect::<Vec<_>>(), vec![2.0]);
    }
    /// During a pass the host asks the timeline only to select (access 2):
    /// a marquee, ⌘A, ⌘C on notes and Escape stay; every edit waits.
    #[test]
    fn while_the_timeline_only_selects_it_offers_what_changes_nothing() {
        let offered = |b: &Bridge, c: NoteCommand| {
            let i = NoteCommand::ALL.iter().position(|x| *x == c).unwrap();
            (b.action_output[1] as u64 >> i) & 1 == 1
        };
        let observe = |b: &mut Bridge, access: f64| {
            b.input = packet(0.0, &[access, 0.0, 0.0, f64::NAN, 4.0, 1.0, 0.0]);
            b.command(1).unwrap();
        };
        let plan = |b: &mut Bridge, c: NoteCommand| {
            let i = NoteCommand::ALL.iter().position(|x| *x == c).unwrap();
            b.input = vec![i as f64, 0.0, 4.0, -1.0, 0.0, 0.0, 40.0];
            b.command(12).unwrap();
            b.action_output[3]
        };
        let mut b = fixture();
        b.input = vec![1.0, 1.0];
        b.command(2).unwrap();
        assert!(offered(&b, NoteCommand::Delete) && offered(&b, NoteCommand::Right));
        observe(&mut b, 2.0);
        for c in [
            NoteCommand::Copy,
            NoteCommand::SelectAll,
            NoteCommand::Deselect,
        ] {
            assert!(offered(&b, c), "{c:?} is offered while selecting");
        }
        for c in NoteCommand::ALL.into_iter().filter(|c| {
            ![
                NoteCommand::Copy,
                NoteCommand::SelectAll,
                NoteCommand::Deselect,
            ]
            .contains(c)
        }) {
            assert!(!offered(&b, c), "{c:?} is no edit offered while selecting");
        }
        assert_eq!(
            plan(&mut b, NoteCommand::Delete),
            0.0,
            "a delete is not planned"
        );
        assert_eq!(plan(&mut b, NoteCommand::Copy), 2.0, "the notes are copied");
        assert_eq!(b.editor.clipboard_len(), 1);
        // A press on a note drags nothing; a marquee begins and outlives the
        // next observation.
        b.input = vec![1.0, 0.0, 0.0, 40.0, 12.0, 0.0, 0.0, 0.0];
        b.command(3).unwrap();
        assert_eq!(b.output[0], 0.0, "no note drag");
        b.input = vec![0.0, 0.0, 0.0];
        b.command(9).unwrap();
        assert_eq!(b.output[9], 1.0, "a marquee while selecting");
        observe(&mut b, 2.0);
        assert_eq!(b.output[9], 1.0, "the marquee outlives the observation");
        b.command(11).unwrap();
        // A part's copy reaches the engine's edit lane: offered with edits only.
        let part = |b: &mut Bridge, access: f64| {
            b.input = packet(0.0, &[access, 0.0, 0.0, f64::NAN, 4.0, 1.0, 1.0]);
            b.input.extend([
                0.0,
                1.0,
                0.0,
                0.0,
                4.0,
                f64::NAN,
                0.0,
                f64::NAN,
                f64::NAN,
                f64::NAN,
                4.0,
                f64::NAN,
            ]);
            b.command(1).unwrap();
        };
        part(&mut b, 2.0);
        b.input = vec![0.0];
        b.command(14).unwrap();
        assert!(
            b.editor.ids().next().is_none(),
            "a part is selected, no notes"
        );
        assert!(
            !offered(&b, NoteCommand::Copy),
            "a part's copy waits while selecting"
        );
        assert!(offered(&b, NoteCommand::Deselect));
        part(&mut b, 1.0);
        assert!(offered(&b, NoteCommand::Copy), "a part copies with edits");
        // No editor at all: nothing is offered.
        part(&mut b, 0.0);
        assert!(NoteCommand::ALL.into_iter().all(|c| !offered(&b, c)));
    }
    #[test]
    fn copied_packets_preserve_order_and_clock_only_observations_keep_the_drag() {
        let mut b = fixture();
        b.input = vec![3.0, 2.0, 1.0, 2.0];
        b.command(2).unwrap();
        assert_eq!(b.editor.ids().collect::<Vec<_>>(), vec![2.0, 1.0]);
        b.input = vec![2.0, 100.0, 100.0, 100.0, 10.0, 0.0, 0.0, 0.0];
        b.command(3).unwrap();
        b.input = vec![150.0, 90.0, 0.0];
        b.command(4).unwrap();
        let revision = b.context.revision;
        b.input = packet(0.0, &[1.0, 0.0, 0.0, f64::NAN, 4.0, 1.0, 0.0]);
        b.command(1).unwrap();
        assert_eq!(b.context.revision, revision);
        assert!(b.editor.dragging());
        b.command(5).unwrap();
        assert_eq!(
            b.commit.iter().map(|e| e.id.unwrap()).collect::<Vec<_>>(),
            vec![2.0, 1.0]
        );
        assert_eq!(b.commit[0].change.beat, Some(1.5));
        assert_eq!(b.commit[1].change.midi, Some(61.0));
        assert_eq!(b.output[4], 3.0, "a note drag awaits its answer");
        assert_eq!(b.output[7], 2.0);
        b.command(8).unwrap();
        assert_eq!(b.output[4], 0.0);
        assert_eq!(b.output[6], 0.0);
    }
    #[test]
    fn a_velocity_press_reports_its_mode_and_commits_six_wide_edits() {
        let mut b = fixture();
        b.input = vec![1.0, 100.0, 100.0, 100.0, 10.0, 0.0, 0.0, 1.0];
        b.command(3).unwrap();
        assert_eq!(b.output[3], 2.0, "a velocity drag");
        b.input = vec![100.0, 90.0, 0.0];
        b.command(4).unwrap();
        assert_eq!(b.output[6], 1.0, "one preview");
        let preview = &b.output[HEADER + b.output[5] as usize..];
        assert_eq!(preview.len(), 5);
        assert!(preview[4] > 0.0 && preview[4] <= 1.0);
        b.command(5).unwrap();
        let rows = &b.output[HEADER + b.output[5] as usize + 5..];
        assert_eq!(rows.len(), 6);
        assert_eq!(rows[5], 8.0, "velocity only");
        assert_eq!(rows[4], b.commit[0].change.velocity.unwrap());
        // The extend flag wins over velocity: a shift-press only selects.
        b.command(8).unwrap();
        b.input = vec![1.0, 100.0, 100.0, 100.0, 10.0, 0.0, 1.0, 1.0];
        b.command(3).unwrap();
        assert!(!b.editor.dragging());
        // The old seven-value press is refused.
        b.input = vec![1.0, 100.0, 100.0, 100.0, 10.0, 0.0, 0.0];
        assert!(b.command(3).is_err());
    }
    #[test]
    fn a_velocity_command_takes_its_value_as_an_eighth_input() {
        let i = NoteCommand::ALL
            .iter()
            .position(|x| *x == NoteCommand::Velocity)
            .unwrap() as f64;
        let mut b = fixture();
        b.input = vec![1.0, 1.0];
        b.command(2).unwrap();
        b.input = vec![i, 0.0, 4.0, -1.0, 0.0, 0.0, 40.0, 30.0];
        b.command(12).unwrap();
        assert_eq!(b.action_output[3], 1.0, "done");
        assert_eq!(b.action_output[2], 1.0, "an edit");
        let rows = &b.action_output[ACTION_HEADER..];
        assert_eq!(rows.len(), 6);
        assert_eq!(rows[4], 30.0 / 127.0);
        assert_eq!(rows[5], 8.0, "velocity only");
        // Without a value there is nothing to set.
        b.input = vec![i, 0.0, 4.0, -1.0, 0.0, 0.0, 40.0];
        b.command(12).unwrap();
        assert_eq!(b.action_output[3], 0.0, "unavailable");
        // Nine values are refused.
        b.input = vec![i, 0.0, 4.0, -1.0, 0.0, 0.0, 40.0, 30.0, 1.0];
        assert!(b.command(12).is_err());
    }
    #[test]
    fn native_revision_stamps_are_used_exactly_and_cancel_stale_gestures() {
        let mut b = fixture();
        b.input = packet(0.0, &[1.0, 0.0, 0.0, 100.0, 4.0, 1.0, 0.0]);
        b.command(1).unwrap();
        assert_eq!(b.context.revision, 100);
        b.input = vec![1.0, 100.0, 100.0, 100.0, 10.0, 0.0, 0.0, 0.0];
        b.command(3).unwrap();
        b.input = vec![150.0, 90.0, 0.0];
        b.command(4).unwrap();
        b.command(5).unwrap();
        assert_eq!(b.output[8], 100.0);
        b.command(8).unwrap();
        b.input = vec![1.0, 100.0, 100.0, 100.0, 10.0, 0.0, 0.0, 0.0];
        b.command(3).unwrap();
        b.input = packet(0.0, &[1.0, 0.0, 0.0, 101.0, 4.0, 1.0, 0.0]);
        b.command(1).unwrap();
        assert!(!b.editor.dragging());
        b.command(5).unwrap();
        assert!(b.commit.is_empty());
    }
    #[test]
    fn malformed_packets_preserve_notes_and_new_documents_cancel_before_commit() {
        let mut b = fixture();
        let before = b.notes.clone();
        b.input = packet(0.0, &[1.0, 1.0, 2.0, f64::NAN, 4.0]);
        assert!(b.command(1).is_err());
        assert_eq!(b.notes, before);
        b.input = vec![1.0, 100.0, 100.0, 100.0, 10.0, 0.0, 0.0, 0.0];
        b.command(3).unwrap();
        b.input = vec![150.0, 90.0, 0.0];
        b.command(4).unwrap();
        assert!(b.editor.dragging());
        b.input = packet(0.5, &[1.0, 0.0, 0.0, f64::NAN, 4.0, 1.0, 0.0]);
        b.command(1).unwrap();
        assert!(!b.editor.dragging());
        b.command(5).unwrap();
        assert!(b.commit.is_empty());
    }
    #[test]
    fn parts_ride_the_observation_and_an_audio_part_selects_and_moves() {
        let mut b = fixture();
        // The fixture's two note parts, and an audio part (layer 2, key 9).
        let mut input = packet(0.0, &[1.0, 0.0, 0.0, f64::NAN, 4.0, 1.0, 3.0]);
        for row in [
            [
                0.0,
                7.0,
                0.0,
                0.0,
                4.0,
                f64::NAN,
                0.0,
                f64::NAN,
                f64::NAN,
                f64::NAN,
                4.0,
                f64::NAN,
            ],
            [
                1.0,
                8.0,
                1.0,
                0.0,
                4.0,
                8.0,
                0.0,
                f64::NAN,
                f64::NAN,
                f64::NAN,
                4.0,
                f64::NAN,
            ],
            [
                2.0,
                9.0,
                1.0,
                8.0,
                10.0,
                f64::NAN,
                1.0,
                -8.0,
                4086.0,
                10.0,
                4.0,
                256.0,
            ],
        ] {
            input.extend(row);
        }
        b.input = input.clone();
        b.command(1).unwrap();
        b.input = vec![2.0];
        b.command(14).unwrap();
        assert_eq!((b.region_output[0], b.region_output[18]), (2.0, 9.0));
        // Pressed on its strip and dragged 2 beats left at 40 px a beat.
        b.input = vec![2.0, 100.0, 100.0, 40.0, 0.0, f64::NAN, f64::NAN];
        b.command(15).unwrap();
        assert_eq!(b.region_output[1], 1.0);
        b.input = vec![20.0, 100.0, -1.0, 0.0];
        b.command(16).unwrap();
        assert_eq!(b.region_output[7], -2.0);
        assert_eq!(b.region_output[17], 0.5, "an eighth grid at 40 px a beat");
        b.command(17).unwrap();
        assert_eq!(
            (b.action_output[2], b.action_output[6], b.action_output[8]),
            (5.0, -2.0, 2.0)
        );
        b.command(8).unwrap();
        // An earlier part is deleted: the selection follows its key.
        let mut after = packet(0.0, &[1.0, 0.0, 0.0, f64::NAN, 4.0, 1.0, 1.0]);
        after.extend([
            0.0,
            9.0,
            1.0,
            6.0,
            8.0,
            f64::NAN,
            1.0,
            -6.0,
            4088.0,
            8.0,
            4.0,
            256.0,
        ]);
        b.input = after;
        b.command(1).unwrap();
        assert_eq!((b.region_output[0], b.region_output[18]), (0.0, 9.0));
        // Malformed part rows are refused.
        let mut bad = input;
        bad[CONTEXT_HEADER + 6] = 8.0;
        b.input = bad;
        assert!(b.command(1).is_err());
    }
    #[test]
    fn registry_handles_and_buffer_admission_are_terminal_and_bounded() {
        let before = note_timeline_notes_live();
        let id = note_timeline_notes_new();
        assert_ne!(id, 0);
        assert_eq!(note_timeline_notes_live(), before + 1);
        assert_eq!(note_timeline_notes_output_len(id), HEADER as u32);
        assert!(note_timeline_notes_input(id, u32::MAX).is_null());
        assert_eq!(note_timeline_notes_command(id, 999), 0);
        assert_eq!(note_timeline_notes_free(id), 1);
        assert_eq!(note_timeline_notes_free(id), 0);
        assert!(note_timeline_notes_input(id, 8).is_null());
        assert!(note_timeline_notes_output(id).is_null());
        assert_eq!(note_timeline_notes_command(id, 7), 0);
        assert_eq!(note_timeline_notes_live(), before);
    }
}
