//! Translate beat-based assistant edits to the same bounded gain lanes as Tracks.
//! Live edits and offline arrangement copies share this pure operation.
use note_core::loop_format::{valid_volume, volume_at, RackStrip, SongRacks};
use serde::Deserialize;

type Points = Vec<[f64; 2]>;

#[derive(Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Edit {
    Volume {
        strip: String,
        points: Points,
    },
    ClearVolume {
        strip: String,
    },
    FadeIn {
        strip: String,
        start: f64,
        end: f64,
    },
    FadeOut {
        strip: String,
        start: f64,
        end: f64,
    },
    Duck {
        strip: String,
        start: f64,
        end: f64,
        depth_db: Option<f64>,
        ramp_beats: Option<f64>,
    },
}

impl Edit {
    pub fn prepare(
        self,
        racks: Option<&SongRacks>,
        tracks: usize,
        length: f64,
    ) -> Result<(RackStrip, Points), String> {
        let key = match &self {
            Self::Volume { strip, .. }
            | Self::ClearVolume { strip }
            | Self::FadeIn { strip, .. }
            | Self::FadeOut { strip, .. }
            | Self::Duck { strip, .. } => strip,
        };
        let strip = match key.as_str() {
            "master" => RackStrip::Master,
            "drums" => RackStrip::Drums,
            _ => (0..tracks)
                .map(RackStrip::Track)
                .find(|s| s.volume_key() == *key)
                .ok_or("Choose a track in this song, drums or master.")?,
        };
        let old = racks
            .and_then(|r| r.volume.get(key))
            .map_or(&[][..], Vec::as_slice);
        let points = match self {
            Self::ClearVolume { .. } => vec![],
            Self::Volume { points, .. } => {
                if points.is_empty() || points.iter().any(|p| p[0] > length) {
                    return Err(
                        "Supply points within the song. Use clear_volume to remove a curve.".into(),
                    );
                }
                points
            }
            Self::FadeIn { start, end, .. }
            | Self::FadeOut { start, end, .. }
            | Self::Duck { start, end, .. } => {
                if !(0. <= start && start < end && end <= length) {
                    return Err("Use 0 <= start < end <= song length in beats.".into());
                }
                let gain = |beat| f64::from(volume_at(old, beat));
                let mut out: Points = old.iter().copied().take_while(|p| p[0] < start).collect();
                match self {
                    Self::FadeIn { .. } => {
                        // Outside an interior fade the song keeps its old
                        // level. Bound the return ramp to 1/32 beat.
                        let left = (start - 1. / 32.).max(0.);
                        if start > 0. && out.last().is_none_or(|p| p[0] < left) {
                            out.push([left, gain(left)]);
                        }
                        out.extend([[start, 0.], [end, gain(end)]]);
                    }
                    Self::FadeOut { .. } => {
                        out.extend([[start, gain(start)], [end, 0.]]);
                        let right = (end + 1. / 32.).min(length);
                        if right > end && !old.iter().any(|p| end < p[0] && p[0] <= right) {
                            out.push([right, gain(right)]);
                        }
                    }
                    Self::Duck {
                        depth_db,
                        ramp_beats,
                        ..
                    } => {
                        let depth = depth_db.unwrap_or(-12.);
                        let ramp = ramp_beats.unwrap_or((end - start) / 8.);
                        let a = start + ramp;
                        let b = end - ramp;
                        if !(-96.0..0.0).contains(&depth) || !(start < a && a <= b && b < end) {
                            return Err("Use a negative depth_db down to -96 and a positive ramp_beats up to half the dip.".into());
                        }
                        let floor = 10f64.powf(depth / 20.);
                        out.push([start, gain(start)]);
                        // Keep existing changes inside the dip, scaling them by
                        // the envelope so ducking never lifts a quieter point.
                        let mut beats: Vec<_> = old
                            .iter()
                            .map(|p| p[0])
                            .filter(|&t| start < t && t < end)
                            .collect();
                        beats.extend([a, b]);
                        beats.sort_by(f64::total_cmp);
                        beats.dedup();
                        for t in beats {
                            let fraction = ((t - start).min(end - t) / ramp).min(1.);
                            out.push([t, gain(t) * (1. - fraction * (1. - floor))]);
                        }
                        out.push([end, gain(end)]);
                    }
                    _ => unreachable!(),
                }
                out.extend(old.iter().copied().filter(|p| p[0] > end));
                out
            }
        };
        if !valid_volume(&points) {
            return Err("Use up to 512 [beat, gain] points in increasing beat order, with gain from 0 to 1.".into());
        }
        Ok((strip, points))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};
    fn apply(racks: &SongRacks, edit: Value) -> Result<Points, String> {
        let recipe: Edit = serde_json::from_value(edit).map_err(|e| e.to_string())?;
        recipe.prepare(Some(racks), 2, 16.).map(|(_, p)| p)
    }
    #[test]
    fn automation_preserves_the_curve_and_respects_the_fader() {
        let mut r = SongRacks::default();
        let original = vec![[0., 1.], [4., 0.5], [8., 0.], [12., 0.5], [16., 1.]];
        r.volume.insert("track1".into(), original.clone());
        let p = apply(
            &r,
            json!({"kind":"duck","strip":"track1","start":4,"end":12,"depth_db":-6,"ramp_beats":1}),
        )
        .unwrap();
        assert_eq!(p.len(), 7);
        assert_eq!(p[0], original[0]);
        assert_eq!(p[6], original[4]);
        assert_eq!(p[3], [8., 0.]);
        assert!((p[2][1] - 0.375 * 10f64.powf(-0.3)).abs() < 1e-8);
        assert_eq!(
            apply(
                &r,
                json!({"kind":"fade_in","strip":"track1","start":0,"end":4})
            )
            .unwrap()[1],
            [4., 0.5]
        );
        assert_eq!(
            apply(
                &r,
                json!({"kind":"fade_out","strip":"track1","start":12,"end":16})
            )
            .unwrap()[4],
            [16., 0.]
        );
        assert!(apply(&r, json!({"kind":"clear_volume","strip":"track1"}))
            .unwrap()
            .is_empty());
        assert_eq!(r.volume["track1"], original);
    }
    #[test]
    fn middle_fades_preserve_the_surrounding_mix() {
        let mut r = SongRacks::default();
        let intro = apply(&r, json!({"kind":"fade_in","strip":"master","start":4,"end":8})).unwrap();
        r.volume.insert("master".into(), intro);
        let both = apply(&r, json!({"kind":"fade_out","strip":"master","start":8,"end":12})).unwrap();
        for (beat, gain) in [(0.,1.), (4.,0.), (8.,1.), (12.,0.), (16.,1.)] {
            assert_eq!(volume_at(&both, beat), gain);
        }
    }
    #[test]
    fn automation_rejects_invalid_edits() {
        for action in [
            json!({"kind":"volume","strip":"track2","points":[[0,1]]}),
            json!({"kind":"volume","strip":"track0","points":[[0,1.01]]}),
            json!({"kind":"volume","strip":"track0","points":[[1,1],[1,0]]}),
            json!({"kind":"volume","strip":"track0","points":[[17,0]]}),
            json!({"kind":"duck","strip":"drums","start":1,"end":3,"ramp_beats":1.1}),
            json!({"kind":"duck","strip":"drums","start":0,"end":4,"depth_db":2}),
            json!({"kind":"fade_in","strip":"master","start":1,"end":1}),
            json!({"kind":"fade_out","strip":"master","start":0,"end":18}),
        ] {
            assert!(
                apply(&SongRacks::default(), action.clone()).is_err(),
                "{action}"
            );
        }
    }
}
