//! Native Tracks painting and controls. The shared viewport computes navigation
//! and lane layout; the shared Looper owns every note, edit and history step.
use super::*;
use note_core::{timeline_notes, timeline_view};
use std::sync::{
    mpsc::{self, Receiver, TryRecvError},
    Arc,
};

/// The reply channel of the edit the editor is committing (its phase is the
/// editor's own `committing()`), and when it was sent.
pub(super) struct PendingCommand {
    receiver: Receiver<Result<note_native_audio::control::NoteActionResult, String>>,
    result: Option<note_native_audio::control::NoteActionResult>,
    sent: f64,
}
/// How long an edit may wait for its reply and its revision before the editor
/// lets go of it and says so (native-window-dsp #17).
const COMMIT_WAIT: f64 = 10.0;

#[derive(Default)]
pub(super) struct PitchCache {
    notes: Option<Arc<[loop_model::DrawnNote]>>,
    pitches: Vec<f64>,
}
impl PitchCache {
    fn used(&mut self, view: &LoopSnapshot, track: usize) -> Vec<f64> {
        if self
            .notes
            .as_ref()
            .is_none_or(|notes| !Arc::ptr_eq(notes, &view.notes))
        {
            self.pitches = view
                .notes
                .iter()
                .filter(|n| n.track == track && n.active != Some(false))
                .map(|n| n.midi)
                .collect();
            self.pitches.sort_by(f64::total_cmp);
            self.pitches.dedup();
            self.notes = Some(view.notes.clone());
        }
        let mut used = self.pitches.clone();
        for note in view
            .pass
            .iter()
            .filter(|n| n.track == track && n.active != Some(false))
        {
            if let Err(index) = used.binary_search_by(|m| m.total_cmp(&note.midi)) {
                used.insert(index, note.midi);
            }
        }
        used
    }
}
use note_native_audio::control::LoopSnapshot;

struct NoteLayout<'a> {
    original: &'a loop_model::DrawnNote,
    note: loop_model::DrawnNote,
    index: usize,
    rect: Rect,
    lane_rect: Rect,
    row_height: f64,
    color: Color32,
}

impl App {
    /// The editor sees the song's notes and parts as the view has them.
    pub(super) fn observe_view(&mut self, view: &LoopSnapshot) {
        let editor = &mut self.instrument.note_editor;
        editor.synchronize(&view.notes, view.revision);
        editor.observe_parts(view.regions.iter().map(timeline_notes::RegionBounds::from));
    }
    fn ruler_context(&self, view: &LoopSnapshot, enabled: bool) -> timeline_notes::RangeContext {
        timeline_notes::RangeContext {
            revision: view.revision,
            length: view.state.beats,
            looping: view.state.r#loop,
            meter: self.instrument.viewport.state().meter,
            cycle: Some([view.state.cycle.start, view.state.cycle.end]),
            enabled,
        }
    }
    fn editor_command_input(&self, view: &LoopSnapshot, big: bool) -> timeline_notes::CommandInput {
        timeline_notes::CommandInput {
            context: timeline_notes::Context {
                revision: view.revision,
                length: view.state.beats,
                looping: view.state.r#loop,
                quantize: view.quantize,
                bar: self.instrument.viewport.state().meter,
            },
            play: view.position,
            meter: self.instrument.viewport.state().meter,
            track: None,
            armed: view.state.armed,
            big,
            pixels_per_beat: self.instrument.viewport.state().pixels_per_beat,
            // The native window sends no command that carries a value.
            value: f64::NAN,
        }
    }
    fn note_command(
        &mut self,
        view: &LoopSnapshot,
        command: timeline_notes::NoteCommand,
        big: bool,
        time: f64,
    ) {
        if self.instrument.note_command.is_some() {
            return;
        }
        let input = self.editor_command_input(view, big);
        let plan = self
            .instrument
            .note_editor
            .note_command(command, &view.notes, input);
        use timeline_notes::CommandStatus;
        match plan.status {
            CommandStatus::Unavailable => return,
            CommandStatus::Copied(count) => {
                self.instrument.note_message = Some((
                    format!(
                        "Copied {count} {}",
                        if count == 1 { "note" } else { "notes" }
                    ),
                    time,
                ))
            }
            CommandStatus::NoRoom => {
                self.instrument.note_message = Some(("Not enough room for the notes".into(), time))
            }
            CommandStatus::Done => self.instrument.note_message = None,
        }
        if let Some(action) = plan.action {
            self.submit_editor_action(plan.revision, action, time);
        }
    }
    /// Every edit the window sends commits in the editor until its answer: a
    /// finished gesture already is; a key, menu or ruler command starts here.
    fn submit_editor_action(
        &mut self,
        revision: u64,
        action: timeline_notes::NoteAction,
        time: f64,
    ) {
        self.instrument.note_editor.submit(revision);
        let (reply, receiver) = mpsc::sync_channel(1);
        self.handle.send(Command::NoteAction {
            revision,
            action,
            reply,
        });
        self.instrument.note_command = Some(PendingCommand {
            receiver,
            result: None,
            sent: time,
        });
        self.evidence.lock().unwrap().loop_commands += 1;
    }
    fn settle_note_command(&mut self, view: &LoopSnapshot, time: f64) {
        let Some(pending) = self.instrument.note_command.as_mut() else {
            return;
        };
        let expired = time - pending.sent > COMMIT_WAIT;
        if pending.result.is_none() {
            match pending.receiver.try_recv() {
                Ok(Ok(result)) => pending.result = Some(result),
                Err(TryRecvError::Empty) if !expired => return,
                Err(TryRecvError::Empty) => {
                    self.instrument.note_message = Some((
                        "The edit was not confirmed. Check it before trying again.".into(),
                        time,
                    ));
                    self.instrument.note_editor.settle();
                    self.instrument.note_command = None;
                    return;
                }
                other => {
                    let message = match other {
                        Ok(Err(e)) => e,
                        _ => "Note command was not delivered".into(),
                    };
                    self.instrument.note_message = Some((message, time));
                    self.instrument.note_editor.settle();
                    self.instrument.note_command = None;
                    return;
                }
            }
        }
        let result = pending.result.clone().unwrap();
        if result.accepted && view.revision < result.revision {
            if !expired {
                return;
            }
            // The revision the engine named never arrived: stop waiting.
            self.instrument.note_message = Some((
                "The timeline is still updating. Check it before trying again.".into(),
                time,
            ));
            self.instrument.note_editor.settle();
            self.instrument.note_command = None;
            return;
        }
        if result.accepted && view.revision == result.revision {
            self.observe_view(view);
            if let Some(clip) = &result.clipboard {
                if self
                    .instrument
                    .note_editor
                    .accept_region_clip(view.revision, clip.clone())
                {
                    self.instrument.note_message = Some(("Copied the region".into(), time));
                }
            }
            if let Some(ids) = &result.selection {
                self.instrument
                    .note_editor
                    .select(&view.notes, ids.iter().copied());
            }
            if let Some(region) = result.region {
                if let Some(layer) = region {
                    self.instrument.note_editor.select_region(layer);
                } else {
                    self.instrument.note_editor.clear();
                }
            }
        }
        self.instrument.note_editor.settle();
        self.instrument.note_command = None;
    }

