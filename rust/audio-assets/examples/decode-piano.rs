use std::{env, fs::File, io::Write};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = env::args().collect();
    if args.len() != 4 {
        return Err("usage: decode-piano <rate> <input.flac> <output.f32>".into());
    }
    let encoded = std::fs::read(&args[2])?;
    let pcm = note_audio_assets::decode_flac(&encoded, args[1].parse()?)?;
    let info = pcm.info();
    let mut output = std::io::BufWriter::new(File::create(&args[3])?);
    for frame in 0..info.frames {
        for channel in 0..info.channels {
            output.write_all(&pcm.channel(channel).unwrap()[frame].to_le_bytes())?;
        }
    }
    output.flush()?;
    println!(
        "{{\"rate\":{},\"frames\":{},\"channels\":{}}}",
        info.rate, info.frames, info.channels
    );
    Ok(())
}
