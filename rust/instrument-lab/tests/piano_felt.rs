//! Exercise the stock Piano's felt side with five passes of a synthetic
//! low-register study through the app's engine. With pad x 0.10 and
//! pad y 0.80, the felt should reduce treble against the historical website
//! reference while the master retains headroom and the low end stays centered.
use note_instrument_lab::piano::DEFINITION;
use note_instrument_lab::piano_app::app;
use note_instrument_lab::piano_felt::{song, song_measure};
use note_instrument_lab::Options;
use serde_json::Value;

fn f(v: &Value, k: &str) -> f64 {
    v[k].as_f64().unwrap_or_else(|| panic!("{k} in {v}"))
}

/// Historical website Felt reference: the balance over
/// `piano_felt::SONG_BANDS` (dB against the whole).
const SITE_FELT_BANDS: [f64; 5] = [-29.1, -3.7, -4.5, -9.4, -29.9];

#[test]
fn the_low_register_study_holds_its_low_end_and_leaves_the_guard_alone() {
    let (music, macros) = song(5);
    let s = app(DEFINITION, &music, &macros, &Options::default()).unwrap();
    let m = song_measure(&s);
    // Under the reference master the output guard does nothing to speak of.
    assert!(f(&m, "guard_worst_50ms_db") < -60.0, "{m}");
    // Keep at least 2.5 dB of headroom.
    assert!(f(&m, "master_peak_db") < -2.5, "{m}");
    // The low end in the middle and in phase.
    assert!(f(&m, "side_vs_mid_under_150_db") < -12.0, "{m}");
    assert!(f(&m, "correlation_under_150") > 0.9, "{m}");
    // Not squashed: loud enough, not pushed.
    assert!((-21.0..-15.0).contains(&f(&m, "lufs")), "{m}");
    // At this pad setting, the top band is 10–15 dB below the reference.
    let top = m["bands_db"].as_array().unwrap()[4].as_f64().unwrap();
    let under = SITE_FELT_BANDS[4] - top;
    assert!((10.0..15.0).contains(&under), "top {top} against {}: {m}", SITE_FELT_BANDS[4]);
}
