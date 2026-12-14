use super::*;
use crate::session::Status;
use note_native_audio::{control::Host, render::Renderer};
use std::sync::{mpsc::Receiver, Mutex};

struct Harness {
    ctx: egui::Context,
    app: App,
    host: Host,
    _renderer: Renderer,
    receiver: crate::session::Inbox,
    evidence: Arc<Mutex<Evidence>>,
    time: f64,
    size: egui::Vec2,
    enabled: bool,
    regions_override: Option<Arc<[loop_model::Region]>>,
}
impl Harness {
    fn new() -> Self {
        let (renderer, port) = Renderer::new(48000).unwrap();
        let mut host = Host::interactive(port, 48000, None).unwrap();
        let doc = note_core::loop_format::sanitize(
            &json!({"version":2,"length":4,"layers":[
                {"track":0,"notes":[{"id":1,"midi":60,"beat":1,"duration":0.75,"velocity":0.7}]},
                {"track":1,"notes":[{"id":2,"midi":64,"beat":2,"duration":0.5,"velocity":0.6}]}
            ]}),
            2,
        )
        .unwrap();
        host.loop_command(loop_model::Command::Load(doc.into(), String::new()))
            .unwrap();
        let ctx = egui::Context::default();
        let (handle, receiver) = Handle::for_test(128);
        let evidence = Arc::new(Mutex::new(Evidence::default()));
        let mut app = App::with_handle(handle, Some(Qa::Tracks), false, evidence.clone());
        app.configure_desktop(&ctx, true, false);
        let mut h = Self {
            ctx,
            app,
            host,
            _renderer: renderer,
            receiver,
            evidence,
            time: 0.0,
            size: egui::vec2(1280.0, 800.0),
            enabled: true,
            regions_override: None,
        };
        h.frame(vec![], egui::Modifiers::NONE, true);
        h.frame(vec![], egui::Modifiers::NONE, true);
        h
    }
    fn frame(&mut self, mut events: Vec<egui::Event>, modifiers: egui::Modifiers, focused: bool) {
        events.insert(0, egui::Event::ModifiersChanged(modifiers));
        self.time += 0.02;
        let mut audio = self.host.snapshot();
        if let Some(regions) = &self.regions_override {
            audio.looper.as_mut().unwrap().regions = regions.clone();
        }
        let status = Status {
            audio: Some(audio),
            ..Default::default()
        };
        self.ctx
            .run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, self.size)),
                    time: Some(self.time),
                    events,
                    focused,
                    ..Default::default()
                },
                |ui| self.app.instrument_ui(ui, &status, self.enabled),
            )
            .textures_delta
            .clear();
    }
    fn pointer(&mut self, point: egui::Pos2, pressed: Option<bool>, shift: bool) {
        let modifiers = egui::Modifiers {
            shift,
            ..Default::default()
        };
        let mut events = vec![egui::Event::PointerMoved(point)];
        if let Some(pressed) = pressed {
            events.push(egui::Event::PointerButton {
                pos: point,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers,
            });
        }
        self.frame(events, modifiers, true);
    }
    fn layout(&self) -> Value {
        self.evidence.lock().unwrap().tracks_layout.clone()
    }
    fn geometry(&self, id: f64) -> Value {
        self.layout()["noteRects"]
            .as_array()
            .unwrap()
            .iter()
            .find(|n| n["id"] == id)
            .unwrap()
            .clone()
    }
    fn rect(value: &Value) -> Rect {
        Rect::from_min_size(
            egui::pos2(
                value["x"].as_f64().unwrap() as f32,
                value["y"].as_f64().unwrap() as f32,
            ),
            egui::vec2(
                value["width"].as_f64().unwrap() as f32,
                value["height"].as_f64().unwrap() as f32,
            ),
        )
    }
    fn point(&self, id: f64) -> egui::Pos2 {
        Self::rect(&self.geometry(id)["rect"]).center()
    }
    fn marquee_points(&self) -> (egui::Pos2, egui::Pos2) {
        let a = Self::rect(&self.geometry(1.0)["rect"]);
        let b = Self::rect(&self.geometry(2.0)["rect"]);
        let bounds = a.union(b).expand(5.0);
        (bounds.min, bounds.max)
    }
    fn edits(&mut self) -> usize {
        let commands = self.receiver.try_iter().collect::<Vec<_>>();
        let mut count = 0;
        for command in commands {
            match command {
                Command::EditLoop(commit) => {
                    assert!(self.host.edit_loop(commit).unwrap());
                    count += 1;
                }
                Command::NoteAction {
                    revision,
                    action,
                    reply,
                } => {
                    // A note drag's commit (an edit of notes).
                    let drag = matches!(action, timeline_notes::NoteAction::Edit(_));
                    let result = self.host.apply_note_action(revision, action);
                    count += usize::from(drag && result.as_ref().is_ok_and(|r| r.accepted));
                    reply.try_send(result).unwrap();
                }
                Command::Loop(command) => {
                    self.host.loop_command(command).unwrap();
                }
                Command::On(midi) => self.host.player_on(midi, 0.8).unwrap(),
                Command::NormalizedOn { midi, velocity } => {
                    self.host.player_on_normalized(midi, velocity).unwrap()
                }
                Command::Off(midi) => self.host.player_off(midi).unwrap(),
                Command::ReleasePlayer => self.host.release_player().unwrap(),
                Command::CountIn(bars) => self.host.set_count_in(bars).unwrap(),
                Command::ClickTap => {
                    self.host
                        .click_command(note_core::click_controller::Command::Tap)
                        .unwrap();
                }
                // The mixer panel's meters (a test may open it).
                Command::SetMetering(_) => {}
                other => panic!("unexpected gesture command {other:?}"),
            }
        }
        self.frame(vec![], egui::Modifiers::NONE, true);
        count
    }
    fn history(&mut self, redo: bool) {
        let key = if redo { "redo" } else { "undo" };
        let point = Self::rect(&self.layout()[key]).center();
        self.pointer(point, Some(true), false);
        self.pointer(point, Some(false), false);
        assert_eq!(self.edits(), 0);
    }
    fn advance_audio(&mut self, seconds: f64) {
        let end = self.host.now() + seconds;
        let mut output = [0.0; note_native_audio::render::BLOCK * 2];
        while self.host.now() < end {
            self._renderer.output(&mut output, 2, false);
            self.host.pump(self.host.now()).unwrap();
        }
        self.frame(vec![], egui::Modifiers::NONE, true);
    }
    fn music_key(&mut self, key: Key, pressed: bool) {
        let mut raw = egui::RawInput {
            focused: true,
            events: vec![egui::Event::Key {
                key,
                physical_key: Some(key),
                pressed,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        };
        self.app.input_enabled = self.enabled;
        self.app.retain_input(&self.ctx, &mut raw);
        self.frame(raw.events, egui::Modifiers::NONE, true);
        self.edits();
    }
    fn click(&mut self, point: egui::Pos2) {
        self.pointer(point, Some(true), false);
        self.pointer(point, Some(false), false);
        self.edits();
    }
}
#[test]
fn marquee_widgets_select_both_tracks_without_history_then_move_the_group() {
    for size in [egui::vec2(1280.0, 800.0), egui::vec2(740.0, 640.0)] {
        let mut h = Harness::new();
        h.size = size;
        h.frame(vec![], egui::Modifiers::NONE, true);
        let before = h.host.snapshot().looper.unwrap();
        let (from, to) = h.marquee_points();
        h.pointer(from, Some(true), false);
        assert!(!h.layout()["marquee"].is_null());
        h.pointer(to, None, false);
        assert_eq!(h.layout()["selected"], json!([1.0, 2.0]));
        assert_eq!(h.layout()["marquee"]["moved"], true);
        assert_eq!(
            json!(&*h.host.snapshot().looper.unwrap().notes),
            json!(&*before.notes)
        );
        h.pointer(to, Some(false), false);
        assert_eq!(h.edits(), 0);
        let after = h.host.snapshot().looper.unwrap();
        assert_eq!(after.revision, before.revision);
        assert_eq!(after.can_undo, before.can_undo);
        let point = h.point(1.0);
        let g = h.geometry(1.0);
        let target = point + egui::vec2(g["pixelsPerBeat"].as_f64().unwrap() as f32 * 0.5, 0.0);
        h.pointer(point, Some(true), false);
        h.pointer(target, None, false);
        h.pointer(target, Some(false), false);
        assert_eq!(h.edits(), 1);
        let changed = h.host.snapshot().looper.unwrap();
        for id in [1.0, 2.0] {
            let was = before.notes.iter().find(|n| n.id == Some(id)).unwrap();
            let now = changed.notes.iter().find(|n| n.id == Some(id)).unwrap();
            assert!((now.beat - was.beat - 0.5).abs() < 2e-6);
        }
        h.history(false);
        assert_eq!(
            json!(&*h.host.snapshot().looper.unwrap().notes),
            json!(&*before.notes)
        );
    }
}
#[test]
fn marquee_shift_cancel_and_document_changes_preserve_valid_base_selection() {
    for reason in 0..6 {
        let mut h = Harness::new();
        let point = h.point(2.0);
        h.pointer(point, Some(true), false);
        h.pointer(point, Some(false), false);
        h.edits();
        assert_eq!(h.layout()["selected"], json!([2.0]));
        let before = json!(&*h.host.snapshot().looper.unwrap().notes);
        let (from, to) = h.marquee_points();
        h.pointer(from, Some(true), true);
        h.pointer(to, None, true);
        assert_eq!(h.layout()["selected"], json!([2.0, 1.0]));
        match reason {
            0 => h.frame(
                vec![egui::Event::Key {
                    key: Key::Escape,
                    physical_key: Some(Key::Escape),
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }],
                egui::Modifiers::NONE,
                true,
            ),
            1 => h.frame(
                vec![egui::Event::WindowFocused(false)],
                egui::Modifiers::NONE,
                false,
            ),
            2 => {
                h.app.instrument.tracks_open = false;
                h.frame(vec![], egui::Modifiers::NONE, true);
            }
            3 => {
                h.enabled = false;
                h.frame(vec![], egui::Modifiers::NONE, true);
            }
            4 => {
                h.size = egui::vec2(740.0, 640.0);
                h.frame(vec![], egui::Modifiers::NONE, true);
            }
            _ => {
                h.host
                    .loop_command(loop_model::Command::Mute(1.0, true))
                    .unwrap();
                h.frame(vec![], egui::Modifiers::NONE, true);
            }
        }
        assert!(
            !h.app.instrument.note_editor.interacting(),
            "reason {reason}"
        );
        assert_eq!(
            h.app.instrument.note_editor.ids().collect::<Vec<_>>(),
            vec![2.0]
        );
        h.pointer(to, Some(false), false);
        assert_eq!(h.edits(), 0);
        assert_eq!(json!(&*h.host.snapshot().looper.unwrap().notes), before);
    }
}
#[test]
fn populated_note_widgets_move_resize_select_and_undo_one_gesture_at_a_time() {
    for size in [egui::vec2(1280.0, 800.0), egui::vec2(740.0, 640.0)] {
        let mut h = Harness::new();
        h.size = size;
        h.frame(vec![], egui::Modifiers::NONE, true);
        let n = h.geometry(1.0);
        let point = h.point(1.0);
        let target = point
            + egui::vec2(
                n["pixelsPerBeat"].as_f64().unwrap() as f32 * 0.5,
                -n["rowHeight"].as_f64().unwrap() as f32 * 2.0,
            );
        h.pointer(point, Some(true), false);
        assert_eq!(h.layout()["dragging"], true);
        h.pointer(target, None, false);
        assert_eq!(h.geometry(1.0)["beat"], 1.5);
        assert_eq!(h.geometry(1.0)["midi"], 62.0);
        assert_eq!(
            h.host.snapshot().looper.unwrap().notes[0].beat,
            1.0,
            "Preview must not mutate the document."
        );
        assert_eq!(h.receiver.try_iter().count(), 0);
        h.pointer(target, Some(false), false);
        assert_eq!(h.geometry(1.0)["beat"], 1.5, "Keep pending preview.");
        assert_eq!(h.edits(), 1);
        assert_eq!(h.host.snapshot().looper.unwrap().notes[0].midi, 62.0);
        let second = h.point(2.0);
        h.pointer(second, Some(true), true);
        h.pointer(second, Some(false), true);
        assert_eq!(h.layout()["selected"].as_array().unwrap().len(), 2);
        let point = h.point(1.0);
        let n = h.geometry(1.0);
        let target = point
            + egui::vec2(
                n["pixelsPerBeat"].as_f64().unwrap() as f32 * 0.5,
                -n["rowHeight"].as_f64().unwrap() as f32,
            );
        h.pointer(point, Some(true), false);
        h.pointer(target, None, false);
        h.pointer(target, Some(false), false);
        assert_eq!(h.edits(), 1);
        let before = h.host.snapshot().looper.unwrap();
        assert_eq!(before.notes[0].beat, 2.0);
        assert_eq!(before.notes[1].beat, 2.5);
        assert_eq!(before.notes[1].midi, 65.0);
        let n = h.geometry(1.0);
        let rect = Harness::rect(&n["rect"]);
        let edge = egui::pos2(rect.right() - 1.0, rect.center().y);
        let ppb = n["pixelsPerBeat"].as_f64().unwrap();
        let target = edge + egui::vec2(ppb as f32 * 0.5, 0.0);
        h.pointer(edge, Some(true), false);
        h.pointer(target, None, false);
        h.pointer(target, Some(false), false);
        assert_eq!(h.edits(), 1);
        let after = h.host.snapshot().looper.unwrap();
        // The end lands on the zoom's grid (D4): 2.75 + 0.5 beats, from beat 2.
        let grid = note_core::timeline_edit::grid_step(ppb, 4.0);
        assert_eq!(after.notes[0].duration, (3.25 / grid).round() * grid - 2.0);
        assert_eq!(after.notes[1].duration, 0.5);
        h.history(false);
        assert_eq!(h.host.snapshot().looper.unwrap().notes[0].duration, 0.75);
        h.history(false);
        assert_eq!(h.host.snapshot().looper.unwrap().notes[1].beat, 2.0);
        h.history(false);
        assert_eq!(h.host.snapshot().looper.unwrap().notes[0].beat, 1.0);
        h.history(true);
        h.history(true);
        h.history(true);
        assert_eq!(
            json!(&*h.host.snapshot().looper.unwrap().notes),
            json!(&*after.notes)
        );
    }
}
#[test]
fn keyboard_activation_selects_and_group_delete_is_one_undoable_change() {
    let mut h = Harness::new();
    let first = h.point(1.0);
    h.pointer(first, Some(true), false);
    h.pointer(first, Some(false), false);
    assert_eq!(h.edits(), 0);
    let second = h.point(2.0);
    h.pointer(second, Some(true), true);
    h.pointer(second, Some(false), true);
    assert_eq!(h.edits(), 0);
    assert_eq!(h.layout()["selected"].as_array().unwrap().len(), 2);
    h.frame(
        vec![egui::Event::Key {
            key: Key::Space,
            physical_key: Some(Key::Space),
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }],
        egui::Modifiers::NONE,
        true,
    );
    assert_eq!(h.edits(), 0);
    assert_eq!(h.layout()["selected"], json!([2.0]));
    h.frame(
        vec![egui::Event::Key {
            key: Key::Space,
            physical_key: Some(Key::Space),
            pressed: false,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }],
        egui::Modifiers::NONE,
        true,
    );
    let first = h.point(1.0);
    h.pointer(first, Some(true), true);
    h.pointer(first, Some(false), true);
    assert_eq!(h.layout()["selected"].as_array().unwrap().len(), 2);
    h.frame(
        vec![egui::Event::Key {
            key: Key::Delete,
            physical_key: Some(Key::Delete),
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }],
        egui::Modifiers::NONE,
        true,
    );
    assert_eq!(h.edits(), 0);
    assert!(h.host.snapshot().looper.unwrap().notes.is_empty());
    h.history(false);
    assert_eq!(h.host.snapshot().looper.unwrap().notes.len(), 2);
}
#[test]
fn native_note_drag_cancels_on_escape_focus_loss_hide_disable_resize_and_document_change() {
    for reason in 0..6 {
        let mut h = Harness::new();
        let before = json!(&*h.host.snapshot().looper.unwrap().notes);
        let point = h.point(1.0);
        let target = point + egui::vec2(30.0, -20.0);
        h.pointer(point, Some(true), false);
        h.pointer(target, None, false);
        assert_eq!(h.layout()["dragging"], true);
        match reason {
            0 => h.frame(
                vec![egui::Event::Key {
                    key: Key::Escape,
                    physical_key: Some(Key::Escape),
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }],
                egui::Modifiers::NONE,
                true,
            ),
            1 => h.frame(
                vec![egui::Event::WindowFocused(false)],
                egui::Modifiers::NONE,
                false,
            ),
            2 => {
                h.app.instrument.tracks_open = false;
                h.frame(vec![], egui::Modifiers::NONE, true);
            }
            3 => {
                h.enabled = false;
                h.frame(vec![], egui::Modifiers::NONE, true);
            }
            4 => {
                h.size = egui::vec2(740.0, 640.0);
                h.frame(vec![], egui::Modifiers::NONE, true);
            }
            _ => {
                h.host
                    .loop_command(loop_model::Command::Mute(1.0, true))
                    .unwrap();
                h.frame(vec![], egui::Modifiers::NONE, true);
            }
        }
        assert!(
            !h.app.instrument.note_editor.dragging(),
            "cancellation reason {reason}"
        );
        h.pointer(target, Some(false), false);
        assert_eq!(h.edits(), 0);
        assert_eq!(json!(&*h.host.snapshot().looper.unwrap().notes), before);
    }
}

#[test]
fn clipboard_commands_restore_an_emptied_phrase_nudge_duplicate_and_group_history() {
    for size in [egui::vec2(1280.0, 800.0), egui::vec2(740.0, 640.0)] {
        let mut h = Harness::new();
        h.size = size;
        h.frame(vec![], egui::Modifiers::NONE, true);
        let initial = h.host.snapshot().looper.unwrap();
        h.app
            .instrument
            .note_editor
            .select(&initial.notes, [1.0, 2.0]);
        h.frame(vec![egui::Event::Copy], egui::Modifiers::COMMAND, true);
        assert_eq!(h.edits(), 0);
        assert_eq!(h.layout()["clipboard"], 2);
        assert_eq!(h.host.snapshot().looper.unwrap().revision, initial.revision);
        h.frame(
            vec![egui::Event::Key {
                key: Key::Delete,
                physical_key: Some(Key::Delete),
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            egui::Modifiers::NONE,
            true,
        );
        h.edits();
        assert!(h.host.snapshot().looper.unwrap().notes.is_empty());
        h.frame(
            vec![egui::Event::Paste("unrelated OS text".into())],
            egui::Modifiers::COMMAND,
            true,
        );
        h.edits();
        let pasted = h.host.snapshot().looper.unwrap();
        assert_eq!(pasted.notes.len(), 2);
        assert_eq!(pasted.state.beats, 4.0);
        assert_eq!(h.layout()["selected"].as_array().unwrap().len(), 2);
        assert_eq!(
            pasted
                .notes
                .iter()
                .map(|n| (n.beat, n.midi, n.duration, n.velocity))
                .collect::<Vec<_>>(),
            vec![(0.0, 60.0, 0.75, 0.7), (1.0, 64.0, 0.5, 0.6)]
        );
        h.history(false);
        assert!(h.host.snapshot().looper.unwrap().notes.is_empty());
        h.history(true);
        assert_eq!(h.host.snapshot().looper.unwrap().notes.len(), 2);
        let view = h.host.snapshot().looper.unwrap();
        h.app
            .instrument
            .note_editor
            .select(&view.notes, view.notes.iter().filter_map(|n| n.id));
        h.frame(
            vec![egui::Event::Key {
                key: Key::ArrowUp,
                physical_key: Some(Key::ArrowUp),
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::SHIFT,
            }],
            egui::Modifiers::SHIFT,
            true,
        );
        h.edits();
        assert_eq!(h.host.snapshot().looper.unwrap().notes[0].midi, 72.0);
        h.history(false);
        let view = h.host.snapshot().looper.unwrap();
        h.app
            .instrument
            .note_editor
            .select(&view.notes, view.notes.iter().filter_map(|n| n.id));
        h.frame(
            vec![egui::Event::Key {
                key: Key::D,
                physical_key: Some(Key::D),
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::COMMAND,
            }],
            egui::Modifiers::COMMAND,
            true,
        );
        h.edits();
        assert_eq!(h.host.snapshot().looper.unwrap().notes.len(), 4);
        h.history(false);
        assert_eq!(h.host.snapshot().looper.unwrap().notes.len(), 2);
    }
}
#[test]
fn command_ack_waits_for_its_snapshot_and_rejects_newer_revision_selection() {
    let mut h = Harness::new();
    let before = h.host.snapshot().looper.unwrap();
    h.app.instrument.note_editor.select(&before.notes, [1.0]);
    h.app
        .note_command(&before, timeline_notes::NoteCommand::Duplicate, false, 0.0);
    let Command::NoteAction {
        revision,
        action,
        reply,
    } = h.receiver.try_recv().unwrap()
    else {
        panic!("planned action")
    };
    let result = h.host.apply_note_action(revision, action).unwrap();
    assert!(result.accepted);
    reply.try_send(Ok(result.clone())).unwrap();
    h.app.settle_note_command(&before, 0.1);
    assert!(h.app.instrument.note_command.is_some());
    h.host.loop_command(loop_model::Command::Undo).unwrap();
    h.app
        .settle_note_command(&h.host.snapshot().looper.unwrap(), 0.2);
    assert!(h.app.instrument.note_command.is_none());
    assert_eq!(
        h.app.instrument.note_editor.ids().collect::<Vec<_>>(),
        vec![1.0]
    );
    let rejected = h
        .host
        .apply_note_action(revision, timeline_notes::NoteAction::Delete(vec![1.0]))
        .unwrap();
    assert!(!rejected.accepted);
    assert_eq!(h.host.snapshot().looper.unwrap().notes.len(), 2);
}

#[test]
fn tracks_edit_menu_fits_the_header_and_owns_its_arrow_keys() {
    for size in [egui::vec2(1280.0, 800.0), egui::vec2(740.0, 640.0)] {
        let mut h = Harness::new();
        h.size = size;
        let view = h.host.snapshot().looper.unwrap();
        h.app.instrument.note_editor.select(&view.notes, [1.0]);
        h.frame(vec![], egui::Modifiers::NONE, true);
        let menu = Harness::rect(&h.layout()["editMenu"]);
        let undo = Harness::rect(&h.layout()["undo"]);
        assert!(menu.right() < undo.left());
        h.pointer(menu.center(), Some(true), false);
        h.pointer(menu.center(), Some(false), false);
        h.frame(vec![], egui::Modifiers::NONE, true);
        assert!(egui::Popup::is_any_open(&h.ctx));
        let export = h.layout()["editItems"]
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["command"] == "Export MIDI")
            .unwrap()
            .clone();
        assert_eq!(export["enabled"], true);
        let export_rect = Harness::rect(&export["rect"]);
        assert!(export_rect.height() >= 44.0 && export_rect.right() <= size.x);
        h.frame(
            vec![egui::Event::Key {
                key: Key::ArrowUp,
                physical_key: Some(Key::ArrowUp),
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            egui::Modifiers::NONE,
            true,
        );
        assert_eq!(h.edits(), 0);
        assert_eq!(h.host.snapshot().looper.unwrap().revision, view.revision);
        let copy = h.layout()["editItems"]
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["command"] == "Copy")
            .unwrap()
            .clone();
        assert_eq!(copy["enabled"], true);
        let target = Harness::rect(&copy["rect"]).center();
        h.pointer(target, Some(true), false);
        h.pointer(target, Some(false), false);
        h.edits();
        assert_eq!(h.layout()["clipboard"], 1);
        assert!(!egui::Popup::is_any_open(&h.ctx));
        assert_eq!(h.host.snapshot().looper.unwrap().revision, view.revision);
    }
}
#[test]
fn disconnected_command_delivery_keeps_selection_and_recovers_the_editor() {
    let mut h = Harness::new();
    let view = h.host.snapshot().looper.unwrap();
    h.app.instrument.note_editor.select(&view.notes, [1.0]);
    let (handle, _receiver) = Handle::for_test(0);
    h.app.handle = handle;
    h.app
        .note_command(&view, timeline_notes::NoteCommand::Duplicate, false, 0.0);
    h.app.settle_note_command(&view, 0.1);
    assert!(h.app.instrument.note_command.is_none());
    assert_eq!(
        h.app.instrument.note_editor.ids().collect::<Vec<_>>(),
        vec![1.0]
    );
    assert!(h
        .app
        .instrument
        .note_message
        .as_ref()
        .unwrap()
        .0
        .contains("not delivered"));
}

fn region_rect(h: &Harness, layer: usize) -> Rect {
    Harness::rect(
        &h.layout()["regions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["layer"] == layer)
            .unwrap()["rect"],
    )
}
fn region_drag_point(h: &Harness, layer: usize) -> egui::Pos2 {
    let r = region_rect(h, layer);
    let layout = h.layout();
    let badge = layout["takeBadges"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["layer"] == layer);
    egui::pos2(
        badge.map_or(r.left() + 25.0, |b| Harness::rect(&b["rect"]).right() + 6.0),
        r.top() + 7.0,
    )
}
#[test]
fn region_clipboard_widgets_keep_take_folders_through_empty_paste_duplicate_and_split() {
    for size in [egui::vec2(1280.0, 800.0), egui::vec2(740.0, 640.0)] {
        let mut h = Harness::new();
        h.size = size;
        let doc=note_core::loop_format::sanitize(&json!({"version":2,"length":16,"layers":[
            {"track":0,"group":7,"take":1,"active":false,"span":[4,8],"notes":[{"id":1,"beat":4,"raw":3.8,"midi":60,"duration":0.5,"velocity":0.7},{"id":3,"beat":7,"raw":6.8,"midi":62,"duration":0.5,"velocity":0.6}]},
            {"track":0,"group":7,"take":2,"active":true,"span":[4,12],"notes":[{"id":2,"beat":5,"raw":4.8,"midi":67,"duration":0.75,"velocity":0.8},{"id":4,"beat":8,"raw":7.8,"midi":69,"duration":0.5,"velocity":0.8}]}
        ],"quantize":[1,0]}),2).unwrap();
        h.host
            .loop_command(loop_model::Command::Load(doc.into(), String::new()))
            .unwrap();
        h.frame(vec![], egui::Modifiers::NONE, true);
        let point = region_drag_point(&h, 1);
        h.pointer(point, Some(true), false);
        h.pointer(point, Some(false), false);
        h.edits();
        assert_eq!(h.layout()["regionSelection"], 1);
        let before = h.host.snapshot().looper.unwrap();
        h.frame(vec![egui::Event::Copy], egui::Modifiers::COMMAND, true);
        assert!(h.app.instrument.note_command.is_some());
        assert_eq!(h.app.instrument.note_editor.clipboard_kind(), 0);
        h.edits();
        assert_eq!(h.app.instrument.note_editor.clipboard_kind(), 2);
        assert_eq!(h.host.snapshot().looper.unwrap().revision, before.revision);
        let key = |key, modifiers| egui::Event::Key {
            key,
            physical_key: Some(key),
            pressed: true,
            repeat: false,
            modifiers,
        };
        h.frame(
            vec![key(Key::Delete, egui::Modifiers::NONE)],
            egui::Modifiers::NONE,
            true,
        );
        h.edits();
        assert!(h.host.snapshot().looper.unwrap().notes.is_empty());
        h.frame(
            vec![egui::Event::Paste("unrelated OS clipboard".into())],
            egui::Modifiers::COMMAND,
            true,
        );
        h.edits();
        let pasted = h.host.snapshot().looper.unwrap();
        assert_eq!(pasted.notes.len(), 4);
        assert_eq!(
            pasted
                .notes
                .iter()
                .filter(|n| n.active == Some(true))
                .count(),
            2
        );
        assert_eq!(h.layout()["regionSelection"], 1);
        let document = json!(&*pasted.document);
        assert_eq!(document["layers"][0]["take"], 1.0);
        assert_eq!(document["layers"][1]["take"], 2.0);
        assert_eq!(document["layers"][0]["notes"][0]["raw"], 0.0);
        h.frame(
            vec![key(Key::D, egui::Modifiers::COMMAND)],
            egui::Modifiers::COMMAND,
            true,
        );
        h.edits();
        assert_eq!(h.host.snapshot().looper.unwrap().notes.len(), 8);
        assert_eq!(h.layout()["regionSelection"], 3);
        assert_eq!(h.app.instrument.note_editor.clipboard_kind(), 2);
        h.history(false);
        assert_eq!(
            json!(&*h.host.snapshot().looper.unwrap().document),
            document
        );
        h.history(true);
        assert_eq!(h.host.snapshot().looper.unwrap().notes.len(), 8);
        h.history(false);
        let view = h.host.snapshot().looper.unwrap();
        h.app.observe_view(&view);
        h.app.instrument.note_editor.select_region(1);
        h.host
            .loop_command(loop_model::Command::Locate(2.0))
            .unwrap();
        h.frame(vec![], egui::Modifiers::NONE, true);
        h.frame(
            vec![key(Key::T, egui::Modifiers::COMMAND)],
            egui::Modifiers::COMMAND,
            true,
        );
        h.edits();
        assert_eq!(h.layout()["regionSelection"], Value::Null);
        assert_ne!(
            json!(&*h.host.snapshot().looper.unwrap().document),
            document
        );
        h.history(false);
        assert_eq!(
            json!(&*h.host.snapshot().looper.unwrap().document),
            document
        );
    }
}

#[test]
fn a_late_region_copy_reply_cannot_replace_the_clipboard_of_a_newer_document() {
    let mut h = Harness::new();
    let view = h.host.snapshot().looper.unwrap();
    h.app.instrument.note_editor.select(&view.notes, [1.0]);
    h.app
        .note_command(&view, timeline_notes::NoteCommand::Copy, false, 0.0);
    assert_eq!(h.app.instrument.note_editor.clipboard_kind(), 1);
    h.app.observe_view(&view);
    h.app.instrument.note_editor.select_region(0);
    h.app
        .note_command(&view, timeline_notes::NoteCommand::Copy, false, 0.0);
    let Command::NoteAction {
        revision,
        action,
        reply,
    } = h.receiver.try_recv().unwrap()
    else {
        panic!("region copy request missing")
    };
    let result = h.host.apply_note_action(revision, action).unwrap();
    assert!(result.accepted && result.clipboard.is_some());
    h.host.loop_command(loop_model::Command::Clear).unwrap();
    reply.try_send(Ok(result)).unwrap();
    h.frame(vec![], egui::Modifiers::NONE, true);
    assert_eq!(h.app.instrument.note_editor.clipboard_kind(), 1);
    assert_eq!(h.app.instrument.note_editor.clipboard_len(), 1);
    assert!(h.app.instrument.note_command.is_none());
}

#[test]
fn drawing_a_cycle_before_the_first_note_keeps_it_when_record_starts() {
    let mut h = Harness::new();
    h.host.loop_command(loop_model::Command::Clear).unwrap();
    h.host.loop_command(loop_model::Command::SetLoop(true)).unwrap();
    h.frame(vec![], egui::Modifiers::NONE, true);
    h.app.instrument.viewport.fit(24.0);
    h.frame(vec![], egui::Modifiers::NONE, true);

    let ruler = Harness::rect(&h.layout()["cycle"]["hit"]);
    let x = |beat| ruler.left() + h.app.instrument.viewport.x_of(beat) as f32;
    let from = egui::pos2(x(0.0) + 1.0, ruler.center().y);
    let to = egui::pos2(x(20.0), ruler.center().y);
    assert!(ruler.contains(from) && ruler.contains(to));
    h.pointer(from, Some(true), false);
    h.pointer(to, None, false);
    assert_eq!(h.layout()["cycle"]["end"], 20.0);
    h.pointer(to, Some(false), false);
    h.edits();
    assert!(h.host.snapshot().looper.unwrap().regions.is_empty());
    h.click(h.app.record_rect.unwrap().center());
    let view = h.host.snapshot().looper.unwrap();
    assert_eq!((view.state.cycle.start, view.state.cycle.end), (0.0, 20.0));
    assert!(view.state.r#loop);
    assert!(view.notes.is_empty());
    assert_eq!(view.state.state, loop_model::Mode::Overdubbing);
}

#[test]
fn native_cycle_grips_record_three_takes_then_the_badge_selects_and_restores_every_alternative() {
    for size in [egui::vec2(1280.0, 800.0), egui::vec2(740.0, 640.0)] {
        let mut h = Harness::new();
        h.size = size;
        let doc=note_core::loop_format::sanitize(&json!({"version":2,"length":12,"layers":[{"track":0,"notes":[{"id":1,"beat":4,"midi":55,"duration":0.5,"velocity":0.6}]}]}),2).unwrap();
        h.host
            .loop_command(loop_model::Command::Load(doc.into(), String::new()))
            .unwrap();
        h.host.set_loop_tempo(120.0).unwrap();
        h.frame(vec![], egui::Modifiers::NONE, true);
        let initial = json!(&*h.host.snapshot().looper.unwrap().document);
        let ppb = h.geometry(1.0)["pixelsPerBeat"].as_f64().unwrap() as f32;
        let cycle = Harness::rect(&h.layout()["cycle"]["rect"]);
        let from = egui::pos2(cycle.right(), cycle.center().y);
        h.pointer(from, Some(true), false);
        h.pointer(from - egui::vec2(ppb * 4.0, 0.0), None, false);
        assert_eq!(h.layout()["cycle"]["end"], 8.0);
        assert_eq!(json!(&*h.host.snapshot().looper.unwrap().document), initial);
        h.pointer(from - egui::vec2(ppb * 4.0, 0.0), Some(false), false);
        h.edits();
        let cycle = Harness::rect(&h.layout()["cycle"]["rect"]);
        let from = egui::pos2(cycle.left(), cycle.center().y);
        let to = from + egui::vec2(ppb * 4.0, 0.0);
        h.pointer(from, Some(true), false);
        h.pointer(to, None, false);
        assert_eq!(h.layout()["cycle"]["start"], 4.0);
        h.pointer(to, Some(false), false);
        h.edits();
        let view = h.host.snapshot().looper.unwrap();
        assert_eq!((view.state.cycle.start, view.state.cycle.end), (4.0, 8.0));
        assert_eq!(view.state.beats, 12.0);
        assert_eq!(json!(&*view.document)["layers"], initial["layers"]);
        let arm = Harness::rect(&h.layout()["arm"][1]).center();
        h.click(arm);
        assert_eq!(h.host.snapshot().looper.unwrap().state.armed, 1);
        h.click(h.app.record_rect.unwrap().center());
        assert_eq!(
            h.host.snapshot().looper.unwrap().state.state,
            loop_model::Mode::Overdubbing
        );
        let start = h.host.now();
        for (at, key, midi) in [
            (0.2, Key::A, 48.0),
            (2.2, Key::S, 50.0),
            (4.2, Key::D, 52.0),
        ] {
            h.advance_audio((start + at - h.host.now()).max(0.0));
            h.music_key(key, true);
            assert!(h.host.snapshot().lit_notes.contains(&midi));
            h.advance_audio(0.2);
            h.music_key(key, false);
            assert!(!h.host.snapshot().lit_notes.contains(&midi));
        }
        h.click(h.app.record_rect.unwrap().center());
        let finished = h.host.snapshot().looper.unwrap();
        assert_eq!(
            finished.takes[1].len(),
            1,
            "Finished state {:?}, document {}, elapsed {}",
            finished.state.state,
            json!(&*finished.document),
            h.host.now() - start
        );
        assert_eq!(finished.takes[1][0].takes.len(), 3);
        assert_eq!(
            finished
                .notes
                .iter()
                .filter(|n| n.track == 1)
                .map(|n| n.midi)
                .collect::<Vec<_>>(),
            vec![48.0, 50.0, 52.0]
        );
        assert_eq!(finished.notes.iter().filter(|n| n.track == 0).count(), 1);
        h.click(h.app.loop_play_rect.unwrap().center());
        assert_eq!(
            h.host.snapshot().looper.unwrap().state.state,
            loop_model::Mode::Paused
        );
        h.music_key(Key::F, true);
        assert_eq!(h.host.snapshot().held, 1);
        for take in [3, 2, 1] {
            let badge = Harness::rect(&h.layout()["takeBadges"][0]["rect"]).center();
            h.click(badge);
            let layout = h.layout();
            let item = layout["takeItems"]
                .as_array()
                .unwrap()
                .iter()
                .find(|t| t["take"] == json!(take as f64))
                .unwrap();
            h.click(Harness::rect(&item["rect"]).center());
            let selected = h.host.snapshot().looper.unwrap();
            assert_eq!(
                selected
                    .notes
                    .iter()
                    .filter(|n| n.track == 1 && n.active == Some(true))
                    .count(),
                1
            );
            assert_eq!(
                selected
                    .notes
                    .iter()
                    .find(|n| n.track == 1 && n.active == Some(true))
                    .unwrap()
                    .midi,
                46.0 + take as f64 * 2.0
            );
            assert_eq!(
                h.host.snapshot().held,
                1,
                "Choosing an alternative keeps the independently held player voice."
            );
        }
        h.music_key(Key::F, false);
        let saved = h.host.snapshot().looper.unwrap().document;
        let admitted = note_core::loop_format::sanitize(&json!(&*saved), 2).unwrap();
        h.host
            .loop_command(loop_model::Command::Load(admitted.into(), String::new()))
            .unwrap();
        h.frame(vec![], egui::Modifiers::NONE, true);
        assert_eq!(
            json!(&*h.host.snapshot().looper.unwrap().document),
            json!(&*saved)
        );
        assert_eq!(h.host.snapshot().looper.unwrap().takes[1][0].takes.len(), 3);
        h.host.stop("cycle-widget-test").unwrap();
        h.advance_audio(note_native_audio::render::DRAIN_SECONDS);
        assert!(h.host.drained());
    }
}

#[test]
fn count_in_and_click_widgets_drive_the_shared_native_recording_clock() {
    for size in [egui::vec2(1280.0, 800.0), egui::vec2(740.0, 640.0)] {
        let mut h = Harness::new();
        h.size = size;
        h.host.loop_command(loop_model::Command::Clear).unwrap();
        h.host.set_loop_tempo(120.0).unwrap();
        h.frame(vec![], egui::Modifiers::NONE, true);
        for expected in [1, 2, 0, 1] {
            let rect = Harness::rect(&h.layout()["countIn"]["rect"]);
            assert!(rect.width() >= 44.0 && rect.height() >= 44.0);
            assert!(rect.right() < Harness::rect(&h.layout()["plot"]).left());
            h.click(rect.center());
            assert_eq!(h.host.snapshot().click.count_in, expected);
        }
        h.click(Harness::rect(&h.layout()["click"]["rect"]).center());
        assert_eq!(
            h.host.snapshot().click.state,
            note_core::click_controller::ClickState::Sounding
        );
        h.click(h.app.record_rect.unwrap().center());
        assert!(h.host.snapshot().looper.unwrap().state.count_in);
        h.click(Harness::rect(&h.layout()["countIn"]["rect"]).center());
        assert_eq!(h.host.snapshot().click.count_in, 1);
        h.advance_audio(0.15);
        h.music_key(Key::A, true);
        h.advance_audio(0.2);
        h.music_key(Key::A, false);
        assert!(h
            .host
            .snapshot()
            .looper
            .unwrap()
            .drawn_notes()
            .next()
            .is_none());
        h.advance_audio(1.85);
        h.music_key(Key::S, true);
        h.advance_audio(0.2);
        h.music_key(Key::S, false);
        h.click(h.app.record_rect.unwrap().center());
        let view = h.host.snapshot().looper.unwrap();
        assert_eq!(view.notes.len(), 1);
        assert_eq!(view.notes[0].midi, 50.0);
        h.click(h.app.loop_play_rect.unwrap().center());
        assert_eq!(
            h.host.snapshot().click.state,
            note_core::click_controller::ClickState::Armed
        );
        h.click(Harness::rect(&h.layout()["click"]["rect"]).center());
        assert_eq!(
            h.host.snapshot().click.state,
            note_core::click_controller::ClickState::Sounding
        );
        h.click(Harness::rect(&h.layout()["click"]["rect"]).center());
        assert_eq!(
            h.host.snapshot().click.state,
            note_core::click_controller::ClickState::Off
        );
        h.host.stop("count-in-widget-test").unwrap();
        h.advance_audio(note_native_audio::render::DRAIN_SECONDS);
        assert!(h.host.drained(), "{}", h.host.cleanup());
    }
}

#[test]
fn restoring_preferences_refreshes_sound_controls_even_when_the_instrument_does_not_change() {
    let mut h = Harness::new();
    h.host.loop_command(loop_model::Command::Clear).unwrap();
    h.frame(vec![], egui::Modifiers::NONE, true);
    let mut settings = h.host.music_settings();
    settings.sound.release = 1.6;
    settings.sound.brightness = 0.4;
    settings.count_in = 2;
    let selected = h.host.snapshot().instrument;
    h.host.restore_music_settings(settings).unwrap();
    h.frame(vec![], egui::Modifiers::NONE, true);
    assert_eq!(h.host.snapshot().instrument, selected);
    assert_eq!(h.app.instrument.sound.release, 1.6);
    assert_eq!(h.app.instrument.sound.brightness, 0.4);
    assert_eq!(h.layout()["countIn"]["bars"], 2);
}

#[test]
fn native_cycle_drag_cancellation_drops_the_preview_without_a_late_commit() {
    for reason in 0..5 {
        let mut h = Harness::new();
        let before = json!(&*h.host.snapshot().looper.unwrap().document);
        let cycle = Harness::rect(&h.layout()["cycle"]["rect"]);
        let from = cycle.center();
        let to = from + egui::vec2(cycle.width(), 0.0);
        h.pointer(from, Some(true), false);
        h.pointer(to, None, false);
        assert_eq!(h.layout()["rangeDragging"], true);
        assert_eq!(json!(&*h.host.snapshot().looper.unwrap().document), before);
        match reason {
            0 => h.frame(
                vec![egui::Event::Key {
                    key: Key::Escape,
                    physical_key: Some(Key::Escape),
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }],
                egui::Modifiers::NONE,
                true,
            ),
            1 => {
                h.enabled = false;
                h.frame(vec![], egui::Modifiers::NONE, true);
            }
            2 => h.frame(
                vec![egui::Event::WindowFocused(false)],
                egui::Modifiers::NONE,
                false,
            ),
            3 => {
                h.size = egui::vec2(740.0, 640.0);
                h.frame(vec![], egui::Modifiers::NONE, true);
            }
            _ => {
                h.host
                    .loop_command(loop_model::Command::SetCycle(Some(0.0), Some(8.0)))
                    .unwrap();
                h.frame(vec![], egui::Modifiers::NONE, true);
            }
        }
        assert_eq!(h.layout()["rangeDragging"], false);
        assert!(h.app.instrument.note_editor.finish_range().is_none());
        let expected = json!(&*h.host.snapshot().looper.unwrap().document);
        h.pointer(to, Some(false), false);
        h.edits();
        assert_eq!(
            json!(&*h.host.snapshot().looper.unwrap().document),
            expected
        );
        if reason != 4 {
            assert_eq!(expected, before);
        }
    }
}

#[test]
fn a_take_menu_click_cannot_choose_a_same_numbered_group_in_a_replaced_song() {
    let mut h = Harness::new();
    let doc=note_core::loop_format::sanitize(&json!({"version":2,"length":4,"layers":[
        {"track":0,"group":7,"take":1,"active":false,"notes":[{"id":1,"beat":1,"midi":60,"duration":0.5,"velocity":0.7}]},
        {"track":0,"group":7,"take":2,"active":true,"notes":[{"id":2,"beat":2,"midi":67,"duration":0.5,"velocity":0.7}]}
    ]}),2).unwrap();
    h.host
        .loop_command(loop_model::Command::Load(doc.clone().into(), String::new()))
        .unwrap();
    h.frame(vec![], egui::Modifiers::NONE, true);
    let badge = Harness::rect(&h.layout()["takeBadges"][0]["rect"]).center();
    h.click(badge);
    let layout = h.layout();
    let item = layout["takeItems"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["take"] == 1.0)
        .unwrap();
    let point = Harness::rect(&item["rect"]).center();
    h.pointer(point, Some(true), false);
    h.pointer(point, Some(false), false);
    let Command::NoteAction {
        revision,
        action,
        reply,
    } = h.receiver.try_recv().unwrap()
    else {
        panic!("revision-checked take request missing")
    };
    assert!(matches!(
        action,
        timeline_notes::NoteAction::ChooseTake {
            group: 7.0,
            take: 1.0
        }
    ));
    h.host.loop_command(loop_model::Command::Clear).unwrap();
    h.host
        .loop_command(loop_model::Command::Load(doc.into(), String::new()))
        .unwrap();
    let before = json!(&*h.host.snapshot().looper.unwrap().document);
    let result = h.host.apply_note_action(revision, action).unwrap();
    assert!(!result.accepted);
    reply.try_send(Ok(result)).unwrap();
    h.frame(vec![], egui::Modifiers::NONE, true);
    assert_eq!(json!(&*h.host.snapshot().looper.unwrap().document), before);
    assert!(h.app.instrument.note_command.is_none());
}
#[test]
fn region_widgets_move_cross_tracks_repeat_and_undo_through_the_shared_editor() {
    for size in [egui::vec2(1280.0, 800.0), egui::vec2(740.0, 640.0)] {
        let mut h = Harness::new();
        h.size = size;
        h.app.instrument.viewport.zoom_to(2.0, None, 0.0);
        h.frame(vec![], egui::Modifiers::NONE, true);
        let before = h.host.snapshot().looper.unwrap();
        assert_eq!(before.regions.len(), 2);
        let start = region_drag_point(&h, 0);
        h.pointer(start, Some(true), false);
        assert_eq!(h.layout()["regionSelection"], 0);
        assert_eq!(h.layout()["regionDragging"], true);
        let ppb = h.geometry(1.0)["pixelsPerBeat"].as_f64().unwrap() as f32;
        h.pointer(start + egui::vec2(ppb, 0.0), None, false);
        assert_eq!(h.host.snapshot().looper.unwrap().revision, before.revision);
        h.pointer(start + egui::vec2(ppb, 0.0), Some(false), false);
        h.edits();
        let moved = h.host.snapshot().looper.unwrap();
        assert_eq!(moved.notes[0].beat, 2.0);
        assert_eq!(moved.notes[1].beat, 2.0);
        assert!(!h.app.instrument.note_editor.region_pending());
        h.history(false);
        assert_eq!(
            json!(&*h.host.snapshot().looper.unwrap().notes),
            json!(&*before.notes)
        );
        let start = region_drag_point(&h, 0);
        let to = egui::pos2(start.x + ppb, h.point(2.0).y);
        h.pointer(start, Some(true), false);
        h.pointer(to, None, false);
        h.pointer(to, Some(false), false);
        h.edits();
        assert!(h
            .host
            .snapshot()
            .looper
            .unwrap()
            .notes
            .iter()
            .all(|n| n.track == 1));
        assert_eq!(h.layout()["regionSelection"], 0);
        h.history(false);
        let r = region_rect(&h, 0);
        let start = egui::pos2(r.right() - 9.0, r.top() + 7.0);
        let to = start + egui::vec2(r.width(), 0.0);
        h.pointer(start, Some(true), false);
        h.pointer(to, None, false);
        assert_eq!(
            h.app.instrument.note_editor.region_preview().unwrap().times,
            1.0
        );
        h.pointer(to, Some(false), false);
        h.edits();
        // A live loop (D3): the part repeats to beat 8; no note is copied.
        let repeated = h.host.snapshot().looper.unwrap();
        assert_eq!(repeated.notes.len(), 2);
        assert_eq!(repeated.regions[0].loop_end, Some(8.0));
        assert_eq!(repeated.state.beats, 8.0);
        h.history(false);
        assert_eq!(
            json!(&*h.host.snapshot().looper.unwrap().notes),
            json!(&*before.notes)
        );
    }
}
#[test]
fn region_widget_cancellation_and_delivery_failures_leave_no_pending_preview() {
    for reason in 0..6 {
        let mut h = Harness::new();
        let before = h.host.snapshot().looper.unwrap();
        let start = region_drag_point(&h, 0);
        h.pointer(start, Some(true), false);
        h.pointer(start + egui::vec2(70.0, 0.0), None, false);
        match reason {
            0 => h.frame(
                vec![egui::Event::Key {
                    key: Key::Escape,
                    physical_key: Some(Key::Escape),
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }],
                egui::Modifiers::NONE,
                true,
            ),
            1 => h.frame(vec![], egui::Modifiers::NONE, false),
            2 => {
                h.size = egui::vec2(1000.0, 700.0);
                h.frame(vec![], egui::Modifiers::NONE, true);
            }
            3 => {
                h.app.instrument.tracks_open = false;
                h.frame(vec![], egui::Modifiers::NONE, true);
            }
            4 => {
                h.enabled = false;
                h.frame(vec![], egui::Modifiers::NONE, true);
            }
            _ => {
                h.app.instrument.note_editor.finish_region();
                let (handle, _rx) = Handle::for_test(0);
                h.app.handle = handle;
                h.app.submit_editor_action(
                    before.revision,
                    timeline_notes::NoteAction::RegionMove {
                        layer: 0,
                        delta: 1.0,
                        track: None,
                    },
                    0.0,
                );
                h.app.settle_note_command(&before, 0.1);
            }
        }
        assert!(h.app.instrument.note_editor.region_preview().is_none());
        assert!(!h.app.instrument.note_editor.interacting());
        assert_eq!(h.host.snapshot().looper.unwrap().revision, before.revision);
        assert_eq!(h.edits(), 0);
    }
}
#[test]
fn region_move_clamped_to_no_change_completes_without_stranding_the_preview() {
    let mut h = Harness::new();
    let doc=note_core::loop_format::sanitize(&json!({"version":2,"length":4096,"layers":[{"track":0,"notes":[{"id":1,"beat":4095.98,"midi":60,"duration":0.02,"velocity":0.7}]}]}),2).unwrap();
    h.host
        .loop_command(loop_model::Command::Load(doc.into(), String::new()))
        .unwrap();
    let view = h.host.snapshot().looper.unwrap();
    let mut source: timeline_notes::RegionBounds = (&view.regions[0]).into();
    let begin = timeline_notes::RegionBegin {
        point: [0.0, 0.0],
        pixels_per_beat: 10.0,
        gesture: timeline_notes::RegionGesture::Move,
        limits: None,
        context: timeline_notes::Context {
            revision: view.revision,
            length: view.state.beats,
            looping: view.state.r#loop,
            quantize: view.quantize,
            bar: 4.0,
        },
    };
    h.app.observe_view(&view);
    h.app
        .instrument
        .note_editor
        .press_region(source.layer, begin);
    h.app
        .instrument
        .note_editor
        .region_motion([10.0, 0.0], None, false);
    assert_eq!(
        h.app.instrument.note_editor.region_preview().unwrap().delta,
        0.0
    );
    assert!(h.app.instrument.note_editor.finish_region().is_none());
    // Retain the no-change acknowledgment check with a stale host projection:
    // the shared document still clamps it, and acknowledgment must settle it.
    source.end -= 1.0;
    source.move_limits = Some([-source.start, 1.0]);
    h.app.instrument.note_editor.observe_parts([source]);
    h.app
        .instrument
        .note_editor
        .press_region(source.layer, begin);
    // ⌥: a beat exactly (the grid at this zoom is a bar).
    h.app
        .instrument
        .note_editor
        .region_motion([10.0, 0.0], None, true);
    let plan = h.app.instrument.note_editor.finish_region().unwrap();
    h.app
        .submit_editor_action(plan.revision, plan.action.unwrap(), h.time);
    h.edits();
    assert_eq!(h.host.snapshot().looper.unwrap().revision, view.revision);
    assert!(h.app.instrument.note_editor.region_preview().is_none());
    assert!(h.app.instrument.note_command.is_none());
}
#[test]
fn canonical_region_context_cancels_widgets_without_changing_the_note_revision() {
    for size in [egui::vec2(1280.0, 800.0), egui::vec2(740.0, 640.0)] {
        for repeat in [false, true] {
            let mut h = Harness::new();
            h.size = size;
            h.app.instrument.viewport.zoom_to(2.0, None, 0.0);
            h.frame(vec![], egui::Modifiers::NONE, true);
            let before = h.host.snapshot().looper.unwrap();
            let r = region_rect(&h, 0);
            let start = egui::pos2(
                if repeat {
                    r.right() - 6.0
                } else {
                    region_drag_point(&h, 0).x
                },
                r.top() + 7.0,
            );
            h.pointer(start, Some(true), false);
            assert!(h.app.instrument.note_editor.region_dragging());
            let ppb = h.geometry(1.0)["pixelsPerBeat"].as_f64().unwrap() as f32;
            h.pointer(start + egui::vec2(ppb * 4.0, 0.0), None, false);
            assert!(h.app.instrument.note_editor.region_preview().unwrap().moved);
            // Supply a changed canonical view with the same notes/revision,
            // the condition that previously left the gesture stale.
            let mut regions = before.regions.to_vec();
            regions[0].end = 3.0;
            h.regions_override = Some(Arc::from(regions));
            h.frame(vec![], egui::Modifiers::NONE, true);
            assert!(!h.app.instrument.note_editor.region_dragging());
            assert!(h.app.instrument.note_editor.region_preview().is_none());
            assert_eq!(h.app.instrument.note_editor.region_layer(), Some(0));
            h.pointer(start, Some(false), false);
            assert_eq!(h.receiver.try_iter().count(), 0);
            assert_eq!(h.host.snapshot().looper.unwrap().revision, before.revision);
            h.regions_override = None;
            h.frame(vec![], egui::Modifiers::NONE, true);
            assert_eq!(
                json!(&*h.host.snapshot().looper.unwrap().document),
                json!(&*before.document)
            );
        }
    }
}
#[test]
fn quantized_region_widgets_use_limits_from_original_timing_and_inactive_takes() {
    for size in [egui::vec2(1280.0, 800.0), egui::vec2(740.0, 640.0)] {
        for grouped in [false, true] {
            let mut h = Harness::new();
            h.size = size;
            let mut layers = vec![
                json!({"track":0,"notes":[{"id":1,"beat":4,"raw":3.8,"midi":60,"duration":0.5,"velocity":0.7}]}),
            ];
            if grouped {
                layers[0]["group"] = json!(7);
                layers[0]["take"] = json!(1);
                layers[0]["active"] = json!(true);
                layers.push(json!({"track":0,"group":7,"take":2,"active":false,"notes":[{"id":2,"beat":4,"raw":3.2,"midi":64,"duration":0.5,"velocity":0.7}]}));
            }
            let doc = note_core::loop_format::sanitize(
                &json!({"version":2,"length":16,"quantize":[1,0],"layers":layers}),
                2,
            )
            .unwrap();
            h.host
                .loop_command(loop_model::Command::Load(doc.into(), String::new()))
                .unwrap();
            h.frame(vec![], egui::Modifiers::NONE, true);
            let before = h.host.snapshot().looper.unwrap();
            let start = region_drag_point(&h, 0);
            let ppb = h.geometry(1.0)["pixelsPerBeat"].as_f64().unwrap() as f32;
            h.pointer(start, Some(true), false);
            h.pointer(start - egui::vec2(4.0 * ppb, 0.0), None, false);
            h.frame(vec![], egui::Modifiers::NONE, true);
            let ghost_rect = Harness::rect(&h.layout()["regionNoteGhosts"][0]);
            // D2: the part reaches beat 0; played onsets no longer hold it back.
            let delta = -4.0;
            assert_eq!(
                h.app.instrument.note_editor.region_preview().unwrap().delta,
                delta
            );
            let ghosts = before
                .notes
                .iter()
                .filter_map(|n| h.app.instrument.note_editor.region_note_preview(n))
                .collect::<Vec<_>>();
            assert_eq!(ghosts.len(), 1);
            assert_eq!(ghosts[0].beat, 0.0);
            assert_eq!(h.host.snapshot().looper.unwrap().revision, before.revision);
            h.pointer(start - egui::vec2(4.0 * ppb, 0.0), Some(false), false);
            h.edits();
            let after = h.host.snapshot().looper.unwrap();
            let committed = after.notes.iter().find(|n| n.id == ghosts[0].id).unwrap();
            assert_eq!(ghosts[0].beat, committed.beat);
            assert_eq!(ghosts[0].raw, committed.raw);
            assert_eq!(ghosts[0].track, committed.track);
            assert_eq!(ghost_rect, Harness::rect(&h.geometry(1.0)["rect"]));
            assert_eq!(after.regions[0].start, 4.0 + delta);
            assert_eq!(after.regions[0].end, 8.0 + delta);
            assert!(after
                .document
                .as_ref()
                .as_ref()
                .unwrap()
                .layers
                .iter()
                .flat_map(|l| l.notes.iter())
                .all(|n| n.raw.is_none_or(|v| v >= 0.0)));
            assert!(note_core::loop_format::sanitize(&json!(&*after.document), 2).is_some());
            h.history(false);
            assert_eq!(
                json!(&*h.host.snapshot().looper.unwrap().document),
                json!(&*before.document)
            );
            h.history(true);
            assert_eq!(
                json!(&*h.host.snapshot().looper.unwrap().document),
                json!(&*after.document)
            );
        }
    }
}

#[test]
fn region_interiors_match_committed_geometry_on_other_tracks_and_repeats() {
    for size in [egui::vec2(1280.0, 800.0), egui::vec2(740.0, 640.0)] {
        for kind in 0..4 {
            let mut h = Harness::new();
            h.size = size;
            let repeat = kind >= 2;
            let wrapped = kind == 3;
            let mut layers = vec![
                json!({"track":0,"span":if repeat {[0,4]} else {[4,8]},"notes":[{"id":1,"beat":if repeat {0} else {4},"raw":if wrapped {3.9} else if repeat {0.13} else {3.8},"midi":if repeat {60} else {90},"duration":if wrapped {0.02} else {0.5},"velocity":0.7}]}),
            ];
            if kind == 1 {
                layers.push(json!({"track":1,"notes":[{"id":2,"beat":1,"midi":48,"duration":0.7,"velocity":0.6}]}));
            }
            let doc = note_core::loop_format::sanitize(&json!({"version":2,"length":if wrapped {4} else {16},"quantize":[1,0.25],"layers":layers}), 2).unwrap();
            h.host
                .loop_command(loop_model::Command::Load(doc.into(), String::new()))
                .unwrap();
            h.app.instrument.viewport.zoom_to(0.5, None, 0.0);
            h.frame(vec![], egui::Modifiers::NONE, true);
            let before = h.host.snapshot().looper.unwrap();
            let r = region_rect(&h, 0);
            let start = egui::pos2(
                if repeat {
                    r.right() - 8.0
                } else {
                    region_drag_point(&h, 0).x
                },
                r.top() + 7.0,
            );
            let ppb = h.geometry(1.0)["pixelsPerBeat"].as_f64().unwrap() as f32;
            let plot = Harness::rect(&h.layout()["plot"]);
            let end = if repeat {
                // Whole parts: the loop end lands on the grid.
                start + egui::vec2(ppb * if wrapped { 4.0 } else { 8.0 }, 0.0)
            } else {
                egui::pos2(
                    start.x,
                    plot.top() + h.app.instrument.viewport.lanes()[1].top as f32 + 32.0,
                )
            };
            assert!(plot.contains(end));
            h.pointer(start, Some(true), false);
            h.pointer(end, None, false);
            h.frame(vec![], egui::Modifiers::NONE, true);
            assert_eq!(h.host.snapshot().looper.unwrap().revision, before.revision);
            let projected = before
                .notes
                .iter()
                .flat_map(|n| h.app.instrument.note_editor.region_note_copies(n))
                .collect::<Vec<_>>();
            assert_eq!(
                projected.len(),
                if repeat {
                    if wrapped {
                        2
                    } else {
                        3
                    }
                } else {
                    1
                }
            );
            let mut painted = h.layout()["regionNoteGhosts"]
                .as_array()
                .unwrap()
                .iter()
                .map(Harness::rect)
                .collect::<Vec<_>>();
            assert_eq!(painted.len(), projected.len());
            assert!(painted.iter().all(|r| plot.contains(r.center())));
            h.pointer(end, Some(false), false);
            h.edits();
            let after = h.host.snapshot().looper.unwrap();
            assert!(after.revision > before.revision);
            if repeat {
                // A live loop: the part's own note, and its loop end. (This
                // window draws no repeats yet; the web timeline does.)
                assert_eq!(after.notes.iter().filter(|n| n.layer == 0).count(), 1);
                assert_eq!(
                    after.regions[0].loop_end,
                    Some(if wrapped { 8.0 } else { 12.0 })
                );
                h.history(false);
                continue;
            }
            let mut committed = after
                .notes
                .iter()
                .filter(|n| n.layer == 0)
                .map(|n| Harness::rect(&h.geometry(n.id.unwrap())["rect"]))
                .collect::<Vec<_>>();
            let sort = |a: &Rect, b: &Rect| {
                a.left()
                    .total_cmp(&b.left())
                    .then_with(|| a.top().total_cmp(&b.top()))
            };
            painted.sort_by(sort);
            committed.sort_by(sort);
            assert_eq!(painted, committed);
            assert_eq!(
                after.notes.iter().filter(|n| n.layer == 0).count(),
                projected.len()
            );
            assert!(note_core::loop_format::sanitize(&json!(&*after.document), 2).is_some());
            h.history(false);
            assert_eq!(
                json!(&*h.host.snapshot().looper.unwrap().document),
                json!(&*before.document)
            );
            h.history(true);
            assert_eq!(
                json!(&*h.host.snapshot().looper.unwrap().document),
                json!(&*after.document)
            );
        }
    }
}
#[test]
fn every_answer_to_a_note_drag_settles_the_editor() {
    // A commit the engine applies, refuses (the song changed under it) or
    // finds nothing to do for: each answer settles the editor, so the next
    // press is admitted and no preview stays frozen.
    for case in ["applied", "refused", "nothing"] {
        let mut h = Harness::new();
        let view = h.host.snapshot().looper.unwrap();
        let begin = |view: &LoopSnapshot| timeline_notes::Begin {
            point: [100.0, 100.0],
            scale: [100.0, 10.0],
            resize: false,
            context: timeline_notes::Context {
                revision: view.revision,
                length: view.state.beats,
                looping: view.state.r#loop,
                quantize: view.quantize,
                bar: 4.0,
            },
        };
        let editor = &mut h.app.instrument.note_editor;
        editor.synchronize(&view.notes, view.revision);
        assert!(
            editor.press(&view.notes, 1.0, begin(&view), false),
            "{case}"
        );
        editor.motion([150.0, 100.0], false);
        let mut commit = editor.finish().unwrap();
        assert!(editor.press(&view.notes, 1.0, begin(&view), false) == false);
        match case {
            "refused" => {
                h.host
                    .loop_command(loop_model::Command::Quantize(0.0, 0.25))
                    .unwrap();
            }
            "nothing" => {
                for edit in &mut commit.edits {
                    edit.id = Some(999.0);
                }
            }
            _ => {}
        }
        h.app.submit_editor_action(
            commit.revision,
            timeline_notes::NoteAction::Edit(commit.edits),
            h.time,
        );
        assert_eq!(h.edits(), usize::from(case != "refused"), "{case}");
        assert!(h.app.instrument.note_command.is_none(), "{case}");
        let now = h.host.snapshot().looper.unwrap();
        let editor = &mut h.app.instrument.note_editor;
        assert!(
            editor.preview(&now.notes[0]).beat == now.notes[0].beat,
            "{case}"
        );
        assert!(
            editor.press(&now.notes, 1.0, begin(&now), false),
            "{case}: the next press is admitted"
        );
    }
}
#[test]
fn changing_a_track_instrument_opens_sound_in_place_of_the_open_panel() {
    for open in [Panel::Mixer, Panel::Tempo] {
        let mut h = Harness::new();
        h.app.instrument.panel = open;
        h.frame(vec![], egui::Modifiers::NONE, true);
        h.frame(vec![], egui::Modifiers::NONE, true);
        let arm = Harness::rect(&h.layout()["arm"][0]);
        // "Change Track 1 instrument" sits under the arm cap.
        h.click(arm.translate(egui::vec2(0.0, 44.0)).center());
        assert_eq!(h.app.instrument.panel, Panel::Sound, "{open:?}");
        assert!(!h.app.instrument.mixer_open() && !h.app.instrument.play_open());
    }
}
#[test]
fn an_edit_whose_revision_never_arrives_lets_go_of_the_editor() {
    let mut h = Harness::new();
    let (reply, receiver) = mpsc::sync_channel(1);
    reply
        .send(Ok(note_native_audio::control::NoteActionResult {
            accepted: true,
            refusal: None,
            revision: u64::MAX,
            selection: None,
            region: None,
            clipboard: None,
        }))
        .unwrap();
    assert!(h.app.instrument.note_editor.submit(h.host.snapshot().looper.unwrap().revision));
    h.app.instrument.note_command = Some(PendingCommand {
        receiver,
        result: None,
        sent: h.time,
    });
    h.frame(vec![], egui::Modifiers::NONE, true);
    assert!(h.app.instrument.note_editor.committing(), "still waiting");
    for _ in 0..((COMMIT_WAIT / 0.02) as usize + 2) {
        h.frame(vec![], egui::Modifiers::NONE, true);
    }
    assert!(!h.app.instrument.note_editor.committing());
    assert!(h.app.instrument.note_command.is_none());
    assert!(h
        .app
        .instrument
        .note_message
        .as_ref()
        .is_some_and(|(m, _)| m.contains("still updating")));
}
