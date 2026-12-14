//! Original NOTE Display geometry, independent of canvas, egui and audio.
//! Ported from src/ui/note-display.ts. Coordinates are logical pixels; fitting
//! and rounding happen in device pixels, as on the authored display.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Deserialize)]
pub struct Glyph {
    pub w: f64,
    #[serde(default)]
    pub h: f64,
    pub dots: Vec<f64>,
}
#[derive(Debug, Deserialize)]
pub struct Face {
    pub rows: usize,
    #[serde(flatten)]
    pub glyphs: BTreeMap<String, Glyph>,
}
impl Face {
    pub fn glyph(&self, ch: char) -> &Glyph {
        self.glyphs
            .get(&ch.to_string())
            .or_else(|| self.glyphs.get("?"))
            .unwrap_or_else(|| &self.glyphs[" "])
    }
    pub fn measure(&self, text: &str) -> f64 {
        (text.chars().map(|c| self.glyph(c).w + 1.0).sum::<f64>() - 1.0).max(0.0)
    }
    pub fn fit(&self, text: &str, columns: f64) -> String {
        if self.measure(text) <= columns {
            return text.into();
        }
        let mut s = text.to_owned();
        while !s.is_empty() && self.measure(&format!("{}…", s.trim_end())) > columns {
            s.pop();
        }
        format!("{}…", s.trim_end())
    }
}
#[derive(Debug, Deserialize)]
pub struct Assets {
    pub small: Face,
    pub big: Face,
    pub micro: Face,
    pub transport: BTreeMap<String, Glyph>,
    pub icons: BTreeMap<String, Glyph>,
    pub mark: Glyph,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Part {
    About,
    Scene,
    Sound,
    Time,
    Tempo,
    Click,
    Rec,
    Play,
    Loop,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Field {
    Mark,
    SceneLabel,
    Scene,
    SoundLabel,
    Sound,
    TimeLabel,
    Time,
    BpmLabel,
    Bpm,
    KeyLabel,
    Key,
    Click,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Font {
    Small,
    Big,
    Micro,
    Mark,
}
#[derive(Clone, Copy, Debug, Serialize)]
pub struct Box2 {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}
#[derive(Clone, Debug, Serialize)]
pub struct Placement {
    pub field: Field,
    pub part: Part,
    pub font: Font,
    pub x: f64,
    pub y: f64,
    pub pitch: f64,
    pub columns: f64,
}
#[derive(Clone, Debug, Serialize)]
pub struct Layout {
    pub tier: &'static str,
    pub natural: f64,
    pub pitch: f64,
    pub top: f64,
    pub fields: Vec<Placement>,
    pub caps: BTreeMap<Part, Box2>,
    pub zones: BTreeMap<Part, Box2>,
    pub extents: BTreeMap<Part, [f64; 2]>,
    pub dividers: Vec<f64>,
}
pub struct Reserve<'a> {
    pub scenes: &'a [&'a str],
    pub sounds: &'a [&'a str],
    pub wide_time: bool,
}
#[derive(Clone, Copy)]
struct Tier {
    name: &'static str,
    scene: f64,
    sound: bool,
    tempo: bool,
    click: bool,
    time: u8,
    mark: bool,
}
const TIERS: [Tier; 11] = [
    Tier {
        name: "full",
        scene: f64::INFINITY,
        sound: true,
        tempo: true,
        click: true,
        time: 2,
        mark: true,
    },
    Tier {
        name: "short",
        scene: 40.0,
        sound: true,
        tempo: true,
        click: true,
        time: 2,
        mark: true,
    },
    Tier {
        name: "no-sound",
        scene: f64::INFINITY,
        sound: false,
        tempo: true,
        click: true,
        time: 2,
        mark: true,
    },
    Tier {
        name: "no-sound-short",
        scene: 40.0,
        sound: false,
        tempo: true,
        click: true,
        time: 2,
        mark: true,
    },
    Tier {
        name: "least",
        scene: 31.0,
        sound: false,
        tempo: true,
        click: true,
        time: 2,
        mark: true,
    },
    Tier {
        name: "no-click",
        scene: 31.0,
        sound: false,
        tempo: true,
        click: false,
        time: 2,
        mark: true,
    },
    Tier {
        name: "no-tempo",
        scene: 31.0,
        sound: false,
        tempo: false,
        click: false,
        time: 2,
        mark: true,
    },
    Tier {
        name: "small-time",
        scene: 31.0,
        sound: false,
        tempo: false,
        click: false,
        time: 1,
        mark: true,
    },
    Tier {
        name: "no-time",
        scene: 31.0,
        sound: false,
        tempo: false,
        click: false,
        time: 0,
        mark: true,
    },
    Tier {
        name: "no-scene",
        scene: 0.0,
        sound: false,
        tempo: false,
        click: false,
        time: 0,
        mark: true,
    },
    Tier {
        name: "no-mark",
        scene: 0.0,
        sound: false,
        tempo: false,
        click: false,
        time: 2,
        mark: false,
    },
];
type PlacedPart = (Part, Vec<(Field, f64, f64)>);
struct Plan {
    tier: Tier,
    ps: f64,
    pb: f64,
    parts: Vec<PlacedPart>,
    content: f64,
}
impl Assets {
    pub fn font(&self, font: Font) -> &Face {
        match font {
            Font::Small | Font::Mark => &self.small,
            Font::Big => &self.big,
            Font::Micro => &self.micro,
        }
    }
    fn plan(&self, t: Tier, ps: f64, dpr: f64, height: f64, reserve: &Reserve<'_>) -> Plan {
        let pb = (ps * 16.0 / 11.0).round().max(3.0);
        let s = |v: &str| self.small.measure(v) * ps;
        let l = |v: &str| self.micro.measure(v) * ps;
        let mut parts = Vec::new();
        if t.mark {
            parts.push((
                Part::About,
                vec![(Field::Mark, self.mark.w * ps / 2.0, 0.0)],
            ));
        }
        if t.scene > 0.0 {
            let cols = reserve
                .scenes
                .iter()
                .map(|v| self.small.measure(v))
                .fold(self.micro.measure("visual"), f64::max);
            parts.push((
                Part::Scene,
                vec![(Field::Scene, cols.min(t.scene) * ps, 0.0)],
            ));
        }
        if t.sound {
            let width = reserve
                .sounds
                .iter()
                .map(|v| s(v))
                .fold(l("sound"), f64::max);
            parts.push((Part::Sound, vec![(Field::Sound, width, 0.0)]));
        }
        let code = if reserve.wide_time {
            "00:00.0"
        } else {
            "0:00.0"
        };
        if t.time > 0 {
            parts.push((
                Part::Time,
                vec![(
                    Field::Time,
                    if t.time == 1 {
                        l("time").max(s(code))
                    } else {
                        self.big.measure(code) * pb
                    },
                    0.0,
                )],
            ));
        }
        if t.tempo {
            parts.push((
                Part::Tempo,
                vec![
                    (Field::Bpm, l("bpm").max(s("000")), 7.0 * ps),
                    (Field::Key, s("F♯ minor"), 0.0),
                ],
            ));
        }
        if t.click {
            parts.push((Part::Click, vec![(Field::Click, 15.0 * ps, 0.0)]));
        }
        let cap_width = if height < 48.0 { 34.0 } else { 36.0 };
        // Transport is split into its three parts after its group is positioned.
        parts.push((
            Part::Rec,
            vec![(Field::Mark, (88.0 + cap_width) * dpr, 0.0)],
        ));
        let content = parts
            .iter()
            .flat_map(|(_, items)| items)
            .map(|(_, w, after)| w + after)
            .sum();
        Plan {
            tier: t,
            ps,
            pb,
            parts,
            content,
        }
    }
    pub fn layout(&self, width: f64, height: f64, dpr: f64, reserve: &Reserve<'_>) -> Layout {
        assert!(
            width.is_finite()
                && height.is_finite()
                && dpr.is_finite()
                && width > 0.0
                && height > 0.0
                && dpr > 0.0
        );
        let w = (width * dpr).round();
        let h = (height * dpr).round();
        let ps_max = ((h - 2.0 * (4.0 * dpr).round()) / 17.0).floor().max(2.0);
        let pad_of = |ps: f64| (4.0 * ps).max((12.0 * dpr).round());
        let tries = [
            (0, 0),
            (0, 1),
            (1, 1),
            (2, 1),
            (2, 2),
            (3, 1),
            (3, 2),
            (4, 1),
            (4, 2),
            (5, 1),
            (5, 2),
            (6, 1),
            (6, 2),
            (7, 1),
            (7, 2),
            (8, 1),
            (8, 2),
            (9, 1),
            (9, 2),
            (10, 1),
            (10, 2),
        ];
        let pick = tries
            .into_iter()
            .find_map(|(tier, down)| {
                let ps = ps_max
                    .min((1.5 * dpr).round().max(2.0))
                    .max(ps_max - f64::from(down));
                let p = self.plan(TIERS[tier], ps, dpr, height, reserve);
                let room = w - 2.0 * pad_of(ps) - p.content;
                let gaps = (p.parts.len() - 1) as f64;
                let gap = room / gaps;
                let keeps44 = p.parts.iter().enumerate().all(|(i, (_, items))| {
                    let middle = i > 0 && i < p.parts.len() - 1;
                    let width = items.iter().map(|(_, w, a)| w + a).sum::<f64>();
                    width
                        + gap / if middle { 1.0 } else { 2.0 }
                        + if middle { 0.0 } else { pad_of(ps) }
                        >= 44.0 * dpr
                });
                (room >= 8.0 * ps * gaps && keeps44).then_some(p)
            })
            .unwrap_or_else(|| self.plan(TIERS[10], (ps_max - 2.0).max(2.0), dpr, height, reserve));
        let full = self.plan(TIERS[0], ps_max, dpr, height, reserve);
        let natural =
            ((2.0 * pad_of(ps_max) + full.content + (full.parts.len() - 1) as f64 * 9.0 * ps_max)
                / dpr)
                .ceil();
        let Plan {
            tier,
            ps,
            pb,
            parts,
            content,
        } = pick;
        let gaps = (parts.len() - 1) as f64;
        let room = w - 2.0 * pad_of(ps) - content;
        let gap = (8.0 * ps).max((room / gaps.max(1.0)).min(30.0 * ps));
        let span = content + gap * gaps;
        let top = ((h - 17.0 * ps) / 2.0).round();
        let low = top + 9.0 * ps;
        let big = top + 16.0 * ps - 11.0 * pb;
        let mut x = (pad_of(ps) + ((w - 2.0 * pad_of(ps) - span) / 2.0).max(0.0)).round();
        let mut fields = Vec::new();
        let mut caps = BTreeMap::new();
        let mut extents = Vec::new();
        for (part, items) in parts {
            let start = x;
            if part == Part::Rec {
                let (cw, ch) = if height < 48.0 {
                    (34.0, 30.0)
                } else {
                    (36.0, 38.0)
                };
                for (i, id) in [Part::Rec, Part::Play, Part::Loop].into_iter().enumerate() {
                    let cx = (x + i as f64 * 44.0 * dpr).round();
                    caps.insert(
                        id,
                        Box2 {
                            x: cx / dpr,
                            y: (top + 8.0 * ps - ch * dpr / 2.0).round() / dpr,
                            w: cw,
                            h: ch,
                        },
                    );
                    extents.push((id, cx, cx + cw * dpr, true));
                }
                x += items[0].1;
            } else {
                for (field, width, after) in items {
                    let cols = (width / ps).round().max(1.0);
                    let (font, y, pitch) = match field {
                        Field::Mark => (Font::Mark, top, ps / 2.0),
                        Field::Click => (Font::Small, top, ps),
                        Field::Time if tier.time == 2 => (Font::Big, big, pb),
                        _ => (Font::Small, low, ps),
                    };
                    fields.push(Placement {
                        field,
                        part,
                        font,
                        x: x / dpr,
                        y: y / dpr,
                        pitch: pitch / dpr,
                        columns: if font == Font::Mark {
                            self.mark.w
                        } else if font == Font::Big {
                            (width / pb).round()
                        } else {
                            cols
                        },
                    });
                    let label = match field {
                        Field::Scene => Some(Field::SceneLabel),
                        Field::Sound => Some(Field::SoundLabel),
                        Field::Time if tier.time == 1 => Some(Field::TimeLabel),
                        Field::Bpm => Some(Field::BpmLabel),
                        Field::Key => Some(Field::KeyLabel),
                        _ => None,
                    };
                    if let Some(field) = label {
                        fields.push(Placement {
                            field,
                            part,
                            font: Font::Micro,
                            x: x / dpr,
                            y: (top + ps) / dpr,
                            pitch: ps / dpr,
                            columns: cols,
                        });
                    }
                    x += width + after;
                }
                extents.push((part, start, x, false));
            }
            x += gap;
        }
        let mut zones = BTreeMap::new();
        let mut dividers = Vec::new();
        let css = |v: f64| (v / dpr * 10.0).round() / 10.0;
        for (i, &(part, x0, x1, cap)) in extents.iter().enumerate() {
            let mut z0 = if i == 0 {
                0.0
            } else {
                (extents[i - 1].2 + x0) / 2.0
            };
            let mut z1 = extents.get(i + 1).map_or(w, |next| (x1 + next.1) / 2.0);
            if z1 - z0 < 44.0 * dpr {
                z0 = (z0 - (44.0 * dpr - (z1 - z0)) / 2.0).max(0.0);
                z1 = (z0 + 44.0 * dpr).min(w);
            }
            zones.insert(
                part,
                Box2 {
                    x: css(z0),
                    y: 0.0,
                    w: css(z1 - z0),
                    h: css(h),
                },
            );
            if i > 0 && !(cap && extents[i - 1].3) {
                dividers.push(((extents[i - 1].2 + x0) / 2.0 / ps).round() * ps / dpr);
            }
        }
        Layout {
            tier: tier.name,
            natural,
            pitch: ps / dpr,
            top: top / dpr,
            fields,
            caps,
            zones,
            dividers,
            extents: extents
                .into_iter()
                .map(|(id, x0, x1, _)| (id, [x0 / dpr, x1 / dpr]))
                .collect(),
        }
    }
}

