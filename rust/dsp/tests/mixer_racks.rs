//! Strip racks in the mixer (`Mixer::set_rack`): where they sit, what they
//! change, swaps and on/off under sound, and that an empty rack is the
//! graph it always was.
use note_dsp::biquad::Kind as FilterKind;
use note_dsp::chain::*;
use note_dsp::compressor::Parameters as Comp;
use note_dsp::convolver::{Convolver, Impulse, Prepared};
use note_dsp::instrument::{input_bus, BusProfile, Instrument, COUNT};
use note_dsp::mixer::{Configuration, Mixer, Monitor, Options, RackPlace};
use note_dsp::strip::{Band, Parameters};

const RATE: f64 = 48000.0;
const DESKTOP: Options = Options {
    aligned: true,
    limiter: true,
};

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
/// The desktop's graph with two tracks, each playing through its input
/// bus (the slot a track with a rack plays through), and the drums'
/// fader on a custom bus. No room.
fn graph() -> Mixer {
    let room = Convolver::new(
        Prepared::new(Impulse::new(RATE, vec![1.0], None, false).unwrap()).unwrap(),
    )
    .unwrap();
    let bands = [
        Band {
            kind: FilterKind::Lowshelf,
            frequency: 120.0,
            q: 1.0,
        },
        Band {
            kind: FilterKind::Peaking,
            frequency: 1000.0,
            q: 0.8,
        },
        Band {
            kind: FilterKind::Highshelf,
            frequency: 6000.0,
            q: 1.0,
        },
    ];
    let profiles: [BusProfile; COUNT] =
        std::array::from_fn(|i| Instrument::from_code(i as u32).unwrap().bus_profile());
    let mut m = Mixer::with_options(
        Configuration {
            rate: RATE,
            frame: 0,
            bands,
            tracks: &[Parameters::default(); 2],
            master: Parameters::default(),
            reverb: 0.0,
            monitor: Monitor {
                volume: 1.0,
                muted: false,
            },
        },
        room,
        &profiles,
        DESKTOP,
    )
    .unwrap();
    for t in 0..2 {
        m.configure_bus(input_bus(t), unity(), None).unwrap();
        m.activate(t, input_bus(t)).unwrap();
    }
    m.enable_meter(0).unwrap();
    m.enable_meter(1).unwrap();
    m
}
fn block(kind: Kind, values: &[(&str, f64)]) -> BlockSpec {
    let mut b = BlockSpec::new(kind, Field::Attitude);
    for (name, v) in values {
        b = b.with(name, None, *v).unwrap();
    }
    b
}
fn chain(blocks: Vec<BlockSpec>) -> Box<Chain> {
    Box::new(Chain::prepare(&ChainSpec { blocks, seed: 7 }, RATE).unwrap())
}
fn tone(n: usize, hz: f32, level: f32) -> f32 {
    level * (std::f32::consts::TAU * hz * n as f32 / RATE as f32).sin()
}
/// Track 0 plays a 220 Hz tone, track 1 a 330 Hz one.
fn feed(m: &mut Mixer, n: usize) -> [f32; 2] {
    let a = tone(n, 220.0, 0.25);
    let b = tone(n, 330.0, 0.2);
    m.add(0, input_bus(0), [a, a]).unwrap();
    m.add(1, input_bus(1), [b, -b]).unwrap();
    m.process([0.0; 2], [0.0; 2]).unwrap().pre_master
}
fn kink(x: &[f32]) -> f32 {
    x.windows(3)
        .map(|w| (w[2] - 2.0 * w[1] + w[0]).abs())
        .fold(0.0, f32::max)
}

/// No rack, an empty rack set and cleared, a master rack set to none: the
/// graph plays every sample as it did.
#[test]
fn empty_racks_are_the_graph_bit_for_bit() {
    let mut a = graph();
    let mut b = graph();
    for place in [RackPlace::Track(0), RackPlace::Track(1), RackPlace::Fader, RackPlace::Master] {
        assert!(b.set_rack(place, None).unwrap().is_none());
    }
    for n in 0..48000 {
        let x = feed(&mut a, n);
        let y = feed(&mut b, n);
        assert_eq!(x.map(f32::to_bits), y.map(f32::to_bits), "frame {n}");
    }
    assert_eq!(a.monitor_latency(), b.monitor_latency());
}

