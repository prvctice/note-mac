//! The MCP protocol over stdio: version negotiation, the tool list (a
//! snapshot of names and schemas), and the error paths of the transport.
mod common;
use common::Server;
use serde_json::{json, Value};
use std::time::Duration;

const SNAPSHOT: &str = "tests/snapshots/tools.json";

#[test]
fn initialize_negotiates_the_version() {
    for (asked, answered) in [
        ("2024-11-05", "2024-11-05"),
        ("2025-03-26", "2025-03-26"),
        ("2025-06-18", "2025-06-18"),
        ("2025-11-25", "2025-11-25"),
        // An unknown (future) version gets the newest this server speaks.
        ("2099-01-01", "2025-11-25"),
    ] {
        let mut s = Server::start("init", &[]);
        let r = s.initialize(asked);
        let result = &r["result"];
        assert_eq!(result["protocolVersion"], answered, "{asked}");
        assert_eq!(result["serverInfo"]["name"], "note-mcp");
        assert_eq!(result["capabilities"]["tools"]["listChanged"], false);
        assert_eq!(result["capabilities"]["prompts"]["listChanged"], true);
        let text = result["instructions"].as_str().unwrap();
        // The base: what NOTE is, the skills rule, the standing preferences,
        // the names, then the skills there are now.
        for word in [
            "NOTE is a desktop music app",
            "call `list_skills`",
            "`get_skill`",
            "`save_skill`",
            "No hiss",
            "not \"muted\"",
            "Slow, deep, audible movement",
            "Builder",
            "Use the app's names",
            "- Build a drum groove (`drums-from-a-song`): ",
            "- Edit my arrangement (`edit-my-arrangement`): ",
        ] {
            assert!(text.contains(word), "instructions mention {word}");
        }
        assert!(!text.contains("permission"), "no access switches any more");
        // Every initialize leaves the proof Settings → Assistant reads: the
        // client's name and the time, in the support folder it was given.
        let used: Value = serde_json::from_str(
            &std::fs::read_to_string(s.dir.join("support/assistant-used.json")).expect("the last-used record"),
        )
        .unwrap();
        assert_eq!(used["client"], "note-mcp-tests");
        assert_eq!(used["version"], "1");
        assert!(used["at"].as_u64().unwrap() > 1_700_000_000_000, "{used}");
        assert_eq!(s.request("ping", json!({}))["result"], json!({}));
        assert!(s.close().success());
    }
}

#[test]
fn old_sessions_get_no_structured_content() {
    let mut s = Server::start("old", &[]);
    s.initialize("2024-11-05");
    let r = s.call("list_characters", json!({}));
    assert_eq!(r["isError"], false);
    assert!(r.get("structuredContent").is_none());
    assert!(r["content"][1]["text"].as_str().unwrap().starts_with('{'));
}

#[test]
fn tools_list_matches_the_snapshot() {
    let mut s = Server::ready("list", &[]);
    let r = s.request("tools/list", json!({}));
    let tools = r["result"]["tools"].as_array().unwrap();
    let names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert_eq!(
        names,
        [
            "list_skills",
            "get_skill",
            "save_skill",
            "list_blocks",
            "list_instruments",
            "get_instrument",
            "put_instrument",
            "validate_instrument",
            "patch_instrument",
            "remove_instrument",
            "describe_parameters",
            "list_characters",
            "get_character",
            "put_character",
            "apply_character",
            "render_phrase",
            "compare_to_reference",
            "compare_tone",
            "analyze_audio",
            "get_song_sound",
            "capture_instrument",
            "capture_character",
            "list_chains",
            "get_chain",
            "put_chain",
            "get_song_drums",
            "put_song_drums",
            "edit_song_drum_steps",
            "analyze_drum_reference",
            "get_song_arrangement",
            "edit_song_arrangement",
            "sequence_song_copy",
            "master_song_export",
        ]
    );
    for t in tools {
        assert_eq!(t["inputSchema"]["type"], "object", "{}", t["name"]);
        assert!(
            t["description"].as_str().unwrap().len() > 80,
            "{}",
            t["name"]
        );
        assert!(t["annotations"]["readOnlyHint"].is_boolean());
    }
    let text = serde_json::to_string_pretty(&r["result"]).unwrap() + "\n";
    if std::env::var_os("NOTE_MCP_WRITE_SNAPSHOT").is_some() {
        std::fs::create_dir_all("tests/snapshots").unwrap();
        std::fs::write(SNAPSHOT, &text).unwrap();
    }
    let snapshot = std::fs::read_to_string(SNAPSHOT)
        .expect("the snapshot exists (NOTE_MCP_WRITE_SNAPSHOT=1 cargo test writes it)");
    assert!(
        snapshot == text,
        "tools/list changed; review it and rewrite the snapshot with NOTE_MCP_WRITE_SNAPSHOT=1"
    );
}

