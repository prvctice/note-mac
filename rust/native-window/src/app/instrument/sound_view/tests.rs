use super::*;
use std::sync::{mpsc::Receiver, Arc, Mutex};

struct Rig {
    app: App,
    ctx: egui::Context,
    host: Host,
    _renderer: note_native_audio::render::Renderer,
    receiver: crate::session::Inbox,
    sent: Vec<Command>,
    size: egui::Vec2,
    time: f64,
}
impl Rig {
    fn new(w: f32, h: f32) -> Self {
        let (renderer, port) = note_native_audio::render::Renderer::new(48000).unwrap();
        let mut host = Host::interactive(port, 48000, None).unwrap();
        host.select_instrument(Instrument::Rhodes).unwrap();
        let (handle, receiver) = crate::session::Handle::for_test(128);
        let ctx = egui::Context::default();
        ctx.global_style_mut(|s| s.spacing.item_spacing = egui::vec2(14.0, 14.0));
        let mut app = App::with_handle(
            handle,
            None,
            false,
            Arc::new(Mutex::new(Evidence::default())),
        );
        app.configure_desktop(&ctx, true, false);
        app.instrument.panel = Panel::Sound;
        let mut rig = Self {
            app,
            ctx,
            host,
            _renderer: renderer,
            receiver,
            sent: vec![],
            size: egui::vec2(w, h),
            time: 0.0,
        };
        for _ in 0..4 {
            rig.frame(vec![], egui::Modifiers::NONE, true);
        }
        rig
    }
    fn frame(&mut self, mut events: Vec<egui::Event>, modifiers: egui::Modifiers, focused: bool) {
        self.time += 0.02;
        events.insert(0, egui::Event::ModifiersChanged(modifiers));
        let status = Status {
            audio: Some(self.host.snapshot()),
            ..Default::default()
        };
        self.ctx
            .run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
                    time: Some(self.time),
                    events,
                    focused,
                    ..Default::default()
                },
                |ui| self.app.instrument_ui(ui, &status, true),
            )
            .textures_delta
            .clear();
        for command in self.receiver.try_iter() {
            if let Command::SetSound(s, _) = command {
                self.host.set_sound(s).unwrap();
            }
            self.sent.push(command);
        }
    }
    fn pointer(&mut self, p: Pos2, pressed: Option<bool>, shift: bool) {
        let modifiers = egui::Modifiers {
            shift,
            ..Default::default()
        };
        let mut events = vec![egui::Event::PointerMoved(p)];
        if let Some(pressed) = pressed {
            events.push(egui::Event::PointerButton {
                pos: p,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers,
            });
        }
        self.frame(events, modifiers, true);
    }
    fn key(&mut self, key: Key) {
        for pressed in [true, false] {
            self.frame(
                vec![egui::Event::Key {
                    key,
                    physical_key: Some(key),
                    pressed,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }],
                egui::Modifiers::NONE,
                true,
            );
        }
    }
    fn click(&mut self, p: Pos2) {
        self.pointer(p, Some(true), false);
        self.pointer(p, Some(false), false);
        self.frame(vec![], egui::Modifiers::NONE, true);
    }
    fn reveal(&mut self, mut rect: impl FnMut(&Self) -> Rect) {
        for _ in 0..40 {
            let target = rect(self);
            let viewport = self.app.sound_viewport.unwrap();
            if viewport.contains_rect(target) {
                return;
            }
            let dy = if target.bottom() > viewport.bottom() {
                viewport.bottom() - target.bottom() - 4.0
            } else {
                viewport.top() - target.top() + 4.0
            };
            self.frame(
                vec![
                    egui::Event::PointerMoved(viewport.center()),
                    egui::Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Point,
                        phase: egui::TouchPhase::Move,
                        source: egui::MouseWheelSource::Wheel,
                        delta: egui::vec2(0.0, dy),
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                egui::Modifiers::NONE,
                true,
            );
            for _ in 0..12 {
                self.frame(vec![], egui::Modifiers::NONE, true);
            }
        }
        panic!(
            "Control never became reachable: {:?} / {:?}",
            rect(self),
            self.app.sound_viewport
        );
    }
    fn edit(&mut self, field: Field, text: &str) {
        self.begin_edit(field, text);
        self.key(Key::Enter);
    }
    fn begin_edit(&mut self, field: Field, text: &str) {
        self.reveal(|r| r.app.instrument.sound_view.values[field as usize].unwrap());
        self.click(
            self.app.instrument.sound_view.values[field as usize]
                .unwrap()
                .center(),
        );
        self.frame(
            vec![egui::Event::Text(text.into())],
            egui::Modifiers::NONE,
            true,
        );
    }
}
#[test]
fn panel_and_instrument_columns_match_the_retained_original_reference() {
    let r = Rig::new(1440.0, 900.0);
    let [content, viewport] = r.app.instrument.sound_view.scroll_size.unwrap();
    assert!(
        content <= viewport + 1.0,
        "The original desktop panel needs no scrollbar: {content} / {viewport}"
    );
    assert_eq!(
        r.app.instrument.sound_view.panel_rect.unwrap(),
        Rect::from_min_size(egui::pos2(26.0, 288.0), egui::vec2(720.0, 410.0))
    );
    for (index, record) in note_core::instrument_catalog::CATALOG.iter().enumerate() {
        let instrument = Instrument::from_id(record.id).unwrap();
        let rect = r.app.instrument_rects[instrument.code() as usize].unwrap();
        assert_eq!(
            rect.min,
            egui::pos2(
                62.0 + (index / 5) as f32 * 132.0,
                368.0 + (index % 5) as f32 * 44.0
            )
        );
        assert_eq!(rect.height(), 44.0);
        assert!(r.app.instrument_visible[instrument.code() as usize]);
    }
    for field in [Field::Release, Field::Tone, Field::Reverb] {
        let size = r.app.instrument.sound_view.dials[field as usize]
            .unwrap()
            .size();
        assert!((size.x - 52.0).abs() < 0.001 && (size.y - 52.0).abs() < 0.001);
    }
}
#[test]
fn all_original_instrument_choices_remain_reachable_through_the_short_panel_scroll() {
    for (w, h) in [(1280.0, 800.0), (740.0, 640.0)] {
        let mut r = Rig::new(w, h);
        r.app.instrument.tracks_open = true;
        r.frame(vec![], egui::Modifiers::NONE, true);
        for record in note_core::instrument_catalog::CATALOG {
            let instrument = Instrument::from_id(record.id).unwrap();
            let index = instrument.code() as usize;
            r.reveal(|r| r.app.instrument_rects[index].unwrap());
            let rect = r.app.instrument_rects[index].unwrap();
            r.sent.clear();
            r.click(rect.center());
            assert!(
                r.sent
                    .iter()
                    .any(|c| matches!(c,Command::SelectInstrument(note_native_audio::control::Choice::Builtin(i)) if *i==instrument)),
                "{w}x{h}: {}",
                record.name
            );
        }
    }
}
#[test]
fn the_original_sound_door_toggles_after_using_the_editor_with_tracks_open() {
    let mut r = Rig::new(1280.0, 800.0);
    r.app.instrument.tracks_open = true;
    r.frame(vec![], egui::Modifiers::NONE, true);
    for _ in 0..3 {
        assert!(r.app.instrument.sound_open());
        let dial = r.app.release_rect.unwrap().center();
        r.pointer(dial, Some(true), false);
        r.pointer(dial - egui::vec2(0.0, 24.0), Some(false), false);
        let door = r.app.sound_panel_rect.unwrap().center();
        r.click(door);
        assert!(!r.app.instrument.sound_open());
        r.click(door);
        assert!(r.app.instrument.sound_open());
    }
}
#[test]
fn typing_on_the_first_frame_after_a_value_click_reaches_the_editor() {
    let mut r = Rig::new(1440.0, 900.0);
    let point = r.app.instrument.sound_view.values[Field::Reverb as usize]
        .unwrap()
        .center();
    r.pointer(point, Some(true), false);
    r.pointer(point, Some(false), false);
    r.frame(
        vec![egui::Event::Text("42%".into())],
        egui::Modifiers::NONE,
        true,
    );
    r.key(Key::Enter);
    assert!((r.host.snapshot().sound.reverb - 0.42).abs() < 1e-9);
}
#[test]
fn typed_sound_values_keep_the_original_display_units_and_reject_invalid_entries() {
    let mut r = Rig::new(1440.0, 900.0);
    r.edit(Field::Release, "500ms");
    assert!((r.host.snapshot().sound.release - 0.8).abs() < 1e-9);
    r.edit(Field::Tone, "125%");
    assert!((r.host.snapshot().sound.brightness - 10600.0 / 8500.0).abs() < 1e-9);
    r.edit(Field::Reverb, "42%");
    assert!((r.host.snapshot().sound.reverb - 0.42).abs() < 1e-9);
    // The Level reads decibels (its travel is even in them); a percent is
    // still read as one of the gain, to the control's half-decibel step.
    r.edit(Field::Level, "-6");
    assert!((r.host.snapshot().sound.volume - 10f64.powf(-6.0 / 20.0)).abs() < 1e-9);
    r.edit(Field::Level, "\u{2212}12 dB");
    assert!((r.host.snapshot().sound.volume - 10f64.powf(-12.0 / 20.0)).abs() < 1e-9);
    r.edit(Field::Level, "65%");
    assert!((r.host.snapshot().sound.volume - 10f64.powf(-3.5 / 20.0)).abs() < 1e-9);
    r.edit(Field::Level, "off");
    assert_eq!(r.host.snapshot().sound.volume, 0.0);
    // A saved gain keeps its loudness: 0.71 reads -3 dB, three quarters
    // of the way up less a little, where the control puts -3 dB.
    let mut saved = r.host.snapshot().sound;
    saved.volume = 0.71;
    assert_eq!(Field::Level.display(saved, Instrument::Glass), "\u{2212}3 dB");
    assert!((Field::Level.read(saved) - (1.0 - 20.0 * 0.71f64.log10() / -40.0)).abs() < 1e-12);
    r.edit(Field::Level, "0");
    assert_eq!(r.host.snapshot().sound.volume, 1.0);
    r.edit(Field::Release, "not a value");
    assert!(r
        .app
        .instrument
        .sound_view
        .entry
        .as_ref()
        .is_some_and(|e| e.invalid));
    assert!((r.host.snapshot().sound.release - 0.8).abs() < 1e-9);
    r.key(Key::Escape);
    assert!(r.app.instrument.sound_open() && r.app.instrument.sound_view.entry.is_none());
    r.key(Key::Escape);
    assert!(!r.app.instrument.sound_open());
}
#[test]
fn knob_drag_fine_adjustment_keys_and_focus_loss_use_the_existing_sound_command() {
    let mut deltas = vec![];
    for shift in [false, true] {
        let mut r = Rig::new(1440.0, 900.0);
        let before = r.host.snapshot().sound.release;
        let p = r.app.release_rect.unwrap().center();
        r.pointer(p, Some(true), shift);
        r.pointer(p - egui::vec2(0.0, 32.0), None, shift);
        r.pointer(p - egui::vec2(0.0, 32.0), Some(false), shift);
        deltas.push(r.host.snapshot().sound.release - before);
        assert!(r.app.instrument.sound_view.drag.is_none());
        let previous = r.host.snapshot().sound.release;
        r.key(Key::ArrowDown);
        assert!(r.host.snapshot().sound.release < previous);
        r.pointer(p, Some(true), false);
        r.frame(vec![], egui::Modifiers::NONE, false);
        assert!(r.app.instrument.sound_view.drag.is_none());
    }
    assert!(deltas[0] > deltas[1] * 8.0 && deltas[1] > 0.0);
}