/// A gain unit on track 0 changes track 0's sound by its gain and leaves
/// track 1's alone (its meter reads the same); a saturation and phaser
/// rack sounds as the same chain run on that track's signal before the
/// mixer.
#[test]
fn a_unit_on_a_strip_changes_that_strip_as_its_block_would_and_no_other() {
    let mut plain = graph();
    let mut racked = graph();
    racked
        .set_rack(RackPlace::Track(0), Some(chain(vec![block(Kind::Gain, &[("gain_db", -6.0)])])))
        .unwrap();
    for n in 0..24000 {
        feed(&mut plain, n);
        feed(&mut racked, n);
    }
    let (p0, p1) = (plain.meter(0).unwrap(), plain.meter(1).unwrap());
    let (r0, r1) = (racked.meter(0).unwrap(), racked.meter(1).unwrap());
    assert_eq!(format!("{p1:?}"), format!("{r1:?}"), "track 1 is untouched");
    assert!((r0.rms - (p0.rms - 6.0)).abs() < 0.05, "{} vs {}", r0.rms, p0.rms);

    // A nonlinear rack: the mixer's output is the same chain's run on the
    // track's signal ahead of an unracked mixer (the strip and slot are
    // unity), within float rounding.
    let rack = || {
        chain(vec![
            block(
                Kind::Saturation {
                    curve: SaturationCurve::Tube,
                    oversampling: 1,
                },
                &[("drive_db", 18.0)],
            ),
            block(Kind::Phaser { stages: 4 }, &[("feedback", 0.4), ("mix", 0.5)]),
        ])
    };
    let mut racked = graph();
    racked.set_rack(RackPlace::Track(0), Some(rack())).unwrap();
    let mut before = graph();
    let mut own = rack();
    let mut worst = 0.0f32;
    for n in 0..24000 {
        let a = tone(n, 220.0, 0.25);
        let b = tone(n, 330.0, 0.2);
        racked.add(0, input_bus(0), [a, a]).unwrap();
        racked.add(1, input_bus(1), [b, -b]).unwrap();
        let x = racked.process([0.0; 2], [0.0; 2]).unwrap().pre_master;
        let pre = own.process([a, a], &Keys::NONE);
        before.add(0, input_bus(0), pre).unwrap();
        before.add(1, input_bus(1), [b, -b]).unwrap();
        let y = before.process([0.0; 2], [0.0; 2]).unwrap().pre_master;
        worst = worst.max((x[0] - y[0]).abs()).max((x[1] - y[1]).abs());
    }
    assert!(worst < 1e-5, "{worst}");
}

/// Order matters: saturation into a hot EQ is not the EQ into saturation.
#[test]
fn unit_order_matters_for_a_nonlinear_pair() {
    let sat = || {
        block(
            Kind::Saturation {
                curve: SaturationCurve::Tube,
                oversampling: 1,
            },
            &[("drive_db", 20.0)],
        )
    };
    let eq = || {
        BlockSpec::new(
            Kind::Eq {
                bands: vec![EqBand {
                    shape: EqShape::LowShelf,
                    slope: 12,
                }],
            },
            Field::Attitude,
        )
        .with("frequency", Some(0), 400.0)
        .unwrap()
        .with("gain_db", Some(0), 12.0)
        .unwrap()
    };
    let mut ab = graph();
    let mut ba = graph();
    ab.set_rack(RackPlace::Track(0), Some(chain(vec![sat(), eq()]))).unwrap();
    ba.set_rack(RackPlace::Track(0), Some(chain(vec![eq(), sat()]))).unwrap();
    let mut diff = 0.0f64;
    for n in 0..24000 {
        let x = feed(&mut ab, n);
        let y = feed(&mut ba, n);
        diff += f64::from((x[0] - y[0]).powi(2));
    }
    let rms = (diff / 24000.0).sqrt();
    assert!(rms > 0.01, "A→B and B→A differ by {rms} RMS");
}

