//! The skills store (note_core::skills): reading a SKILL.md, refusing a bad
//! one, keeping names apart, copying, bringing skills in, and NOTE's own
//! staying read-only.
use note_core::skills::{self, Draft};
use std::fs;
use std::path::PathBuf;

fn support(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("note-core skills {name} {}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn a_skill_file_reads_with_its_defaults_and_its_parts() {
    // NOTE's own five, in order, each with every field it shows.
    let own = skills::built_in();
    let names: Vec<&str> = own.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["drums-from-a-song", "make-an-instrument", "instrument-from-a-record", "master-my-song", "edit-my-arrangement"]);
    let icons: Vec<&str> = own.iter().map(|s| s.icon.as_str()).collect();
    assert_eq!(icons, ["drums", "keys", "record", "master", "arrange"]);
    for s in &own {
        assert!(s.built_in && s.say.is_some() && s.path().is_none(), "{}", s.name);
        let parts = s.sections();
        assert!(!parts.intro.is_empty() && (4..=6).contains(&parts.steps.len()) && !parts.notes.is_empty(), "{}", s.name);
        // The steps are for the person: no tool names in them.
        for step in &parts.steps {
            assert!(!step.contains('_') && !step.contains('`'), "{}: {step}", s.name);
        }
    }

    // Another assistant's skill: quoted and folded values, comments, other keys, no metadata.
    let text = "---\n# a comment\nname: tape-it\ndescription: >\n  Make the song sound\n  like a cassette: warm.\nlicense: MIT\nallowed-tools:\n  - Read\n---\n\nWarm it up.\n\n1. Bounce it.\n2. Run it through **tape**,\n   slowly.\n\n## Notes\n\n- Use `master_song_export` and [the docs](https://x).\nPlain words.\n";
    let s = skills::parse(text, true).unwrap();
    assert_eq!(s.name, "tape-it");
    assert_eq!(s.description, "Make the song sound like a cassette: warm.");
    assert_eq!(s.title, "Tape it", "a title from the name");
    assert_eq!(s.summary, "Make the song sound like a cassette: warm", "the description's first sentence");
    assert_eq!((s.say.clone(), s.icon.as_str()), (None, "spark"));
    let parts = s.sections();
    assert_eq!(parts.intro, "Warm it up.");
    assert_eq!(parts.steps, ["Bounce it.", "Run it through tape, slowly."]);
    let notes: Vec<(&str, &str)> = parts.notes.iter().map(|n| (n.kind, n.text.as_str())).collect();
    assert_eq!(notes, [("heading", "Notes"), ("bullet", "Use master_song_export and the docs. Plain words.")]);

    let quoted = "---\nname: \"a-b\"\ndescription: 'It''s here. More.'\nmetadata:\n  title: \"Say \\\"hi\\\"\"\n  icon: unknown\n  say: Do it # a comment\n---\nBody\n";
    let s = skills::parse(quoted, true).unwrap();
    assert_eq!((s.name.as_str(), s.description.as_str(), s.title.as_str()), ("a-b", "It's here. More.", "Say \"hi\""));
    assert_eq!((s.summary.as_str(), s.icon.as_str(), s.say.as_deref()), ("It's here", "spark", Some("Do it")));

    // Refused with a plain reason.
    for (bad, why) in [
        ("no heading at all", "heading"),
        ("---\ndescription: d\n---\nx", "no name"),
        ("---\nname: ok\n---\nx", "no description"),
        ("---\nname: Not OK\ndescription: d\n---\nx", "isn't a skill name"),
        ("---\nname: a--b\ndescription: d\n---\nx", "isn't a skill name"),
    ] {
        let e = skills::parse(bad, true).unwrap_err();
        assert!(e.contains(why), "{bad:?}: {e}");
    }

    // What NOTE writes reads back the same.
    let draft = Draft {
        name: None,
        title: "Lo-fi: tape".into(),
        description: "Warm \"tape\" #1: yes".into(),
        summary: Some("- a line".into()),
        say: Some("true".into()),
        icon: Some("tape".into()),
        body: "1. One.".into(),
    };
    let back = skills::parse(&skills::render("lo-fi-tape", &draft), true).unwrap();
    assert_eq!((back.title.as_str(), back.description.as_str()), ("Lo-fi: tape", "Warm \"tape\" #1: yes"));
    assert_eq!((back.summary.as_str(), back.say.as_deref(), back.icon.as_str()), ("- a line", Some("true"), "tape"));
}

