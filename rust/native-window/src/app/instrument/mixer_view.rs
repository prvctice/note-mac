//! Native paint/input adapter for the shared mixer store and gesture model.
use super::*;
use crate::session::Handle;
use note_core::{
    mixer::{Key as MixKey, MixerState, Patch, Shape},
    mixer_controls as gesture,
};
/// Every strip the engine mixes: each track's, then the master.
const STRIPS: usize = note_core::config::TRACK_COUNT + 1;
const MASTER: usize = note_core::config::TRACK_COUNT;
/// The strips this diagnostic panel shows: the first two tracks (the ones
/// every song had) and the master.
const SHOWN: [usize; 3] = [0, 1, MASTER];
#[derive(Clone, Copy)]
struct KnobDrag {
    strip: usize,
    key: MixKey,
    point: Pos2,
    raw: f64,
}
struct Entry {
    strip: usize,
    key: MixKey,
    text: String,
    focus: bool,
    error: bool,
}
pub(super) struct MixerView {
    values: MixerState,
    initialized: bool,
    restored: Option<u64>,
    faders: [gesture::Fader; STRIPS],
    drag: Option<KnobDrag>,
    entry: Option<Entry>,
    controls: [[Option<Rect>; 5]; STRIPS],
    resets: [Option<Rect>; STRIPS],
    viewport: Option<Rect>,
    metering: bool,
    meter_frame: Option<u64>,
    meters: [Reading; STRIPS],
    meter_max_peak: [f64; STRIPS],
    meter_reads: u64,
}
use note_native_audio::{meter::Reading, render::MeterFrame};
impl Default for MixerView {
    fn default() -> Self {
        Self {
            values: MixerState::new(Shape::new(note_core::config::TRACK_COUNT as u32)),
            initialized: false,
            restored: None,
            faders: [gesture::Fader::default(); STRIPS],
            drag: None,
            entry: None,
            controls: [[None; 5]; STRIPS],
            resets: [None; STRIPS],
            viewport: None,
            metering: false,
            meter_frame: None,
            meters: [Reading::default(); STRIPS],
            meter_max_peak: [f64::NEG_INFINITY; STRIPS],
            meter_reads: 0,
        }
    }
}
impl MixerView {
    fn commit(&mut self, strip: usize, key: MixKey, value: f64, handle: &Handle) {
        let mut next = self.values.strips()[strip];
        let before = next;
        next.apply(key, Some(value));
        if next != before {
            self.values
                .set(&self.values.shape().name(strip as u32), &Patch::from(next))
                .expect("known mixer strip");
            handle.send(Command::SetMixer {
                strip,
                key,
                value: next.value(key).unwrap(),
                gesture: None,
            });
        }
    }
    pub(super) fn layout(&self) -> Value {
        let rect = |r: Rect| json!({"x":r.min.x,"y":r.min.y,"width":r.width(),"height":r.height()});
        json!({"controls":self.controls.map(|r|r.map(|r|r.map(rect))),"resets":self.resets.map(|r|r.map(rect)),"viewport":self.viewport.map(rect),"values":self.values.merge_json(json!({})),"metering":self.metering,"meterFrame":self.meter_frame,"meters":self.meters.map(|r|[r.peak,r.rms]),"meterMaxPeak":self.meter_max_peak,"meterReads":self.meter_reads})
    }
    pub(super) fn follow(&mut self, on: bool, handle: &Handle) {
        if self.metering != on {
            self.metering = on;
            self.meter_frame = None;
            self.meters = [Reading::default(); STRIPS];
            handle.send(Command::SetMetering(on));
        }
    }
    fn readings(&mut self, frame: MeterFrame) {
        if self.metering && self.meter_frame != Some(frame.frame) {
            self.meter_frame = Some(frame.frame);
            self.meters = frame.strips;
            self.meter_reads += 1;
            for (peak, r) in self.meter_max_peak.iter_mut().zip(frame.strips) {
                *peak = peak.max(r.peak);
            }
        }
    }
    pub(super) fn panel(
        &mut self,
        ui: &mut egui::Ui,
        scene: Rect,
        status: &Status,
        handle: &Handle,
        enabled: bool,
    ) -> bool {
        if let Some(audio) = &status.audio {
            if let Some(frame) = audio.mixer_meters {
                self.readings(frame);
            }
            if !self.initialized || self.restored != audio.settings_restored_at {
                self.values = audio.mixer.clone();
                self.initialized = true;
                self.restored = audio.settings_restored_at;
                for i in 0..STRIPS {
                    self.faders[i].sync(self.values.strips()[i].level);
                }
            }
        }
        let height = (scene.height() - 24.0).clamp(80.0, 460.0);
        let rect = Rect::from_min_size(
            egui::pos2(
                scene.left() + 12.0,
                (scene.bottom() - height - 12.0).max(scene.top() + 12.0),
            ),
            egui::vec2(scene.width().min(780.0) - 24.0, height),
        );
        let mut close = false;
        egui::Area::new(egui::Id::unique("note-mixer-panel"))
            .fixed_pos(rect.min)
            .default_size(rect.size())
            .show(ui.ctx(), |ui| {
                ui.set_max_height(height);
                egui::Frame::new()
                    .fill(CASING)
                    .corner_radius(28.0)
                    .inner_margin(24.0)
                    .show(ui, |ui| {
                        ui.set_width(rect.width() - 48.0);
                        egui::ScrollArea::vertical()
                            .id_salt("mixer-body")
                            .max_height((height - 48.0).max(32.0))
                            .show(ui, |ui| {
                                self.viewport = Some(ui.clip_rect());
                                ui.horizontal(|ui| {
                                    ui.label(egui::RichText::new("Mixer").size(28.0));
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            let back = ui
                                                .add_sized(
                                                    [44.0, 44.0],
                                                    egui::Button::new("×").frame(false),
                                                )
                                                .on_hover_text("Back to playing");
                                            back.widget_info(|| {
                                                egui::WidgetInfo::labeled(
                                                    egui::Role::Button,
                                                    true,
                                                    "Close mixer",
                                                )
                                            });
                                            close = back.clicked();
                                        },
                                    );
                                });
                                ui.add_space(12.0);
                                let width =
                                    (ui.available_width() - 24.0) / SHOWN.len() as f32;
                                let (body, _) = ui.allocate_exact_size(
                                    egui::vec2(ui.available_width(), 324.0),
                                    egui::Sense::hover(),
                                );
                                let mut body_ui =
                                    ui.new_child(egui::UiBuilder::new().max_rect(body));
                                let ui = &mut body_ui;
                                for (shown, strip) in SHOWN.into_iter().enumerate() {
                                    let x = body.left() + shown as f32 * (width + 12.0);
                                    let column = Rect::from_min_size(
                                        egui::pos2(x, body.top()),
                                        egui::vec2(width, 324.0),
                                    );
                                    if shown != 0 {
                                        ui.painter().line_segment(
                                            [
                                                column.left_top() - egui::vec2(6.0, 0.0),
                                                column.left_bottom() - egui::vec2(6.0, 0.0),
                                            ],
                                            Stroke::new(1.0, Color32::from_gray(65)),
                                        );
                                    }
                                    let ink = [SOUND, TIME, TEXT][shown];
                                    let name = if strip == MASTER {
                                        "Master".into()
                                    } else {
                                        format!("Track {}", strip + 1)
                                    };
                                    ui.painter().rect_filled(
                                        Rect::from_min_size(
                                            column.min + egui::vec2(0.0, 8.0),
                                            egui::vec2(8.0, 8.0),
                                        ),
                                        2.0,
                                        ink,
                                    );
                                    ui.painter().text(
                                        column.min + egui::vec2(16.0, 0.0),
                                        Align2::LEFT_TOP,
                                        &name,
                                        FontId::proportional(16.0),
                                        TEXT,
                                    );
                                    let sound = if strip == MASTER {
                                        "All sound"
                                    } else {
                                        status
                                            .audio
                                            .as_ref()
                                            .and_then(|a| a.looper.as_ref())
                                            .and_then(|l| l.instruments.get(strip))
                                            .copied()
                                            .flatten()
                                            .or_else(|| status.audio.as_ref().map(|a| a.instrument))
                                            .map(Host::instrument_name)
                                            .unwrap_or("Glass")
                                    };
                                    ui.painter().text(
                                        column.min + egui::vec2(16.0, 23.0),
                                        Align2::LEFT_TOP,
                                        sound,
                                        FontId::proportional(13.0),
                                        MUTED,
                                    );
                                    let knob_width = ((width - 60.0) / 2.0).max(44.0);
                                    for (n, key, label) in [
                                        (0, MixKey::High, "High"),
                                        (1, MixKey::Mid, "Mid"),
                                        (2, MixKey::Low, "Low"),
                                        (3, MixKey::Pan, "Pan"),
                                    ] {
                                        if strip == MASTER && key == MixKey::Pan {
                                            continue;
                                        }
                                        let at = column.min
                                            + egui::vec2(
                                                (n % 2) as f32 * knob_width,
                                                50.0 + (n / 2) as f32 * 108.0,
                                            );
                                        self.knob(
                                            ui,
                                            Rect::from_min_size(at, egui::vec2(knob_width, 100.0)),
                                            strip,
                                            key,
                                            label,
                                            &name,
                                            ink,
                                            handle,
                                            enabled,
                                        );
                                    }
                                    let fader = Rect::from_min_size(
                                        egui::pos2(column.right() - 48.0, column.top() + 50.0),
                                        egui::vec2(44.0, 216.0),
                                    );
                                    self.fader(ui, fader, strip, &name, ink, handle, enabled);
                                    self.readout(
                                        ui,
                                        Rect::from_min_size(
                                            egui::pos2(column.right() - 60.0, column.top() + 272.0),
                                            egui::vec2(60.0, 44.0),
                                        ),
                                        strip,
                                        MixKey::Level,
                                        &name,
                                        handle,
                                        enabled,
                                    );
                                    let reset = Rect::from_min_size(
                                        egui::pos2(x, column.top() + 272.0),
                                        egui::vec2(76.0, 44.0),
                                    );
                                    self.resets[strip] = Some(reset);
                                    let reset = ui
                                        .add_enabled_ui(enabled, |ui| {
                                            ui.put(reset, egui::Button::new("Reset").frame(false))
                                        })
                                        .inner
                                        .on_hover_text(format!("Reset {name}"));
                                    reset.widget_info(|| {
                                        egui::WidgetInfo::labeled(
                                            egui::Role::Button,
                                            enabled,
                                            format!("Reset {name}"),
                                        )
                                    });
                                    if reset.clicked() {
                                        self.values
                                            .reset(Some(&self.values.shape().name(strip as u32)))
                                            .unwrap();
                                        self.faders[strip].sync(0.0);
                                        handle.send(Command::ResetMixer(Some(strip)));
                                    }
                                }
                            });
                    });
            });
        if close {
            self.drag = None;
            self.entry = None;
            for f in &mut self.faders {
                f.end(0);
            }
        }
        close
    }
    #[allow(clippy::too_many_arguments)]
    fn fader(
        &mut self,
        ui: &mut egui::Ui,
        rect: Rect,
        strip: usize,
        name: &str,
        ink: Color32,
        handle: &Handle,
        enabled: bool,
    ) {
        self.controls[strip][MixKey::Level as usize] = Some(rect);
        let response = ui
            .add_enabled_ui(enabled, |ui| {
                ui.interact(
                    rect,
                    egui::Id::unique(("mix-fader", strip)),
                    egui::Sense::click_and_drag(),
                )
            })
            .inner;
        let mut f = self.faders[strip];
        if !f.dragging() {
            f.sync(self.values.strips()[strip].level);
        }
        if response.is_pointer_button_down_on()
            && ui.input(|i| i.pointer.primary_pressed())
            && !f.dragging()
        {
            if let Some(p) = response.interact_pointer_pos() {
                response.request_focus();
                if let Some(v) = f.begin(0, p.y as f64, rect.bottom() as f64, rect.height() as f64)
                {
                    self.commit(strip, MixKey::Level, v, handle);
                }
            }
        }
        if f.dragging() {
            if let Some(p) = response.interact_pointer_pos() {
                if let Some(v) = f.motion(
                    0,
                    p.y as f64,
                    rect.height() as f64,
                    ui.input(|i| i.modifiers.shift),
                ) {
                    self.commit(strip, MixKey::Level, v, handle);
                }
            }
            if !ui.input(|i| i.pointer.primary_down()) {
                f.end(0);
            }
        }
        if response.double_clicked() {
            if let Some(v) = f.commit(0.0) {
                self.commit(strip, MixKey::Level, v, handle);
            }
        }
        if response.hovered() {
            let (delta, fine) = ui.input_mut(|i| {
                let d = i
                    .raw
                    .events
                    .iter()
                    .filter_map(|event| {
                        if let egui::Event::MouseWheel { delta, unit, .. } = event {
                            Some(
                                delta.y
                                    * if *unit == egui::MouseWheelUnit::Line {
                                        16.0
                                    } else {
                                        1.0
                                    },
                            )
                        } else {
                            None
                        }
                    })
                    .sum::<f32>();
                i.smooth_scroll_delta.y = 0.0;
                (d, i.modifiers.shift)
            });
            if delta != 0.0 {
                if let Some(v) = f.wheel(-f64::from(delta), false, fine) {
                    self.commit(strip, MixKey::Level, v, handle);
                }
            }
        }
        if response.has_focus() {
            ui.memory_mut(|m| {
                m.set_focus_lock_filter(
                    response.id,
                    egui::EventFilter {
                        horizontal_arrows: true,
                        vertical_arrows: true,
                        escape: true,
                        ..Default::default()
                    },
                )
            });
            for (key, name) in [
                (egui::Key::ArrowUp, "ArrowUp"),
                (egui::Key::ArrowRight, "ArrowRight"),
                (egui::Key::ArrowDown, "ArrowDown"),
                (egui::Key::ArrowLeft, "ArrowLeft"),
                (egui::Key::PageUp, "PageUp"),
                (egui::Key::PageDown, "PageDown"),
                (egui::Key::Home, "Home"),
                (egui::Key::End, "End"),
                (egui::Key::Num0, "0"),
                (egui::Key::Escape, "Escape"),
            ] {
                if ui.input_mut(|i| i.consume_key(i.modifiers, key)) {
                    if let (_, Some(v)) = f.key(name) {
                        self.commit(strip, MixKey::Level, v, handle);
                    }
                }
            }
        }
        response
            .widget_info(|| egui::WidgetInfo::slider(enabled, f.value(), format!("{name} level")));
        let centre = rect.bottom() - 6.0 - (f.position() / 1000.0) as f32 * (rect.height() - 12.0);
        let x = rect.left() + 16.0;
        ui.painter().line_segment(
            [
                egui::pos2(x, rect.top() + 6.0),
                egui::pos2(x, rect.bottom() - 6.0),
            ],
            Stroke::new(2.0, Color32::from_gray(65)),
        );
        let unity = rect.bottom() - 6.0 - 0.75 * (rect.height() - 12.0);
        ui.painter().line_segment(
            [
                egui::pos2(rect.left() + 4.0, unity),
                egui::pos2(rect.left() + 28.0, unity),
            ],
            Stroke::new(1.0, MUTED),
        );
        let cap = Rect::from_center_size(egui::pos2(x, centre), egui::vec2(28.0, 12.0));
        ui.painter().rect_filled(
            cap,
            3.0,
            if f.dragging() {
                ink.gamma_multiply(0.4)
            } else {
                Color32::from_gray(29)
            },
        );
        ui.painter().rect_stroke(
            cap,
            3.0,
            Stroke::new(1.0, Color32::from_gray(80)),
            egui::StrokeKind::Inside,
        );
        ui.painter().line_segment(
            [
                cap.left_center() + egui::vec2(4.0, 0.0),
                cap.right_center() - egui::vec2(4.0, 0.0),
            ],
            Stroke::new(2.0, ink),
        );
        if self.metering {
            let bar = Rect::from_min_max(
                egui::pos2(rect.right() - 6.0, rect.top() + 6.0),
                egui::pos2(rect.right() - 2.0, rect.bottom() - 6.0),
            );
            ui.painter().rect_filled(bar, 1.0, Color32::from_gray(65));
            let reading = self.meters[strip];
            let rms = gesture::meter_position(reading.rms) as f32;
            let peak = gesture::meter_position(reading.peak) as f32;
            ui.painter().rect_filled(
                Rect::from_min_max(
                    egui::pos2(bar.left(), bar.bottom() - bar.height() * rms),
                    bar.right_bottom(),
                ),
                0.0,
                ink,
            );
            let y = (bar.bottom() - bar.height() * peak).clamp(bar.top() + 2.0, bar.bottom());
            ui.painter().rect_filled(
                Rect::from_min_max(egui::pos2(bar.left(), y - 2.0), egui::pos2(bar.right(), y)),
                0.0,
                ink.gamma_multiply(0.6),
            );
        }
        if response.has_focus() {
            ui.painter()
                .rect_stroke(rect, 3.0, Stroke::new(1.0, TEXT), egui::StrokeKind::Inside);
        }
        self.faders[strip] = f;
    }
    #[allow(clippy::too_many_arguments)]
    fn knob(
        &mut self,
        ui: &mut egui::Ui,
        rect: Rect,
        strip: usize,
        key: MixKey,
        label: &str,
        name: &str,
        ink: Color32,
        handle: &Handle,
        enabled: bool,
    ) {
        let centre = egui::pos2(rect.center().x, rect.top() + 40.0);
        let dial = Rect::from_center_size(centre, egui::vec2(44.0, 44.0));
        self.controls[strip][key as usize] = Some(dial);
        ui.painter().text(
            egui::pos2(rect.center().x, rect.top()),
            Align2::CENTER_TOP,
            label,
            FontId::proportional(13.0),
            MUTED,
        );
        let response = ui
            .add_enabled_ui(enabled, |ui| {
                ui.interact(
                    dial,
                    egui::Id::unique(("mix-knob", strip, key as usize)),
                    egui::Sense::click_and_drag(),
                )
            })
            .inner;
        if response.is_pointer_button_down_on()
            && ui.input(|i| i.pointer.primary_pressed())
            && self.drag.is_none()
        {
            if let Some(point) = response.interact_pointer_pos() {
                response.request_focus();
                self.drag = Some(KnobDrag {
                    strip,
                    key,
                    point,
                    raw: self.values.strips()[strip].value(key).unwrap(),
                });
            }
        }
        let (min, max, step) = gesture::knob_spec(key);
        if let Some(mut drag) = self.drag.filter(|d| d.strip == strip && d.key == key) {
            if let Some(point) = response.interact_pointer_pos() {
                let delta = point - drag.point;
                drag.raw = gesture::knob_value(
                    drag.raw,
                    delta.x as f64,
                    delta.y as f64,
                    min,
                    max,
                    0.0,
                    ui.input(|i| i.modifiers.shift),
                );
                drag.point = point;
                let next = gesture::knob_value(drag.raw, 0.0, 0.0, min, max, step, false);
                self.commit(strip, key, next, handle);
                self.drag = Some(drag);
            }
            if !ui.input(|i| i.pointer.primary_down()) {
                self.drag = None;
            }
        }
        if response.double_clicked() {
            self.commit(strip, key, 0.0, handle);
        }
        if response.has_focus() {
            ui.memory_mut(|m| {
                m.set_focus_lock_filter(
                    response.id,
                    egui::EventFilter {
                        horizontal_arrows: true,
                        vertical_arrows: true,
                        escape: true,
                        ..Default::default()
                    },
                )
            });
            for (pressed, delta) in [
                (egui::Key::ArrowUp, step),
                (egui::Key::ArrowRight, step),
                (egui::Key::ArrowDown, -step),
                (egui::Key::ArrowLeft, -step),
            ] {
                if ui.input_mut(|i| i.consume_key(i.modifiers, pressed)) {
                    self.commit(
                        strip,
                        key,
                        (self.values.strips()[strip].value(key).unwrap() + delta).clamp(min, max),
                        handle,
                    );
                }
            }
        }
        let value = self.values.strips()[strip].value(key).unwrap();
        response
            .widget_info(|| egui::WidgetInfo::slider(enabled, value, format!("{name} {label}")));
        let ratio = ((value - min) / (max - min)).clamp(0.0, 1.0);
        ui.painter()
            .circle_filled(centre, 18.0, Color32::from_gray(29));
        let arc = |end: f64| {
            (0..=32)
                .map(|n| {
                    let a = (-225.0 + end * n as f64 / 32.0).to_radians();
                    centre + egui::vec2(a.cos() as f32, a.sin() as f32) * 20.0
                })
                .collect::<Vec<_>>()
        };
        ui.painter().add(egui::Shape::line(
            arc(270.0),
            Stroke::new(2.0, Color32::from_gray(65)),
        ));
        ui.painter()
            .add(egui::Shape::line(arc(ratio * 270.0), Stroke::new(2.0, ink)));
        let a = (-225.0 + ratio * 270.0).to_radians();
        ui.painter().line_segment(
            [
                centre,
                centre + egui::vec2(a.cos() as f32, a.sin() as f32) * 12.0,
            ],
            Stroke::new(2.0, TEXT),
        );
        if response.has_focus() {
            ui.painter()
                .rect_stroke(dial, 3.0, Stroke::new(1.0, TEXT), egui::StrokeKind::Inside);
        }
        self.readout(
            ui,
            Rect::from_min_size(
                egui::pos2(rect.left(), rect.top() + 62.0),
                egui::vec2(rect.width(), 44.0),
            ),
            strip,
            key,
            name,
            handle,
            enabled,
        );
    }
    #[allow(clippy::too_many_arguments)]
    fn readout(
        &mut self,
        ui: &mut egui::Ui,
        rect: Rect,
        strip: usize,
        key: MixKey,
        name: &str,
        handle: &Handle,
        enabled: bool,
    ) {
        let value = self.values.strips()[strip].value(key).unwrap();
        if self
            .entry
            .as_ref()
            .is_some_and(|e| e.strip == strip && e.key == key)
        {
            let mut entry = self.entry.take().unwrap();
            let response = ui.put(
                rect,
                egui::TextEdit::singleline(&mut entry.text).id_salt((
                    "mix-entry",
                    strip,
                    key as usize,
                )),
            );
            response.widget_info(|| {
                egui::WidgetInfo::text_edit(
                    enabled,
                    &entry.text,
                    &entry.text,
                    format!("{name} {}", key.name()),
                )
            });
            if entry.focus {
                response.request_focus();
                if let Some(mut state) = egui::text_edit::TextEditState::load(ui.ctx(), response.id)
                {
                    state
                        .cursor
                        .set_char_range(Some(egui::text::CCursorRange::two(
                            egui::text::CCursor::new(0),
                            egui::text::CCursor::new(entry.text.chars().count()),
                        )));
                    state.store(ui.ctx(), response.id);
                }
                entry.focus = false;
            }
            if response.changed() {
                entry.error = false;
            }
            let escape = ui.input(|i| i.key_pressed(egui::Key::Escape));
            let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
            let commit = enter || response.lost_focus();
            if escape {
                return;
            }
            if commit {
                if let Some(value) = gesture::parse_value(key, &entry.text) {
                    let next = if key == MixKey::Level {
                        let mut f = self.faders[strip];
                        f.commit(value);
                        self.faders[strip] = f;
                        f.value()
                    } else {
                        let (min, max, step) = gesture::knob_spec(key);
                        gesture::knob_value(value, 0.0, 0.0, min, max, step, false)
                    };
                    self.commit(strip, key, next, handle);
                    return;
                } else if !enter && response.lost_focus() {
                    return;
                } else {
                    response.request_focus();
                    entry.error = true;
                }
            }
            if entry.error {
                ui.painter().rect_stroke(
                    rect,
                    3.0,
                    Stroke::new(1.0, Color32::from_rgb(241, 156, 156)),
                    egui::StrokeKind::Inside,
                );
                response.on_hover_text("Enter decibels, or C/L/R and a percentage for pan.");
            }
            self.entry = Some(entry);
            return;
        }
        let text = if key == MixKey::Pan {
            gesture::pan_label(value)
        } else if key == MixKey::Level {
            format!("{} dB", gesture::db_label(value))
        } else {
            gesture::db_label(value)
        };
        let response = ui
            .add_enabled_ui(enabled, |ui| {
                ui.put(
                    rect,
                    egui::Button::new(egui::RichText::new(&text).size(13.0)).frame(false),
                )
            })
            .inner
            .on_hover_text(format!("Edit {name} {}", key.name()));
        response.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::Role::Button,
                enabled,
                format!("Edit {name} {}: {text}", key.name()),
            )
        });
        if response.clicked() {
            self.entry = Some(Entry {
                strip,
                key,
                text,
                focus: true,
                error: false,
            });
        }
    }
}

#[cfg(test)]
#[path = "mixer_view_tests.rs"]
mod tests;
