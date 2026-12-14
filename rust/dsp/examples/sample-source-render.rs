//! Offline proof driver. File/trace parsing and output allocation are not part
//! of the shared render callback. Arguments are documented by the test runner.
use note_dsp::sample::{Config, Pcm, Source};
use std::{env, fs, path::Path};
fn run() -> Result<(), Box<dyn std::error::Error>> {
    let args = env::args().skip(1).collect::<Vec<_>>();
    if args.len() != 11 {
        return Err("Expected render-rate buffer-rate channels call-frame start offset playback-rate frames input.f32 trace.txt output.f32".into());
    }
    let rate: f64 = args[0].parse()?;
    let buffer_rate: f64 = args[1].parse()?;
    let channels: usize = args[2].parse()?;
    let call: u64 = args[3].parse()?;
    let start: f64 = args[4].parse()?;
    let offset: f64 = args[5].parse()?;
    let playback_rate: f64 = args[6].parse()?;
    let frames: usize = args[7].parse()?;
    if !(1..=2).contains(&channels) || call as usize > frames || frames > 10_000_000 {
        return Err("Invalid proof geometry".into());
    }
    let bytes = fs::read(&args[8])?;
    if bytes.len() % (channels * 4) != 0 {
        return Err("Invalid PCM shape".into());
    }
    let input = bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|b| f32::from_le_bytes(*b))
        .collect::<Vec<_>>();
    let left = input
        .iter()
        .step_by(channels)
        .copied()
        .collect::<Vec<_>>()
        .into_boxed_slice();
    let right = (channels == 2).then(|| {
        input
            .iter()
            .skip(1)
            .step_by(2)
            .copied()
            .collect::<Vec<_>>()
            .into_boxed_slice()
    });
    let pcm = Pcm::new(buffer_rate, left, right)?;
    let mut source = Source::new(
        pcm.info(),
        rate,
        call,
        Config {
            start,
            offset,
            playback_rate,
        },
    )?;
    let trace = fs::read_to_string(&args[9])?;
    let actions = trace
        .lines()
        .filter(|s| !s.trim().is_empty())
        .map(|s| s.split_whitespace().collect::<Vec<_>>())
        .collect::<Vec<_>>();
    let mut output = vec![0.0_f32; frames * 2];
    let mut next = 0;
    let mut left = [0.0; 257];
    let mut right = left;
    while source.frame() < (frames as u64) {
        while next < actions.len() && actions[next][0].parse::<u64>()? == source.frame() {
            let action = &actions[next];
            match action[1] {
                "detune" => source.detune(action[2].parse()?, action[3].parse()?)?,
                "stop" => source.stop(action[2].parse()?)?,
                _ => return Err("Unknown source action".into()),
            };
            next += 1;
        }
        let frame = source.frame() as usize;
        let until = if next < actions.len() {
            actions[next][0].parse::<usize>()?
        } else {
            frames
        };
        if until < frame {
            return Err("Nonmonotonic source trace".into());
        }
        let count = 257.min(frames - frame).min(until - frame);
        if count == 0 {
            return Err("Source trace did not advance".into());
        }
        source.process(&pcm, &mut left[..count], &mut right[..count])?;
        for i in 0..count {
            output[(frame + i) * 2] = left[i];
            output[(frame + i) * 2 + 1] = right[i];
        }
    }
    if next != actions.len() {
        return Err("Unapplied source commands".into());
    }
    let encoded = output
        .iter()
        .flat_map(|v| v.to_le_bytes())
        .collect::<Vec<_>>();
    let path = Path::new(&args[10]);
    if path.exists() {
        return Err("Proof output already exists".into());
    }
    fs::write(path, encoded)?;
    println!("frame={} ended={:?}", source.frame(), source.ended_frame());
    Ok(())
}
fn main() {
    if let Err(e) = run() {
        eprintln!("{e}");
        std::process::exit(1);
    }
}