    pub(super) fn loop_action(&mut self, command: loop_model::Command) {
        self.instrument.note_editor.cancel();
        self.handle.send(Command::Loop(command));
        self.evidence.lock().unwrap().loop_commands += 1;
    }
    pub(super) fn instrument_tracks(
        &mut self,
        ui: &mut egui::Ui,
        band: Rect,
        view: Option<&LoopSnapshot>,
        enabled: bool,
        storage: &crate::persistence::StorageStatus,
        audio: Option<&note_native_audio::control::Snapshot>,
    ) {
        let Some(view) = view else {
            return;
        };
        let selected = audio.map_or(Instrument::Glass, |a| a.instrument);
        let click = audio.map(|a| a.click);
        let header = Rect::from_min_size(band.min, egui::vec2(band.width(), 44.0));
        let plot = Rect::from_min_max(
            band.min + egui::vec2(248.0, 44.0),
            band.max - egui::vec2(0.0, 8.0),
        );
        let time = ui.input(|i| i.time);
        let command_mode = enabled && !view.state.phase.in_pass();
        self.settle_note_command(view, time);
        if let Some(result) = self
            .instrument
            .export_job
            .as_mut()
            .and_then(|job| job.poll())
        {
            self.instrument.export_job = None;
            let message = match result {
                Ok(path) => format!("MIDI exported to {}", path.display()),
                Err(error) => error,
            };
            self.instrument.note_message = Some((message.clone(), time));
            self.instrument.export_message = Some(message);
        }
        let ruler_enabled = enabled
            && matches!(
                view.state.state,
                loop_model::Mode::Empty | loop_model::Mode::Playing | loop_model::Mode::Paused
            );
        let ruler_editable = ruler_enabled && self.instrument.note_command.is_none();
        let editable = ruler_editable && view.state.state != loop_model::Mode::Empty;
        self.observe_view(view);
        if self.instrument.note_editor.range_preview().is_some() {
            let context = self.ruler_context(view, ruler_enabled);
            self.instrument.note_editor.observe_range(context);
        }
        let gesture_editable = if self.instrument.note_editor.range_dragging() {
            ruler_editable
        } else {
            editable
        };
        let cancel = !gesture_editable
            || self.instrument.edit_plot.is_some_and(|old| old != plot)
            || ui.input(|i| !i.focused || i.viewport().visible() == Some(false))
            || (self.instrument.note_editor.interacting()
                && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape)));
        if cancel {
            self.instrument.note_editor.cancel();
        }
        self.instrument.edit_plot = Some(plot);
        if self.instrument.note_editor.range_dragging() {
            if let Some(point) = ui.input(|i| i.pointer.latest_pos()) {
                let beat = self
                    .instrument
                    .viewport
                    .beat_of(f64::from(point.x - plot.left()));
                self.instrument
                    .note_editor
                    .range_motion(f64::from(point.x), beat);
            }
            if ui.input(|i| i.pointer.primary_released()) {
                if let Some(plan) = self.instrument.note_editor.finish_range() {
                    if let Some(action) = plan.action {
                        self.submit_editor_action(plan.revision, action, time);
                    }
                }
            } else if !ui.input(|i| i.pointer.primary_down()) {
                self.instrument.note_editor.cancel();
            }
        }
        if self.instrument.note_editor.region_dragging() {
            if let Some(point) = ui.input(|i| i.pointer.latest_pos()) {
                let track = self.instrument.viewport.lanes().iter().position(|lane| {
                    f64::from(point.y) >= f64::from(plot.top()) + lane.top
                        && f64::from(point.y) < f64::from(plot.top()) + lane.top + lane.height
                });
                self.instrument.note_editor.region_motion(
                    [point.x.into(), point.y.into()],
                    track,
                    ui.input(|i| i.modifiers.alt),
                );
            }
            if ui.input(|i| i.pointer.primary_released()) {
                if let Some(plan) = self.instrument.note_editor.finish_region() {
                    if let Some(action) = plan.action {
                        self.submit_editor_action(plan.revision, action, time);
                    }
                }
            } else if !ui.input(|i| i.pointer.primary_down()) {
                self.instrument.note_editor.cancel();
            }
        }
        if self.instrument.note_editor.dragging() {
            if let Some(point) = ui.input(|i| i.pointer.latest_pos()) {
                self.instrument.note_editor.motion(
                    [point.x.into(), point.y.into()],
                    ui.input(|i| i.modifiers.alt),
                );
            }
            if ui.input(|i| i.pointer.primary_released()) {
                // A note drag's commit is an edit like any other: its answer
                // (applied, refused or a no-op) settles the editor, so a
                // refused commit never leaves the editor waiting for a
                // revision that will not come.
                if let Some(commit) = self.instrument.note_editor.finish() {
                    self.submit_editor_action(
                        commit.revision,
                        timeline_notes::NoteAction::Edit(commit.edits),
                        time,
                    );
                }
            } else if !ui.input(|i| i.pointer.primary_down()) {
                self.instrument.note_editor.cancel();
            }
        }
        let background = ui.interact(
            plot,
            ui.scope_id().with("track-notes-background"),
            egui::Sense::click_and_drag(),
        );
        let mut note_rects = Vec::new();
        let rect_json =
            |r: Rect| json!({"x":r.min.x,"y":r.min.y,"width":r.width(),"height":r.height()});
        let count_rect = Rect::from_min_size(
            egui::pos2(band.left() + 4.0, plot.top()),
            egui::vec2(140.0, 44.0),
        );
        let click_rect = Rect::from_min_size(
            egui::pos2(band.left() + 148.0, plot.top()),
            egui::vec2(92.0, 44.0),
        );
        if let Some(click) = click {
            ui.add_enabled_ui(enabled && !view.state.phase.in_pass(), |ui| {
                let label = match click.count_in {
                    0 => "Count-in: Off",
                    1 => "Count-in: 1 bar",
                    _ => "Count-in: 2 bars",
                };
                if ui
                    .put(
                        count_rect,
                        egui::Button::new(
                            egui::RichText::new(label)
                                .size(13.0)
                                .color(if click.count_in > 0 { CASING } else { TEXT }),
                        )
                        .selected(click.count_in > 0),
                    )
                    .on_hover_text("Bars of click before recording: off, one or two")
                    .clicked()
                {
                    self.handle.send(Command::CountIn(
                        note_core::click_controller::next_count_in(click.count_in as f64),
                    ));
                }
            });
            ui.add_enabled_ui(enabled, |ui| {
                let label = match click.state {
                    note_core::click_controller::ClickState::Off => "Click: Off",
                    note_core::click_controller::ClickState::Armed => "Click: Armed",
                    note_core::click_controller::ClickState::Sounding => "Click: On",
                };
                if ui
                    .put(
                        click_rect,
                        egui::Button::new(
                            egui::RichText::new(label)
                                .size(13.0)
                                .color(if click.enabled { CASING } else { TEXT }),
                        )
                        .selected(click.enabled),
                    )
                    .on_hover_text("Metronome: tap to start or silence the click")
                    .clicked()
                {
                    self.handle.send(Command::ClickTap);
                }
            });
        }
        let state = match view.state.phase {
            loop_model::Phase::CountIn => "Counting in",
            loop_model::Phase::Empty => "Record a loop to begin",
            loop_model::Phase::Waiting => "Waiting for your first note",
            loop_model::Phase::Recording => "Recording",
            loop_model::Phase::Overdubbing => "Overdubbing",
            loop_model::Phase::Playing => "Playing",
            loop_model::Phase::Paused => "Paused",
        };
        let edit_menu = ui
            .scope(|ui| {
                ui.spacing_mut().button_padding = egui::vec2(4.0, 4.0);
                ui.put(
                    Rect::from_min_size(header.min + egui::vec2(2.0, 2.0), egui::vec2(84.0, 30.0)),
                    egui::Button::new(egui::RichText::new("Tracks ▾").size(18.0)).frame(false),
                )
            })
            .inner;
        let mut edit_items = Vec::new();
        egui::Popup::menu(&edit_menu).show(|ui| {
            use timeline_notes::NoteCommand::*;
            let exporting = self.instrument.export_job.is_some();
            let can_export = command_mode
                && !exporting
                && self.instrument.note_command.is_none()
                && !self.instrument.note_editor.interacting()
                && crate::export::available(view);
            let export = ui.add_enabled(
                can_export,
                egui::Button::new(if exporting {
                    "Exporting MIDI…"
                } else {
                    "Export MIDI…"
                })
                .min_size(egui::vec2(180.0, 44.0)),
            );
            edit_items.push(
                json!({"command":"Export MIDI","rect":rect_json(export.rect),"enabled":can_export}),
            );
            if export.clicked() {
                self.handle.send(Command::ReleasePlayer);
                match crate::platform::midi_destination() {
                    Ok(Some(path)) => {
                        match crate::export::Job::start(&self.handle, view.revision, path) {
                            Ok(job) => {
                                self.instrument.export_job = Some(job);
                                self.instrument.export_message = Some("Exporting MIDI…".into());
                            }
                            Err(error) => self.instrument.export_message = Some(error),
                        }
                    }
                    Ok(None) => {}
                    Err(error) => self.instrument.export_message = Some(error),
                }
                ui.close();
            }
            if let Some(message) = &self.instrument.export_message {
                ui.set_max_width(320.0);
                ui.label(message);
            }
            ui.separator();
            for (command, label, shortcut) in [
                (Copy, "Copy", "⌘C"),
                (Paste, "Paste", "⌘V"),
                (Duplicate, "Duplicate", "⌘D"),
                (Delete, "Delete", "⌫"),
                (SelectAll, "Select all", "⌘A"),
                (Cycle, "Cycle to selection", ""),
                (Split, "Split at playhead", "⌘T"),
                (Deselect, "Deselect", ""),
            ] {
                let allowed = command_mode
                    && self.instrument.note_command.is_none()
                    && !self.instrument.note_editor.interacting()
                    && self.instrument.note_editor.editor_available(
                        command,
                        &view.notes,
                        self.editor_command_input(view, false),
                    );
                let item =
                    ui.add_enabled(allowed, egui::Button::new(label).shortcut_text(shortcut));
                edit_items
                    .push(json!({"command":label,"rect":rect_json(item.rect),"enabled":allowed}));
                if item.clicked() {
                    self.note_command(view, command, false, time);
                    ui.close();
                }
            }
        });
        let edit_menu_rect = rect_json(edit_menu.rect);
        edit_menu.on_hover_text("Edit selected notes · Shift + Up/Down moves an octave");
        ui.painter().text(
            header.left_top() + egui::vec2(8.0, 32.0),
            Align2::LEFT_TOP,
            storage.label,
            FontId::proportional(11.0),
            MUTED,
        );
        if let Some(error) = &storage.error {
            ui.interact(
                Rect::from_min_size(
                    header.left_top() + egui::vec2(8.0, 32.0),
                    egui::vec2(80.0, 12.0),
                ),
                egui::Id::unique("loop-storage-status"),
                egui::Sense::hover(),
            )
            .on_hover_text(error);
            if storage.can_retry {
                let retry = Rect::from_min_size(
                    header.left_top() + egui::vec2(344.0, 0.0),
                    egui::vec2(120.0, 44.0),
                );
                if ui
                    .put(retry, egui::Button::new("Retry save").frame(false))
                    .clicked()
                {
                    self.handle.send(Command::RetrySave);
                }
            }
        }
        let undo = Rect::from_min_size(
            egui::pos2(header.left() + 90.0, header.top()),
            egui::vec2(68.0, 44.0),
        );
        if ui
            .add_enabled_ui(
                enabled && self.instrument.note_command.is_none() && view.can_undo,
                |ui| ui.put(undo, egui::Button::new("Undo").frame(false)),
            )
            .inner
            .clicked()
        {
            self.loop_action(loop_model::Command::Undo);
        }
        let redo = undo.translate(egui::vec2(68.0, 0.0));
        if ui
            .add_enabled_ui(
                enabled && self.instrument.note_command.is_none() && view.can_redo,
                |ui| ui.put(redo, egui::Button::new("Redo").frame(false)),
            )
            .inner
            .clicked()
        {
            self.loop_action(loop_model::Command::Redo);
        }
        ui.painter().text(
            header.left_center() + egui::vec2(240.0, 0.0),
            Align2::LEFT_CENTER,
            state,
            FontId::proportional(14.0),
            MUTED,
        );
        let zoom_rect = Rect::from_min_size(
            egui::pos2(header.right() - 240.0, header.top() + 8.0),
            egui::vec2(180.0, 28.0),
        );
        let mut zoom = self.instrument.viewport.state().zoom;
        if ui
            .put(
                zoom_rect,
                egui::Slider::new(&mut zoom, 0.25..=4.0)
                    .show_value(false)
                    .text("Zoom"),
            )
            .changed()
        {
            self.instrument.note_editor.cancel();
            self.instrument.viewport.zoom_to(zoom, None, view.position);
        }
        let fit = Rect::from_min_size(
            egui::pos2(header.right() - 52.0, header.top()),
            egui::vec2(52.0, 44.0),
        );
        if ui.put(fit, egui::Button::new("Fit").frame(false)).clicked() {
            self.instrument.note_editor.cancel();
            self.instrument.viewport.fit(view.state.beats);
        }
        self.instrument
            .viewport
            .resize(plot.width().into(), plot.height().into());
        self.instrument.viewport.advance(timeline_view::Advance {
            dt: ui.ctx().input(|i| f64::from(i.stable_dt)),
            length: view.state.beats,
            play: view.position,
            running: matches!(
                view.state.state,
                loop_model::Mode::Recording
                    | loop_model::Mode::Overdubbing
                    | loop_model::Mode::Playing
            ),
            region_end: view
                .drawn_notes()
                .map(|n| n.beat + n.duration)
                .fold(f64::NEG_INFINITY, f64::max),
            dragging: self.instrument.note_editor.interacting(),
            reduced_motion: false,
        });
        let viewport = self.instrument.viewport.state();
        let painter = ui.painter_at(plot);
        painter.rect_filled(plot, 5.0, Color32::from_rgb(22, 22, 21));
        let first = viewport.scroll.floor().max(0.0) as i64;
        let last = self.instrument.viewport.beat_of(plot.width().into()).ceil() as i64;
        for beat in first..=last {
            let x = plot.left() + self.instrument.viewport.x_of(beat as f64) as f32;
            let bar = beat % 4 == 0;
            painter.line_segment(
                [egui::pos2(x, plot.top()), egui::pos2(x, plot.bottom())],
                Stroke::new(
                    1.0,
                    if bar {
                        Color32::from_gray(66)
                    } else {
                        Color32::from_gray(38)
                    },
                ),
            );
            if bar {
                painter.text(
                    egui::pos2(x + 6.0, plot.top() + 25.0),
                    Align2::LEFT_CENTER,
                    format!("{}", beat / 4 + 1),
                    FontId::proportional(12.0),
                    MUTED,
                );
            }
        }
        let ruler = Rect::from_min_size(
            plot.min,
            egui::vec2(plot.width(), timeline_view::RULER as f32),
        );
        let cycle_hit = Rect::from_min_size(plot.min, egui::vec2(plot.width(), 24.0));
        let cycle_response = ui.interact(
            cycle_hit,
            ui.scope_id().with("cycle-range"),
            egui::Sense::click_and_drag(),
        );
        cycle_response.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::Role::Slider,
                ruler_editable,
                "Cycle range: drag the ends or move the bar",
            )
        });
        let range = self.instrument.note_editor.range_preview();
        let (cycle_start, cycle_end) = range
            .map(|r| (r.start, r.end))
            .unwrap_or((view.state.cycle.start, view.state.cycle.end));
        let cycle_x0 = plot.left() + self.instrument.viewport.x_of(cycle_start) as f32;
        let cycle_x1 = plot.left() + self.instrument.viewport.x_of(cycle_end) as f32;
        let cycle_rect = Rect::from_min_max(
            egui::pos2(cycle_x0, plot.top() + 5.0),
            egui::pos2(cycle_x1, plot.top() + 13.0),
        );
        let ink = if view.state.r#loop { TIME } else { MUTED };
        if cycle_end > cycle_start {
            ui.painter_at(ruler).rect_filled(cycle_rect, 4.0, ink);
            for x in [cycle_x0, cycle_x1] {
                ui.painter_at(ruler).rect_filled(
                    Rect::from_min_size(
                        egui::pos2(x - 2.0, plot.top() + 2.0),
                        egui::vec2(4.0, 14.0),
                    ),
                    2.0,
                    ink,
                );
            }
        }
        if ruler_editable
            && !self.instrument.note_editor.interacting()
            && cycle_response.is_pointer_button_down_on()
            && ui.input(|i| i.pointer.primary_pressed())
        {
            if let Some(point) = ui.input(|i| i.pointer.press_origin()) {
                let kind = if cycle_start == cycle_end {
                    timeline_notes::RangeKind::New
                } else if (point.x - cycle_x1).abs() <= 12.0 {
                    timeline_notes::RangeKind::End
                } else if (point.x - cycle_x0).abs() <= 12.0 {
                    timeline_notes::RangeKind::Start
                } else if point.x > cycle_x0 && point.x < cycle_x1 {
                    timeline_notes::RangeKind::Body
                } else {
                    timeline_notes::RangeKind::New
                };
                let context = self.ruler_context(view, ruler_editable);
                self.instrument
                    .note_editor
                    .press_range(timeline_notes::RangeBegin {
                        kind,
                        x: point.x.into(),
                        beat: self
                            .instrument
                            .viewport
                            .beat_of(f64::from(point.x - plot.left())),
                        pixels_per_beat: viewport.pixels_per_beat,
                        context,
                    });
                cycle_response.request_focus();
            }
        }
        let locate_hit = Rect::from_min_max(egui::pos2(plot.left(), plot.top() + 24.0), ruler.max);
        let locate_response = ui.interact(
            locate_hit,
            ui.scope_id().with("loop-locate"),
            egui::Sense::click_and_drag(),
        );
        if editable && (locate_response.clicked() || locate_response.drag_stopped()) {
            if let Some(point) = ui.input(|i| i.pointer.latest_pos()) {
                if let Some(plan) = self.instrument.note_editor.locate_plan(
                    self.ruler_context(view, editable),
                    self.instrument
                        .viewport
                        .beat_of(f64::from(point.x - plot.left())),
                    viewport.pixels_per_beat,
                ) {
                    if let Some(action) = plan.action {
                        self.submit_editor_action(plan.revision, action, time);
                    }
                }
            }
        }
        let lanes = self.instrument.viewport.lanes().to_vec();
        let mut arms = Vec::new();
        let mut mutes = Vec::new();
        let mut solos = Vec::new();
        let mut quantizes = Vec::new();
        let mut quantize_items = Vec::new();
        let mut take_badges = Vec::new();
        let mut take_items = Vec::new();
        let mut take_badge_hits = Vec::new();
        let mut region_layouts = Vec::new();
        let mut layouts = Vec::new();
        let region_preview = self.instrument.note_editor.region_preview();
        let projected = view
            .drawn_notes()
            .flat_map(|n| self.instrument.note_editor.region_note_copies(n))
            .collect::<Vec<_>>();
        let mut region_note_ghosts = Vec::new();
        for (track, lane) in lanes.iter().enumerate() {
            let info = &view.state.tracks[track];
            let top = plot.top() + lane.top as f32;
            // The website uses two 44px rows: identity/instrument on the left,
            // Mute/Solo and Quantize on the right. Sound's short layout uses one
            // row so neither lane's controls overlap the other lane or keyboard.
            let compact = lane.height < 88.0;
            let origin = egui::pos2(
                band.left(),
                top + ((lane.height as f32 - if compact { 44.0 } else { 88.0 }) / 2.0).max(0.0),
            );
            let arm =
                Rect::from_min_size(origin, egui::vec2(if compact { 88.0 } else { 132.0 }, 44.0));
            let text = format!(
                "{}Track {}",
                if view.state.armed == track {
                    "● "
                } else {
                    ""
                },
                track + 1
            );
            let kind = view
                .instruments
                .get(track)
                .copied()
                .flatten()
                .unwrap_or(selected);
            let name = Host::instrument_name(kind);
            let color = if view.state.armed == track {
                TIME
            } else {
                TEXT
            };
            let response = ui
                .add_enabled_ui(enabled, |ui| {
                    ui.interact(
                        arm,
                        egui::Id::unique(("native-track-arm", track)),
                        egui::Sense::click(),
                    )
                })
                .inner;
            response.widget_info(|| {
                egui::WidgetInfo::labeled(
                    egui::Role::Button,
                    enabled,
                    format!("Arm Track {} · {name}", track + 1),
                )
            });
            if response.clicked() {
                self.loop_action(loop_model::Command::Arm(track as f64));
            }
            ui.painter().text(
                arm.left_top() + egui::vec2(8.0, if compact { 2.0 } else { 14.0 }),
                Align2::LEFT_TOP,
                text,
                FontId::proportional(14.0),
                color,
            );
            if compact {
                ui.painter().text(
                    arm.left_top() + egui::vec2(8.0, 24.0),
                    Align2::LEFT_TOP,
                    name,
                    FontId::proportional(12.0),
                    MUTED,
                );
            } else {
                let instrument = arm.translate(egui::vec2(0.0, 44.0));
                if ui
                    .add_enabled_ui(enabled, |ui| {
                        ui.put(instrument, egui::Button::new(name).frame(false))
                    })
                    .inner
                    .on_hover_text(format!("Change Track {} instrument", track + 1))
                    .clicked()
                {
                    self.loop_action(loop_model::Command::Arm(track as f64));
                    // Sound replaces whichever panel was open: two never draw at once.
                    self.instrument.panel = Panel::Sound;
                }
            }
            let mute = Rect::from_min_size(
                origin + egui::vec2(if compact { 88.0 } else { 144.0 }, 0.0),
                egui::vec2(44.0, 44.0),
            );
            if cap(
                ui,
                mute,
                &format!("Mute Track {}", track + 1),
                "M",
                enabled,
                info.muted,
            ) {
                self.loop_action(loop_model::Command::Mute(track as f64, !info.muted));
            }
            let solo = mute.translate(egui::vec2(44.0, 0.0));
            if cap(
                ui,
                solo,
                &format!("Solo Track {}", track + 1),
                "S",
                enabled,
                info.soloed,
            ) {
                self.loop_action(loop_model::Command::Solo(track as f64, !info.soloed));
            }
            let quantize = Rect::from_min_size(
                origin
                    + if compact {
                        egui::vec2(176.0, 0.0)
                    } else {
                        egui::vec2(144.0, 44.0)
                    },
                egui::vec2(if compact { 56.0 } else { 88.0 }, 44.0),
            );
            let division = view.quantize[track];
            let labels = ["Off", "1/4", "1/8", "1/16"];
            let grids = note_core::loop_format::GRID;
            let value = labels[grids.iter().position(|d| *d == division).unwrap_or(0)];
            let response = ui
                .add_enabled_ui(enabled, |ui| {
                    ui.spacing_mut().button_padding.x = 6.0;
                    ui.put(
                        quantize,
                        egui::Button::new(
                            egui::RichText::new(format!("Q {value}"))
                                .size(if compact { 12.0 } else { 14.0 })
                                .color(if division > 0.0 { CASING } else { TEXT }),
                        )
                        .selected(division > 0.0),
                    )
                })
                .inner;
            response.widget_info(|| {
                egui::WidgetInfo::labeled(
                    egui::Role::Button,
                    enabled,
                    format!("Quantize Track {}: {value}", track + 1),
                )
            });
            let mut items = Vec::new();
            egui::Popup::menu(&response).show(|ui| {
                if !enabled {
                    ui.disable();
                }
                ui.label(format!("Quantize · Track {}", track + 1));
                for (grid, label) in grids.into_iter().zip(labels) {
                    let item = ui.add_sized(
                        [156.0, 44.0],
                        egui::Button::new(egui::RichText::new(label).color(if division == grid {
                            CASING
                        } else {
                            TEXT
                        }))
                        .selected(division == grid),
                    );
                    items.push(rect_json(item.rect));
                    if item.clicked() {
                        self.loop_action(loop_model::Command::Quantize(track as f64, grid));
                        ui.close();
                    }
                }
            });
            quantizes.push(rect_json(response.rect));
            response.on_hover_text(format!(
                "Quantize Track {}: {value}. Off restores original timing.",
                track + 1
            ));
            quantize_items.push(items);
            arms.push(rect_json(arm));
            mutes.push(rect_json(mute));
            solos.push(rect_json(solo));
            let lane_rect = Rect::from_min_size(
                egui::pos2(plot.left(), top),
                egui::vec2(plot.width(), lane.height as f32),
            );
            let p = ui.painter_at(lane_rect);
            p.line_segment(
                [lane_rect.left_bottom(), lane_rect.right_bottom()],
                Stroke::new(1.0, Color32::from_gray(58)),
            );
            for region in view.regions.iter().filter(|r| r.track == track && r.active) {
                let end = if region.live == Some(true) {
                    region.end.max(view.position)
                } else {
                    region.end
                };
                let x = plot.left() + self.instrument.viewport.x_of(region.start) as f32;
                let width = ((end - region.start) * viewport.pixels_per_beat) as f32;
                if width < 0.5 || x + width < plot.left() || x > plot.right() {
                    continue;
                }
                let rect = Rect::from_min_size(
                    egui::pos2(x, lane_rect.top() + 2.0),
                    egui::vec2(width.max(2.0), lane_rect.height() - 4.0),
                );
                region_layouts.push((region, rect, lane_rect));
            }
            // Match the website's readable pitch-row convention: one semitone
            // of air, 15px maximum, used-pitch rows for a wide register.
            let mut used = self.instrument.pitch_cache[track].used(view, track);
            used.extend(
                view.drawn_notes()
                    .filter(|n| n.track == track)
                    .map(|n| self.instrument.note_editor.preview(n).midi),
            );
            used.extend(
                projected
                    .iter()
                    .filter(|(_, n)| n.track == track)
                    .map(|(_, n)| n.midi),
            );
            used.sort_by(f64::total_cmp);
            used.dedup();
            let inner = (lane.height - 23.0).max(4.0);
            let mut low = used.first().copied().unwrap_or(60.0) - 1.0;
            let mut high = used.last().copied().unwrap_or(60.0) + 1.0;
            let need = (inner / 15.0).ceil();
            let rows = high - low + 1.0;
            if rows < need {
                let extra = need - rows;
                low -= (extra / 2.0).floor();
                high += (extra / 2.0).ceil();
            }
            let compact = inner / (high - low + 1.0) < 11.0;
            let row_height = if compact {
                (inner / used.len().max(1) as f64).min(15.0)
            } else {
                inner / (high - low + 1.0)
            };
            let rect_for = |note: &loop_model::DrawnNote| {
                let x = plot.left() + self.instrument.viewport.x_of(note.beat) as f32;
                let width = (note.duration * viewport.pixels_per_beat) as f32;
                let height = (row_height - 1.0).max(2.0) as f32;
                let row = if compact {
                    let index = used.iter().position(|m| *m == note.midi).unwrap_or(0);
                    (inner - row_height * used.len() as f64) / 2.0
                        + (used.len() - 1 - index) as f64 * row_height
                } else {
                    (high - note.midi) * row_height
                };
                let y = top + 19.0 + row as f32;
                Rect::from_min_size(egui::pos2(x, y), egui::vec2(width.max(4.0), height))
            };
            let color = if info.muted {
                Color32::from_rgb(112, 111, 105)
            } else if track == 0 {
                SOUND
            } else {
                TIME
            };
            for (_, note) in &projected {
                if note.track == track {
                    let rect = rect_for(note);
                    if rect.intersects(lane_rect) {
                        region_note_ghosts.push((rect, lane_rect, color));
                    }
                }
            }
            for (index, original) in view
                .drawn_notes()
                .enumerate()
                .filter(|(_, n)| n.track == track)
            {
                let note = if region_preview.is_some_and(|p| p.repeat()) {
                    self.instrument
                        .note_editor
                        .region_note_preview(original)
                        .unwrap_or_else(|| self.instrument.note_editor.preview(original))
                } else {
                    self.instrument.note_editor.preview(original)
                };
                let rect = rect_for(&note);
                if !rect.intersects(lane_rect) {
                    continue;
                }
                layouts.push(NoteLayout {
                    original,
                    note,
                    index,
                    rect,
                    lane_rect,
                    row_height,
                    color,
                });
            }
        }
        for (region, rect, lane_rect) in &region_layouts {
            let p = ui.painter_at(*lane_rect);
            let color = if region.track == 0 { SOUND } else { TIME };
            let moving = region_preview
                .is_some_and(|r| r.moved && !r.repeat() && r.source.layer == region.layer);
            let ink = if moving {
                color.gamma_multiply(0.4)
            } else {
                color
            };
            p.rect_filled(*rect, 6.0, ink.gamma_multiply(0.13));
            let strip = Rect::from_min_max(rect.min, egui::pos2(rect.right(), rect.top() + 15.0));
            p.rect_filled(
                strip,
                egui::CornerRadius {
                    nw: 6,
                    ne: 6,
                    sw: 0,
                    se: 0,
                },
                ink.gamma_multiply(0.23),
            );
            if self.instrument.note_editor.region_layer() == Some(region.layer) {
                p.rect_stroke(
                    rect.shrink(0.75),
                    6.0,
                    Stroke::new(1.5, TEXT),
                    egui::StrokeKind::Inside,
                );
            }
            let badge = if region.take_count > 1 {
                let rect =
                    Rect::from_min_size(strip.min, egui::vec2(44.0_f32.min(rect.width()), 24.0))
                        .intersect(*lane_rect);
                let response = ui
                    .add_enabled_ui(editable && region.live != Some(true), |ui| {
                        ui.put(
                            rect,
                            egui::Button::new(
                                egui::RichText::new(format!(
                                    "{}/{}",
                                    region.take.unwrap_or(1.0),
                                    region.take_count
                                ))
                                .size(13.0)
                                .color(color),
                            )
                            .frame(false),
                        )
                    })
                    .inner;
                response.widget_info(|| {
                    egui::WidgetInfo::labeled(
                        egui::Role::Button,
                        editable,
                        format!(
                            "Choose take: {} of {}",
                            region.take.unwrap_or(1.0),
                            region.take_count
                        ),
                    )
                });
                take_badges.push(json!({"group":region.group,"track":region.track,"layer":region.layer,"rect":rect_json(rect)}));
                take_badge_hits.push(rect);
                egui::Popup::menu(&response).show(|ui|{
                    ui.label("Takes");
                    if let Some(group)=view.takes.get(region.track).and_then(|groups|groups.iter().find(|g|Some(g.group)==region.group)) {
                        for take in &group.takes {
                            let n=take.take.unwrap_or(1.0);
                            let item=ui.add_enabled_ui(editable && region.live!=Some(true),|ui|ui.add_sized([156.0,44.0],egui::Button::new(egui::RichText::new(format!("Take {n}")).size(16.0).color(if take.active {CASING} else {TEXT})).selected(take.active))).inner;
                            take_items.push(json!({"group":group.group,"take":n,"active":take.active,"rect":rect_json(item.rect),"enabled":editable}));
                            if item.clicked() {self.submit_editor_action(view.revision,timeline_notes::NoteAction::ChooseTake {group:group.group,take:n},time);ui.close();}
                        }
                    }
                });
                Some(rect)
            } else {
                None
            };
            if region.live != Some(true) && rect.width() > 40.0 {
                let center = egui::pos2(rect.right() - 9.0, strip.center().y);
                p.circle_stroke(center, 3.5, Stroke::new(1.0, color));
                p.line_segment(
                    [
                        center + egui::vec2(3.0, -4.0),
                        center + egui::vec2(3.0, 0.0),
                    ],
                    Stroke::new(1.0, color),
                );
            }
            if editable && region.live != Some(true) {
                let drag_strip = Rect::from_min_max(
                    egui::pos2(badge.map_or(strip.left(), |r| r.right()), strip.top()),
                    strip.max,
                )
                .intersect(*lane_rect);
                let response = ui.interact(
                    drag_strip,
                    ui.scope_id().with(("loop-region", region.layer)),
                    egui::Sense::click_and_drag(),
                );
                let repeat = ui.input(|i| {
                    i.pointer
                        .latest_pos()
                        .is_some_and(|p| p.x >= rect.right() - 20.0)
                });
                if response.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_pressed())
                {
                    if let Some(point) = ui.input(|i| i.pointer.press_origin()) {
                        if self.instrument.note_editor.press_region(
                            region.layer,
                            timeline_notes::RegionBegin {
                                point: [point.x.into(), point.y.into()],
                                pixels_per_beat: viewport.pixels_per_beat,
                                gesture: if repeat {
                                    timeline_notes::RegionGesture::Loop
                                } else {
                                    timeline_notes::RegionGesture::Move
                                },
                                limits: None,
                                context: timeline_notes::Context {
                                    revision: view.revision,
                                    length: view.state.beats,
                                    looping: view.state.r#loop,
                                    quantize: view.quantize,
                                    bar: viewport.meter,
                                },
                            },
                        ) {
                            response.request_focus();
                        }
                    }
                }
                response.on_hover_cursor(if repeat {
                    egui::CursorIcon::ResizeEast
                } else {
                    egui::CursorIcon::Grab
                });
            }
        }
        if editable
            && !self.instrument.note_editor.region_dragging()
            && ui.input(|i| i.pointer.primary_pressed())
            && background.is_pointer_button_down_on()
        {
            if let Some(point) = ui.input(|i| i.pointer.press_origin()) {
                if !ruler.contains(point)
                    && !take_badge_hits.iter().any(|r| r.contains(point))
                    && !layouts.iter().any(|n| {
                        timeline_notes::editable(n.original)
                            && n.rect.intersect(n.lane_rect).contains(point)
                    })
                {
                    self.instrument.note_editor.begin_marquee(
                        &view.notes,
                        view.revision,
                        [point.x.into(), point.y.into()],
                        ui.input(|i| i.modifiers.shift),
                    );
                    background.request_focus();
                }
            }
        }
        if self.instrument.note_editor.marquee().is_some() {
            if let Some(point) = ui.input(|i| i.pointer.latest_pos()) {
                let boxes = layouts
                    .iter()
                    .filter_map(|n| {
                        n.original.id.map(|id| timeline_notes::NoteBox {
                            id,
                            rect: [
                                n.rect.left().into(),
                                n.rect.top().into(),
                                n.rect.width().into(),
                                n.rect.height().into(),
                            ],
                        })
                    })
                    .collect::<Vec<_>>();
                self.instrument.note_editor.marquee_motion(
                    &view.notes,
                    &boxes,
                    [point.x.into(), point.y.into()],
                );
            }
            if ui.input(|i| i.pointer.primary_released()) {
                let from = self
                    .instrument
                    .note_editor
                    .marquee()
                    .map(|m| egui::pos2(m.from[0] as f32, m.from[1] as f32));
                if self.instrument.note_editor.finish_marquee() == Some(false) {
                    if let Some((region, _, _)) =
                        region_layouts.iter().rev().find(|(region, rect, lane)| {
                            region.live != Some(true)
                                && from.is_some_and(|p| rect.intersect(*lane).contains(p))
                        })
                    {
                        self.instrument.note_editor.select_region(region.layer);
                    }
                }
            } else if !ui.input(|i| i.pointer.primary_down()) {
                self.instrument.note_editor.cancel();
            }
        }
        for NoteLayout {
            original,
            note,
            index,
            rect,
            lane_rect,
            row_height,
            color,
        } in layouts
        {
            let track = note.track;
            let p = ui.painter_at(lane_rect);
            let moving = region_preview
                .filter(|r| r.moved && !r.repeat() && r.source.layer == original.layer);
            if !region_preview
                .is_some_and(|r| r.repeat() && r.times > 0.0 && r.source.layer == original.layer)
            {
                p.rect_filled(
                    rect,
                    2.0,
                    if moving.is_some() {
                        color.gamma_multiply(0.4)
                    } else {
                        color
                    },
                );
            }
            if note
                .id
                .is_some_and(|id| self.instrument.note_editor.selected(id))
            {
                p.rect_stroke(
                    rect.expand(1.5),
                    2.0,
                    Stroke::new(1.0, TEXT),
                    egui::StrokeKind::Inside,
                );
            }
            let response = ui.interact(
                rect.intersect(lane_rect),
                ui.scope_id().with((
                    "loop-note",
                    note.id.map(f64::to_bits),
                    note.track,
                    note.layer,
                    index,
                )),
                egui::Sense::click_and_drag(),
            );
            let grip = (rect.width() * 0.3).clamp(1.0, 7.0);
            let resize = ui.input(|i| {
                i.pointer
                    .latest_pos()
                    .is_some_and(|at| at.x >= rect.right() - grip)
            });
            if editable && timeline_notes::editable(original) {
                response.widget_info(|| {
                    egui::WidgetInfo::labeled(
                        egui::Role::Button,
                        true,
                        format!(
                            "Track {} · {} · beat {:.2} · {:.2} beats",
                            track + 1,
                            note_core::music::note_name(note.midi).unwrap_or_default(),
                            note.beat,
                            note.duration
                        ),
                    )
                });
                if response.hovered() {
                    ui.ctx().set_cursor_icon(if resize {
                        egui::CursorIcon::ResizeHorizontal
                    } else {
                        egui::CursorIcon::Grab
                    });
                }
                let keyboard = response.clicked() && !ui.input(|i| i.pointer.primary_released());
                if keyboard
                    || (response.is_pointer_button_down_on()
                        && ui.input(|i| i.pointer.primary_pressed()))
                {
                    response.request_focus();
                    let point = ui
                        .input(|i| i.pointer.press_origin())
                        .unwrap_or(rect.center());
                    self.instrument.note_editor.press(
                        &view.notes,
                        original.id.unwrap(),
                        timeline_notes::Begin {
                            point: [point.x.into(), point.y.into()],
                            scale: [viewport.pixels_per_beat, row_height],
                            resize: resize && !keyboard,
                            context: timeline_notes::Context {
                                revision: view.revision,
                                length: view.state.beats,
                                looping: view.state.r#loop,
                                quantize: view.quantize,
                                bar: viewport.meter,
                            },
                        },
                        ui.input(|i| i.modifiers.shift),
                    );
                    if keyboard {
                        self.instrument.note_editor.finish();
                    }
                }
            }
            note_rects.push(json!({"id":note.id,"layer":note.layer,"track":track,"midi":note.midi,"beat":note.beat,"duration":note.duration,"raw":note.raw,"selected":note.id.is_some_and(|id|self.instrument.note_editor.selected(id)),"rect":rect_json(rect),"rowHeight":row_height,"pixelsPerBeat":viewport.pixels_per_beat}));
            response.on_hover_text(format!(
                    "{} · beat {:.2} · {:.2} beats\nDrag to move · right edge to resize · Shift-click to select together · Alt bypasses drag snap; track Quantize still applies",
                    note_core::music::note_name(note.midi).unwrap_or_default(),
                    note.beat,
                    note.duration
                ));
        }
        if let Some(preview) = self
            .instrument
            .note_editor
            .region_preview()
            .filter(|p| p.moved)
        {
            let source = preview.source;
            let track = if preview.repeat() {
                source.track
            } else {
                preview.track
            };
            if let Some(lane) = lanes.get(track) {
                let top = plot.top() + lane.top as f32 + 2.0;
                let height = lane.height as f32 - 4.0;
                let color = if track == 0 { SOUND } else { TIME };
                let count = if preview.repeat() {
                    preview.times as usize
                } else {
                    1
                };
                for i in 0..count {
                    let delta = if preview.repeat() {
                        (i + 1) as f64 * (source.end - source.start)
                    } else {
                        preview.delta
                    };
                    let x =
                        plot.left() + self.instrument.viewport.x_of(source.start + delta) as f32;
                    let width = ((source.end - source.start) * viewport.pixels_per_beat) as f32;
                    let rect = Rect::from_min_size(egui::pos2(x, top), egui::vec2(width, height));
                    if rect.intersects(plot) {
                        painter.rect_filled(rect, 6.0, color.gamma_multiply(0.18));
                        painter.rect_stroke(
                            rect.shrink(0.75),
                            6.0,
                            Stroke::new(1.5, TEXT),
                            egui::StrokeKind::Inside,
                        );
                    }
                }
            }
        }
        let ghost_rects = region_note_ghosts
            .iter()
            .map(|(rect, _, _)| rect_json(*rect))
            .collect::<Vec<_>>();
        for (rect, lane, color) in region_note_ghosts {
            ui.painter_at(lane).rect_filled(rect, 2.0, color);
        }
        if let Some(marquee) = self.instrument.note_editor.marquee().filter(|m| m.moved) {
            let rect = Rect::from_two_pos(
                egui::pos2(marquee.from[0] as f32, marquee.from[1] as f32),
                egui::pos2(marquee.to[0] as f32, marquee.to[1] as f32),
            );
            painter.rect_filled(rect, 0.0, TEXT.gamma_multiply(0.07));
            painter.rect_stroke(
                rect,
                0.0,
                Stroke::new(1.0, TEXT.gamma_multiply(0.55)),
                egui::StrokeKind::Inside,
            );
        }
        let x = plot.left() + self.instrument.viewport.x_of(view.position) as f32;
        painter.line_segment(
            [egui::pos2(x, plot.top()), egui::pos2(x, plot.bottom())],
            Stroke::new(1.5, TIME),
        );
        if !ui.ctx().text_edit_focused()
            && command_mode
            && self.instrument.note_command.is_none()
            && !self.instrument.note_editor.interacting()
            && !egui::Popup::is_any_open(ui.ctx())
        {
            if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape)) {
                self.instrument.note_editor.clear();
            }
            use timeline_notes::NoteCommand::*;
            let mut requested = None;
            for (key, command) in [
                (Key::C, Copy),
                (Key::V, Paste),
                (Key::D, Duplicate),
                (Key::A, SelectAll),
                (Key::T, Split),
            ] {
                if ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, key)) {
                    requested = Some((command, false));
                }
            }
            if ui.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Copy))) {
                requested = Some((Copy, false));
            }
            if ui.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Paste(_)))) {
                requested = Some((Paste, false));
            }
            for (key, command) in [
                (Key::ArrowLeft, Left),
                (Key::ArrowRight, Right),
                (Key::ArrowUp, Up),
                (Key::ArrowDown, Down),
                (Key::Delete, Delete),
                (Key::Backspace, Delete),
            ] {
                if ui.input_mut(|i| i.consume_key(egui::Modifiers::SHIFT, key)) {
                    requested = Some((command, true));
                } else if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, key)) {
                    requested = Some((command, false));
                }
            }
            if let Some((command, big)) = requested {
                self.note_command(view, command, big, time);
            }
            if ui.input_mut(|i| {
                i.consume_key(
                    egui::Modifiers::COMMAND.plus(egui::Modifiers::SHIFT),
                    Key::Z,
                )
            }) {
                self.loop_action(loop_model::Command::Redo);
            } else if ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::Z)) {
                self.loop_action(loop_model::Command::Undo);
            }
        }
        if let Some((message, started)) = &self.instrument.note_message {
            if time - started < 3.0 {
                let galley =
                    ui.painter()
                        .layout_no_wrap(message.clone(), FontId::proportional(14.0), TEXT);
                let origin = plot.right_top() + egui::vec2(-galley.size().x - 12.0, 8.0);
                ui.painter().rect_filled(
                    Rect::from_min_size(
                        origin - egui::vec2(6.0, 4.0),
                        galley.size() + egui::vec2(12.0, 8.0),
                    ),
                    3.0,
                    CASING,
                );
                ui.painter().galley(origin, galley, TEXT);
            }
        }
        self.evidence.lock().unwrap().tracks_layout = json!({"countIn":{"rect":rect_json(count_rect),"bars":click.map(|c|c.count_in)},"click":{"rect":rect_json(click_rect),"enabled":click.map(|c|c.enabled),"state":click.map(|c|format!("{:?}",c.state))},"cycle": {"start":cycle_start,"end":cycle_end,"rect":rect_json(cycle_rect),"hit":rect_json(cycle_hit)},"ruler":rect_json(ruler),"rangeDragging":self.instrument.note_editor.range_dragging(),"rangePending":self.instrument.note_editor.range_pending(),"takeBadges":take_badges,"takeItems":take_items,"regions":region_layouts.iter().map(|(r,rect,_)|json!({"layer":r.layer,"track":r.track,"start":r.start,"end":r.end,"live":r.live,"rect":rect_json(*rect)})).collect::<Vec<_>>(),"regionSelection":self.instrument.note_editor.region_layer(),"regionDragging":self.instrument.note_editor.region_dragging(),"regionPending":self.instrument.note_editor.region_pending(),"editMenu":edit_menu_rect,"editItems":edit_items,"clipboard":self.instrument.note_editor.clipboard_len(),"commandPending":self.instrument.note_command.is_some(),"band":rect_json(band),"plot":rect_json(plot),"arm":arms,"mute":mutes,"solo":solos,"quantize":quantizes,"quantizeItems":quantize_items,"undo":rect_json(undo),"redo":rect_json(redo),"notes":view.notes.len()+view.pass.len(),"noteRects":note_rects,"regionNoteGhosts":ghost_rects,"selected":self.instrument.note_editor.ids().collect::<Vec<_>>(),"dragging":self.instrument.note_editor.dragging(),"marquee":self.instrument.note_editor.marquee().map(|m|json!({"from":m.from,"to":m.to,"moved":m.moved}))});
    }
}

#[cfg(test)]
#[path = "tracks_tests.rs"]
mod tests;
