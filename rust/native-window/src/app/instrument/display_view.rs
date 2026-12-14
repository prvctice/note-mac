//! Thin egui painter for the original Display. Musical state stays in Host.
use super::*;
use note_core::display::{self, Assets, Box2, Field, Font, Layout, Part, Reserve};

pub(super) fn assets() -> &'static Assets {
    static DATA: OnceLock<Assets> = OnceLock::new();
    DATA.get_or_init(|| {
        serde_json::from_str(include_str!("../../../assets/display-bitmaps.json"))
            .expect("original Display assets")
    })
}
const SCENES: &[&str] = &[
    "Pool",
    "Aquarium",
    "Galaxy",
    "Signal",
    "Night Passage",
    "Nature",
    "Dance Floor",
    "Living Garden",
    "Prism",
    "Constellation",
    "Ink",
];
const SOUNDS: &[&str] = &[
    "Grand piano",
    "Rhodes",
    "Organ",
    "Felt",
    "Waves",
    "Glass",
    "Wurlitzer",
    "Vibraphone",
    "Ice",
];
// The authored poster deal; deterministic in this preview so native comparisons
// are repeatable. A per-launch deal choice is a separate session preference.
const VISUAL: Color32 = Color32::from_rgb(232, 90, 155);
const VOICE: Color32 = Color32::from_rgb(245, 227, 69);
const CLOCK: Color32 = Color32::WHITE;
const TEMPO: Color32 = Color32::from_rgb(143, 199, 232);
const LABEL: Color32 = Color32::from_rgb(243, 184, 223);
const PANEL: Color32 = Color32::from_rgb(20, 20, 20);
const CAP: Color32 = Color32::from_rgb(28, 28, 27);
const REC: Color32 = Color32::from_rgb(228, 74, 31);

