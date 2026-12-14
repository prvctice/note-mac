//! What a live track's sound passes after its instrument and room, offline:
//! the track's effects rack, the track's mixer strip, the master strip, the
//! master rack, the output make-up and the true-peak limiter (`render_phrase {track}`; the worker runs it on the
//! render before measuring it). The strips are the app's own
//! (`note_dsp::strip::Strip` with `note_core::mixer::BANDS`, levels through
//! `note_core::mixer::gain`); the limiter is the chain's limiter block at
//! the output's ceiling and release. A rack is the Mixer's own
//! (`note_instrument::rack::compile_rack`, prepared at its values, its off
//! units bypassed and the whole settled on silence, as native-audio's
//! `rack_host` does).
use note_dsp::biquad::Kind;
use note_dsp::strip::{Band, Parameters, Specification, Strip};
use note_instrument_lab::Audio;
use serde_json::{json, Value};

fn bands() -> [Band; 3] {
    note_core::mixer::BANDS.map(|b| Band {
        kind: match b.kind {
            "lowshelf" => Kind::Lowshelf,
            "peaking" => Kind::Peaking,
            _ => Kind::Highshelf,
        },
        frequency: b.frequency,
        q: b.q.unwrap_or(1.0),
    })
}

fn strip(rate: f64, v: &Value, pan: bool) -> Result<Option<Strip>, String> {
    if !v.is_object() {
        return Ok(None);
    }
    let eq = |i: usize| v["eq"][i].as_f64().unwrap_or(0.0);
    let parameters = Parameters {
        gain: note_core::mixer::gain(v["level"].as_f64().unwrap_or(0.0)),
        pan: if pan { v["pan"].as_f64().unwrap_or(0.0) } else { 0.0 },
        eq: [eq(0), eq(1), eq(2)],
    };
    Strip::new(rate, Specification { bands: bands(), pan }, parameters)
        .map(Some)
        .map_err(|e| format!("post: strip {e:?}"))
}

/// How long a prepared rack runs on silence first (native-audio
/// `rack_host::SETTLE_SECONDS`).
const RACK_SETTLE_SECONDS: f64 = 0.25;

/// A rack's units (`note.chain/1` unit documents: a block with plain
/// numbers, `"on": false` when off) prepared as the Mixer runs them.
fn rack(rate: f64, v: &Value, name: &str) -> Result<Option<Box<note_dsp::chain::Chain>>, String> {
    let Some(list) = v.as_array() else {
        return Ok(None);
    };
    let units = list
        .iter()
        .map(|u| note_instrument::rack::Unit::from_block(u, None))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("post: {name} {e}"))?;
    let compiled = note_instrument::rack::compile_rack(&units).map_err(|e| format!("post: {name} {e}"))?;
    let Some(c) = &compiled.chain else {
        return Ok(None);
    };
    let mut chain = c
        .prepare_values(rate, &compiled.values(), &note_instrument::chain::NoFiles)
        .map_err(|e| format!("post: {name} {e:?}"))?;
    for (unit, info) in units.iter().zip(&compiled.units) {
        if !unit.on {
            let _ = chain.set_enabled_now(info.block, false);
        }
    }
    for _ in 0..(RACK_SETTLE_SECONDS * rate) as usize {
        chain.process([0.0; 2], &note_dsp::chain::Keys::NONE);
    }
    Ok(Some(chain))
}

