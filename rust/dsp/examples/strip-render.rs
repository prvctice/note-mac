//! Muted engineering driver. Band policy is injected by the comparison fixture.
use note_dsp::{
    biquad::Kind,
    strip::{Band, Field, Parameters, Specification, Strip},
};
use std::{env, fs};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = env::args().skip(1).collect();
    if args.len() != 14 {
        return Err("rate panEnabled lowHz midHz midQ highHz gain pan lowDb midDb highDb input.f32 output.f32 changes.txt".into());
    }
    let specification = Specification {
        bands: [
            Band {
                kind: Kind::Lowshelf,
                frequency: args[2].parse()?,
                q: 1.0,
            },
            Band {
                kind: Kind::Peaking,
                frequency: args[3].parse()?,
                q: args[4].parse()?,
            },
            Band {
                kind: Kind::Highshelf,
                frequency: args[5].parse()?,
                q: 1.0,
            },
        ],
        pan: match args[1].as_str() {
            "0" => false,
            "1" => true,
            _ => return Err("Expected pan flag 0 or 1".into()),
        },
    };
    let parameters = Parameters {
        gain: args[6].parse()?,
        pan: args[7].parse()?,
        eq: [args[8].parse()?, args[9].parse()?, args[10].parse()?],
        cut: 0.0,
    };
    let mut strip = Strip::new(args[0].parse()?, specification, parameters)?;
    let mut changes = Vec::new();
    for line in fs::read_to_string(&args[13])?.lines() {
        let words: Vec<_> = line.split_whitespace().collect();
        if words.len() != 4 {
            return Err("Expected frame field target tau".into());
        }
        let field = Field::from_code(words[1].parse()?).ok_or("Unknown parameter field")?;
        changes.push((
            words[0].parse::<usize>()?,
            field,
            words[2].parse::<f64>()?,
            words[3].parse::<f64>()?,
        ));
    }
    if changes.windows(2).any(|w| w[0].0 > w[1].0) {
        return Err("Unordered parameter changes".into());
    }
    let input = fs::read(&args[11])?;
    if input.len() % 8 != 0 {
        return Err("Partial stereo frame".into());
    }
    let mut output = Vec::with_capacity(input.len());
    let mut change = 0;
    for (frame, bytes) in input.as_chunks::<8>().0.iter().enumerate() {
        while changes.get(change).is_some_and(|c| c.0 == frame) {
            let (_, field, value, tau) = changes[change];
            strip.set_target(field, value, tau)?;
            change += 1;
        }
        let pair = [
            f32::from_le_bytes(bytes[..4].try_into()?),
            f32::from_le_bytes(bytes[4..].try_into()?),
        ];
        if !pair.iter().all(|v| v.is_finite()) {
            return Err("Nonfinite input".into());
        }
        for sample in strip.process(pair) {
            output.extend_from_slice(&sample.to_le_bytes());
        }
    }
    if change != changes.len() {
        return Err("Changes outside rendered input".into());
    }
    fs::write(&args[12], output)?;
    println!("frames={}", strip.frame());
    Ok(())
}