fn tint(ink: Color32, over: Color32) -> Color32 {
    let a = ink.to_array();
    let b = over.to_array();
    Color32::from_rgb(
        (a[0] as f32 * 0.2 + b[0] as f32 * 0.8).round() as u8,
        (a[1] as f32 * 0.2 + b[1] as f32 * 0.8).round() as u8,
        (a[2] as f32 * 0.2 + b[2] as f32 * 0.8).round() as u8,
    )
}
pub(super) fn box_rect(origin: Pos2, b: Box2) -> Rect {
    Rect::from_min_size(
        origin + egui::vec2(b.x as f32, b.y as f32),
        egui::vec2(b.w as f32, b.h as f32),
    )
}
fn points(p: &egui::Painter, origin: Pos2, pitch: f64, dots: &[f64], color: Color32) {
    let pitch = pitch as f32;
    for pair in dots.as_chunks::<2>().0.iter() {
        p.circle_filled(
            origin
                + egui::vec2(
                    (pair[0] as f32 + 0.5) * pitch,
                    (pair[1] as f32 + 0.5) * pitch,
                ),
            pitch * 0.42,
            color,
        );
    }
}
pub(super) fn natural(dpr: f64, height: f64) -> f64 {
    assets()
        .layout(
            2000.0,
            height,
            dpr,
            &Reserve {
                scenes: SCENES,
                sounds: SOUNDS,
                wide_time: false,
            },
        )
        .natural
}
pub(super) fn fitted_width(available: f64, height: f64, dpr: f64, single_row: bool) -> f64 {
    let natural = natural(dpr, height);
    let mut width = natural.min(available);
    if single_row {
        // A door that no longer fits returns beside the Display as a 44px cap.
        // Reserve that space before fitting again, just as the original flex rail.
        for _ in 0..4 {
            let layout = assets().layout(
                width,
                height,
                dpr,
                &Reserve {
                    scenes: SCENES,
                    sounds: SOUNDS,
                    wide_time: false,
                },
            );
            let missing = [Part::Sound, Part::Tempo, Part::Click]
                .iter()
                .filter(|id| !layout.zones.contains_key(id))
                .count();
            let next = natural.min(available - missing as f64 * 44.0);
            if next == width {
                break;
            }
            width = next;
        }
    }
    width
}
pub(super) struct Values<'a> {
    pub scene: &'a str,
    pub sound: &'a str,
    pub seconds: f64,
    pub bpm: f64,
    pub note: &'a str,
    pub key: &'a str,
    pub click: bool,
    pub click_beat: Option<f64>,
    pub recording: bool,
    pub playing: bool,
    pub can_play: bool,
    pub repeating: bool,
    pub beat: f64,
    pub length: f64,
    pub open: Option<Part>,
    pub reduced: bool,
}
pub(super) fn paint(ui: &egui::Ui, rect: Rect, values: &Values<'_>) -> Layout {
    let dpr = f64::from(ui.ctx().pixels_per_point());
    let mut scenes = SCENES.to_vec();
    scenes.push(values.scene);
    let mut sounds = SOUNDS.to_vec();
    sounds.push(values.sound);
    let layout = assets().layout(
        rect.width().into(),
        rect.height().into(),
        dpr,
        &Reserve {
            scenes: &scenes,
            sounds: &sounds,
            wide_time: values.seconds >= 600.0,
        },
    );
    let p = ui.painter().with_clip_rect(rect);
    let origin = rect.min;
    p.rect_filled(rect, 10.0, PANEL);
    for x in &layout.dividers {
        let dots = (0..17)
            .flat_map(|row| [0.0, row as f64])
            .collect::<Vec<_>>();
        points(
            &p,
            origin + egui::vec2(*x as f32, layout.top as f32),
            layout.pitch,
            &dots,
            Color32::WHITE.gamma_multiply(0.085),
        );
    }
    for (id, ink) in [
        (values.open, VOICE),
        (values.click.then_some(Part::Click), VISUAL),
    ] {
        if let Some(extent) = id.and_then(|id| layout.extents.get(&id)) {
            let pad = 2.0 * layout.pitch;
            let plate = Rect::from_min_size(
                origin + egui::vec2((extent[0] - pad) as f32, (layout.top - pad) as f32),
                egui::vec2(
                    (extent[1] - extent[0] + 2.0 * pad) as f32,
                    (21.0 * layout.pitch) as f32,
                ),
            );
            p.rect_filled(plate, 6.0, tint(ink, PANEL));
        }
    }
    for f in &layout.fields {
        let at = origin + egui::vec2(f.x as f32, f.y as f32);
        if f.field == Field::Mark {
            points(&p, at, f.pitch, &assets().mark.dots, Color32::WHITE);
            continue;
        }
        if f.field == Field::Click {
            let beat = values.click_beat;
            let angle = if values.click && !values.reduced {
                beat.map_or(0.0, |b| {
                    25.0_f64.to_radians() * (std::f64::consts::PI * b).cos()
                })
            } else {
                0.0
            };
            let metro = display::metronome(angle);
            let alpha = if values.click { 1.0 } else { 0.38 };
            let odd = values.click
                && values.reduced
                && beat.is_some_and(|b| b.floor().rem_euclid(2.0) == 1.0);
            for (dots, color) in [
                (&metro[0], Color32::WHITE),
                (
                    &metro[1],
                    if values.click { VISUAL } else { Color32::WHITE },
                ),
                (
                    &metro[2],
                    if !values.click {
                        Color32::WHITE
                    } else if odd {
                        VOICE
                    } else {
                        VISUAL
                    },
                ),
            ] {
                points(&p, at, f.pitch, dots, color.gamma_multiply(alpha));
            }
            continue;
        }
        let (text, color) = match f.field {
            Field::SceneLabel => ("visual".into(), LABEL),
            Field::SoundLabel => ("sound".into(), LABEL),
            Field::TimeLabel => ("time".into(), LABEL),
            Field::BpmLabel => ("bpm".into(), LABEL),
            Field::KeyLabel => (
                if values.note.is_empty() {
                    "key"
                } else {
                    "note"
                }
                .into(),
                LABEL,
            ),
            Field::Scene => (values.scene.into(), VISUAL),
            Field::Sound => (values.sound.into(), VOICE),
            Field::Time => (display::time_text(values.seconds), CLOCK),
            Field::Bpm => (format!("{:0.0}", values.bpm.max(0.0)), TEMPO),
            Field::Key => (
                if values.note.is_empty() {
                    values.key
                } else {
                    values.note
                }
                .replace('#', "♯"),
                TEMPO,
            ),
            _ => unreachable!(),
        };
        let font = assets().font(f.font);
        let text = font.fit(&text, f.columns);
        let zone = layout.zones[&f.part];
        let hovered = ui.rect_contains_pointer(box_rect(origin, zone));
        // labelTint(pink)=0.44 in note-deal.ts, lifted by STRENGTH.full.
        let color = if f.font == Font::Micro {
            color.gamma_multiply(if hovered || values.open == Some(f.part) {
                0.44 * 1.6
            } else {
                0.44
            })
        } else {
            color
        };
        let mut x = 0.0;
        for ch in text.chars() {
            let glyph = font.glyph(ch);
            let dots = glyph
                .dots
                .as_chunks::<2>()
                .0
                .iter()
                .filter(|v| x + v[0] < f.columns)
                .flat_map(|v| [x + v[0], v[1]])
                .collect::<Vec<_>>();
            points(&p, at, f.pitch, &dots, color);
            x += glyph.w + 1.0;
        }
    }
    for (&id, &b) in &layout.caps {
        let (key, ink, alpha, active) = match id {
            Part::Rec => (
                if values.recording { "rec" } else { "recRing" },
                if values.recording {
                    REC
                } else {
                    Color32::WHITE
                },
                if values.recording { 1.0 } else { 0.5 },
                values.recording,
            ),
            Part::Play => (
                if values.playing { "stop" } else { "play" },
                Color32::WHITE,
                if values.playing || values.can_play {
                    1.0
                } else {
                    0.5
                },
                false,
            ),
            Part::Loop => (
                "loop",
                if values.repeating {
                    VOICE
                } else {
                    Color32::WHITE
                },
                if values.repeating { 1.0 } else { 0.5 },
                values.repeating,
            ),
            _ => unreachable!(),
        };
        let rect = box_rect(origin, b);
        p.rect_filled(rect, 6.0, if active { tint(ink, CAP) } else { CAP });
        let glyph = &assets().transport[key];
        let (w, h, dots) = if id == Part::Loop {
            let turn =
                if values.repeating && values.playing && values.length > 0.0 && !values.reduced {
                    values.beat.rem_euclid(values.length) / values.length * 360.0
                } else {
                    0.0
                };
            (16.0, 16.0, loop_points(turn, glyph))
        } else {
            (glyph.w, glyph.h, glyph.dots.clone())
        };
        let at = origin
            + egui::vec2(
                ((b.x + (b.w - w * layout.pitch) / 2.0) * dpr).round() as f32 / dpr as f32,
                ((b.y + (b.h - h * layout.pitch) / 2.0) * dpr).round() as f32 / dpr as f32,
            );
        points(&p, at, layout.pitch, &dots, ink.gamma_multiply(alpha));
    }
    layout
}
fn loop_points(deg: f64, glyph: &display::Glyph) -> Vec<f64> {
    let angle = deg.rem_euclid(360.0).round().to_radians();
    let mut dots = Vec::new();
    for r in 0..16 {
        for c in 0..16 {
            let dx = c as f64 - 7.5;
            let dy = r as f64 - 7.5;
            let sx = (4.5 + angle.cos() * dx + angle.sin() * dy + 0.5).floor();
            let sy = (5.5 - angle.sin() * dx + angle.cos() * dy + 0.5).floor();
            if glyph
                .dots
                .as_chunks::<2>()
                .0
                .iter()
                .any(|v| v[0] == sx && v[1] == sy)
            {
                dots.extend([c as f64, r as f64]);
            }
        }
    }
    dots
}