/// Switched off, a unit crossfades to its dry signal: once the ramp has
/// passed, the strip plays as an unracked one (to within 1e-6), and a
/// switch on and off makes no step.
#[test]
fn bypass_returns_the_dry_path_without_a_click() {
    let mut plain = graph();
    let mut racked = graph();
    racked
        .set_rack(
            RackPlace::Track(0),
            Some(chain(vec![
                block(Kind::Phaser { stages: 6 }, &[("feedback", 0.5)]),
                block(Kind::Tremolo, &[("depth", 0.8)]),
            ])),
        )
        .unwrap();
    let mut out = Vec::new();
    for n in 0..24000 {
        feed(&mut plain, n);
        out.push(feed(&mut racked, n)[0]);
    }
    let steady = kink(&out[12000..]);
    racked.set_rack_enabled(RackPlace::Track(0), 0, false).unwrap();
    racked.set_rack_enabled(RackPlace::Track(0), 1, false).unwrap();
    let mut edge = Vec::new();
    let mut worst = 0.0f32;
    for n in 24000..72000 {
        let x = feed(&mut plain, n);
        let y = feed(&mut racked, n);
        edge.push(y[0]);
        if n > 24000 + 2400 {
            worst = worst.max((x[0] - y[0]).abs()).max((x[1] - y[1]).abs());
        }
    }
    assert!(worst < 1e-6, "bypassed: {worst} from the dry path");
    let switched = kink(&edge[..4800]);
    assert!(switched < 2.0 * steady.max(1e-3), "a step: {switched} vs {steady}");
    // On again: no step either.
    racked.set_rack_enabled(RackPlace::Track(0), 0, true).unwrap();
    let mut back = Vec::new();
    for n in 72000..76800 {
        back.push(feed(&mut racked, n)[0]);
    }
    assert!(kink(&back) < 2.0 * steady.max(1e-3), "{} vs {steady}", kink(&back));
}

/// An off echo in a saved rack should not make every dry note reserve
/// the mixer's entire tail budget. Re-enable it and the allowance returns.
#[test]
fn a_disabled_echo_does_not_extend_the_mixers_tail() {
    let mut plain = graph();
    let mut racked = graph();
    let mut echo = chain(vec![block(Kind::Delay, &[("time", 2.0), ("feedback", 0.95)])]);
    echo.set_enabled_now(0, false).unwrap();
    racked.set_rack(RackPlace::Master, Some(echo)).unwrap();
    for n in 0..4800 {
        feed(&mut plain, n);
        feed(&mut racked, n);
    }
    assert_eq!(racked.pending_tail_frames(), plain.pending_tail_frames());
    racked.set_rack_enabled(RackPlace::Master, 0, true).unwrap();
    for n in 4800..7200 {
        feed(&mut racked, n);
    }
    assert!(racked.pending_tail_frames() > 59 * RATE as u64);
}

/// A reverb switched off rings out: its tail keeps sounding after the
/// input to it has faded.
#[test]
fn a_bypassed_reverb_rings_out() {
    let mut m = graph();
    m.set_rack(
        RackPlace::Track(0),
        Some(chain(vec![{
            let mut b = BlockSpec::new(Kind::Plate, Field::Environment);
            let i = Kind::Plate.params().iter().position(|p| p.param.name == "decay").unwrap();
            b.values[i] = 4.0;
            let mix = b.values.len() - 1;
            b.values[mix] = 1.0;
            b
        }])),
    )
    .unwrap();
    // A burst, then silence on the track; switched off right after it.
    for n in 0..9600 {
        let a = if n < 4800 { tone(n, 440.0, 0.3) } else { 0.0 };
        m.add(0, input_bus(0), [a, a]).unwrap();
        m.process([0.0; 2], [0.0; 2]).unwrap();
    }
    m.set_rack_enabled(RackPlace::Track(0), 0, false).unwrap();
    let mut late = 0.0f32;
    for n in 0..24000 {
        let y = m.process([0.0; 2], [0.0; 2]).unwrap().pre_master;
        if n > 9600 {
            late = late.max(y[0].abs());
        }
    }
    assert!(late > 1e-4, "the plate still rings 0.2 s after it was switched off: {late}");
}