#[test]
fn yours_are_kept_apart_copied_brought_in_and_never_over_notes_own() {
    let dir = support("store");
    let draft = |name: Option<&str>, title: &str| Draft {
        name: name.map(str::to_owned),
        title: title.into(),
        description: "Does a thing. Use when asked.".into(),
        summary: None,
        say: Some("Do the thing".into()),
        icon: None,
        body: "An intro.\n\n1. A step.\n".into(),
    };

    // Saving: a name from the title; a clash gets -2, -3; replace overwrites only one of Yours.
    let a = skills::save(&dir, &draft(None, "Voice memo to piano!"), false).unwrap();
    assert_eq!((a.name.as_str(), a.built_in), ("voice-memo-to-piano", false));
    assert_eq!(a.path().unwrap(), dir.join("Skills/voice-memo-to-piano/SKILL.md"));
    let b = skills::save(&dir, &draft(Some("voice-memo-to-piano"), "Again"), false).unwrap();
    assert_eq!(b.name, "voice-memo-to-piano-2");
    let c = skills::save(&dir, &draft(Some("voice-memo-to-piano"), "Replaced"), true).unwrap();
    assert_eq!((c.name.as_str(), c.title.as_str()), ("voice-memo-to-piano", "Replaced"));
    let d = skills::save(&dir, &draft(Some("master-my-song"), "Mine"), true).unwrap();
    assert_eq!(d.name, "master-my-song-2", "a built-in's name is never written, even with replace");
    assert!(skills::save(&dir, &draft(Some("Bad Name"), "x"), false).unwrap_err().contains("isn't a skill name"));
    assert!(skills::save(&dir, &Draft { body: " ".into(), ..draft(None, "x") }, false).is_err());
    assert!(skills::save(&dir, &Draft { icon: Some("cat".into()), ..draft(None, "x") }, false).is_err());
    assert_eq!(skills::find(&dir, "master-my-song").unwrap().built_in, true);

    // The list: NOTE's own first in order, then Yours by title.
    let titles: Vec<String> = skills::list(&dir).into_iter().skip(5).map(|s| s.title).collect();
    assert_eq!(titles, ["Again", "Mine", "Replaced"]);

    // Copy to Yours: <name>-mine, “<Title>, my version”, independent of the original.
    let copy = skills::copy(&dir, "drums-from-a-song").unwrap();
    assert_eq!((copy.name.as_str(), copy.title.as_str()), ("drums-from-a-song-mine", "Build a drum groove, my version"));
    assert_eq!(copy.say.as_deref(), Some("Build a groove with my kit"));
    assert_eq!(copy.body, skills::find(&dir, "drums-from-a-song").unwrap().body);
    assert_eq!(skills::copy(&dir, "drums-from-a-song").unwrap().name, "drums-from-a-song-mine-2");
    // NOTE's own can't be removed; Yours can.
    assert!(skills::removable(&dir, "drums-from-a-song").is_err());
    assert_eq!(skills::removable(&dir, "drums-from-a-song-mine").unwrap(), dir.join("Skills/drums-from-a-song-mine"));

    // Bringing one in: a lone .md file, or a folder with its other files; a clash renames it.
    let outside = dir.join("outside");
    fs::create_dir_all(outside.join("kit/scripts")).unwrap();
    fs::write(outside.join("tape.md"), "---\nname: voice-memo-to-piano\ndescription: Other.\nmetadata:\n  title: From a file\n---\n1. Go.\n").unwrap();
    let i = skills::import(&dir, &outside.join("tape.md")).unwrap();
    assert_eq!((i.name.as_str(), i.title.as_str()), ("voice-memo-to-piano-3", "From a file"));
    assert!(fs::read_to_string(i.path().unwrap()).unwrap().contains("name: voice-memo-to-piano-3\n"));
    fs::write(outside.join("kit/SKILL.md"), "---\nname: kit-skill\ndescription: A kit.\n---\nUse it.\n").unwrap();
    fs::write(outside.join("kit/scripts/run.sh"), "echo hi\n").unwrap();
    fs::write(outside.join("kit/._junk"), "x").unwrap();
    let k = skills::import(&dir, &outside.join("kit")).unwrap();
    assert_eq!(k.name, "kit-skill");
    assert!(dir.join("Skills/kit-skill/scripts/run.sh").is_file());
    assert!(!dir.join("Skills/kit-skill/._junk").exists());
    // A copy of one of Yours takes its other files along.
    skills::copy(&dir, "kit-skill").unwrap();
    assert!(dir.join("Skills/kit-skill-mine/scripts/run.sh").is_file());
    // Refused, with nothing written.
    fs::write(outside.join("notes.txt"), "hi").unwrap();
    fs::write(outside.join("bad.md"), "---\nname: x\n---\nno description\n").unwrap();
    fs::create_dir_all(outside.join("empty")).unwrap();
    let before = skills::list(&dir).len();
    assert!(skills::import(&dir, &outside.join("notes.txt")).unwrap_err().contains(".md"));
    assert!(skills::import(&dir, &outside.join("bad.md")).unwrap_err().contains("no description"));
    assert!(skills::import(&dir, &outside.join("empty")).unwrap_err().contains("SKILL.md"));
    assert!(skills::import(&dir, &outside.join("missing.md")).is_err());
    assert_eq!(skills::list(&dir).len(), before);

    // A folder made by hand: its folder is its id, kept apart from NOTE's own.
    fs::create_dir_all(dir.join("Skills/Master My Song")).unwrap();
    fs::write(dir.join("Skills/Master My Song/SKILL.md"), "---\ndescription: By hand.\n---\nHi\n").unwrap();
    let hand = skills::list(&dir).into_iter().find(|s| s.description == "By hand.").unwrap();
    assert_eq!(hand.name, "master-my-song-3");
    assert_eq!(skills::find(&dir, "master-my-song-3").unwrap().folder.unwrap(), dir.join("Skills/Master My Song"));

    // Last runs, kept per skill.
    skills::locked(&dir, || skills::set_run(&dir, "kit-skill", Some(5))).unwrap();
    skills::locked(&dir, || skills::set_run(&dir, "master-my-song", Some(7))).unwrap();
    skills::locked(&dir, || skills::set_run(&dir, "kit-skill", None)).unwrap();
    assert_eq!(skills::runs(&dir).into_iter().collect::<Vec<_>>(), [("master-my-song".to_string(), 7)]);
    fs::remove_dir_all(&dir).unwrap();
}