pub(super) fn icon(
    ui: &mut egui::Ui,
    rect: Rect,
    name: &str,
    key: &str,
    enabled: bool,
    on: bool,
    pitch: f64,
) -> egui::Response {
    let response = control(ui, rect, name, enabled);
    let phone = ui.max_rect().width() <= 700.0;
    let size = if phone {
        egui::vec2(34.0, 30.0)
    } else {
        egui::vec2(36.0, 38.0)
    };
    let cap = Rect::from_center_size(rect.center(), size);
    let p = ui.painter();
    p.rect_filled(cap, 6.0, if on { tint(VOICE, CAP) } else { CAP });
    let glyph = &assets().icons[key];
    let origin =
        cap.center() - egui::vec2((glyph.w * pitch) as f32, (glyph.h * pitch) as f32) / 2.0;
    let alpha = if !enabled {
        0.25
    } else if on || response.hovered() {
        1.0
    } else {
        0.5
    };
    points(
        p,
        origin,
        pitch,
        &glyph.dots,
        if on { VOICE } else { Color32::WHITE }.gamma_multiply(alpha),
    );
    response.on_hover_text(name)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn transparent_doors_keep_the_authored_hit_area_with_long_accessible_names() {
        let ctx = egui::Context::default();
        let rect = Rect::from_min_size(egui::pos2(50.0, 50.0), egui::vec2(44.0, 52.0));
        ctx.run_ui(egui::RawInput::default(), |ui| {
            let response = control(
                ui,
                rect,
                "Finish recording loop and return to playing",
                true,
            );
            assert_eq!(
                response.rect, rect,
                "An accessible label must not resize the invisible door over the authored cap."
            );
        })
        .textures_delta
        .clear();
    }
    fn same_json(actual: &Value, expected: &Value) {
        match (actual, expected) {
            (Value::Number(a), Value::Number(b)) => assert!(
                (a.as_f64().unwrap() - b.as_f64().unwrap()).abs() < 1e-9,
                "{a} != {b}"
            ),
            (Value::Array(a), Value::Array(b)) => {
                assert_eq!(a.len(), b.len());
                for (a, b) in a.iter().zip(b) {
                    same_json(a, b);
                }
            }
            (Value::Object(a), Value::Object(b)) => {
                assert_eq!(a.len(), b.len());
                for (key, a) in a {
                    same_json(a, &b[key]);
                }
            }
            _ => assert_eq!(actual, expected),
        }
    }
    #[test]
    fn layout_and_hit_zones_match_original_renderer_at_every_reference_size() {
        let reference: Value =
            serde_json::from_str(include_str!("../../../assets/display-reference.json")).unwrap();
        let scenes = reference["scenes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s.as_str().unwrap())
            .collect::<Vec<_>>();
        let sounds = reference["sounds"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s.as_str().unwrap())
            .collect::<Vec<_>>();
        for case in reference["cases"].as_array().unwrap() {
            let d = case["dpr"].as_f64().unwrap();
            let actual = assets().layout(
                case["width"].as_f64().unwrap(),
                case["height"].as_f64().unwrap(),
                d,
                &Reserve {
                    scenes: &scenes,
                    sounds: &sounds,
                    wide_time: case["time"].as_f64().unwrap() >= 600.0,
                },
            );
            let expected = &case["layout"];
            assert_eq!(actual.natural, expected["natural"].as_f64().unwrap());
            let actual = serde_json::to_value(actual).unwrap();
            same_json(&actual["zones"], &expected["zones"]);
            let close = |a: f64, b: f64| assert!((a - b).abs() < 1e-9, "{a} != {b} at {case}");
            close(
                actual["pitch"].as_f64().unwrap() * d,
                expected["pitch"].as_f64().unwrap(),
            );
            close(
                actual["top"].as_f64().unwrap() * d,
                expected["top"].as_f64().unwrap(),
            );
            for f in actual["fields"].as_array().unwrap() {
                let name = f["field"].as_str().unwrap();
                if name == "click" {
                    continue;
                }
                let e = &expected["fields"][name];
                assert!(!e.is_null(), "missing original field {name}");
                assert_eq!(f["font"], e["font"]);
                close(f["x"].as_f64().unwrap() * d, e["x"].as_f64().unwrap());
                close(f["y"].as_f64().unwrap() * d, e["y"].as_f64().unwrap());
                close(f["pitch"].as_f64().unwrap() * d, e["p"].as_f64().unwrap());
                close(f["columns"].as_f64().unwrap(), e["cols"].as_f64().unwrap());
            }
        }
    }
    #[test]
    fn pendulum_matches_original_raster_including_overlap_order() {
        let reference: Value =
            serde_json::from_str(include_str!("../../../assets/display-reference.json")).unwrap();
        for case in reference["metronomes"].as_array().unwrap() {
            let actual = display::metronome(case["angle"].as_f64().unwrap());
            for (group, name) in ["body", "arm", "weight"].into_iter().enumerate() {
                same_json(&serde_json::to_value(&actual[group]).unwrap(), &case[name]);
            }
        }
        assert_eq!(display::time_text(59.999), "0:59.9");
        assert_eq!(display::time_text(600.01), "10:00.0");
        assert_eq!(assets().small.fit("Grand piano", 10.0), "…");
    }
    #[test]
    fn original_doors_stay_reachable_and_operate_native_controls_after_resizing() {
        for (width, dpr) in [
            (1440.0, 1.0),
            (1000.0, 1.0),
            (961.0, 2.0),
            (960.0, 2.0),
            (740.0, 2.0),
        ] {
            let ctx = egui::Context::default();
            ctx.set_pixels_per_point(dpr);
            let (_renderer, port) = note_native_audio::render::Renderer::new(48000).unwrap();
            let host = Host::interactive(port, 48000, None).unwrap();
            let (handle, receiver) = Handle::for_test(128);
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
                        screen_rect: Some(Rect::from_min_size(
                            Pos2::ZERO,
                            egui::vec2(width, 900.0),
                        )),
                        events,
                        ..Default::default()
                    },
                    |ui| app.instrument_ui(ui, &status, true),
                )
                .textures_delta
                .clear();
            };
            for _ in 0..2 {
                draw(&mut app, vec![]);
            }
            let geometry = evidence.lock().unwrap().layout.clone();
            let click = &geometry["metronome"];
            let click = Rect::from_min_size(
                egui::pos2(
                    click["x"].as_f64().unwrap() as f32,
                    click["y"].as_f64().unwrap() as f32,
                ),
                egui::vec2(
                    click["width"].as_f64().unwrap() as f32,
                    click["height"].as_f64().unwrap() as f32,
                ),
            );
            let sound = app.sound_panel_rect.unwrap();
            let tempo = app.play_panel_rect.unwrap();
            let targets = [
                sound,
                tempo,
                click,
                app.record_rect.unwrap(),
                app.loop_play_rect.unwrap(),
                app.repeat_rect.unwrap(),
            ];
            let bounds = Rect::from_min_size(Pos2::ZERO, egui::vec2(width, 900.0));
            for a in targets {
                assert!(bounds.contains_rect(a));
                assert!(a.width() >= 43.99 && a.height() >= 43.99);
            }
            for (i, a) in targets.iter().enumerate() {
                for b in targets.iter().skip(i + 1) {
                    assert!(
                        !a.shrink(0.1).intersects(b.shrink(0.1)),
                        "overlap at width {width}: {a:?}, {b:?}"
                    );
                }
            }
            let tap = |app: &mut App, point| {
                for pressed in [true, false] {
                    draw(
                        app,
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
            };
            tap(&mut app, click.center());
            assert!(
                receiver.try_iter().any(|c| matches!(c, Command::ClickTap)),
                "The Display's metronome must reach the existing Rust controller."
            );
            tap(&mut app, sound.center());
            assert!(app.instrument.sound_open());
            tap(&mut app, tempo.center());
            assert!(app.instrument.play_open() && !app.instrument.sound_open());
        }
    }
}
