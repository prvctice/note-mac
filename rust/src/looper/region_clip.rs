//! Complete musical parts, independent of either UI. Clipboard v2 retains take
//! alternatives and reversible timing; stored song documents remain version 2.
use super::*;
use loop_format::{MoveLane, TrackControls};
use std::collections::BTreeSet;
const MAX_ID: f64 = 9_007_199_254_740_991.0;
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RegionClipNote {
    pub beat: f64,
    pub duration: f64,
    pub midi: f64,
    pub velocity: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raw: Option<f64>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ClipRegion {
    pub track: usize,
    pub start: f64,
    pub end: f64,
    pub notes: Vec<RegionClipNote>,
    /// An audio part: its take, and where the take's first sample sits
    /// (relative, like the part). The paste plays the same take file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio: Option<AudioClip>,
    /// A live loop's end (relative, like the part).
    #[serde(default, rename = "loopEnd", skip_serializing_if = "Option::is_none")]
    pub loop_end: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub take: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active: Option<bool>,
    /// The part's recorded wheels and knobs (relative, like the part). On a
    /// track whose instrument or effects have no such control, a lane waits
    /// unheard, as in a part moved there.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub wheels: Vec<WheelPoint>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub moves: Vec<MoveLane>,
}
/// Both wheels between `lo` and `hi`, with where they stood at `lo`.
fn clip_wheels(points: &[WheelPoint], lo: f64, hi: f64) -> Vec<WheelPoint> {
    let inside = points.iter().filter(|p| p.beat >= lo && p.beat <= hi);
    let before = points.iter().rev().find(|p| p.beat < lo);
    before
        .filter(|_| !points.iter().any(|p| p.beat == lo))
        .map(|p| WheelPoint { beat: lo, ..*p })
        .into_iter()
        .chain(inside.copied())
        .collect()
}
fn valid_wheels(points: &[WheelPoint]) -> bool {
    points.len() <= loop_format::MAX_WHEEL_POINTS
        && points.iter().all(|p| {
            (0.0..=MAX_BEATS).contains(&p.beat)
                && p.bend <= 16383
                && p.pad_y.is_none_or(|v| v <= 127)
        })
        && points.windows(2).all(|p| p[0].beat <= p[1].beat)
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Clip {
    pub kind: String,
    pub version: u8,
    pub regions: Vec<ClipRegion>,
}
#[derive(Clone, Debug, Default)]
pub struct PastedRegion {
    pub track: Option<f64>,
    pub notes: Vec<RegionClipNote>,
    pub span: Option<[f64; 2]>,
}
#[derive(Clone, Debug)]
pub struct PastedClip {
    pub regions: Vec<PastedRegion>,
    /// Legacy permissive input and complete, strictly validated parts use
    /// separate admission paths. An invalid v2 must never fall back to v1.
    pub complete: Option<Clip>,
}
fn identity(n: f64) -> bool {
    n.is_finite() && (1.0..=MAX_ID).contains(&n) && n.fract() == 0.0
}
impl Clip {
    pub fn from_value(value: &serde_json::Value, tracks: usize) -> Option<Self> {
        complete_from_value(value, tracks)
    }
    pub fn valid(&self, tracks: usize) -> bool {
        if self.kind != "note-regions"
            || self.version != 2
            || self.regions.is_empty()
            || self.regions.len() > MAX_NOTES
        {
            return false;
        }
        let mut count = 0usize;
        let mut groups: BTreeMap<u64, (usize, usize)> = BTreeMap::new();
        for r in &self.regions {
            count = count.saturating_add(r.notes.len());
            // A part is notes, or one audio take: never both, never neither.
            let audio_ok = r.audio.as_ref().is_none_or(|a| {
                loop_format::valid_audio_id(&a.id)
                    && loop_format::valid_audio_at(a.at)
                    && a.tempo.is_none_or(loop_format::valid_audio_tempo)
            });
            if r.track >= tracks
                || !loop_format::valid_span([r.start, r.end])
                || r.notes.is_empty() == r.audio.is_none()
                || !audio_ok
                || r.loop_end
                    .is_some_and(|e| !loop_format::valid_loop([r.start, r.end], e))
                || r.audio.is_some() && !(r.wheels.is_empty() && r.moves.is_empty())
                || !valid_wheels(&r.wheels)
                || !loop_format::valid_moves(&r.moves, 0.0)
                || count > MAX_NOTES
            {
                return false;
            }
            match r.group {
                Some(g) if identity(g) && r.take.is_some_and(identity) && r.active.is_some() => {
                    let v = groups.entry(g.to_bits()).or_default();
                    v.0 += 1;
                    v.1 += usize::from(r.active == Some(true));
                }
                None if r.take.is_none() && r.active.is_none() => {}
                _ => return false,
            }
            for n in &r.notes {
                if !n.beat.is_finite()
                    || n.beat.abs() > MAX_BEATS
                    || n.raw.is_some_and(|r| !r.is_finite() || r.abs() > MAX_BEATS)
                    || !n.duration.is_finite()
                    || !(0.0..=MAX_BEATS).contains(&n.duration)
                    || !n.midi.is_finite()
                    || !(0.0..=127.0).contains(&n.midi)
                    || n.midi.fract() != 0.0
                    || !n.velocity.is_finite()
                    || !(0.0..=1.0).contains(&n.velocity)
                {
                    return false;
                }
            }
        }
        groups
            .values()
            .all(|&(members, active)| members >= 2 && active == 1)
    }
    pub fn note_count(&self) -> usize {
        self.regions.iter().map(|r| r.notes.len()).sum()
    }
    /// The notes the clip sounds once pasted, live loops' repeats included.
    pub fn expanded_count(&self) -> usize {
        self.regions
            .iter()
            .map(|r| {
                let span = [r.start, r.end];
                let repeats = r.loop_end.map_or(0, |e| loop_format::repeat_count(span, e));
                r.notes.len() * (1 + repeats)
            })
            .sum()
    }
    /// Whether the clip holds an audio part.
    pub fn has_audio(&self) -> bool {
        self.regions.iter().any(|r| r.audio.is_some())
    }
    pub fn placement_limits(&self) -> Option<[f64; 2]> {
        let mut limits = [0.0, MAX_BEATS];
        for r in &self.regions {
            limits[0] = max(limits[0], -r.start);
            limits[1] = min(limits[1], MAX_BEATS - r.loop_end.unwrap_or(r.end));
            if let Some(a) = &r.audio {
                limits[0] = max(limits[0], -MAX_BEATS - a.at);
                limits[1] = min(limits[1], MAX_BEATS - a.at);
            }
            for n in &r.notes {
                for beat in [Some(n.beat), n.raw].into_iter().flatten() {
                    limits[0] = max(limits[0], -beat);
                    limits[1] = min(limits[1], MAX_BEATS - 0.02 - beat);
                }
            }
        }
        (limits[0] <= limits[1]).then_some(limits)
    }
}
impl State {
    pub(super) fn copy_regions(&self, indexes: &[f64], bar: f64) -> Option<Clip> {
        let mut picked = Vec::new();
        let mut seen = BTreeSet::new();
        for &index in indexes {
            if !index.is_finite() || index.fract() != 0.0 || index < 0.0 {
                continue;
            }
            let Some(layer) = self.layers.get(index as usize) else {
                continue;
            };
            if let Some(group) = layer.group.filter(|g| *g != 0.0) {
                if self.recording_group(group) {
                    continue;
                }
                for (i, l) in self.layers.iter().enumerate() {
                    if l.group == Some(group) && seen.insert(i) {
                        picked.push(i);
                    }
                }
            } else {
                if seen.insert(index as usize) {
                    picked.push(index as usize);
                }
            }
        }
        if picked.is_empty() {
            return None;
        }
        let origin = picked.iter().fold(f64::INFINITY, |at, &i| {
            min(at, self.layer_bounds(i, bar).start)
        });
        let regions = picked
            .into_iter()
            .map(|i| {
                let l = &self.layers[i];
                let b = self.layer_bounds(i, bar);
                let mut wheels = clip_wheels(&l.wheels, b.start, b.end);
                for p in &mut wheels {
                    p.beat -= origin;
                }
                let moves = l.moves.iter().filter_map(|lane| {
                    let mut points = movement::clip(lane, b.start, b.end);
                    for p in &mut points {
                        p[0] -= origin;
                    }
                    let to = lane.to.clone();
                    (!points.is_empty()).then_some(MoveLane { to, points })
                });
                ClipRegion {
                    track: l.track as usize,
                    start: b.start - origin,
                    end: b.end - origin,
                    audio: l.audio.clone().map(|mut a| {
                        a.at -= origin;
                        a
                    }),
                    loop_end: l.loop_end.map(|e| e - origin),
                    group: l.group,
                    take: l.take,
                    active: l.active,
                    wheels,
                    moves: moves.collect(),
                    // A trimmed part copies the notes that sound.
                    notes: l
                        .notes
                        .iter()
                        .filter(|n| loop_format::sounds(l, n))
                        .map(|n| RegionClipNote {
                            beat: n.beat - origin,
                            duration: n.duration,
                            midi: n.midi,
                            velocity: n.velocity,
                            raw: n.raw.map(|v| v - origin),
                        })
                        .collect(),
                }
            })
            .collect();
        let clip = Clip {
            kind: "note-regions".into(),
            version: 2,
            regions,
        };
        clip.valid(self.config.tracks).then_some(clip)
    }
}

/// Recall can also bring the instrument's settings and gestures. A plain
/// KeepPhrase (used by the web player) copies the armed track instead.
pub(super) struct Keep {
    pub instrument: InstrumentId,
    pub performance: Option<Performance>,
}
pub(super) struct Performance {
    pub alternative: bool,
    pub source: Option<usize>,
    pub controls: Option<TrackControls>,
    pub wheels: Vec<WheelPoint>,
    pub moves: Vec<MoveLane>,
}
fn valid_sound(instrument: &InstrumentId, controls: Option<&TrackControls>) -> bool {
    if instrument.0.len() > 200 {
        return false;
    }
    let Ok(id) = String::from_utf16(&instrument.0) else {
        return false;
    };
    loop_format::valid_character_id(&id) && controls.is_none_or(|c| c.instrument == id && c.valid())
}
impl Performance {
    fn valid(&self, region: &ClipRegion, id: &InstrumentId) -> bool {
        let span = region.end - region.start;
        valid_sound(id, self.controls.as_ref())
            && region.loop_end.is_none()
            && region.notes.iter().all(|n| {
                n.beat >= region.start
                    && n.duration >= 0.02
                    && n.beat + n.duration <= region.end + 1e-9
                    && n.raw.is_none()
            })
            && valid_wheels(&self.wheels)
            && self.wheels.iter().all(|p| p.beat <= span)
            && loop_format::valid_moves(&self.moves, 0.0)
            && self
                .moves
                .iter()
                .all(|l| l.points.iter().all(|p| p[0] <= span))
    }
}

enum Alternate {
    Pair { original: usize },
    Append { group: f64, take: f64 },
}
/// One target decision shared by the review and the commit. Borrow the
/// tracks so testing availability never clones the song or its note data.
struct Targets<'a> {
    layers: &'a [Layer],
    kinds: &'a [TrackKind],
    muted: &'a [bool],
    quant: &'a [f64],
    instruments: &'a [Option<InstrumentId>],
    sound: Option<&'a loop_format::SongSound>,
    used: usize,
}
impl Targets<'_> {
    fn alternate(
        &self,
        t: usize,
        id: &InstrumentId,
        controls: Option<&TrackControls>,
    ) -> Option<Alternate> {
        let suitable = |i| {
            self.kinds.get(i) == Some(&TrackKind::Midi)
                && self.muted.get(i) == Some(&false)
                && self.quant.get(i) == Some(&0.)
        };
        if t >= self.used
            || self.used != self.instruments.len()
            || !suitable(t)
            || self.instruments[t].as_ref() != Some(id)
            || self
                .sound
                .and_then(|s| s.tracks.get(t))
                .and_then(|s| s.controls.as_ref())
                != controls
            || !valid_sound(id, controls)
        {
            return None;
        }
        // A compatible free strip always wins over an alternate.
        if (0..self.used).any(|i| {
            suitable(i)
                && self.instruments[i].as_ref().is_none_or(|other| other == id)
                && !self.layers.iter().any(|l| l.track == i as f64)
        }) {
            return None;
        }
        let mut members = self
            .layers
            .iter()
            .enumerate()
            .filter(|(_, l)| l.track == t as f64);
        let (original, first) = members.next()?;
        if first.audio.is_some() || first.notes.is_empty() {
            return None;
        }
        let Some(group) = first.group else {
            return (members.next().is_none() && first.take.is_none() && first.active.is_none())
                .then_some(Alternate::Pair { original });
        };
        if !identity(group)
            || self
                .layers
                .iter()
                .any(|l| l.group == Some(group) && l.track != t as f64)
        {
            return None;
        }
        let mut active = 0;
        let mut takes = BTreeSet::new();
        for (_, layer) in std::iter::once((original, first)).chain(members) {
            if layer.audio.is_some()
                || layer.notes.is_empty()
                || layer.group != Some(group)
                || !takes.insert(layer.take.filter(|v| identity(*v))? as u64)
            {
                return None;
            }
            active += usize::from(layer.active?);
        }
        let take = (*takes.last()? + 1) as f64;
        (takes.len() >= 2 && active == 1 && identity(take))
            .then_some(Alternate::Append { group, take })
    }
}
impl Document {
    /// Structural compatibility only. Keep also checks placement, available
    /// note and group ids, and the current transport at the moment of edit.
    pub fn can_keep_alternative(
        &self,
        track: usize,
        instrument: &InstrumentId,
        controls: Option<&TrackControls>,
    ) -> bool {
        Targets {
            layers: &self.layers,
            kinds: &self.kinds,
            muted: &self.muted,
            quant: &self.quantize,
            instruments: &self.instruments,
            sound: self.sound.as_deref(),
            used: self.tracks.unwrap_or(self.instruments.len()),
        }
        .alternate(track, instrument, controls)
        .is_some()
    }
}

