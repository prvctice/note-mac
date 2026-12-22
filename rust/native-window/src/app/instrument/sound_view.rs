//! Port of index.html's Instrument page and styles/field-ui.css. The native
//! adapter paints the original controls and sends the existing engine commands.
use super::*;
use note_core::mixer_controls::{
    knob_value, monitor_level_gain, monitor_level_parse, monitor_level_position,
    monitor_level_text, MONITOR_LEVEL_FLOOR_DB,
};
/// The Level's step on its control: half a decibel (its travel is even in
/// decibels, `monitor_level_gain`).
const LEVEL_STEP: f64 = 0.5 / -MONITOR_LEVEL_FLOOR_DB;
#[cfg(test)]
mod tests;

const FAINT: Color32 = Color32::from_rgb(161, 158, 152);
const EDGE: Color32 = Color32::from_rgba_premultiplied(20, 20, 20, 20);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Field {
    Attack,
    Release,
    Tone,
    Reverb,
    Level,
}
impl Field {
    fn name(self) -> &'static str {
        match self {
            Self::Attack => "Attack",
            Self::Release => "Release",
            Self::Tone => "Tone",
            Self::Reverb => "Reverb",
            Self::Level => "Level",
        }
    }
    fn spec(self) -> (f64, f64, f64) {
        match self {
            Self::Attack => (120.0, 500.0, 1.0),
            Self::Release => (50.0, 3000.0, 10.0),
            Self::Tone => (1500.0, 14000.0, 100.0),
            Self::Reverb => (0.0, 1.0, 0.01),
            // The control's position; the setting is its gain.
            Self::Level => (0.0, 1.0, LEVEL_STEP),
        }
    }
    fn read(self, s: SoundSettings) -> f64 {
        match self {
            Self::Attack => s.attack * 1000.0,
            Self::Release => s.release * 1000.0,
            Self::Tone => s.brightness * 8500.0,
            Self::Reverb => s.reverb,
            Self::Level => monitor_level_position(s.volume),
        }
    }
    fn write(self, s: &mut SoundSettings, value: f64) {
        let (min, max, step) = self.spec();
        let value = knob_value(value, 0.0, 0.0, min, max, step, false);
        match self {
            Self::Attack => s.attack = value / 1000.0,
            Self::Release => s.release = value / 1000.0,
            Self::Tone => s.brightness = value / 8500.0,
            Self::Reverb => s.reverb = value,
            Self::Level => s.volume = monitor_level_gain(value),
        }
    }
    fn display(self, s: SoundSettings, selected: Instrument) -> String {
        let v = self.read(s);
        match self {
            Self::Attack => format!("{v:.0}ms"),
            Self::Release => {
                let seconds = Host::instrument_record(selected).release_time(v);
                if seconds >= 1.0 {
                    format!("{seconds:.1}s")
                } else {
                    format!("{:.0}ms", seconds * 1000.0)
                }
            }
            Self::Tone => format!("{:.0}%", v / 85.0),
            Self::Reverb => format!("{:.0}%", v * 100.0),
            Self::Level => monitor_level_text(s.volume),
        }
    }
    fn parse(self, text: &str, selected: Instrument) -> Option<f64> {
        if self == Self::Level {
            return monitor_level_parse(text);
        }
        let text = text.trim().to_ascii_lowercase();
        let (number, unit) = if let Some(n) = text.strip_suffix("ms") {
            (n, "ms")
        } else if let Some(n) = text.strip_suffix('s') {
            (n, "s")
        } else if let Some(n) = text.strip_suffix('%') {
            (n, "%")
        } else {
            (text.as_str(), "")
        };
        let number = number.trim();
        // Match the original decimal field; reject Rust's exponent/NaN/inf forms.
        if number.is_empty()
            || number
                .chars()
                .any(|c| !c.is_ascii_digit() && !matches!(c, '.' | '+' | '-'))
        {
            return None;
        }
        let mut value = number.parse::<f64>().ok().filter(|v| v.is_finite())?;
        match self {
            Self::Tone if unit.is_empty() || unit == "%" => value *= 85.0,
            Self::Reverb if unit.is_empty() || unit == "%" => value /= 100.0,
            Self::Attack | Self::Release if unit.is_empty() || unit == "ms" || unit == "s" => {
                if unit == "s" {
                    value *= 1000.0;
                }
                if self == Self::Release {
                    value = Host::instrument_record(selected).release_from_display(value / 1000.0);
                }
            }
            _ => return None,
        }
        value.is_finite().then_some(value)
    }
}
struct Drag {
    field: Field,
    point: Pos2,
    raw: f64,
}
struct Entry {
    field: Field,
    text: String,
    focus: bool,
    invalid: bool,
}
#[derive(Default)]
pub(super) struct SoundView {
    drag: Option<Drag>,
    entry: Option<Entry>,
    selected: Option<Instrument>,
    pub(super) panel_rect: Option<Rect>,
    pub(super) dials: [Option<Rect>; 5],
    pub(super) values: [Option<Rect>; 5],
    scroll_size: Option<[f32; 2]>,
}
pub(super) struct Output {
    pub selectors: [Option<Rect>; 9],
    pub visible: [bool; 9],
    pub organ: [Option<Rect>; 10],
    pub viewport: Rect,
    pub closed: bool,
    pub return_focus: bool,
}
impl SoundView {
    pub(super) fn layout(&self) -> Value {
        let rect = |r: Rect| json!({"x":r.min.x,"y":r.min.y,"width":r.width(),"height":r.height()});
        json!({"source":"original-instrument-page","panel":self.panel_rect.map(rect),"dials":self.dials.map(|r|r.map(rect)),"values":self.values.map(|r|r.map(rect)),"scroll":self.scroll_size})
    }
    pub(super) fn reverb_value_rect(&self) -> Option<Rect> {
        self.values[Field::Reverb as usize]
    }
    fn finish_entry(&mut self, selected: Instrument, sound: &mut SoundSettings) {
        if let Some(entry) = self.entry.take() {
            if let Some(value) = entry.field.parse(&entry.text, selected) {
                entry.field.write(sound, value);
            }
        }
    }
    #[allow(clippy::too_many_arguments)]
    pub(super) fn panel(
        &mut self,
        ui: &mut egui::Ui,
        scene: Rect,
        status: &Status,
        sound: &mut SoundSettings,
        organ: &mut OrganSettings,
        handle: &crate::session::Handle,
        enabled: bool,
    ) -> Output {
        let selected = status
            .audio
            .as_ref()
            .map_or(Instrument::Glass, |a| a.instrument);
        if self.selected != Some(selected) {
            self.entry = None;
            self.drag = None;
            self.selected = Some(selected);
        }
        if !enabled || ui.input(|i| !i.focused) {
            self.drag = None;
            self.entry = None;
        }
        let mobile = ui.ctx().content_rect().width() <= 800.0;
        let inset = if mobile { 8.0 } else { 12.0 };
        let width = if mobile {
            scene.width() - inset * 2.0
        } else {
            720.0_f32.min(scene.width() - 24.0)
        };
        let natural: f32 = if mobile {
            620.0
        } else if selected == Instrument::Organ {
            500.0
        } else {
            410.0
        };
        let height = natural.min((scene.height() - 2.0 * inset).max(0.0));
        let rect = Rect::from_min_size(
            egui::pos2(scene.left() + inset, scene.bottom() - height - inset),
            egui::vec2(width, height),
        );
        self.panel_rect = Some(rect);
        self.dials = [None; 5];
        self.values = [None; 5];
        let pad = if ui.ctx().content_rect().width() <= 600.0 {
            20.0
        } else {
            24.0
        };
        let mut output = Output {
            selectors: [None; 9],
            visible: [false; 9],
            organ: [None; 10],
            viewport: Rect::NOTHING,
            closed: false,
            return_focus: false,
        };
        let before = *sound;
        let outside = ui.input(|i| {
            i.pointer.primary_pressed()
                && i.pointer
                    .interact_pos()
                    .is_some_and(|p| scene.contains(p) && !rect.contains(p))
        });
        let escape = self.entry.is_none()
            && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape));
        if outside || escape {
            output.closed = true;
            output.return_focus = escape;
            if outside {
                self.finish_entry(selected, sound);
                if before != *sound {
                    handle.send(Command::SetSound(*sound, None));
                }
            }
            self.drag = None;
            self.entry = None;
            return output;
        }
        let organ_before = organ.clone();
        let mut selection = None;
        egui::Area::new(egui::Id::unique("note-original-sound-panel"))
            .order(egui::Order::Foreground)
            .fixed_pos(rect.min)
            .show(ui.ctx(), |ui| {
                ui.set_min_size(rect.size());
                ui.set_clip_rect(scene);
                // All authored gaps are explicit below. Inheriting egui's
                // generic row spacing adds phantom content and a scrollbar.
                ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
                ui.painter().rect(
                    rect,
                    28.0,
                    CASING,
                    Stroke::new(1.0, EDGE),
                    egui::StrokeKind::Inside,
                );
                let header = Rect::from_min_size(rect.min, egui::vec2(width, 76.0));
                ui.painter().text(
                    header.min + egui::vec2(pad, 20.0),
                    Align2::LEFT_TOP,
                    "Sound",
                    FontId::new(28.0, egui::FontFamily::Name("note-light".into())),
                    TEXT,
                );
                let tab = Rect::from_min_size(
                    header.min + egui::vec2(134.0, 20.0),
                    egui::vec2(72.0, 44.0),
                );
                choice(ui, tab, "Instrument", true, enabled, 14.0);
                let sampler = tab.translate(egui::vec2(96.0, 0.0));
                choice(ui, sampler, "Sampler", false, false, 14.0)
                    .on_hover_text("Sampler is not yet connected in this native build.");
                let close = Rect::from_min_size(
                    egui::pos2(rect.right() - pad - 32.0, rect.top() + 20.0),
                    egui::vec2(44.0, 44.0),
                );
                if word(
                    ui,
                    close,
                    "×",
                    FontId::proportional(18.0),
                    MUTED,
                    enabled,
                    "Close sound menu",
                )
                .clicked()
                {
                    output.closed = true;
                    output.return_focus = true;
                }
                let body = Rect::from_min_max(
                    rect.min + egui::vec2(pad, 80.0),
                    rect.right_bottom() - egui::vec2(pad, 48.0),
                );
                ui.scope_builder(egui::UiBuilder::new().max_rect(body), |ui| {
                    ui.set_clip_rect(body.intersect(rect));
                    let scroll = egui::ScrollArea::vertical()
                        .id_salt("original-sound-content")
                        .max_height(body.height().max(0.0))
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            output.viewport = ui.clip_rect();
                            let origin = ui.cursor().min;
                            let content_width = ui.available_width();
                            let list_width = 240.0;
                            let editor_x = if mobile { 0.0 } else { 276.0 };
                            let editor_y = if mobile { 232.0 } else { 10.0 };
                            for (index, record) in
                                note_core::instrument_catalog::CATALOG.iter().enumerate()
                            {
                                let kind = Instrument::from_id(record.id)
                                    .expect("shared native instrument catalog");
                                let row = index % 5;
                                let column = index / 5;
                                let r = Rect::from_min_size(
                                    origin
                                        + egui::vec2(
                                            12.0 + column as f32 * 132.0,
                                            row as f32 * 44.0,
                                        ),
                                    egui::vec2(
                                        if column == 0 {
                                            108.0
                                        } else {
                                            list_width - 132.0
                                        },
                                        44.0,
                                    ),
                                );
                                let response =
                                    choice(ui, r, record.name, kind == selected, enabled, 18.0);
                                output.selectors[kind.code() as usize] = Some(r);
                                output.visible[kind.code() as usize] =
                                    output.viewport.contains_rect(r);
                                if response.clicked() {
                                    self.finish_entry(selected, sound);
                                    self.drag = None;
                                    selection = Some(kind);
                                }
                            }
                            let editor = origin + egui::vec2(editor_x, editor_y);
                            let editor_width = (content_width - editor_x).max(100.0);
                            let record = Host::instrument_record(selected);
                            ui.painter().text(
                                editor,
                                Align2::LEFT_TOP,
                                record.name,
                                FontId::proportional(18.0),
                                TEXT,
                            );
                            let description = ui.painter().layout(
                                record.description.into(),
                                FontId::proportional(14.0),
                                MUTED,
                                editor_width,
                            );
                            let description_height = description.size().y.max(18.9);
                            ui.painter()
                                .galley(editor + egui::vec2(0.0, 24.0), description, MUTED);
                            let knobs_y = editor.y + 24.3 + description_height + 20.0;
                            let mut fields = Vec::new();
                            if record.controls.contains(&"attack") {
                                fields.push(Field::Attack);
                            }
                            if record.controls.contains(&"release") {
                                fields.push(Field::Release);
                            }
                            fields.extend([Field::Tone, Field::Reverb]);
                            let knob_width = (editor_width - 16.0 * (fields.len() - 1) as f32)
                                / fields.len() as f32;
                            for (index, field) in fields.into_iter().enumerate() {
                                self.knob(
                                    ui,
                                    Rect::from_min_size(
                                        egui::pos2(
                                            editor.x + index as f32 * (knob_width + 16.0),
                                            knobs_y,
                                        ),
                                        egui::vec2(knob_width, 112.0),
                                    ),
                                    field,
                                    selected,
                                    sound,
                                    enabled,
                                );
                            }
                            let mut y = knobs_y + 132.0;
                            if selected == Instrument::Organ {
                                for (label, value, choices, offset) in [
                                    (
                                        "Organ",
                                        &mut organ.registration,
                                        note_core::music_settings::ORGAN_REGISTRATIONS.as_slice(),
                                        0,
                                    ),
                                    (
                                        "Chorus",
                                        &mut organ.chorus,
                                        note_core::music_settings::ORGAN_CHORUSES.as_slice(),
                                        4,
                                    ),
                                    (
                                        "Rotary",
                                        &mut organ.rotary,
                                        note_core::music_settings::ORGAN_SPEEDS.as_slice(),
                                        7,
                                    ),
                                ] {
                                    ui.painter().text(
                                        egui::pos2(editor.x, y),
                                        Align2::LEFT_TOP,
                                        label,
                                        FontId::proportional(12.0),
                                        MUTED,
                                    );
                                    y += 16.0;
                                    let mut x = editor.x + 12.0;
                                    for (index, (id, name)) in choices.iter().enumerate() {
                                        let size = ui
                                            .painter()
                                            .layout_no_wrap(
                                                (*name).into(),
                                                FontId::proportional(14.0),
                                                TEXT,
                                            )
                                            .size();
                                        let r = Rect::from_min_size(
                                            egui::pos2(x, y),
                                            egui::vec2(size.x.max(44.0), 44.0),
                                        );
                                        if choice(ui, r, name, value == id, enabled, 14.0).clicked()
                                        {
                                            *value = (*id).into();
                                        }
                                        output.organ[offset + index] = Some(r);
                                        x += r.width() + 24.0;
                                    }
                                    y += 56.0;
                                }
                            }
                            self.level(
                                ui,
                                Rect::from_min_size(
                                    egui::pos2(editor.x, y),
                                    egui::vec2(editor_width, 44.0),
                                ),
                                selected,
                                sound,
                                enabled,
                            );
                            ui.painter().text(
                                egui::pos2(editor.x, y + 48.0),
                                Align2::LEFT_TOP,
                                "Drag a knob · click a value to type",
                                FontId::proportional(12.0),
                                FAINT,
                            );
                            if let Some(error) =
                                status.audio.as_ref().and_then(|a| a.piano.error.as_ref())
                            {
                                ui.painter().text(
                                    egui::pos2(editor.x, y + 70.0),
                                    Align2::LEFT_TOP,
                                    error,
                                    FontId::proportional(12.0),
                                    TIME,
                                );
                            }
                            ui.allocate_rect(
                                Rect::from_min_max(
                                    origin,
                                    egui::pos2(
                                        origin.x + content_width,
                                        (y + 76.0).max(origin.y + 220.0),
                                    ),
                                ),
                                egui::Sense::hover(),
                            );
                        });
                    self.scroll_size = Some([scroll.content_size.y, scroll.inner_rect.height()]);
                });
                let footer = Rect::from_min_size(
                    egui::pos2(rect.left() + pad, rect.bottom() - 48.0),
                    egui::vec2(width - pad * 2.0, 44.0),
                );
                word(
                    ui,
                    Rect::from_min_size(footer.min, egui::vec2(130.0, 44.0)),
                    "Audio & MIDI…",
                    FontId::proportional(14.0),
                    FAINT,
                    false,
                    "Audio & MIDI",
                )
                .on_hover_text("Native device settings are still being connected.");
                word(
                    ui,
                    Rect::from_min_size(
                        egui::pos2(footer.right() - 124.0, footer.top()),
                        egui::vec2(124.0, 44.0),
                    ),
                    "Help & shortcuts ↗",
                    FontId::proportional(14.0),
                    FAINT,
                    false,
                    "Help & shortcuts",
                )
                .on_hover_text("Help is not yet available in this preview.");
            });
        if output.closed {
            self.finish_entry(selected, sound);
        }
        if before != *sound {
            handle.send(Command::SetSound(*sound, None));
        }
        if organ_before != *organ {
            handle.send(Command::SetOrgan(organ.clone()));
        }
        if let Some(kind) = selection {
            handle.send(Command::SelectInstrument(kind.into()));
        }
        if output.closed {
            self.entry = None;
            self.drag = None;
        }
        output
    }

    fn knob(
        &mut self,
        ui: &mut egui::Ui,
        rect: Rect,
        field: Field,
        selected: Instrument,
        sound: &mut SoundSettings,
        enabled: bool,
    ) {
        let center = egui::pos2(rect.center().x, rect.top() + 48.2);
        let dial = Rect::from_center_size(center, egui::vec2(52.0, 52.0));
        self.dials[field as usize] = Some(dial);
        ui.painter().text(
            egui::pos2(rect.center().x, rect.top()),
            Align2::CENTER_TOP,
            field.name(),
            FontId::proportional(12.0),
            MUTED,
        );
        let response = ui
            .add_enabled_ui(enabled, |ui| {
                ui.interact(
                    dial,
                    egui::Id::unique(("sound-dial", field as usize)),
                    egui::Sense::click_and_drag(),
                )
            })
            .inner;
        if response.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_pressed()) {
            if let Some(point) = response.interact_pointer_pos() {
                response.request_focus();
                self.drag = Some(Drag {
                    field,
                    point,
                    raw: field.read(*sound),
                });
            }
        }
        if let Some(drag) = self.drag.as_mut().filter(|d| d.field == field) {
            if let Some(point) = ui.input(|i| i.pointer.interact_pos()) {
                let delta = point - drag.point;
                let (min, max, _) = field.spec();
                drag.raw = knob_value(
                    drag.raw,
                    delta.x.into(),
                    delta.y.into(),
                    min,
                    max,
                    0.0,
                    ui.input(|i| i.modifiers.shift),
                );
                drag.point = point;
                field.write(sound, drag.raw);
            }
            if !ui.input(|i| i.pointer.primary_down()) {
                self.drag = None;
            }
        }
        let (min, max, step) = field.spec();
        keyboard(ui, &response, field, sound, min, max, step);
        response
            .widget_info(|| egui::WidgetInfo::slider(enabled, field.read(*sound), field.name()));
        let ratio = ((field.read(*sound) - min) / (max - min)).clamp(0.0, 1.0);
        ui.painter()
            .circle_stroke(center, 25.5, Stroke::new(1.0, FAINT));
        let arc = (0..=48)
            .map(|n| {
                let a = (-225.0 + ratio * 270.0 * n as f64 / 48.0).to_radians();
                center + egui::vec2(a.cos() as f32, a.sin() as f32) * 25.0
            })
            .collect::<Vec<_>>();
        ui.painter()
            .add(egui::Shape::line(arc, Stroke::new(2.0, ACCENT)));
        let angle = (-225.0 + ratio * 270.0).to_radians();
        let direction = egui::vec2(angle.cos() as f32, angle.sin() as f32);
        ui.painter().line_segment(
            [center + direction * 10.0, center + direction * 21.0],
            Stroke::new(1.0, TEXT),
        );
        if response.has_focus() {
            ui.painter().rect_stroke(
                dial.expand(3.0),
                2.0,
                Stroke::new(1.0, TEXT),
                egui::StrokeKind::Inside,
            );
        }
        self.readout(
            ui,
            Rect::from_min_size(
                egui::pos2(rect.left(), dial.bottom() - 6.0),
                egui::vec2(rect.width(), 44.0),
            ),
            field,
            selected,
            sound,
            enabled,
        );
    }
    fn level(
        &mut self,
        ui: &mut egui::Ui,
        rect: Rect,
        selected: Instrument,
        sound: &mut SoundSettings,
        enabled: bool,
    ) {
        ui.painter().text(
            egui::pos2(rect.left(), rect.center().y),
            Align2::LEFT_CENTER,
            "Level",
            FontId::proportional(12.0),
            MUTED,
        );
        let track = Rect::from_min_max(
            rect.min + egui::vec2(40.0, 0.0),
            rect.max - egui::vec2(52.0, 0.0),
        );
        self.dials[Field::Level as usize] = Some(track);
        let response = ui
            .add_enabled_ui(enabled, |ui| {
                ui.interact(
                    track,
                    egui::Id::unique("sound-level"),
                    egui::Sense::click_and_drag(),
                )
            })
            .inner;
        if response.is_pointer_button_down_on() {
            if let Some(p) = response.interact_pointer_pos() {
                Field::Level.write(
                    sound,
                    f64::from((p.x - track.left()) / track.width()).clamp(0.0, 1.0),
                );
                response.request_focus();
            }
        }
        keyboard(ui, &response, Field::Level, sound, 0.0, 1.0, LEVEL_STEP);
        let position = Field::Level.read(*sound);
        response.widget_info(|| egui::WidgetInfo::slider(enabled, position, "Level"));
        let y = track.center().y;
        let x = track.left() + track.width() * position as f32;
        ui.painter().line_segment(
            [egui::pos2(track.left(), y), egui::pos2(track.right(), y)],
            Stroke::new(1.0, Color32::from_rgba_unmultiplied(242, 239, 232, 64)),
        );
        ui.painter().line_segment(
            [egui::pos2(track.left(), y), egui::pos2(x, y)],
            Stroke::new(1.0, TEXT),
        );
        ui.painter().line_segment(
            [egui::pos2(x, y - 7.0), egui::pos2(x, y + 7.0)],
            Stroke::new(2.0, TEXT),
        );
        self.readout(
            ui,
            Rect::from_min_size(
                egui::pos2(rect.right() - 44.0, rect.top()),
                egui::vec2(44.0, 44.0),
            ),
            Field::Level,
            selected,
            sound,
            enabled,
        );
    }
    fn readout(
        &mut self,
        ui: &mut egui::Ui,
        rect: Rect,
        field: Field,
        selected: Instrument,
        sound: &mut SoundSettings,
        enabled: bool,
    ) {
        self.values[field as usize] = Some(rect);
        if self.entry.as_ref().is_some_and(|e| e.field == field)
            && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape))
        {
            self.entry = None;
        }
        if !self.entry.as_ref().is_some_and(|e| e.field == field) {
            if word(
                ui,
                rect,
                &field.display(*sound, selected),
                FontId::proportional(14.0),
                TEXT,
                enabled,
                &format!("{} value", field.name()),
            )
            .on_hover_cursor(egui::CursorIcon::Text)
            .clicked()
            {
                self.finish_entry(selected, sound);
                self.entry = Some(Entry {
                    field,
                    text: field.display(*sound, selected),
                    focus: true,
                    invalid: false,
                });
            } else {
                return;
            }
        }
        if self.entry.as_ref().is_some_and(|e| e.field == field) {
            let mut entry = self.entry.take().unwrap();
            let response = ui.put(
                rect.shrink2(egui::vec2(0.0, 8.0)),
                egui::TextEdit::singleline(&mut entry.text)
                    .id_salt(("sound-value", field as usize))
                    .font(FontId::proportional(14.0))
                    .align(Align2::CENTER_CENTER),
            );
            response.widget_info(|| {
                egui::WidgetInfo::text_edit(
                    enabled,
                    &entry.text,
                    &entry.text,
                    format!("{} value", field.name()),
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
            if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape)) {
                return;
            }
            let enter = ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Enter));
            if enter || response.lost_focus() {
                if let Some(value) = field.parse(&entry.text, selected) {
                    field.write(sound, value);
                    return;
                }
                if response.lost_focus() && !enter {
                    return;
                }
                entry.invalid = true;
                response.request_focus();
            }
            if entry.invalid {
                ui.painter().rect_stroke(
                    rect.shrink2(egui::vec2(0.0, 8.0)),
                    2.0,
                    Stroke::new(1.0, TIME),
                    egui::StrokeKind::Inside,
                );
                response.on_hover_text("Enter a number in the displayed units: ms, s or %.");
            }
            self.entry = Some(entry);
        }
    }
}
fn word(
    ui: &mut egui::Ui,
    rect: Rect,
    label: &str,
    font: FontId,
    color: Color32,
    enabled: bool,
    name: &str,
) -> egui::Response {
    let response = ui
        .add_enabled_ui(enabled, |ui| {
            ui.interact(
                rect,
                egui::Id::unique(("sound-word", name)),
                egui::Sense::click(),
            )
        })
        .inner;
    let centered = name.ends_with(" value") || name == "Close sound menu";
    ui.painter().text(
        if centered {
            rect.center()
        } else {
            rect.left_center()
        },
        if centered {
            Align2::CENTER_CENTER
        } else {
            Align2::LEFT_CENTER
        },
        label,
        font,
        if enabled {
            if response.hovered() {
                TEXT
            } else {
                color
            }
        } else {
            Color32::from_rgb(94, 92, 88)
        },
    );
    if response.has_focus() {
        ui.painter()
            .rect_stroke(rect, 2.0, Stroke::new(1.0, TEXT), egui::StrokeKind::Inside);
    }
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, name));
    response
}
fn choice(
    ui: &mut egui::Ui,
    rect: Rect,
    label: &str,
    active: bool,
    enabled: bool,
    size: f32,
) -> egui::Response {
    let response = word(
        ui,
        rect,
        label,
        if active {
            FontId::new(size, egui::FontFamily::Name("note-medium".into()))
        } else {
            FontId::proportional(size)
        },
        if active { TEXT } else { FAINT },
        enabled,
        label,
    );
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::RadioButton, enabled, active, label)
    });
    if active {
        ui.painter()
            .circle_filled(rect.left_center() - egui::vec2(9.0, 0.0), 3.0, ACCENT);
    }
    response
}
fn keyboard(
    ui: &mut egui::Ui,
    response: &egui::Response,
    field: Field,
    sound: &mut SoundSettings,
    min: f64,
    max: f64,
    step: f64,
) {
    if !response.has_focus() {
        return;
    }
    ui.memory_mut(|m| {
        m.set_focus_lock_filter(
            response.id,
            egui::EventFilter {
                horizontal_arrows: true,
                vertical_arrows: true,
                ..Default::default()
            },
        )
    });
    for (key, delta) in [
        (Key::ArrowUp, step),
        (Key::ArrowRight, step),
        (Key::ArrowDown, -step),
        (Key::ArrowLeft, -step),
    ] {
        if ui.input_mut(|i| i.consume_key(i.modifiers, key)) {
            field.write(sound, (field.read(*sound) + delta).clamp(min, max));
        }
    }
    if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Home)) {
        field.write(sound, min);
    }
    if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::End)) {
        field.write(sound, max);
    }
}
