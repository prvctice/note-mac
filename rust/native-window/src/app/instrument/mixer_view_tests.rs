use super::*;
use std::sync::mpsc::Receiver;
struct Rig {
    ctx: egui::Context,
    view: MixerView,
    host: Host,
    handle: Handle,
    receiver: crate::session::Inbox,
    width: f32,
    height: f32,
    frame: u64,
}
impl Rig {
    fn new(width: f32, height: f32) -> Self {
        let (_renderer, port) = note_native_audio::render::Renderer::new(48000).unwrap();
        let ctx = egui::Context::default();
        configure_style(&ctx);
        let (handle, receiver) = Handle::for_test(128);
        let mut r = Self {
            ctx,
            view: Default::default(),
            host: Host::interactive(port, 48000, None).unwrap(),
            handle,
            receiver,
            width,
            height,
            frame: 0,
        };
        for _ in 0..4 {
            r.draw(vec![], egui::Modifiers::NONE);
        }
        r
    }
    fn draw(&mut self, events: Vec<egui::Event>, _modifiers: egui::Modifiers) {
        self.frame += 1;
        let status = Status {
            audio: Some(self.host.snapshot()),
            ..Default::default()
        };
        let scene = Rect::from_min_size(Pos2::ZERO, egui::vec2(self.width, self.height - 60.0));
        self.ctx
            .run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        Pos2::ZERO,
                        egui::vec2(self.width, self.height),
                    )),
                    time: Some(self.frame as f64 / 60.0),
                    events,
                    ..Default::default()
                },
                |ui| {
                    self.view.panel(ui, scene, &status, &self.handle, true);
                },
            )
            .textures_delta
            .clear();
        for command in self.receiver.try_iter() {
            match command {
                Command::SetMixer {
                    strip, key, value, ..
                } => self.host.set_mixer(strip, key, value).unwrap(),
                Command::ResetMixer(strip) => self.host.reset_mixer(strip).unwrap(),
                Command::SetMetering(on) => self.host.set_metering(on),
                _ => panic!("unexpected mixer command: {command:?}"),
            }
        }
    }
    fn point(&mut self, p: Pos2, pressed: bool) {
        self.draw(
            vec![
                egui::Event::PointerMoved(p),
                egui::Event::PointerButton {
                    pos: p,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            egui::Modifiers::NONE,
        );
    }
    fn key(&mut self, key: egui::Key) {
        for pressed in [true, false] {
            self.draw(
                vec![egui::Event::Key {
                    key,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }],
                egui::Modifiers::NONE,
            );
        }
    }
    fn value(&self, strip: usize, key: MixKey) -> f64 {
        self.host.snapshot().mixer.strips()[strip]
            .value(key)
            .unwrap()
    }
}
#[test]
fn fader_widgets_preserve_cap_grab_cancel_keyboard_wheel_and_reset() {
    for (w, h) in [(1280.0, 800.0), (740.0, 640.0)] {
        let mut r = Rig::new(w, h);
        assert!(
            r.view
                .viewport
                .unwrap()
                .contains_rect(r.view.resets[0].unwrap()),
            "normal mixer height must show Reset and the level readout"
        );
        let rect = r.view.controls[0][MixKey::Level as usize].unwrap();
        assert!(r.view.viewport.unwrap().contains_rect(rect));
        let cap = egui::pos2(
            rect.left() + 16.0,
            rect.bottom() - 6.0 - 0.75 * (rect.height() - 12.0),
        );
        r.point(cap, true);
        assert_eq!(r.value(0, MixKey::Level), 0.0);
        r.draw(
            vec![egui::Event::PointerMoved(cap - egui::vec2(0.0, 30.0))],
            egui::Modifiers::NONE,
        );
        assert_eq!(r.value(0, MixKey::Level), 3.5);
        r.key(egui::Key::Escape);
        assert_eq!(r.value(0, MixKey::Level), 0.0);
        assert!(!r.view.faders[0].dragging());
        r.point(cap, false);
        r.key(egui::Key::End);
        assert_eq!(r.value(0, MixKey::Level), -60.0);
        r.key(egui::Key::Home);
        assert_eq!(r.value(0, MixKey::Level), 6.0);
        r.key(egui::Key::Num0);
        assert_eq!(r.value(0, MixKey::Level), 0.0);
        r.draw(
            vec![
                egui::Event::PointerMoved(cap),
                egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    phase: egui::TouchPhase::Move,
                    source: egui::MouseWheelSource::Wheel,
                    delta: egui::vec2(0.0, 40.0),
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            egui::Modifiers::NONE,
        );
        assert_eq!(r.value(0, MixKey::Level), 0.8);
        for _ in 0..24 {
            let viewport = r.view.viewport.unwrap();
            let reset = r.view.resets[0].unwrap();
            if viewport.contains_rect(reset) {
                break;
            }
            let delta = viewport.bottom() - reset.bottom() - 16.0;
            r.draw(
                vec![
                    egui::Event::PointerMoved(egui::pos2(
                        viewport.left() + 56.0,
                        viewport.center().y,
                    )),
                    egui::Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Point,
                        phase: egui::TouchPhase::Move,
                        source: egui::MouseWheelSource::Wheel,
                        delta: egui::vec2(0.0, delta),
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                egui::Modifiers::NONE,
            );
            for _ in 0..8 {
                r.draw(vec![], egui::Modifiers::NONE);
            }
        }
        assert!(r
            .view
            .viewport
            .unwrap()
            .contains_rect(r.view.resets[0].unwrap()));
        let reset = r.view.resets[0].unwrap().center();
        r.point(reset, true);
        r.point(reset, false);
        assert_eq!(r.value(0, MixKey::Level), 0.0);
        assert!(r.view.controls[MASTER][MixKey::Pan as usize].is_none());
    }
}
#[test]
fn knobs_and_typed_pan_write_the_same_saved_mixer_values() {
    let mut r = Rig::new(1280.0, 800.0);
    let dial = r.view.controls[1][MixKey::High as usize].unwrap();
    let point = dial.center();
    r.point(point, true);
    r.draw(
        vec![egui::Event::PointerMoved(point + egui::vec2(40.0, 0.0))],
        egui::Modifiers::NONE,
    );
    r.point(point + egui::vec2(40.0, 0.0), false);
    assert_eq!(r.value(1, MixKey::High), 6.0);
    let pan = r.view.controls[1][MixKey::Pan as usize].unwrap();
    let value = egui::pos2(pan.center().x, pan.bottom() + 22.0);
    r.point(value, true);
    r.point(value, false);
    r.draw(vec![], egui::Modifiers::NONE);
    assert!(r.view.entry.is_some());
    r.draw(vec![egui::Event::Text("L35".into())], egui::Modifiers::NONE);
    r.key(egui::Key::Enter);
    assert!((r.value(1, MixKey::Pan) + 0.35).abs() < 1e-12);
    assert!(r.view.entry.is_none());
    let saved = r
        .host
        .music_settings()
        .merge(json!({"mixer":{"track9":{"level":-3},"track1":{"future":"keep"}}}))
        .unwrap();
    assert_eq!(saved["mixer"]["track9"]["level"], -3);
    assert_eq!(saved["mixer"]["track1"]["future"], "keep");
    assert_eq!(saved["mixer"]["track1"]["high"], 6.0);
}

#[test]
fn rail_mixer_button_opens_the_real_panel_without_toggling_tracks() {
    let (_renderer, port) = note_native_audio::render::Renderer::new(48000).unwrap();
    let host = Host::interactive(port, 48000, None).unwrap();
    let ctx = egui::Context::default();
    let (handle, _receiver) = Handle::for_test(128);
    let evidence = Arc::new(Mutex::new(Evidence::default()));
    let mut app = App::with_handle(handle, None, false, evidence.clone());
    app.configure_desktop(&ctx, true, false);
    let status = Status {
        audio: Some(host.snapshot()),
        ..Default::default()
    };
    let draw = |app: &mut App, events| {
        ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1280.0, 800.0))),
                events,
                ..Default::default()
            },
            |ui| app.instrument_ui(ui, &status, true),
        )
        .textures_delta
        .clear();
    };
    for _ in 0..4 {
        draw(&mut app, vec![]);
    }
    let r = evidence.lock().unwrap().layout["mixerToggle"].clone();
    let point = egui::pos2(
        r["x"].as_f64().unwrap() as f32 + 22.0,
        r["y"].as_f64().unwrap() as f32 + 22.0,
    );
    for pressed in [true, false] {
        draw(
            &mut app,
            vec![
                egui::Event::PointerMoved(point),
                egui::Event::PointerButton {
                    pos: point,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
    }
    assert!(app.instrument.mixer_open());
    assert!(!app.instrument.tracks_open);
    assert!(!app.instrument.sound_open());
    assert_eq!(evidence.lock().unwrap().layout["mixerOpen"], true);
}

#[test]
fn invalid_entry_stays_editable_on_enter_and_escape_keeps_the_previous_value() {
    let mut r = Rig::new(1280.0, 800.0);
    let dial = r.view.controls[0][MixKey::High as usize].unwrap();
    let readout = egui::pos2(dial.center().x, dial.bottom() + 22.0);
    r.point(readout, true);
    r.point(readout, false);
    r.draw(vec![], egui::Modifiers::NONE);
    assert!(r.view.entry.is_some());
    r.draw(
        vec![egui::Event::Text("not a number".into())],
        egui::Modifiers::NONE,
    );
    r.key(egui::Key::Enter);
    assert!(r.view.entry.as_ref().is_some_and(|entry| entry.error));
    assert_eq!(r.value(0, MixKey::High), 0.0);
    r.key(egui::Key::Escape);
    assert!(r.view.entry.is_none());
    assert_eq!(r.value(0, MixKey::High), 0.0);
}

#[test]
fn meter_subscription_is_bounded_and_hidden_meters_ignore_late_readings() {
    let (handle, receiver) = Handle::for_test(8);
    let mut view = MixerView::default();
    view.follow(true, &handle);
    view.follow(true, &handle);
    assert!(matches!(
        receiver.try_recv().unwrap(),
        Command::SetMetering(true)
    ));
    assert!(receiver.try_recv().is_err());
    let frame = MeterFrame {
        frame: 2048,
        strips: [Reading {
            peak: -6.0,
            rms: -12.0,
        }; STRIPS],
        drums: Reading::default(),
        spectrum: None,
        output_reduction_db: 0.0,
        rack_reductions_db: Default::default(),
    };
    view.readings(frame);
    view.readings(frame);
    assert_eq!(view.meter_reads, 1);
    assert_eq!(view.meters, frame.strips);
    assert_eq!(gesture::meter_position(f64::NEG_INFINITY), 0.0);
    assert_eq!(gesture::meter_position(f64::INFINITY), 0.0);
    assert_eq!(gesture::meter_position(0.0), 0.75);
    view.follow(false, &handle);
    view.readings(MeterFrame {
        frame: 4096,
        ..frame
    });
    assert!(matches!(
        receiver.try_recv().unwrap(),
        Command::SetMetering(false)
    ));
    assert_eq!(view.meter_frame, None);
    assert_eq!(view.meters, [Reading::default(); STRIPS]);
}