/// A fresh performance can fill an already-existing empty strip. Only
/// this edit restores its instrument and controls through Undo and Redo.
/// Other edits keep their usual sticky sound and mixer settings.
#[derive(Clone, Debug)]
pub(super) struct RecallVoice {
    pub track: usize,
    pub instrument: Option<InstrumentId>,
    pub controls: Option<TrackControls>,
}
impl State {
    pub(super) fn recall_voice(&self, track: usize) -> Box<RecallVoice> {
        Box::new(RecallVoice {
            track,
            instrument: self.inst[track].clone(),
            controls: self
                .sound
                .as_ref()
                .and_then(|s| s.tracks.get(track))
                .and_then(|t| t.controls.clone()),
        })
    }
    pub(super) fn set_recall_voice(&mut self, voice: RecallVoice) {
        self.inst[voice.track] = voice.instrument;
        if self.sound.is_some() || voice.controls.is_some() {
            let sound = self.sound.get_or_insert_with(Default::default);
            sound.tracks.resize(self.config.tracks, Default::default());
            sound.tracks[voice.track].controls = voice.controls;
            if sound.is_empty() {
                self.sound = None;
            }
        }
    }
}

impl Worker {
    pub(super) async fn paste_complete(
        &self,
        clip: Clip,
        target: Option<usize>,
        at: f64,
        bar: f64,
        label: &'static str,
        mut keep: Option<Keep>,
    ) -> Result<Option<Vec<usize>>> {
        let (tracks, total) = {
            let s = self.state.borrow();
            (
                s.config.tracks,
                s.layers
                    .iter()
                    .map(loop_format::expanded_len)
                    .sum::<usize>(),
            )
        };
        if !clip.valid(tracks) || total + clip.expanded_count() > MAX_NOTES {
            return Ok(None);
        }
        let mut alternate = None;
        if let Some(Keep {
            instrument: id,
            performance,
        }) = &keep
        {
            let s = self.state.borrow();
            let Some(t) = target else { return Ok(None) };
            let used = s.tracks_in_use();
            if s.recording()
                || s.batch != Batch::Closed
                || t >= tracks
                || t > used
                || (t == used && !s.config.variable_tracks)
                || id.0.is_empty()
                || id.0.len() > 200
                || clip.regions.len() != 1
                || clip.regions[0].audio.is_some()
                || performance
                    .as_ref()
                    .is_some_and(|p| !p.valid(&clip.regions[0], id))
            {
                return Ok(None);
            }
            if let Some(p) = performance.as_ref().filter(|p| p.alternative) {
                alternate = Targets {
                    layers: &s.layers,
                    kinds: &s.kinds,
                    muted: &s.muted,
                    quant: &s.quant,
                    instruments: &s.inst,
                    sound: s.sound.as_ref(),
                    used,
                }
                .alternate(t, id, p.controls.as_ref());
                if alternate.is_none()
                    || matches!(alternate, Some(Alternate::Pair { .. })) && !identity(s.next_group)
                {
                    return Ok(None);
                }
            } else if t < used
                && (s.muted[t]
                    || s.quant[t] != 0.
                    || s.kinds[t].is_audio()
                    || s.layers.iter().any(|l| l.track == t as f64)
                    || s.inst[t].as_ref().is_some_and(|assigned| assigned != id))
            {
                return Ok(None);
            }
        }
        let groups = clip
            .regions
            .iter()
            .filter_map(|r| r.group.map(f64::to_bits))
            .collect::<BTreeSet<_>>()
            .len();
        {
            let s = self.state.borrow();
            if !identity(s.next_id)
                || clip.note_count() as f64 - 1.0 > MAX_ID - s.next_id
                || groups > 0
                    && (!identity(s.next_group) || groups as f64 - 1.0 > MAX_ID - s.next_group)
            {
                return Ok(None);
            }
        }
        let Some([lo, hi]) = clip.placement_limits() else {
            return Ok(None);
        };
        if !at.is_finite() || at < lo || at > hi {
            return Ok(None);
        }
        let shift = target.map_or(0.0, |t| {
            t as f64 - clip.regions.iter().map(|r| r.track).min().unwrap() as f64
        });
        let mut reach = 0.0;
        let mut layers = Vec::new();
        for r in clip.regions {
            reach = max(reach, r.loop_end.unwrap_or(r.end) + at);
            let notes = r
                .notes
                .into_iter()
                .map(|n| {
                    reach = max(reach, n.beat + at + n.duration);
                    LoopNote {
                        id: 0.0,
                        beat: n.beat + at,
                        duration: n.duration,
                        midi: n.midi,
                        velocity: n.velocity,
                        raw: n.raw.map(|v| v + at),
                    }
                })
                .collect();
            let mut layer = Layer {
                track: min((tracks - 1) as f64, max(0.0, r.track as f64 + shift)),
                notes,
                group: r.group,
                take: r.take,
                active: r.active,
                audio: r.audio.map(|mut a| {
                    a.at += at;
                    a
                }),
                wheels: r.wheels,
                moves: r.moves,
                ..Layer::default()
            };
            layer.wheels = layer.shifted_wheels(at, false);
            layer.moves = layer.shifted_moves(at, false);
            layer.set_span_and_loop(Some([r.start + at, r.end + at]), r.loop_end.map(|e| e + at));
            layers.push(layer);
        }
        // A part lands only on a track of its kind (notes on a note track,
        // audio on an audio track), on a host that plays it.
        {
            let s = self.state.borrow();
            // An explicit end belongs to the musician. Never move it or
            // strand part of a recalled phrase beyond it. An inactive
            // take cannot extend the current loop either.
            if keep.is_some() && (s.end_set || alternate.is_some()) && reach > s.length {
                return Ok(None);
            }
            if layers.iter().any(|l| {
                s.kinds[l.track as usize].is_audio() != l.audio.is_some()
                    || l.audio.is_some() && !s.config.audio
            }) {
                return Ok(None);
            }
        }
        if let Some(p) = keep.as_mut().and_then(|k| k.performance.as_mut()) {
            let Some([origin, _]) = layers[0].span else {
                return Ok(None);
            };
            for point in &mut p.wheels {
                point.beat += origin;
                if point.beat > MAX_BEATS {
                    return Ok(None);
                }
            }
            layers[0].wheels = std::mem::take(&mut p.wheels);
            for point in p.moves.iter_mut().flat_map(|l| &mut l.points) {
                point[0] = (point[0] + origin).min(MAX_BEATS);
            }
            layers[0].moves = std::mem::take(&mut p.moves);
        }
        let indexes = {
            let mut s = self.state.borrow_mut();
            let mut groups = BTreeMap::new();
            let mut indexes = Vec::new();
            // No allocation of a track, change to its instrument or undo step
            // before the entire part has passed validation.
            let before = keep
                .as_ref()
                .and_then(|k| k.performance.as_ref())
                .filter(|p| !p.alternative && (layers[0].track as usize) < s.tracks_in_use())
                .map(|_| {
                    let mut saved = s.save();
                    saved.recall_voice = Some(s.recall_voice(layers[0].track as usize));
                    saved
                });
            s.remember(label, before);
            if let Some(Keep {
                instrument,
                performance,
            }) = keep
            {
                let t = layers[0].track as usize;
                if t == s.tracks_in_use() {
                    let source = performance.as_ref().map_or(Some(s.armed), |p| p.source);
                    s.reset_track(t);
                    s.use_tracks(t + 1);
                    let copy = |sound: &loop_format::SongSound| sound.tracks.get(source?).cloned();
                    if let Some(played) = s.sound.as_ref().and_then(copy) {
                        let sound = s.sound.get_or_insert_with(Default::default);
                        sound.tracks.resize(tracks, Default::default());
                        sound.tracks[t] = played;
                    }
                }
                if let Some(p) = performance {
                    if !p.alternative {
                        s.set_recall_voice(RecallVoice {
                            track: t,
                            instrument: Some(instrument),
                            controls: p.controls,
                        });
                    }
                } else {
                    s.inst[t] = Some(instrument);
                }
            }
            for mut layer in layers {
                for n in &mut layer.notes {
                    n.id = s.next_id;
                    s.next_id += 1.0;
                }
                if let Some(plan) = &alternate {
                    let (group, take) = match *plan {
                        Alternate::Pair { original } => {
                            let group = s.next_group;
                            s.next_group += 1.;
                            let first = &mut s.layers[original];
                            first.group = Some(group);
                            first.take = Some(1.);
                            first.active = Some(true);
                            (group, 2.)
                        }
                        Alternate::Append { group, take } => (group, take),
                    };
                    layer.group = Some(group);
                    layer.take = Some(take);
                    layer.active = Some(false);
                } else if let Some(g) = layer.group {
                    let new = *groups.entry(g.to_bits()).or_insert_with(|| {
                        let g = s.next_group;
                        s.next_group += 1.0;
                        g
                    });
                    layer.group = Some(new);
                }
                indexes.push(s.layers.len());
                s.layers.push(layer);
            }
            s.length = covered_length(s.length, reach, bar);
            s.enter_paused_if_empty();
            indexes
        };
        self.retarget_layers(&indexes, None);
        // Publish callbacks may replace or clear the song. Capture the result
        // before yielding; never dereference old layer indexes after a callback.
        let made = {
            let s = self.state.borrow();
            indexes
                .into_iter()
                .filter(|&i| {
                    alternate.is_some()
                        || s.layers[i].group.is_none()
                        || s.layers[i].active == Some(true)
                })
                .collect()
        };
        self.changed().await?;
        Ok(Some(made))
    }
}
/// Strict v2 decoding preserves invalid-data rejection across JSON boundaries.
/// Null optional numbers are not emitted by canonical clips and cannot silently
/// turn non-finite host values into absent original timing or take membership.
pub(super) fn complete_from_value(value: &serde_json::Value, tracks: usize) -> Option<Clip> {
    let regions = value.get("regions")?.as_array()?;
    for r in regions {
        for key in ["group", "take", "active", "audio", "loopEnd"] {
            if r.get(key).is_some_and(serde_json::Value::is_null) {
                return None;
            }
        }
        for n in r.get("notes")?.as_array()? {
            if n.get("raw").is_some_and(serde_json::Value::is_null) {
                return None;
            }
        }
    }
    let clip: Clip = serde_json::from_value(value.clone()).ok()?;
    clip.valid(tracks).then_some(clip)
}
