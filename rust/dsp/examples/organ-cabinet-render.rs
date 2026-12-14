use note_dsp::organ_cabinet::{Cabinet, Chorus, Speed};
use std::{env, error::Error, fs};
fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = env::args().skip(1).collect();
    if args.len() != 7 {
        return Err("rate created-frame speed chorus input.f32 output.f32 events.txt".into());
    }
    let rate: f64 = args[0].parse()?;
    let created: u64 = args[1].parse()?;
    let speed = Speed::from_code(args[2].parse()?).ok_or("speed")?;
    let chorus = Chorus::from_code(args[3].parse()?).ok_or("chorus")?;
    let bytes = fs::read(&args[4])?;
    if bytes.len() % 4 != 0 {
        return Err("input length".into());
    }
    let input: Vec<_> = bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|b| f32::from_le_bytes(*b))
        .collect();
    let events = fs::read_to_string(&args[6])?;
    let mut events: Vec<_> = events
        .lines()
        .map(|line| {
            let v: Vec<_> = line.split_whitespace().collect();
            if v.len() != 3 {
                return Err("event fields".into());
            }
            let speed: u32 = v[1].parse()?;
            let chorus: u32 = v[2].parse()?;
            Ok::<_, Box<dyn Error>>((
                v[0].parse::<u64>()?,
                if speed == 3 {
                    None
                } else {
                    Some(Speed::from_code(speed).ok_or("speed")?)
                },
                if chorus == 3 {
                    None
                } else {
                    Some(Chorus::from_code(chorus).ok_or("chorus")?)
                },
            ))
        })
        .collect::<Result<_, _>>()?;
    events.push((created + input.len() as u64, None, None));
    let mut c = Cabinet::new(rate, created, speed, chorus)?;
    let mut left = vec![0.0; input.len()];
    let mut right = left.clone();
    let mut offset = 0;
    for (frame, speed, chorus) in events {
        let end = frame.checked_sub(created).ok_or("event before creation")? as usize;
        if end < offset || end > input.len() {
            return Err("event order/bounds".into());
        }
        while offset < end {
            let n = (end - offset).min(137);
            c.process(
                &input[offset..offset + n],
                &mut left[offset..offset + n],
                &mut right[offset..offset + n],
            )?;
            offset += n;
        }
        if let Some(speed) = speed {
            c.set_speed(speed)?;
        }
        if let Some(chorus) = chorus {
            c.set_chorus(chorus)?;
        }
    }
    let mut output = Vec::with_capacity(input.len() * 8);
    for (l, r) in left.into_iter().zip(right) {
        output.extend_from_slice(&l.to_le_bytes());
        output.extend_from_slice(&r.to_le_bytes());
    }
    fs::write(&args[5], output)?;
    Ok(())
}
