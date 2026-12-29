//! Shared effect channels in the mixer: what they hear and when, that the
//! rest of the mix waits for them, solo and mute, coming and going under
//! sound, and that stems with them still add up to the mix.
use note_dsp::biquad::Kind as FilterKind;
use note_dsp::chain::*;
use note_dsp::compressor::Parameters as Comp;
use note_dsp::convolver::{Convolver, Impulse, Prepared};
use note_dsp::instrument::{input_bus, BusProfile, Instrument, COUNT};
use note_dsp::mixer::{
    Configuration, Mix, Mixer, Monitor, Options, RackPlace, SharedChannel, SharedSettings,
    SharedStrip, DRUM_SEND,
};
use note_dsp::strip::{Band, Parameters};

const RATE: f64 = 48000.0;
const DRUMS: usize = COUNT + 2;

fn unity() -> BusProfile {
    BusProfile {
        input_gain: 1.0,
        lowpass: None,
        compressor: Comp {
            threshold: 0.0,
            knee: 0.0,
            ratio: 1.0,
            attack: 0.003,
            release: 0.25,
        },
        output_gain: 1.0,
    }
}
fn chain(blocks: Vec<BlockSpec>) -> Box<Chain> {
    Box::new(Chain::prepare(&ChainSpec { blocks, seed: 7 }, RATE).unwrap())
}
fn drive() -> BlockSpec {
    BlockSpec::new(Kind::Tape, Field::Attitude)
}
fn limiter() -> BlockSpec {
    BlockSpec::new(Kind::Limiter, Field::Attitude)
        .with("ceiling_db", None, 0.0)
        .unwrap()
}
/// The desktop's graph: two tracks on their slots and the drums on a bus
/// of their own, in a room at `reverb`.
fn graph(mix: Mix, reverb: f64) -> Mixer {
    let room = Convolver::new(Prepared::new(Impulse::room(RATE, true).unwrap()).unwrap()).unwrap();
    let bands = [
        (FilterKind::Lowshelf, 120.0),
        (FilterKind::Peaking, 1000.0),
        (FilterKind::Highshelf, 6000.0),
    ]
    .map(|(kind, frequency)| Band { kind, frequency, q: 1.0 });
    let profiles: [BusProfile; COUNT] =
        std::array::from_fn(|i| Instrument::from_code(i as u32).unwrap().bus_profile());
    let mut m = Mixer::with_mix(
        Configuration {
            rate: RATE,
            frame: 0,
            bands,
            tracks: &[Parameters::default(); 2],
            master: Parameters::default(),
            reverb,
            monitor: Monitor { volume: 1.0, muted: false },
        },
        room,
        &profiles,
        Options { aligned: true, limiter: true },
        mix,
    )
    .unwrap();
    for t in 0..2 {
        m.configure_bus(input_bus(t), unity(), None).unwrap();
        m.activate(t, input_bus(t)).unwrap();
    }
    m.configure_bus(DRUMS, unity(), None).unwrap();
    m.activate(2, DRUMS).unwrap();
    m.set_bus_fader(Some(DRUMS), 0.8, 0.0, 0.01).unwrap();
    m
}
fn add(m: &mut Mixer, strip: SharedStrip) {
    let channel = Box::new(SharedChannel::new(RATE, strip).unwrap());
    let (_, refused) = m.add_shared(channel, Mixer::shared_room(m.shared_channels() + 1));
    assert!(refused.is_none());
}
fn sent(key: u32, sends: &[(usize, f64)]) -> SharedStrip {
    let mut strip = SharedStrip::new(key);
    for &(slot, amount) in sends {
        strip.sends[slot] = amount;
    }
    strip
}
fn tone(n: usize, hz: f32, level: f32) -> f32 {
    level * (std::f32::consts::TAU * hz * n as f32 / RATE as f32).sin()
}
fn feed(m: &mut Mixer, n: usize) -> [f32; 2] {
    let a = tone(n, 220.0, 0.12) * if n % 12000 < 6000 { 1.0 } else { 0.0 };
    let b = tone(n, 330.0, 0.1);
    let d = 0.2 * (-((n % 24000) as f32) / 400.0).exp() * tone(n, 90.0, 1.0);
    m.add(0, input_bus(0), [a, a]).unwrap();
    m.add(1, input_bus(1), [b, -b]).unwrap();
    m.add(2, DRUMS, [d, d]).unwrap();
    m.process([0.0; 2], [0.0; 2]).unwrap().pre_master
}
fn kink(x: &[f32]) -> f32 {
    x.windows(3).map(|w| (w[2] - 2.0 * w[1] + w[0]).abs()).fold(0.0, f32::max)
}

/// A channel nothing is sent to changes no sample.
#[test]
fn a_channel_nobody_sends_to_is_the_mix_bit_for_bit() {
    let mut a = graph(Mix::FULL, 0.2);
    let mut b = graph(Mix::FULL, 0.2);
    add(&mut b, SharedStrip::new(1));
    for n in 0..24000 {
        if n == 9000 {
            add(&mut b, SharedStrip::new(2));
        }
        assert_eq!(feed(&mut a, n), feed(&mut b, n), "frame {n}");
    }
    assert_eq!(a.monitor_latency(), b.monitor_latency());
}

