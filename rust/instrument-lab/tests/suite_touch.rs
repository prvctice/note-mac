//! Stock touch at the output of the instrument, including its own effects.
//! Compare the same key and window with no normalisation between strikes.
use note_instrument_lab::attack::note;
use note_instrument_lab::Definition;

#[test]
fn the_middle_of_each_instrument_keeps_its_dynamic_range() {
    for &(id, _) in &note_instrument::SUITE {
        let definition = Definition::Json(note_instrument::suite(id).unwrap().to_owned());
        let key = if id == "note-bass" { 45.0 } else { 60.0 };
        let [soft, medium, firm] = [0.23, 0.58, 0.93].map(|v| {
            let a = note(&definition, key, v, &[]).unwrap();
            assert!(a.level_db.is_finite() && a.level_db > -65.0, "{id} at {v}");
            a.level_db
        });
        let span = firm - soft;
        eprintln!("{id}: {soft:.1}, {medium:.1}, {firm:.1} dB, span {span:.1}");
        // Key travel colours the organ's contact but never raises its drawbars.
        if id == "note-organ" {
            assert!(span.abs() < 1.0 && (medium - soft).abs() < 1.0);
            continue;
        }
        assert!(soft < medium && medium < firm, "{id}: {soft} {medium} {firm}");
        let range = match id {
            "note-phase-77" => 8.0..12.0,
            "note-strings" => 7.0..23.0,
            "note-synth" | "note-bass" | "note-waves" => 5.0..12.0,
            _ => 6.0..15.0,
        };
        assert!(range.contains(&span), "{id}: {span:.1} dB");
    }
}
