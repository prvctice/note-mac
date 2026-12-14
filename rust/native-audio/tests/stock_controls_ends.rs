//! Every stock instrument's pad axes and knobs take their ends through the
//! app's command path: each control at exactly 0 and exactly 1
//! (`SoundAction::Controls`, as a dragged control sends), every command
//! accepted by the host and the renderer, and a chord played there sounds,
//! finite. (The Pedal knob at exactly 1 was once refused; the Bass and the
//! Analog synth joined the suite on night-3.)
use note_native_audio::control::sound::{SoundAction, SoundTarget};
use note_native_audio::control::{Choice, Host};
use note_native_audio::note_instrument;
use note_native_audio::render::{Renderer, BLOCK};

const RATE: u32 = 48000;
const CONTROLS: [&str; 5] = ["pad_x", "pad_y", "k1", "k2", "k3"];

fn until(host: &mut Host, renderer: &mut Renderer, t: f64, peak: &mut f32) {
    let mut out = [0.0f32; BLOCK * 2];
    while host.now() < t {
        renderer.output(&mut out, 2, false);
        assert!(out.iter().all(|v| v.is_finite()), "a sample is not finite");
        *peak = out.iter().fold(*peak, |m, v| m.max(v.abs()));
        let now = host.now();
        host.pump(now).expect("the renderer accepts every command");
    }
}

#[test]
fn every_stock_control_takes_exactly_zero_and_one() {
    // (Phase 77 has no controls of its own: nothing to take to its ends.)
    for (id, json) in note_instrument::SUITE.iter().filter(|(id, _)| *id != "note-phase-77") {
        for control in CONTROLS {
            for end in [0.0, 1.0] {
                let (mut renderer, port) = Renderer::new(RATE).unwrap();
                let mut host = Host::interactive(port, RATE, Some(10.0)).unwrap();
                host.set_library_characters(note_instrument::signature_characters())
                    .unwrap();
                host.put_instrument(id, json).unwrap();
                let mut peak = 0.0f32;
                until(&mut host, &mut renderer, 0.05, &mut peak);
                host.select_instrument(Choice::Custom((*id).into())).unwrap();
                host.sound(SoundAction::Controls {
                    target: SoundTarget::Track(0),
                    values: vec![(control.to_owned(), end)],
                })
                .unwrap_or_else(|e| panic!("{id} {control} = {end}: {e}"));
                until(&mut host, &mut renderer, 0.6, &mut peak);
                let start = host.now();
                for key in [48u8, 55, 60, 64] {
                    host.positioned_on(key, 0.8, None, None).unwrap();
                }
                until(&mut host, &mut renderer, start + 0.6, &mut peak);
                for key in [48u8, 55, 60, 64] {
                    host.player_off(key).unwrap();
                }
                until(&mut host, &mut renderer, start + 1.2, &mut peak);
                // What the app plays (the capture: track strip and master).
                let heard = host
                    .capture
                    .frames()
                    .iter()
                    .fold(0.0f32, |m, f| m.max(f[0].abs()).max(f[1].abs()));
                assert!(heard > 1e-3, "{id} {control} = {end}: silent (peak {heard})");
                let _ = host.stop("test");
            }
        }
    }
}