#[test]
fn escape_cancels_a_valid_pending_value_and_returns_panel_focus_to_its_opener() {
    let mut r = Rig::new(1440.0, 900.0);
    let before = r.host.snapshot().sound;
    r.begin_edit(Field::Reverb, "11%");
    r.key(Key::Escape);
    assert_eq!(r.host.snapshot().sound, before);
    assert!(r.app.instrument.sound_open() && r.app.instrument.sound_view.entry.is_none());
    r.key(Key::Escape);
    assert!(!r.app.instrument.sound_open());
    assert_eq!(r.ctx.memory(|m| m.focused()), r.app.instrument.sound_opener);
}

#[test]
fn leaving_a_value_commits_before_closing_or_selecting_another_instrument() {
    let mut r = Rig::new(1440.0, 900.0);
    r.begin_edit(Field::Reverb, "11%");
    r.sent.clear();
    r.click(
        r.app.instrument_rects[Instrument::Piano.code() as usize]
            .unwrap()
            .center(),
    );
    let setting = r
        .sent
        .iter()
        .position(|c| matches!(c,Command::SetSound(s, _)if(s.reverb-0.11).abs()<1e-9))
        .expect("Commit the previous instrument's edit");
    let select = r
        .sent
        .iter()
        .position(|c| {
            matches!(
                c,
                Command::SelectInstrument(note_native_audio::control::Choice::Builtin(
                    Instrument::Piano
                ))
            )
        })
        .unwrap();
    assert!(setting < select);
    r.begin_edit(Field::Reverb, "22%");
    r.click(egui::pos2(1000.0, 100.0));
    assert!(!r.app.instrument.sound_open());
    assert!((r.host.snapshot().sound.reverb - 0.22).abs() < 1e-9);
}
