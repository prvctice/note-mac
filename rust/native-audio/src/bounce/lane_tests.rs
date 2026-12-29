//! Automation of the controls beside the volume, through the renderer that
//! exports: a lane that holds still is its control set there, and one that
//! moves is the same live, bounced and in stems.
use super::tests::{bounce, drums_play_as_bounced, fixture, rms, scratch, with_drums};
use super::*;
use note_core::loop_format::{Rack, RackStrip, RackUnit, SharedControl, SharedEdit, SongRacks};

const T0: RackStrip = RackStrip::Track(0);
const T1: RackStrip = RackStrip::Track(1);
const SHARED: RackStrip = RackStrip::Shared(1);
/// Between 20 and 400 Hz.
const HALF_CUT: f64 = 89.44271909999159;

fn unit(kind: &str, values: &[(&str, f64)]) -> RackUnit {
    let mut unit = note_instrument::rack::new_unit(kind, std::iter::empty()).unwrap();
    for (key, value) in values {
        unit.values.insert((*key).into(), *value);
    }
    RackUnit { kind: unit.kind, id: unit.id, on: true, options: unit.options, values: unit.values }
}
/// The fixture with drums, a shared echo that both tracks and the drums can
/// send to, and a filter-like effect on track 1.
fn song(dir: &std::path::Path) -> (Song, Setup) {
    let (mut song, setup) = fixture(dir, 2);
    // The song's plain room, which the amounts are of.
    song.document.sound = None;
    with_drums(&mut song);
    for t in 0..2 {
        let strip = note_core::mixer::Strip { level: -18.0, ..song.settings.mixer.strips()[t] };
        song.settings.mixer.set_strip(t, strip);
    }
    song.document.drums.as_mut().unwrap().strip.level = -18.0;
    song.document.version = note_core::loop_format::SHARED_VERSION;
    let racks = song.document.racks.get_or_insert_with(Default::default);
    assert!(racks.edit_shared(&SharedEdit::Add, 2));
    let rack = |u| Some(Rack { units: vec![u], ..Default::default() });
    racks.set(SHARED, rack(unit("delay", &[("mix", 1.0), ("time", 0.25)])), 2);
    racks.set(T1, rack(unit("delay", &[("mix", 0.0), ("time", 0.3)])), 2);
    (song, setup)
}
fn racks(song: &mut Song) -> &mut SongRacks {
    song.document.racks.as_mut().unwrap()
}
/// How far `a` is from `b`, over how loud `b` is.
fn off(a: &[[f32; 2]], b: &[[f32; 2]]) -> f64 {
    let n = a.len().min(b.len());
    let rest: Vec<[f32; 2]> = a[..n].iter().zip(&b[..n]).map(|(a, b)| [a[0] - b[0], a[1] - b[1]]).collect();
    rms(&rest) / rms(&b[..n])
}

/// Held at one place, a lane is heard as its control set to that value.
#[test]
fn a_still_lane_is_its_control_set_there() {
    let dir = scratch("lanes-still");
    let (base, setup) = song(&dir);
    let (plain, _) = bounce(&base, &setup);
    // 0.51 along the low cut is half way through its corners in octaves.
    let strip = |t: usize, f: fn(&mut note_core::mixer::Strip)| {
        move |song: &mut Song| {
            let mut strip = song.settings.mixer.strips()[t];
            f(&mut strip);
            song.settings.mixer.set_strip(t, strip);
        }
    };
    type Set<'a> = Box<dyn Fn(&mut Song) + 'a>;
    let shared = |edit: SharedEdit| -> Set { Box::new(move |s| assert!(racks(s).edit_shared(&edit, 2))) };
    let cases: Vec<(RackStrip, &str, f64, Set)> = vec![
        (T0, "pan", 0.9, Box::new(strip(0, |s| s.pan = Some(0.8)))),
        (T1, "lowCut", 0.51, Box::new(strip(1, |s| s.low_cut = HALF_CUT))),
        (T1, "reverb", 0.2, Box::new(|s| assert!(s.settings.mixer.set_room(1, Some(0.2), true)))),
        (RackStrip::Drums, "pan", 0.1, Box::new(|s| s.document.drums.as_mut().unwrap().strip.pan = -0.8)),
        (RackStrip::Drums, "reverb", 0.6, Box::new(|s| s.document.drums.as_mut().unwrap().strip.reverb = 0.6)),
        (T0, "send1", 0.8, shared(SharedEdit::Send { id: 1, strip: T0, value: 0.8 })),
        (RackStrip::Drums, "send1", 0.5, shared(SharedEdit::Send { id: 1, strip: RackStrip::Drums, value: 0.5 })),
        (T1, "fx:delay.mix", 0.5, Box::new(|s| {
            racks(s).set(T1, Some(Rack { units: vec![unit("delay", &[("mix", 0.5), ("time", 0.3)])], ..Default::default() }), 2);
        })),
    ];
    for (on, to, at, set) in cases {
        let (mut fixed, mut lane) = (base.clone(), base.clone());
        set(&mut fixed);
        assert!(racks(&mut lane).set_lane(on, to, vec![[0.0, at]]), "{on:?} {to}");
        let (fixed, lane) = (bounce(&fixed, &setup).0, bounce(&lane, &setup).0);
        let (heard, apart) = (off(&plain, &fixed), off(&lane, &fixed));
        assert!(heard > 0.01, "{on:?} {to} is heard ({heard})");
        assert!(apart < heard * 0.02, "{on:?} {to}: {apart} of {heard}");
    }
    // A shared channel's own, with something sent to it.
    let mut sent = base.clone();
    racks(&mut sent).edit_shared(&SharedEdit::Send { id: 1, strip: T0, value: 1.0 }, 2);
    let (plain, _) = bounce(&sent, &setup);
    for (to, at, control, value) in [("pan", 0.1, SharedControl::Pan, -0.8), ("lowCut", 0.51, SharedControl::LowCut, HALF_CUT)] {
        let (mut fixed, mut lane) = (sent.clone(), sent.clone());
        racks(&mut fixed).edit_shared(&SharedEdit::Set { id: 1, control, value }, 2);
        assert!(racks(&mut lane).set_lane(SHARED, to, vec![[0.0, at]]));
        let (fixed, lane) = (bounce(&fixed, &setup).0, bounce(&lane, &setup).0);
        let (heard, apart) = (off(&plain, &fixed), off(&lane, &fixed));
        assert!(heard > 0.01, "shared {to} is heard ({heard})");
        assert!(apart < heard * 0.02, "shared {to}: {apart} of {heard}");
    }
    std::fs::remove_dir_all(dir).unwrap();
}