/// What a track sends whole comes back on the very frame its own sound
/// does, whatever the shared rack's latency, and from after its fader; the
/// click waits as long.
#[test]
fn a_shared_rack_with_look_ahead_keeps_the_whole_mix_in_time() {
    for own_room in [false, true] {
        let mut plain = graph(Mix::FULL, 0.0);
        let mut shared = graph(Mix::FULL, 0.0);
        if own_room {
            let gain = || BlockSpec::new(Kind::Gain, Field::Environment);
            plain.configure_bus(input_bus(0), unity(), Some(chain(vec![gain()]))).unwrap();
            shared.configure_bus(input_bus(0), unity(), Some(chain(vec![gain()]))).unwrap();
        }
        add(&mut shared, sent(1, &[(0, 1.0)]));
        add(&mut shared, SharedStrip::new(2));
        shared.set_rack(RackPlace::Shared(1), Some(chain(vec![limiter()]))).unwrap();
        shared
            .set_rack(RackPlace::Shared(2), Some(chain(vec![limiter(), limiter()])))
            .unwrap();
        for m in [&mut plain, &mut shared] {
            m.set_strip(0, note_dsp::strip::Field::Gain, 0.5, 0.001).unwrap();
        }
        let later = (shared.monitor_latency() - plain.monitor_latency()) as usize;
        assert!(later > 0);
        let run = |m: &mut Mixer| -> (Vec<[f32; 2]>, usize) {
            let mut click = None;
            let out = (0..9600)
                .map(|n| {
                    let x = if n == 4800 { [0.25, 0.125] } else { [0.0; 2] };
                    let c = if n == 3000 { [0.5; 2] } else { [0.0; 2] };
                    m.add(0, input_bus(0), x).unwrap();
                    let taps = m.process([0.0; 2], c).unwrap();
                    if click.is_none() && taps.monitor[0].abs() > 0.1 {
                        click = Some(n);
                    }
                    taps.pre_master
                })
                .collect();
            (out, click.unwrap())
        };
        let (a, click_a) = run(&mut plain);
        let (b, click_b) = run(&mut shared);
        assert_eq!(click_b - click_a, later);
        let at = a.iter().position(|x| x[0].abs() > 0.01).unwrap();
        for n in 0..a.len() - later {
            for ch in 0..2 {
                assert!((b[n + later][ch] - 2.0 * a[n][ch]).abs() < 2e-4, "{n}: {:?} {:?}", b[n + later], a[n]);
            }
        }
        assert!(b[at + later][0] > 0.2);
    }
}

/// Every strip's own stem and each shared channel's add up to the mix, the
/// shared racks not being linear at all (a tape, driven by all of them),
/// and one of them with look-ahead; the room, a chain with a room of its
/// own and a master rack beside them.
#[test]
fn stems_with_shared_channels_add_up_to_the_mix() {
    const FRAMES: usize = 60000;
    let arranged = |mix: Mix| {
        let mut m = graph(mix, 0.3);
        m.configure_bus(
            input_bus(0),
            unity(),
            Some(chain(vec![BlockSpec::new(Kind::Reverb, Field::Environment)])),
        )
        .unwrap();
        add(&mut m, sent(1, &[(0, 0.5), (1, 0.8), (DRUM_SEND, 0.3)]));
        add(&mut m, sent(5, &[(1, 0.4)]));
        m.set_rack(RackPlace::Shared(1), Some(chain(vec![drive()]))).unwrap();
        m.set_rack(RackPlace::Shared(5), Some(chain(vec![limiter()]))).unwrap();
        m.set_rack(RackPlace::Master, Some(chain(vec![limiter()]))).unwrap();
        m.set_rack_enabled(RackPlace::Master, 0, false).unwrap();
        m
    };
    let stem = |isolate, shared| Mix { isolate, shared, master: false, space: true };
    let run = |mix| -> Vec<[f32; 2]> {
        let mut m = arranged(mix);
        (0..FRAMES).map(|n| feed(&mut m, n)).collect()
    };
    let whole = run(Mix::FULL);
    let stems: Vec<_> = [
        stem(Some(0), None),
        stem(Some(1), None),
        stem(Some(2), None),
        stem(None, Some(1)),
        stem(None, Some(5)),
    ]
    .map(run)
    .into();
    let mut worst = 0.0f32;
    for n in 0..FRAMES {
        for ch in 0..2 {
            let sum: f32 = stems.iter().map(|s| s[n][ch]).sum();
            worst = worst.max((sum - whole[n][ch]).abs());
        }
    }
    assert!(worst < 1e-5, "{worst}");
    for (i, s) in stems.iter().enumerate() {
        let peak = s.iter().fold(0.0f32, |p, x| p.max(x[0].abs()));
        assert!(peak > 0.02, "stem {i}: {peak}");
    }
}