#[test]
fn transport_errors_are_answers_not_crashes() {
    let mut s = Server::start("errors", &["--max-message-bytes", "4096"]);
    s.initialize("2025-06-18");

    // Not JSON.
    s.send_raw("{\"jsonrpc\": \"2.0\", \"id\": 1, \"method\": ");
    let r = s.recv();
    assert_eq!(r["error"]["code"], -32700, "{r}");
    assert_eq!(r["id"], Value::Null);

    // Not a request.
    s.send(&json!({"id": 7, "method": "tools/list"}));
    let r = s.recv();
    assert_eq!(r["error"]["code"], -32600, "{r}");
    assert_eq!(r["id"], 7);

    // Unknown method, prompt and tool.
    let r = s.request("resources/list", json!({}));
    assert_eq!(r["error"]["code"], -32601);
    let r = s.request("prompts/get", json!({"name": "make-coffee"}));
    assert_eq!(r["error"]["code"], -32602);
    let r = s.request("templates/list", json!({}));
    assert_eq!(r["error"]["code"], -32601);
    let r = s.request(
        "tools/call",
        json!({"name": "make_coffee", "arguments": {}}),
    );
    assert_eq!(r["error"]["code"], -32602);
    assert!(r["error"]["message"]
        .as_str()
        .unwrap()
        .contains("make_coffee"));

    // Oversized: refused whole, and the stream stays in step.
    s.send_raw(&format!(
        "{{\"jsonrpc\": \"2.0\", \"id\": 99, \"method\": \"ping\", \"params\": {{\"pad\": \"{}\"}}}}",
        "x".repeat(20_000)
    ));
    let r = s.recv();
    assert_eq!(r["error"]["code"], -32600, "{r}");
    assert!(r["error"]["message"].as_str().unwrap().contains("limit"));
    assert_eq!(s.request("ping", json!({}))["result"], json!({}));

    // Arguments that break the schema are tool errors with their path.
    let e = s.fails(
        "render_phrase",
        json!({"instrument": "glass", "notes": [{"key": 60}, {"key": 300}]}),
    );
    assert_eq!(e["path"], "$.notes[1].key", "{e}");
    assert_eq!(e["in"], "arguments");
    let e = s.fails("get_instrument", json!({"id": "glass", "colour": "blue"}));
    assert_eq!(e["path"], "$.colour", "{e}");
    let e = s.fails("get_instrument", json!({}));
    assert!(
        e["message"].as_str().unwrap().contains("'id' is required"),
        "{e}"
    );

    // Batches answer every request in them.
    s.send(&json!([
        {"jsonrpc": "2.0", "id": "a", "method": "ping"},
        {"jsonrpc": "2.0", "method": "notifications/initialized"},
        {"jsonrpc": "2.0", "id": "b", "method": "tools/call", "params": {"name": "get_character", "arguments": {"id": "cathedral"}}}
    ]));
    let r = s.recv();
    let answers = r.as_array().expect("a batch answer");
    assert_eq!(answers.len(), 2);
    assert_eq!(answers[0]["id"], "a");
    assert_eq!(
        answers[1]["result"]["structuredContent"]["field"],
        "environment"
    );

    // Still alive, and a clean exit when stdin closes.
    assert_eq!(s.request("ping", json!({}))["result"], json!({}));
    assert!(s.try_recv(Duration::from_millis(50)).is_none());
    assert!(s.close().success());
}

