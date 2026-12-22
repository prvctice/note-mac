//! Reed II. The note that owns the attack is observed in isolation, so
//! the effect cannot come from hearing the previous voice underneath.
use note_dsp::{
    rhodes::{Pickup, TineProfile},
    track_render::TrackBlockCache,
    Command, InstrumentEngine, Route, VoiceId, VoiceParams,
};

const RATE: f64 = 48000.0;
fn engine() -> InstrumentEngine<16> {
    let mut e = InstrumentEngine::new(RATE).unwrap();
    e.prepare_rhodes(&vec![0.5; 2880]).unwrap();
    e.prepare_routing(2).unwrap();
    e
}

fn strike(
    e: &mut InstrumentEngine<16>,
    id: u32,
    frame: u64,
    key: f64,
    dest: usize,
    on: bool,
    strength: f32,
) {
    let p = VoiceParams {
        midi: key,
        start_time: frame as f64 / RATE,
        velocity: f64::from(strength),
        ..VoiceParams::default()
    };
    let mut t = TineProfile::new(p);
    t.reed_memory = on;
    t.lift = 1.0;
    t.tone.levels[1] = strength;
    t.tone.levels[2] = 0.55 * strength;
    t.pickup = Some(Pickup {
        offset: 0.72,
        reed: 1.,
        emf: true,
    });
    t.hammer_gain = 0.;
    t.carrier.levels.fill(1e-6);
    t.bell.levels.fill(1e-6);
    t.delay_mix = 0.;
    t.pan_mod = None;
    e.start_tine(
        VoiceId(id),
        p,
        t,
        Route {
            bus: 0,
            destination: dest,
        },
    )
    .unwrap();
}

fn release(e: &mut InstrumentEngine<16>, id: u32, at: u64) {
    e.command(Command::Release {
        id: VoiceId(id),
        at: Some(at as f64 / RATE),
    })
    .unwrap();
}

fn repeat(on: bool, dest: usize, key: f64, at: u64, block: usize) -> Vec<f32> {
    let mut e = engine();
    strike(&mut e, 1, 0, key, dest, on, 0.97);
    release(&mut e, 1, at - 1200);
    // Admit the second note before the first note has sounded.
    strike(&mut e, 2, at, 60., 0, on, 0.24);
    for i in 3..=10 {
        strike(&mut e, i, 0, 64. + i as f64, 1, on, 0.67);
    }
    let mut cache = TrackBlockCache::<16, 256>::new();
    let mut result = vec![];
    let mut dispatches = 0;
    while e.frame() < at + 1200 {
        let n = block.max(1).min((at + 1200 - e.frame()) as usize);
        let jobs = e.prepare_track_block(&mut cache, n, |jobs| {
            for job in jobs.iter_mut().rev() {
                job.render();
            }
        });
        if jobs > 0 {
            dispatches += 1;
        }
        for _ in 0..n {
            let mut hit = 0.;
            let emit = |id, _, _, s: [f32; 2]| {
                if id == Some(VoiceId(2)) {
                    hit = s[0];
                }
            };
            if jobs > 0 {
                e.render_cached_routed_voices(&cache, emit).unwrap();
            } else {
                e.render_routed_voices(emit).unwrap();
            }
            if e.frame() > at {
                result.push(hit);
            }
        }
    }
    assert!(block < 32 || dispatches > 0);
    result
}

#[test]
fn only_the_same_key_and_destination_transfer_motion() {
    let plain = repeat(false, 0, 60., 6144, 0);
    assert_eq!(plain, repeat(true, 1, 60., 6144, 0));
    assert_eq!(plain, repeat(true, 0, 61., 6144, 0));
    let answer = repeat(true, 0, 60., 6144, 0);
    assert_ne!(answer[400..], plain[400..]);
    // Half a cycle later, the same key is moving the other way.
    assert_ne!(answer[400..], repeat(true, 0, 60., 6236, 0)[400..]);
    for block in [73, 128, 256] {
        assert_eq!(answer, repeat(true, 0, 60., 6144, block));
    }
}

#[test]
fn fast_pedal_repeats_stay_bounded() {
    let mut e = engine();
    let mut peak = 0.0f32;
    for i in 1..=96u32 {
        let start = e.frame();
        if i > 8 {
            e.command(Command::Clean { id: VoiceId(i - 8) }).unwrap();
        }
        let v = if i % 3 == 0 { 0.11 } else { 1. };
        strike(&mut e, i, start, 48., 0, true, v);
        release(&mut e, i, start + 1740);
        let mut l = [0.; 1920];
        let mut r = [0.; 1920];
        e.process(&mut l, &mut r).unwrap();
        for s in l.into_iter().chain(r) {
            assert!(s.is_finite());
            peak = peak.max(s.abs());
        }
    }
    assert!(peak > 0.001 && peak < 2.0, "peak {peak}");
}
