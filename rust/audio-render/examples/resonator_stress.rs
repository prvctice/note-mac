//! Polyphony stress for the stock Piano (the resonator piano), release
//! build: a pedalled glissando (the Pedal knob at 1: every damper lifted,
//! so nothing dies early) climbing the keyboard a key every 20 ms until
//! `voices` notes sound, then held. Reports the callback's time per
//! 128-frame buffer at 48 kHz (2.667 ms of audio) through the whole
//! renderer: the voices, the Piano's attitude and environment, the mixer.
//!
//! ```text
//! cargo run --release --example resonator_stress --features bundled-piano,native-headroom -- [voices...]
//! ```
//! Nothing is played.
use note_audio_render::{Ack, Control, Message, PlanStatus, Renderer, VOICES};
use note_dsp::{live_timing::VoiceToken, VoiceParams};
use note_instrument::InstrumentSet;
use std::sync::atomic::Ordering;
use std::time::Instant;

const RATE: u32 = 48000;
const FRAMES: usize = 128;

fn run(voices: usize, pedal: f64) -> String {
    let (mut renderer, mut port) = Renderer::new(RATE, |n| Ok(vec![0.5; n])).unwrap();
    let mut set = InstrumentSet::new();
    set.put("note-piano", note_instrument::suite("note-piano").unwrap())
        .unwrap();
    let compiled = set.custom("note-piano").unwrap().compiled().clone();
    let mut controls = compiled.default_controls();
    compiled.set_macro(&mut controls, "k2", pedal).unwrap();
    port.commands
        .install_plan(set.plan("note-piano", f64::from(RATE), &[]).unwrap())
        .unwrap();
    let mut out = [0.0f32; FRAMES * 2];
    let mut generation = None;
    let budget = FRAMES as f64 / f64::from(RATE);
    let (mut gliss, mut held) = (Vec::new(), Vec::new());
    let mut started = 0usize;
    let mut next_at = 0.0;
    let mut block = 0u64;
    let mut sounding_max = 0u32;
    loop {
        let now = port.shared.frame.load(Ordering::Acquire) as f64 / f64::from(RATE);
        if let Some(generation) = generation {
            if started < voices && now >= next_at {
                // Up the keyboard in fifths and octaves, wrapping: every
                // note a different key (a real glissando re-strikes none).
                let key = 21.0 + (started * 7 % 88) as f64;
                port.commands
                    .push(Message {
                        token: VoiceToken {
                            slot: started as u32 + 1,
                            generation: 1,
                        },
                        control: Control::StartCustom {
                            slot: 0,
                            generation,
                            params: VoiceParams {
                                midi: key,
                                velocity: 0.75,
                                start_time: now + 0.005,
                                ..VoiceParams::default()
                            },
                            controls,
                            adjust: note_instrument::PadAdjust::NONE,
                            pending: false,
                            destination: 0,
                        },
                    })
                    .unwrap();
                started += 1;
                next_at = now + 0.02;
            }
        }
        let t = Instant::now();
        renderer.output(&mut out, 2, false);
        let took = t.elapsed().as_secs_f64();
        if generation.is_some() {
            if started < voices {
                gliss.push(took);
            } else {
                held.push(took);
            }
        }
        sounding_max = sounding_max.max(port.shared.active.load(Ordering::Acquire));
        while let Ok(ack) = port.acknowledgments.pop() {
            if let Ack::Plan {
                generation: g,
                status: PlanStatus::Bound { .. },
                ..
            } = ack
            {
                generation = Some(g);
            }
        }
        while port.capture.pop().is_ok() {}
        block += 1;
        // Two seconds held after the last note.
        if started >= voices && held.len() as f64 * budget > 2.0 {
            break;
        }
        assert!(block < 1_000_000);
    }
    assert_eq!(
        port.shared.fault.load(Ordering::Acquire),
        0,
        "renderer fault"
    );
    let stats = |x: &mut Vec<f64>| {
        x.sort_by(|a, b| a.total_cmp(b));
        let mean = x.iter().sum::<f64>() / x.len() as f64;
        let p99 = x[(x.len() as f64 * 0.99) as usize];
        let max = *x.last().unwrap();
        format!(
            "mean {:.3} ms ({:.0} %), p99 {:.3} ms ({:.0} %), max {:.3} ms ({:.0} %)",
            mean * 1e3,
            100.0 * mean / budget,
            p99 * 1e3,
            100.0 * p99 / budget,
            max * 1e3,
            100.0 * max / budget
        )
    };
    format!(
        "{voices} voices (pedal {pedal}), {sounding_max} sounding at most\n  glissando: {}\n  held:      {}",
        stats(&mut gliss),
        stats(&mut held)
    )
}

fn main() {
    let mut voices: Vec<usize> = std::env::args()
        .skip(1)
        .filter_map(|a| a.parse().ok())
        .collect();
    if voices.is_empty() {
        voices = vec![64, 96];
    }
    println!(
        "callback per {FRAMES}-frame buffer at {RATE} Hz (budget {:.3} ms), {VOICES} voice slots",
        FRAMES as f64 / f64::from(RATE) * 1e3
    );
    for v in voices {
        println!("{}", run(v.min(VOICES), 1.0));
    }
}
