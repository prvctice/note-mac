//! drums/main (370588fc): the device session readies the drum pads at
//! open (`device.rs`: `host.ready_drum_pads()`).
use super::Sess;
use note_native_audio::control::Host;

pub fn at_open(host: &mut Host) {
    host.ready_drum_pads().unwrap();
}
/// The drum panel open and its pads clicked (opening it sends nothing to
/// the host by itself: the panel polls the state lanes).
pub fn panel_open(s: &mut Sess) {
    use note_core::drum_machine::Quantize;
    for pad in [36u8, 38, 42] {
        s.host
            .drum_hit(pad, 0.8, Quantize::Off, 0.0, false)
            .unwrap();
        s.run(0.4);
    }
    s.run(2.0);
}
/// The song's drum pattern played for a few bars, then stopped.
pub fn drums_played(s: &mut Sess) {
    use note_core::looper::Command;
    s.host.loop_command(Command::Play).unwrap();
    s.run(6.0);
    s.host.loop_command(Command::Stop(String::new())).unwrap();
    s.run(2.0);
}
pub fn track_instrument(host: &mut Host, t: usize) -> Option<String> {
    host.track_instrument(t).map(|c| c.id().to_owned()).ok()
}