/// The job know-how lives in NOTE's five skills: tools to list, read and save
/// them, and one MCP prompt per skill. Reading one records its run where
/// Settings shows it; a saved one lands in the person's own folder and the
/// prompt list says it changed.
#[test]
fn skills_are_tools_and_prompts() {
    let mut s = Server::ready("skills", &[]);
    let support = s.dir.join("support");
    let listed = s.ok("list_skills", json!({}));
    let names: Vec<&str> = listed["skills"].as_array().unwrap().iter().map(|k| k["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["drums-from-a-song", "make-an-instrument", "instrument-from-a-record", "master-my-song", "edit-my-arrangement"]);
    assert_eq!(
        listed["skills"][3],
        json!({"name": "master-my-song", "title": "Master my song", "summary": "A finished, loud, clean WAV of the open song",
               "description": listed["skills"][3]["description"], "say": "Master my song for streaming", "icon": "master", "built_in": true})
    );

    // Every piece of the old instructions' know-how is in a skill.
    let mut all = String::new();
    for name in &names {
        let skill = s.ok("get_skill", json!({"name": name}));
        assert!(skill["text"].as_str().unwrap().starts_with("---\nname: "), "{name}");
        assert!(!skill["steps"].as_array().unwrap().is_empty(), "{name}");
        all += skill["text"].as_str().unwrap();
    }
    for word in [
        "Attitude", "Environment", "render_phrase", "put_instrument", "capture_instrument", "validate_instrument",
        "patch_instrument", "compare_tone", "analyze_drum_reference", "get_song_drums", "put_song_drums",
        "edit_song_drum_steps", "master_song_export", "edit_song_arrangement", "commercial recording", "`live`",
        "resonator family", "include_noise", "Budgets",
    ] {
        assert!(all.contains(word), "a skill mentions {word}");
    }
    // Reading records the run: the skill's own, and the latest on the assistant's record.
    let runs: Value = serde_json::from_str(&std::fs::read_to_string(support.join("skill-runs.json")).unwrap()).unwrap();
    assert!(runs["edit-my-arrangement"].as_u64().unwrap() > 1_700_000_000_000, "{runs}");
    let used: Value = serde_json::from_str(&std::fs::read_to_string(support.join("assistant-used.json")).unwrap()).unwrap();
    assert_eq!(used["client"], "note-mcp-tests");
    assert_eq!(used["skill"]["name"], "edit-my-arrangement");
    assert_eq!(used["skill"]["title"], "Edit my arrangement");
    assert!(s.fails("get_skill", json!({"name": "no-such-skill"}))["message"].as_str().unwrap().contains("no skill named"));

    // Prompts: one per skill, the skill as a user message.
    let prompts = s.request("prompts/list", json!({}));
    let first = &prompts["result"]["prompts"][0];
    assert_eq!(first["name"], "drums-from-a-song");
    assert_eq!(first["title"], "Build a drum groove");
    assert_eq!(prompts["result"]["prompts"][1]["title"], "Describe a sound");
    assert_eq!(prompts["result"]["prompts"][2]["title"], "Build an instrument");
    assert_eq!(prompts["result"]["prompts"].as_array().unwrap().len(), 5);
    let got = s.request("prompts/get", json!({"name": "master-my-song"}));
    let message = &got["result"]["messages"][0];
    assert_eq!(message["role"], "user");
    let text = message["content"]["text"].as_str().unwrap();
    assert!(text.contains("“Master my song”") && text.contains("master_song_export"), "{text}");
    let used: Value = serde_json::from_str(&std::fs::read_to_string(support.join("assistant-used.json")).unwrap()).unwrap();
    assert_eq!(used["skill"]["name"], "master-my-song");

    // Saving: into the person's own folder, never over NOTE's own.
    let saved = s.ok(
        "save_skill",
        json!({"name": "master-my-song", "title": "Lo-fi tape version", "description": "Master the song warm and worn. Use when asked for a tape version.",
               "say": "Give this song the lo-fi tape treatment", "icon": "tape", "body": "Warm it up.\n\n1. Master it quietly.\n2. Keep the low end round.\n"}),
    );
    assert_eq!(saved["saved_as"], "master-my-song-2");
    assert_eq!(saved["steps"], json!(["Master it quietly.", "Keep the low end round."]));
    assert!(support.join("Skills/master-my-song-2/SKILL.md").is_file());
    let changed = s.try_recv(Duration::from_secs(5)).expect("a prompt list change without a client request");
    assert_eq!(changed["method"], "notifications/prompts/list_changed");
    let prompts = s.request("prompts/list", json!({}));
    assert_eq!(prompts["result"]["prompts"][5]["name"], "master-my-song-2");
    let e = s.fails("save_skill", json!({"title": "x", "description": "y", "body": "z", "icon": "cat"}));
    assert_eq!(e["path"], "$.icon", "{e}");
}
