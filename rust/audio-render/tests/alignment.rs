//! Seam B through the whole renderer: on the desktop (aligned) renderer a
//! click and an audio-track impulse scheduled for the same frame reach the
//! monitor together, `monitor_latency_frames(rate)` later (the instrument
//! look-ahead and the output limiter); the website's renderer keeps the
//! click early by its own latency (the look-ahead and the output guard).
use note_audio_render::{monitor_latency_frames, InputBuses, MixerControl, Port, Renderer};
use note_dsp::{
    click::ClickParams,
    click_route::{Command, Operation},
    live_timing::VoiceToken,
};
use std::sync::atomic::Ordering;

const PULL: usize = 256;
const SECONDS: f64 = 0.75;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Lane {
    Click,
    Track,
}

/// The monitor's left channel over 1.5 s, with one hit in `lane` at frame
/// `SECONDS * rate`, and the published latency.
fn monitor(desktop: bool, rate: u32, lane: Lane) -> (Vec<f32>, usize, u64) {
    let entropy = |n| Ok(vec![0.5; n]);
    let (mut renderer, mut port): (Renderer, Port) = if desktop {
        Renderer::desktop(rate, entropy).unwrap()
    } else {
        Renderer::new(rate, entropy).unwrap()
    };
    port.shared.monitor_enabled.store(true, Ordering::Release);
    port.commands
        .mixer(MixerControl::Input { track: 0 })
        .unwrap();
    let at = (SECONDS * f64::from(rate)).round() as usize;
    if lane == Lane::Click {
        port.click
            .commands
            .push(Command {
                sequence: 1,
                token: VoiceToken {
                    slot: 1,
                    generation: 1,
                },
                call_frame: 0,
                operation: Operation::Start(ClickParams {
                    at: at as f64 / f64::from(rate),
                    accent: true,
                }),
            })
            .unwrap();
    }
    let frames = 2 * at;
    let mut out = Vec::with_capacity(frames);
    let mut track = vec![[0.0f32; 2]; PULL];
    while out.len() < frames {
        let start = out.len();
        track.fill([0.0; 2]);
        if lane == Lane::Track && (start..start + PULL).contains(&at) {
            track[at - start] = [0.5; 2];
        }
        let mut output = [0.0f32; PULL * 2];
        renderer.output_to_bus(
            &mut output,
            2,
            InputBuses {
                tracks: [&track, &[], &[], &[]],
                ..Default::default()
            },
        );
        while port.capture.pop().is_ok() {}
        while port.acknowledgments.pop().is_ok() {}
        while port.click.reports.pop().is_ok() {}
        out.extend(output.chunks(2).map(|s| s[0]));
    }
    assert_eq!(port.shared.fault.load(Ordering::Acquire), 0);
    let latency = port.shared.monitor_latency.load(Ordering::Acquire);
    (out, at, latency)
}

fn onset(out: &[f32]) -> usize {
    out.iter().position(|x| x.abs() > 1e-6).expect("sound")
}
fn peak(out: &[f32]) -> usize {
    out.iter()
        .enumerate()
        .max_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))
        .unwrap()
        .0
}

#[test]
fn the_desktop_renderer_brings_the_click_and_a_track_to_the_monitor_together() {
    for rate in [44100, 48000, 96000] {
        let latency = monitor_latency_frames(rate) as usize;
        let look_ahead = (0.006_f32 * rate as f32) as usize;
        // The desktop's output limiter (look-ahead plus its detector's 15
        // frames) in place of the website's soft-clip guard.
        let limiter = (note_dsp::mixer::OUTPUT_LOOKAHEAD_SECONDS * f64::from(rate as f32)).ceil() as usize + 15;
        assert_eq!(latency, look_ahead + limiter);
        let web_expected = look_ahead + note_dsp::waveshaper::Shaper4x::latency_frames();
        let (web_click, at, web_latency) = monitor(false, rate, Lane::Click);
        let (desk_click, _, desk_latency) = monitor(true, rate, Lane::Click);
        let (web_track, ..) = monitor(false, rate, Lane::Track);
        let (desk_track, ..) = monitor(true, rate, Lane::Track);
        assert_eq!(web_latency as usize, web_expected);
        assert_eq!(desk_latency as usize, latency);
        // The click lane: on time on the website, held back to the music on
        // the desktop, and otherwise the same sound.
        let web = onset(&web_click);
        let desk = onset(&desk_click);
        println!(
            "{rate}: click onset web +{} desktop +{}, track peak web +{} desktop +{} (latency {latency})",
            web - at,
            desk - at,
            peak(&web_track) - at,
            peak(&desk_track) - at,
        );
        // (The click's first nonzero sample is one frame after its
        // scheduled time, on both renderers.)
        assert!(web == at || web == at + 1, "{rate}: click at +{}", web - at);
        assert_eq!(desk, web + latency);
        let shift = |out: &[f32]| out[web..web + 2000].to_vec();
        assert_eq!(
            shift(&web_click),
            desk_click[desk..desk + 2000].to_vec(),
            "{rate}: the same click, later"
        );
        // The track (a unity input bus): no look-ahead on the desktop, padded
        // to the same frame.
        assert_eq!(peak(&web_track), at + web_expected);
        assert_eq!(peak(&desk_track), at + latency);
    }
}
