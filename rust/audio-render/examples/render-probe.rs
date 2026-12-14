//! Native side of the shared runtime pull fixture. No device or UI.
use note_audio_render::probe::{Probe, STATE};
use std::{
    env,
    fs::File,
    io::{BufWriter, Write},
};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let a = env::args().skip(1).collect::<Vec<_>>();
    if !(3..=4).contains(&a.len()) {
        return Err("render-probe <rate> <channels> <output-prefix> [source-mask]".into());
    }
    let rate = a[0].parse::<u32>()?;
    let channels = a[1].parse::<usize>()?;
    let mask = a
        .get(3)
        .map(|s| s.parse::<u32>())
        .transpose()?
        .unwrap_or(0x1ff);
    let mut p = Probe::with_sources(rate, channels, mask)?;
    let mut monitor = BufWriter::new(File::create(format!("{}-monitor.f32", a[2]))?);
    let mut capture = BufWriter::new(File::create(format!("{}-capture.f32", a[2]))?);
    let mut states = BufWriter::new(File::create(format!("{}-state.f64", a[2]))?);
    let mut frame = 0;
    let mut step = 0;
    let limit = (rate as f64 * (note_audio_render::DRAIN_SECONDS + 0.5)).ceil() as usize;
    while frame < limit {
        let n = [1, 127, 128, 256, 31, 97][step % 6].min(limit - frame);
        let status = p.pull(n);
        if status != 0 {
            return Err(format!("Probe failed: {status}").into());
        }
        for x in &p.output()[..n * channels] {
            monitor.write_all(&x.to_le_bytes())?;
        }
        for x in &p.capture()[..n * 2] {
            capture.write_all(&x.to_le_bytes())?;
        }
        for x in p.state() {
            states.write_all(&x.to_le_bytes())?;
        }
        frame += n;
        step += 1;
        if frame > rate as usize / 2
            && p.state()[2] == 0.0
            && p.state()[3] == 0.0
            && p.state()[7] == 0.0
        {
            break;
        }
    }
    assert_eq!(p.state().len(), STATE);
    assert_eq!(p.state()[0], frame as f64);
    assert_eq!(p.state()[2], 0.0);
    assert_eq!(p.state()[3], 0.0);
    assert_eq!(p.state()[5], 0.0);
    assert_eq!(p.state()[6], 0.0);
    assert_eq!(p.state()[7], 0.0);
    assert_eq!(p.state()[9], 2.0);
    assert_eq!(p.state()[22], mask.count_ones() as f64);
    monitor.flush()?;
    capture.flush()?;
    states.flush()?;
    Ok(())
}