/// Muted, a channel is silent and the mix is what it was without it; a
/// soloed one leaves only what is sent to it.
#[test]
fn mute_and_solo_open_and_close_the_sends_and_the_dry_sound() {
    let mut plain = graph(Mix::FULL, 0.0);
    let mut m = graph(Mix::FULL, 0.0);
    let strip = sent(1, &[(0, 1.0)]);
    add(&mut m, strip);
    for n in 0..9600 {
        let a = feed(&mut plain, n);
        let b = feed(&mut m, n);
        if n > 4000 && n < 5000 {
            assert!(a != b);
        }
    }
    let muted = SharedSettings { strips: vec![SharedStrip { open: false, ..strip }], ..Default::default() };
    m.set_shared(&muted, 0.01).unwrap();
    for n in 9600..33600 {
        let a = feed(&mut plain, n);
        let b = feed(&mut m, n);
        if n > 12000 {
            for ch in 0..2 {
                assert!((a[ch] - b[ch]).abs() < 1e-9, "frame {n}");
            }
        }
    }
    // Solo the channel: no strip's own sound, only track 1's send.
    let mut heard = SharedSettings { strips: vec![strip], ..Default::default() };
    heard.dry = [false; note_dsp::mixer::SHARED_SENDS];
    m.set_shared(&heard, 0.01).unwrap();
    let mut alone = graph(Mix { isolate: Some(0), ..Mix::FULL }, 0.0);
    for n in 0..33600 {
        feed(&mut alone, n);
    }
    for n in 33600..57600 {
        let a = feed(&mut alone, n);
        let b = feed(&mut m, n);
        if n > 36000 {
            for ch in 0..2 {
                assert!((a[ch] - b[ch]).abs() < 1e-6, "frame {n}");
            }
        }
    }
}

/// Channels, their racks and their amounts come and go under a held tone
/// without a step; a channel gone gives back the mix, frame for frame.
#[test]
fn channels_come_and_go_under_sound_without_a_click() {
    let mut plain = graph(Mix::FULL, 0.0);
    let mut m = graph(Mix::FULL, 0.0);
    let held = |m: &mut Mixer, n: usize| {
        let a = tone(n, 220.0, 0.2);
        m.add(0, input_bus(0), [a, a]).unwrap();
        m.process([0.0; 2], [0.0; 2]).unwrap().pre_master[0]
    };
    let (mut a, mut b) = (Vec::new(), Vec::new());
    let mut returned = 0;
    for n in 0..96000 {
        match n {
            12000 => add(&mut m, sent(3, &[(0, 0.8)])),
            24000 => {
                m.set_rack(RackPlace::Shared(3), Some(chain(vec![limiter()]))).unwrap();
            }
            36000 => {
                let strips = vec![SharedStrip { gain: 0.4, pan: 0.5, ..sent(3, &[(0, 0.2)]) }];
                m.set_shared(&SharedSettings { strips, ..Default::default() }, 0.01).unwrap();
            }
            48000 => assert!(m.remove_shared(3)),
            // Back again while the old one fades.
            48500 => add(&mut m, sent(3, &[(0, 0.8)])),
            60000 => assert!(m.remove_shared(3)),
            _ => {}
        }
        a.push(held(&mut plain, n));
        b.push(held(&mut m, n));
        returned += usize::from(m.take_shared().is_some());
    }
    assert_eq!(returned, 2);
    assert_eq!(m.shared_channels(), 0);
    assert_eq!(m.monitor_latency(), plain.monitor_latency());
    let (quiet, heard) = (kink(&a[6000..]), kink(&b[6000..]));
    // (A crossfade's corners, no more: a step would be a hundred times it.)
    assert!(quiet < 0.0003 && heard < 0.0015, "{heard} beside {quiet}");
    assert_eq!(a[80000..], b[80000..]);
}

/// A refused channel comes back with its room, and nothing changes.
#[test]
fn a_channel_that_cannot_be_taken_in_comes_back() {
    let mut m = graph(Mix::FULL, 0.0);
    add(&mut m, SharedStrip::new(1));
    let again = Box::new(SharedChannel::new(RATE, SharedStrip::new(1)).unwrap());
    assert!(m.add_shared(again, Mixer::shared_room(4)).1.is_some());
    let cramped = Box::new(SharedChannel::new(RATE, SharedStrip::new(2)).unwrap());
    assert!(m.add_shared(cramped, Vec::new()).1.is_some());
    assert_eq!(m.shared_channels(), 1);
    assert!(!m.remove_shared(9));
    assert!(m.set_rack(RackPlace::Shared(9), None).is_err());
    let bad = SharedSettings { strips: vec![SharedStrip { gain: -1.0, ..SharedStrip::new(1) }], ..Default::default() };
    assert!(m.set_shared(&bad, 0.01).is_err());
}
