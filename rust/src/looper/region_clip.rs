//! Complete musical parts, independent of either UI. Clipboard v2 retains take
//! alternatives and reversible timing; stored song documents remain version 2.
use super::*;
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
                loop_format::valid_audio_id(&a.id) && loop_format::valid_audio_at(a.at)
            });
            if r.track >= tracks
                || !loop_format::valid_span([r.start, r.end])
                || r.notes.is_empty() == r.audio.is_none()
                || !audio_ok
                || r.loop_end
                    .is_some_and(|e| !loop_format::valid_loop([r.start, r.end], e))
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
impl Worker {
    pub(super) async fn paste_complete(
        &self,
        clip: Clip,
        target: Option<usize>,
        at: f64,
        bar: f64,
        label: &'static str,
        keep: Option<InstrumentId>,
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
        if let Some(id) = &keep {
            let s = self.state.borrow();
            let Some(t) = target else { return Ok(None) };
            let used = s.tracks_in_use();
            if s.recording() || s.batch != Batch::Closed || t >= tracks || t > used
                || (t == used && !s.config.variable_tracks)
                || id.0.is_empty() || id.0.len() > 200
                || clip.regions.len() != 1 || clip.regions[0].audio.is_some()
                || (t < used && (s.muted[t] || s.quant[t] != 0. || s.kinds[t].is_audio()
                    || s.layers.iter().any(|l| l.track == t as f64)
                    || s.inst[t].as_ref().is_some_and(|assigned| assigned != id)))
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
                ..Layer::default()
            };
            layer.set_span_and_loop(Some([r.start + at, r.end + at]), r.loop_end.map(|e| e + at));
            layers.push(layer);
        }
        // A part lands only on a track of its kind (notes on a note track,
        // audio on an audio track), on a host that plays it.
        {
            let s = self.state.borrow();
            // An explicit end belongs to the musician. Never move it or
            // strand part of a recalled phrase beyond it.
            if keep.is_some() && s.end_set && reach > s.length {
                return Ok(None);
            }
            if layers.iter().any(|l| {
                s.kinds[l.track as usize].is_audio() != l.audio.is_some()
                    || l.audio.is_some() && !s.config.audio
            }) {
                return Ok(None);
            }
        }
        let indexes = {
            let mut s = self.state.borrow_mut();
            let mut groups = BTreeMap::new();
            let mut indexes = Vec::new();
            // No allocation of a track, change to its instrument or undo step
            // before the entire part has passed validation.
            s.remember(label, None);
            if let Some(id) = keep {
                let t = layers[0].track as usize;
                if t == s.tracks_in_use() {
                    let source = s.armed;
                    s.reset_track(t);
                    s.use_tracks(t + 1);
                    if let Some(sound) = &mut s.sound {
                        if t < sound.tracks.len() && source < sound.tracks.len() {
                            sound.tracks[t] = sound.tracks[source].clone();
                        }
                    }
                }
                s.inst[t] = Some(id);
            }
            for mut layer in layers {
                for n in &mut layer.notes {
                    n.id = s.next_id;
                    s.next_id += 1.0;
                }
                if let Some(g) = layer.group {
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
                .filter(|&i| s.layers[i].group.is_none() || s.layers[i].active == Some(true))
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
