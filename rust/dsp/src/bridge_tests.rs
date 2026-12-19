use super::*;

fn oscillator(hz: f32, level: f32) -> Box<Voice> {
    let mut v = Box::new(Voice::new(48_000.).unwrap());
    v.live = 1;
    v.ports.offer(0, 0, 1.);
    v.re[0] = level;
    v.im2[0] = 0.3 * level;
    v.w0[0] = core::f32::consts::TAU * hz / 48000.;
    v
}
fn pair(f: f32, g: f32, local: bool) -> [f32; 4] {
    let mut bank = Bridge::new();
    bank.local = local;
    let mut a = oscillator(f, 1.);
    let mut b = oscillator(g, 0.);
    bank.begin(256, 48_000.);
    bank.gather(&mut a);
    bank.gather(&mut b);
    if !local {
        bank.solve();
        bank.return_to(&mut a);
        bank.return_to(&mut b);
    }
    [b.re[0], b.im[0], b.re2[0], b.im2[0]]
}
#[test]
fn nearby_modes_return_in_both_directions() {
    let to_d = pair(293.28, 293.08, false);
    let to_g = pair(293.08, 293.28, false);
    assert_eq!(to_d, to_g);
    assert!(to_d.iter().all(|x| x.abs() > 1e-7));
    assert_eq!(pair(293.28, 293.08, true), [0.; 4]);
    assert_eq!(pair(293.28, 391.7, false), [0.; 4]);
}
#[test]
fn scatter_cannot_supply_power() {
    let bank = Bridge::new();
    for r in &bank.admittance[1..] {
        for count in [1, 2, 4, 32, 256] {
            for dt in [
                1. / 96000.,
                32. / 48000.,
                128. / 48000.,
                256. / 44100.,
                512. / 22050.,
            ] {
                for phase in 0..8 {
                    let mut x = [0.7, -0.3, 0.1, 0.6];
                    let mut y = [0.1, -0.45, 0.55, 0.2];
                    for j in 0..4 {
                        y[j] += libm::sinf((phase + j) as f32);
                    }
                    let energy = |x: Pair, y: Pair| x.iter().chain(&y).map(|a| a * a).sum::<f32>();
                    let old = energy(x, y);
                    let mut w = Wave {
                        normal: x,
                        transverse: y,
                        count,
                    };
                    r.scatter(&mut w, dt);
                    for j in 0..4 {
                        x[j] += w.normal[j] * count as f32;
                        y[j] += w.transverse[j] * count as f32;
                    }
                    assert!(energy(x, y) <= old * 1.000003);
                }
            }
        }
    }
}
#[test]
fn isolated_boards_and_unsettled_notes() {
    let mut a = oscillator(293., 1.);
    let mut b = oscillator(293., 0.);
    let (mut one, mut two) = (Bridge::new(), Bridge::new());
    for bridge in [&mut one, &mut two] {
        bridge.begin(128, 48000.);
    }
    one.gather(&mut a);
    two.gather(&mut b);
    one.solve();
    two.solve();
    one.return_to(&mut a);
    two.return_to(&mut b);
    assert_eq!(b.re[0], 0.);
    assert_eq!(b.ports.ports[0].cross, [0.; 4]);
    assert_ne!(a.ports.ports[0].cross, [0.; 4]);
    one.begin(256, 48000.);
    a.pending = 1;
    one.gather(&mut a);
    assert_eq!(one.n, 0);
}
#[test]
fn culling_moves_port_not_a_different_partial() {
    let mut ports = Ports::default();
    ports.offer(0, 0, 0.8);
    ports.offer(1, 3, 0.6);
    ports.offer(1, 4, 0.1);
    ports.compact(0, 3, 0, 1);
    assert_eq!(ports.ports[0].index, ABSENT);
    assert_eq!(ports.ports[1].index, 0);
}

fn upper_voice(midi: u8, hz: f32, level: f32) -> Box<Voice> {
    let mut v = oscillator(hz, level);
    v.ports = Ports::default();
    v.ports.select(midi, 17, 0, 1., hz, 1.);
    v
}
fn excite_upper(midi: u8, hz: f32, isolate: bool) -> f32 {
    let mut a = upper_voice(40, 2820., 1.);
    let mut b = upper_voice(midi, hz, 0.);
    let mut bank = Bridge::new();
    bank.upper_alone = isolate;
    bank.begin(256, 48000.);
    bank.gather(&mut a);
    bank.gather(&mut b);
    bank.solve();
    bank.return_to(&mut a);
    bank.return_to(&mut b);
    b.re[0].abs() + b.im[0].abs()
}
#[test]
fn upper_exchange_respects_region_frequency_and_solo() {
    assert!(excite_upper(43, 2818., false) > 1.0e-6);
    assert_eq!(excite_upper(43, 2818., true), 0.);
    assert_eq!(excite_upper(58, 2818., false), 0.);
    assert_eq!(excite_upper(43, 3010., false), 0.);
}
#[test]
fn upper_culling_tracks_winning_oscillator_only() {
    let mut p = Ports::default();
    p.select(48, 11, 2, 0.9, 2510., 0.2);
    p.select(48, 12, 3, 0.4, 2570., 0.5);
    p.select(48, 19, 4, 0.3, 2750., 0.7);
    assert_eq!(p.upper[1].index, 3);
    p.compact(2, 4, 11, 19);
    assert_eq!(p.upper[1].index, 3);
    assert_eq!(p.upper[2].index, 2);
    p.compact(2, 3, 19, 12);
    assert_eq!(p.upper[1].index, 2);
    assert_eq!(p.upper[2].index, ABSENT);
}
#[test]
fn upper_return_does_not_move_low_modes_or_recruit_high_fundamental() {
    let mut bank = Bridge::new();
    let mut zero = Bridge::new();
    zero.upper_strength = 0.;
    let mut a = oscillator(294., 1.);
    let mut b = oscillator(294., 1.);
    let mut high = oscillator(3900., 1.);
    let mut extra = upper_voice(40, 2275., 1.);
    for n in 1..120 {
        bank.begin(n * 128, 48000.);
        zero.begin(n * 128, 48000.);
        bank.gather(&mut a);
        bank.gather(&mut high);
        bank.gather(&mut extra);
        zero.gather(&mut b);
        bank.solve();
        zero.solve();
        bank.return_to(&mut a);
        bank.return_to(&mut extra);
        bank.return_to(&mut high);
        zero.return_to(&mut b);
        assert_eq!(high.re[0], 1.);
        assert_eq!(high.im[0], 0.);
        assert_eq!(a.re[0], b.re[0]);
        assert_eq!(a.im[0], b.im[0]);
        assert_eq!(a.ports.ports[0].cross, b.ports.ports[0].cross);
    }
    assert_ne!(extra.re[0], 1.);
}
#[test]
fn upper_boundaries_and_pitch_bends_cannot_alias_to_low_bins() {
    let mut bank = Bridge::new();
    bank.begin(128, 48000.);
    for freq in [
        1900., 2001., 2320., 3054., 3120., 5110., 6047., 6048., 8100.,
    ] {
        let mut v = upper_voice(91, freq, 1.);
        bank.gather(&mut v);
        for p in v.ports.upper {
            assert!(p.bin == 0 || (LOW_BINS..BINS).contains(&p.bin));
        }
    }
    assert!(bank.n >= 4);
}