/// Adding, replacing and removing a rack under sound crossfade: no step.
#[test]
fn rack_swaps_under_sound_make_no_click() {
    let mut m = graph();
    let mut out = Vec::new();
    for n in 0..24000 {
        out.push(feed(&mut m, n)[0]);
    }
    let steady = kink(&out[12000..]);
    let racks = [
        Some(chain(vec![block(Kind::Gain, &[("gain_db", 6.0)])])),
        Some(chain(vec![
            block(Kind::Phaser { stages: 4 }, &[]),
            block(Kind::Gain, &[("gain_db", -6.0)]),
        ])),
        None,
    ];
    let mut retired = Vec::new();
    let mut worst = 0.0f32;
    let mut n = 24000;
    for rack in racks {
        if let Some(old) = m.set_rack(RackPlace::Track(0), rack).unwrap() {
            retired.push(old);
        }
        let mut seg = Vec::new();
        for _ in 0..4800 {
            seg.push(feed(&mut m, n)[0]);
            n += 1;
        }
        worst = worst.max(kink(&seg));
        while let Some(c) = m.take_drained() {
            retired.push(c);
        }
    }
    assert!(worst < 2.0 * steady.max(1e-3), "a swap stepped: {worst} vs {steady}");
}

/// The master rack runs before the output limiter: a rack 18 dB hot still
/// leaves the output at or under -1 dBTP (the samples, and 4x between
/// them), and its latency moves the monitor's.
#[test]
fn the_master_rack_sits_before_the_limiter() {
    let mut m = graph();
    let before = m.monitor_latency();
    m.set_rack(
        RackPlace::Master,
        Some(chain(vec![
            block(Kind::Gain, &[("gain_db", 18.0)]),
            block(Kind::Limiter, &[("ceiling_db", 0.0)]),
        ])),
    )
    .unwrap();
    assert!(m.monitor_latency() > before, "the master rack's look-ahead counts");
    let ceiling = 10f32.powf(-1.0 / 20.0);
    let mut out = Vec::new();
    for n in 0..48000 {
        out.push(feed(&mut m, n));
    }
    let mut peak = 0.0f32;
    for w in out.windows(2) {
        for ch in 0..2 {
            for k in 0..4 {
                let t = k as f32 / 4.0;
                peak = peak.max((w[0][ch] * (1.0 - t) + w[1][ch] * t).abs());
            }
        }
    }
    assert!(peak > 0.5, "it is hot: {peak}");
    assert!(peak <= ceiling * 1.001, "{peak} over {ceiling}");
}

/// The drums' rack runs before their fader: the fader's meter reads it.
#[test]
fn the_fader_rack_runs_before_the_drums_fader() {
    let mut m = graph();
    let bus = COUNT + 2;
    m.configure_bus(bus, unity(), None).unwrap();
    m.activate(0, bus).unwrap();
    m.set_bus_fader(Some(bus), 1.0, 0.0, 0.01).unwrap();
    m.enable_fader_meter();
    let mut plain = 0.0;
    for (pass, rack) in [None, Some(chain(vec![block(Kind::Gain, &[("gain_db", -12.0)])]))]
        .into_iter()
        .enumerate()
    {
        m.set_rack(RackPlace::Fader, rack).unwrap();
        for n in 0..24000 {
            let a = tone(n, 200.0, 0.3);
            m.add(0, bus, [a, a]).unwrap();
            m.process([0.0; 2], [0.0; 2]).unwrap();
        }
        let r = m.fader_meter().rms;
        if pass == 0 {
            plain = r;
        } else {
            assert!((r - (plain - 12.0)).abs() < 0.1, "{r} vs {plain}");
        }
    }
}
