//! Editor policy on the Looper: adding a note respects a trim, velocity
//! edits, deleting one take.
use super::*;

/// A host that answers every effect at a standing clock.
fn run(looper: &Looper, command: Command) -> Response {
    let mut operation = looper.begin(command);
    let mut reply = None;
    loop {
        match operation.advance(reply.take()) {
            Advance::Complete(value) => return value,
            Advance::Failed(error) => panic!("host operation failed: {error:?}"),
            Advance::Waiting => panic!("missing effect"),
            Advance::Effect(effect) => {
                reply = Some(Ok(match effect {
                    Effect::Clock => Reply::Number(0.0),
                    Effect::Tempo => Reply::Number(120.0),
                    Effect::Meter => Reply::Number(4.0),
                    Effect::CountIn => Reply::Number(0.0),
                    Effect::SetTimer(_) => Reply::Timer(Some(1)),
                    _ => Reply::Unit,
                }));
            }
        }
    }
}
fn load(looper: &Looper, value: serde_json::Value) {
    let data = loop_format::sanitize(&value, 2).expect("valid document");
    assert!(matches!(
        run(looper, Command::Load(Document::from(data), String::new())),
        Response::Bool(true)
    ));
}
fn document(looper: &Looper) -> Document {
    let Response::Document(Some(doc)) = run(looper, Command::Snapshot) else {
        panic!("document")
    };
    doc
}
fn sounding(looper: &Looper) -> Vec<f64> {
    let Response::Notes(view) = run(
        looper,
        Command::Notes {
            all: false,
            pass: false,
        },
    ) else {
        panic!("notes")
    };
    view.notes.iter().map(|n| n.midi).collect()
}
fn add(looper: &Looper, beat: f64, midi: f64) -> Option<f64> {
    let Response::OptionalNumber(id) = run(
        looper,
        Command::AddNote(
            0.0,
            AddedNote {
                beat: Some(beat),
                midi: Some(midi),
                duration: Some(1.0),
                velocity: Some(0.8),
            },
        ),
    ) else {
        panic!("add")
    };
    id
}
fn bool(looper: &Looper, command: Command) -> bool {
    matches!(run(looper, command), Response::Bool(true))
}
fn four_note_part(looper: &Looper) {
    load(
        looper,
        serde_json::json!({"version":2,"length":16,"layers":[{"track":0,"notes":[
            {"beat":0,"duration":1,"midi":60,"velocity":0.5},
            {"beat":2,"duration":1,"midi":62,"velocity":0.5},
            {"beat":5,"duration":1,"midi":65,"velocity":0.5},
            {"beat":7,"duration":0.5,"midi":67,"velocity":0.5}]}]}),
    );
}

#[test]
fn a_note_added_inside_a_trimmed_region_keeps_its_edges() {
    let looper = Looper::new(Config::default());
    four_note_part(&looper);
    assert!(bool(
        &looper,
        Command::RegionTrim {
            index: 0.0,
            start: 0.0,
            end: 4.0
        }
    ));
    assert_eq!(sounding(&looper), [60.0, 62.0]);
    // Its tail runs past the edge: the region does not grow to reveal 65 or 67.
    assert!(add(&looper, 3.5, 64.0).is_some());
    let doc = document(&looper);
    assert_eq!(doc.layers.len(), 1);
    assert_eq!(doc.layers[0].span, Some([0.0, 4.0]));
    assert_eq!(sounding(&looper), [60.0, 62.0, 64.0]);
    // One undo step removes it.
    run(&looper, Command::Undo);
    assert_eq!(sounding(&looper), [60.0, 62.0]);
}

#[test]
fn a_note_added_past_a_trimmed_region_starts_its_own() {
    let looper = Looper::new(Config::default());
    four_note_part(&looper);
    assert!(bool(
        &looper,
        Command::RegionTrim {
            index: 0.0,
            start: 0.0,
            end: 4.0
        }
    ));
    assert!(add(&looper, 9.0, 70.0).is_some());
    let doc = document(&looper);
    assert_eq!(doc.layers.len(), 2, "a region of its own");
    assert_eq!(doc.layers[0].span, Some([0.0, 4.0]), "the trim is kept");
    assert_eq!(doc.layers[0].notes.len(), 4, "hidden notes kept");
    assert_eq!(sounding(&looper), [60.0, 62.0, 70.0]);
}

#[test]
fn a_note_added_past_an_untrimmed_region_still_joins_it() {
    let looper = Looper::new(Config::default());
    load(
        &looper,
        serde_json::json!({"version":2,"length":16,"layers":[{"track":0,"span":[0,4],"notes":[
            {"beat":0,"duration":1,"midi":60,"velocity":0.5}]}]}),
    );
    assert!(add(&looper, 9.0, 70.0).is_some());
    let doc = document(&looper);
    assert_eq!(doc.layers.len(), 1);
    assert_eq!(doc.layers[0].span, Some([0.0, 10.0]), "it grows, as before");
}

#[test]
fn a_note_added_on_an_earlier_region_joins_that_region() {
    let looper = Looper::new(Config::default());
    load(
        &looper,
        serde_json::json!({"version":2,"length":16,"layers":[
            {"track":0,"span":[0,4],"trimmed":true,"notes":[{"beat":0,"duration":1,"midi":60,"velocity":0.5},{"beat":5,"duration":1,"midi":61,"velocity":0.5}]},
            {"track":0,"span":[8,12],"notes":[{"beat":8,"duration":1,"midi":62,"velocity":0.5}]}]}),
    );
    assert!(add(&looper, 1.0, 64.0).is_some());
    let doc = document(&looper);
    assert_eq!(doc.layers[0].notes.len(), 3);
    assert_eq!(doc.layers[0].span, Some([0.0, 4.0]));
    assert_eq!(doc.layers[1].notes.len(), 1);
}