/// Run `post` (`{rack?, track?, master?, master_rack?, makeup_db?,
/// limiter?: {ceiling_db, release}}`) over `audio`, in place. The racks'
/// and the limiter's latency is taken back out, so phrase time 0 stays at
/// sample 0.
pub fn apply(audio: &mut Audio, post: &Value) -> Result<(), String> {
    let rate = f64::from(audio.rate);
    let mut track_rack = rack(rate, &post["rack"], "track rack")?;
    let mut master_rack = rack(rate, &post["master_rack"], "master rack")?;
    let mut track = strip(rate, &post["track"], true)?;
    let mut master = strip(rate, &post["master"], false)?;
    let makeup = 10f32.powf(post["makeup_db"].as_f64().unwrap_or(0.0) as f32 / 20.0);
    let mut limiter = match post["limiter"].as_object() {
        Some(l) => {
            let doc = json!({"format": "note.character/1", "field": "attitude", "id": "output-limiter",
                "name": "Output", "description": "The desktop's output limiter.", "words": ["output"],
                "chain": [{"type": "limiter", "id": "output",
                           "ceiling_db": l.get("ceiling_db").and_then(Value::as_f64).unwrap_or(-1.0),
                           "release": l.get("release").and_then(Value::as_f64).unwrap_or(0.2)}]});
            let c = note_instrument::chain::compile_character_value(&doc).map_err(|e| format!("post: {e}"))?;
            Some(
                c.prepare(rate, c.info().axes, &note_instrument::chain::NoFiles)
                    .map_err(|e| format!("post: limiter {e:?}"))?,
            )
        }
        None => None,
    };
    let latency = limiter.as_ref().map_or(0, |l| l.latency())
        + track_rack.as_ref().map_or(0, |r| r.latency())
        + master_rack.as_ref().map_or(0, |r| r.latency());
    let n = audio.left.len();
    let mut left = Vec::with_capacity(n);
    let mut right = Vec::with_capacity(n);
    // The tail the look-ahead holds back is flushed with silence.
    for i in 0..n + latency {
        let mut x = if i < n { [audio.left[i], audio.right[i]] } else { [0.0; 2] };
        if let Some(r) = track_rack.as_mut() {
            x = r.process(x, &note_dsp::chain::Keys::NONE);
        }
        if let Some(s) = track.as_mut() {
            x = s.process(x);
        }
        if let Some(s) = master.as_mut() {
            x = s.process(x);
        }
        if let Some(r) = master_rack.as_mut() {
            x = r.process(x, &note_dsp::chain::Keys::NONE);
        }
        x = [x[0] * makeup, x[1] * makeup];
        if let Some(l) = limiter.as_mut() {
            x = l.process(x, &note_dsp::chain::Keys::NONE);
        }
        if i >= latency {
            left.push(x[0]);
            right.push(x[1]);
        }
    }
    audio.left = left;
    audio.right = right;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sine(db: f64) -> Audio {
        let a = 10f64.powf(db / 20.0);
        let x: Vec<f32> = (0..48000).map(|i| (a * (2.0 * std::f64::consts::PI * 1000.0 * i as f64 / 48000.0).sin()) as f32).collect();
        Audio { rate: 48000, left: x.clone(), right: x }
    }
    fn peak(a: &Audio) -> f64 {
        20.0 * a.left.iter().chain(&a.right).fold(0f32, |m, v| m.max(v.abs())).max(1e-12).log10() as f64
    }
    #[test]
    fn the_strips_make_up_and_limiter_shape_the_level() {
        let mut quiet = sine(-20.0);
        apply(&mut quiet, &json!({"track": {"level": -6.0, "pan": 0.0, "eq": [0, 0, 0]}})).unwrap();
        // A centred pan keeps each side's level (the app's pan law at 0).
        assert!((peak(&quiet) - (-26.0)).abs() < 0.3, "{}", peak(&quiet));
        let mut loud = sine(-3.0);
        apply(&mut loud, &json!({"master": {"level": 6.0, "eq": [0, 0, 0]}, "makeup_db": 1.0,
                                 "limiter": {"ceiling_db": -1.0, "release": 0.2}})).unwrap();
        assert_eq!(loud.left.len(), 48000);
        assert!(peak(&loud) <= -0.9, "held at the ceiling: {}", peak(&loud));
        assert!(peak(&loud) > -2.0, "{}", peak(&loud));
    }
}
