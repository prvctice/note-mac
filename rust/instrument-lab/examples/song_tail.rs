//! The synthetic low-register study (`piano_felt::song`, five passes) through
//! the app's engine path (`piano_app::app`) at its fixed controls with the
//! Pedal knob set, rendered with a long tail after its last note, to check
//! that nothing grows (docs/piano/LIVE.md, 14). Nothing is played.
//! usage: song_tail <out.wav> <k2> <tail seconds>
use note_instrument_lab::piano::DEFINITION;
use note_instrument_lab::piano_app::{app, write};
use note_instrument_lab::piano_felt::song;
use note_instrument_lab::Options;

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() < 3 {
        return Err("usage: song_tail <out.wav> <k2> <tail seconds>".into());
    }
    let k2: f64 = args[1].parse().map_err(|_| "k2")?;
    let tail: f64 = args[2].parse().map_err(|_| "tail")?;
    let (mut music, mut macros) = song(5);
    music.tail = tail;
    for m in macros.iter_mut() {
        if m.0 == "k2" {
            m.1 = k2;
        }
    }
    let s = app(DEFINITION, &music, &macros, &Options::default())?;
    write(std::path::Path::new(&args[0]), &s)
}