#[test]
fn a_velocity_edit_is_one_undo_step_and_survives_save_and_reopen() {
    let looper = Looper::new(Config::default());
    four_note_part(&looper);
    let ids: Vec<f64> = document(&looper).layers[0]
        .notes
        .iter()
        .map(|n| n.id)
        .collect();
    let edits = ids[..2]
        .iter()
        .map(|&id| NoteEdit {
            id: Some(id),
            change: NoteChange {
                velocity: Some(96.0 / 127.0),
                ..NoteChange::default()
            },
        })
        .collect();
    assert!(matches!(
        run(&looper, Command::EditNotes(edits)),
        Response::Number(n) if n == 2.0
    ));
    let doc = document(&looper);
    let velocities: Vec<f64> = doc.layers[0].notes.iter().map(|n| n.velocity).collect();
    assert_eq!(velocities, [96.0 / 127.0, 96.0 / 127.0, 0.5, 0.5]);
    assert_eq!(doc.layers[0].notes[0].beat, 0.0, "nothing else moves");
    // Reopened, the velocity holds.
    let fresh = Looper::new(Config::default());
    load(&fresh, serde_json::to_value(&doc).unwrap());
    assert_eq!(document(&fresh).layers[0].notes[1].velocity, 96.0 / 127.0);
    // Clamped to 0–1, and one undo for the batch.
    run(
        &looper,
        Command::EditNote(
            ids[3],
            NoteChange {
                velocity: Some(4.0),
                ..NoteChange::default()
            },
        ),
    );
    assert_eq!(document(&looper).layers[0].notes[3].velocity, 1.0);
    run(&looper, Command::Undo);
    run(&looper, Command::Undo);
    assert!(document(&looper).layers[0]
        .notes
        .iter()
        .all(|n| n.velocity == 0.5));
}

fn three_takes(looper: &Looper) {
    load(
        looper,
        serde_json::json!({"version":2,"length":8,"layers":[
            {"track":0,"group":3,"take":1,"active":false,"notes":[{"beat":1,"duration":1,"midi":60,"velocity":0.5}]},
            {"track":0,"group":3,"take":2,"active":true,"notes":[{"beat":1,"duration":1,"midi":62,"velocity":0.5}]},
            {"track":0,"group":3,"take":3,"active":false,"notes":[{"beat":1,"duration":1,"midi":64,"velocity":0.5}]}]}),
    );
}
fn takes(looper: &Looper) -> Vec<(f64, bool)> {
    let Response::Takes(groups) = run(looper, Command::Takes(0.0)) else {
        panic!("takes")
    };
    groups
        .iter()
        .flat_map(|g| g.takes.iter().map(|t| (t.take.unwrap_or(0.0), t.active)))
        .collect()
}

#[test]
fn deleting_a_take_keeps_the_others_and_undoes() {
    let looper = Looper::new(Config::default());
    three_takes(&looper);
    assert!(bool(&looper, Command::DeleteTake(3.0, 3.0)));
    assert_eq!(takes(&looper), [(1.0, false), (2.0, true)]);
    assert_eq!(sounding(&looper), [62.0]);
    // The playing take: the one before it plays; the last pair becomes a part.
    assert!(bool(&looper, Command::DeleteTake(3.0, 2.0)));
    assert_eq!(sounding(&looper), [60.0]);
    assert!(takes(&looper).is_empty(), "one take left is a plain part");
    run(&looper, Command::Undo);
    assert_eq!(takes(&looper), [(1.0, false), (2.0, true)]);
    run(&looper, Command::Undo);
    assert_eq!(takes(&looper), [(1.0, false), (2.0, true), (3.0, false)]);
    // Refused: an unknown take or group.
    assert!(!bool(&looper, Command::DeleteTake(3.0, 9.0)));
    assert!(!bool(&looper, Command::DeleteTake(7.0, 1.0)));
}

#[test]
fn trim_hidden_notes_are_listed_as_not_sounding() {
    let looper = Looper::new(Config::default());
    four_note_part(&looper);
    assert!(bool(
        &looper,
        Command::RegionTrim {
            index: 0.0,
            start: 0.0,
            end: 4.0
        }
    ));
    let Response::Notes(view) = run(
        &looper,
        Command::Notes {
            all: true,
            pass: false,
        },
    ) else {
        panic!("notes")
    };
    let hidden: Vec<(f64, Option<bool>)> = view.notes.iter().map(|n| (n.midi, n.active)).collect();
    assert_eq!(
        hidden,
        [
            (60.0, None),
            (62.0, None),
            (65.0, Some(false)),
            (67.0, Some(false))
        ]
    );
}

#[test]
fn the_browser_abi_reaches_trim_and_delete_take() {
    assert!(matches!(
        command(45, 2.0, 1.0, 5.0, 0, &[]),
        Some(Command::RegionTrim { index, start, end }) if index == 2.0 && start == 1.0 && end == 5.0
    ));
    assert!(matches!(
        command(46, 3.0, 2.0, 0.0, 0, &[]),
        Some(Command::DeleteTake(g, t)) if g == 3.0 && t == 2.0
    ));
}