/// Everything moving at once.
fn moving(song: &mut Song) {
    let racks = racks(song);
    for (on, to, points) in [
        (T0, "pan", vec![[0.0, 0.0], [4.0, 1.0], [8.0, 0.2]]),
        (T0, "send1", vec![[1.0, 0.0], [1.5, 1.0], [6.0, 0.3]]),
        (T1, "lowCut", vec![[0.0, 0.0], [6.0, 1.0]]),
        (T1, "reverb", vec![[2.0, 0.1], [5.0, 1.0]]),
        (T1, "fx:delay.mix", vec![[0.0, 0.0], [3.0, 0.8], [3.0625, 0.1]]),
        (T1, "fx:delay.time", vec![[0.0, 0.3], [7.0, 0.6]]),
        (RackStrip::Drums, "pan", vec![[0.0, 0.5], [3.3, 0.9]]),
        (RackStrip::Drums, "send1", vec![[2.0, 0.0], [5.0, 0.9]]),
        (RackStrip::Drums, "lowCut", vec![[4.0, 0.0], [4.5, 0.7]]),
        (SHARED, "pan", vec![[0.0, 1.0], [8.0, 0.0]]),
        (SHARED, "fx:delay.feedback", vec![[0.0, 0.0], [8.0, 0.6]]),
    ] {
        assert!(racks.set_lane(on, to, points), "{on:?} {to}");
    }
    racks.volume.insert(SHARED.volume_key(), vec![[0.0, 1.0], [6.0, 0.3], [8.0, 1.0]]);
    racks.volume.insert(T0.volume_key(), vec![[0.0, 0.4], [4.0, 1.0]]);
}

#[test]
fn moving_lanes_bounce_as_they_play() {
    let dir = scratch("lanes-live");
    let (mut song, setup) = song(&dir);
    moving(&mut song);
    let (bounced, _) = bounce(&song, &setup);
    drums_play_as_bounced(&song, &setup, &bounced);
    std::fs::remove_dir_all(dir).unwrap();
}

/// A channel sent to by a lane alone has its stem, and the stems add up.
#[test]
fn stems_with_moving_lanes_add_up_to_the_mix() {
    let dir = scratch("lanes-stems");
    let (mut song, setup) = song(&dir);
    moving(&mut song);
    let folder = dir.join("stems");
    write_stems(song, &setup, Format::Float32, "lanes", &folder, None, &mut |_, _| {}).unwrap();
    let wav = |name: &str| crate::audio_input::read_wav(&folder.join(name)).unwrap().samples;
    let mut left = wav("Mix.wav");
    let loud = left.iter().fold(0.0f32, |m, x| m.max(x.abs()));
    for file in ["01 Track 1", "02 Track 2", "Drums", "Shared 1"] {
        let stem = wav(&format!("As heard/{file}.wav"));
        assert!(stem.iter().any(|x| x.abs() > 1e-3), "{file} sounds");
        left.iter_mut().zip(&stem).for_each(|(a, b)| *a -= b);
    }
    let rest = left.iter().fold(0.0f32, |m, x| m.max(x.abs()));
    assert!(rest < loud * 1e-4, "{rest} of {loud} is missing");
    std::fs::remove_dir_all(dir).unwrap();
}