pub fn time_text(seconds: f64) -> String {
    let t = (seconds.max(0.0) * 10.0 + 1e-6).floor() as u64;
    format!("{}:{:02}.{}", t / 600, t / 10 % 60, t % 10)
}

/// Same cached tenth-degree raster as display-glyphs.ts, including overlap order.
pub fn metronome(angle: f64) -> [Vec<f64>; 3] {
    let angle = (angle * 1800.0 / std::f64::consts::PI).round() * std::f64::consts::PI / 1800.0;
    let mut seen = std::collections::BTreeSet::new();
    let mut out: [Vec<f64>; 3] = std::array::from_fn(|_| Vec::new());
    let mut put = |group: usize, c: f64, r: f64| {
        let (c, r) = (c as i32, r as i32);
        if (0..15).contains(&c) && (0..17).contains(&r) && seen.insert((c, r)) {
            out[group].extend([c as f64, r as f64]);
        }
    };
    let round = |v: f64| (v + 0.5).floor();
    let wc = round(7.0 + angle.sin() * 7.0);
    let wr = round(13.0 - angle.cos() * 7.0);
    for (dc, dr) in [(-1., 0.), (0., 0.), (1., 0.), (-1., 1.), (0., 1.), (1., 1.)] {
        put(2, wc + dc, wr + dr);
    }
    for t in 0..=22 {
        let t = t as f64 / 2.0;
        put(
            1,
            round(7.0 + angle.sin() * t),
            round(13.0 - angle.cos() * t),
        );
    }
    for r in 0..17 {
        let half = 2.0 + 5.0 * r as f64 / 16.0;
        let a = round(7.0 - half);
        let b = round(7.0 + half);
        put(0, a, r as f64);
        put(0, b, r as f64);
        if r == 0 || r == 16 {
            for c in a as i32..=b as i32 {
                put(0, c as f64, r as f64);
            }
        }
    }
    out
}
