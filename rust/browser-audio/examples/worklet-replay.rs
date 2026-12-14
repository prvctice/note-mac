//! Replays the actual browser fixture's command clocks through the same typed
//! runtime. Test input only; no second renderer, device or website activation.
use note_browser_audio::{BrowserAudio, SampleStage};
use note_dsp::piano::Key;
use std::{
    env, fs,
    io::{BufWriter, Write},
};
fn commands(h: &mut BrowserAudio, rows: &serde_json::Value) {
    for row in rows.as_array().unwrap() {
        let row = row.as_array().unwrap();
        assert_eq!(row.len(), 32);
        for (value, source) in h.command.iter_mut().zip(row) {
            *value = source.as_f64().unwrap();
        }
        assert_eq!(h.submit(), 0);
    }
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = env::args().skip(1).collect::<Vec<_>>();
    if args.len() != 2 {
        return Err("worklet-replay <browser-plan.json> <output.f32>".into());
    }
    let p: serde_json::Value = serde_json::from_slice(&fs::read(&args[0])?)?;
    let rate = p["rate"].as_u64().unwrap() as u32;
    let origin = p["origin"].as_u64().unwrap();
    let begin = p["begin"].as_u64().unwrap();
    let stop = p["stop"].as_u64().unwrap_or(u64::MAX);
    let end = p["end"].as_u64().unwrap();
    let total = p["frames"].as_u64().unwrap();
    let mut h = BrowserAudio::new(
        rate,
        origin,
        vec![0.5; (rate as f64 * 0.06).floor() as usize],
    )?;
    let mut output = BufWriter::new(fs::File::create(&args[1])?);
    for _ in 0..origin {
        output.write_all(&[0; 16])?;
    }
    let mut frame = origin;
    while frame < end {
        if frame == begin {
            for layer in [7, 11] {
                let sample_frames = p["sampleFrames"].as_u64().unwrap_or(4096) as usize;
                let mut stage =
                    SampleStage::new(Key { root: 60, layer }, rate as f64, sample_frames, 2)
                        .unwrap();
                for (i, v) in stage.channel_mut(0).unwrap().iter_mut().enumerate() {
                    *v = ((i * 17 % 193) as f32 - 96.0) / 512.0;
                }
                for (i, v) in stage.channel_mut(1).unwrap().iter_mut().enumerate() {
                    *v = ((i * 11 % 137) as f32 - 68.0) / 512.0;
                }
                stage.publish(&mut h).unwrap();
            }
            if p["initial"].is_array() {
                commands(&mut h, &p["initial"]);
            }
        }
        if frame == stop {
            commands(&mut h, &p["stops"]);
        }
        if let Some(groups) = p["groups"].as_array() {
            for group in groups {
                if group["frame"].as_u64() == Some(frame) {
                    commands(&mut h, &group["commands"]);
                }
            }
        }
        let n = 128.min(end - frame) as usize;
        assert_eq!(h.pull(frame, n), 0);
        for i in 0..n {
            for value in [
                h.output[i * 2],
                h.output[i * 2 + 1],
                h.capture[i][0],
                h.capture[i][1],
            ] {
                output.write_all(&value.to_le_bytes())?;
            }
        }
        while h.next_event() {}
        while h.collect_sample() {}
        frame += n as u64;
    }
    h.refresh_state();
    assert_eq!(&h.state[2..7], &[0.0; 5]);
    for _ in end..total {
        output.write_all(&[0; 16])?;
    }
    output.flush()?;
    Ok(())
}
