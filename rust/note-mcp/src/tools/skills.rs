//! Skills (note_core::skills): the recipes the assistant follows. NOTE's own
//! five are read-only; the person's own live in the support folder's
//! `Skills/`, where `save_skill` writes. `get_skill` records the run, which
//! Settings → Skills and Settings → Assistant show ("last run").
use super::{bool_or, object, opt_str, req_str, Ctx, Output, Tool};
use crate::error::{ToolError, ToolResult};
use note_core::skills::{self, Draft, Skill, ICONS, MOST_DESCRIPTION, MOST_NAME};
use serde_json::{json, Value};
use std::path::PathBuf;

pub fn tools() -> Vec<Tool> {
    vec![
        Tool {
            name: "list_skills",
            title: "List skills",
            description: "Every skill: a short recipe for one kind of job in NOTE (building a drum groove, making an instrument, mastering ...), NOTE's own first, then the person's own. Each has its name (the id get_skill takes), title, summary, description (what it does and when to use it), the phrase the person says to ask for it, its icon and whether it is built in. Call it before a job; if one fits, read it with get_skill and follow it.",
            schema: || object(json!({}), &[]),
            read_only: true,
            destructive: false,
            idempotent: true,
            long: false,
            run: list_skills,
        },
        Tool {
            name: "get_skill",
            title: "Read a skill",
            description: "One skill's whole recipe (its SKILL.md: the heading, an intro, the numbered steps the person reads and the notes for you with the tools to use), plus its parsed fields and its parts (intro, steps, notes). Follow it for the job. Reading it records the skill's run, which NOTE shows the person.",
            schema: || object(json!({"name": name_schema("The skill's name, from list_skills.")}), &["name"]),
            read_only: true,
            destructive: false,
            idempotent: true,
            long: false,
            run: get_skill,
        },
        Tool {
            name: "save_skill",
            title: "Save a skill",
            description: "Save a recipe as one of the person's own skills (an Agent Skills SKILL.md in NOTE's Skills folder, where Settings → Skills lists it under Yours). Use it when the person asks to keep what you just did as a skill. Write the body as an intro sentence, numbered steps in short plain sentences a musician understands (no tool names), then notes for an assistant with the tools and limits. A name NOTE's own skills use, or one of the person's (unless replace), gets -2, -3 ...; NOTE's own are never touched. Returns the skill as saved and where it is.",
            schema: || {
                object(
                    json!({
                        "name": name_schema("The skill's id; made from the title when omitted."),
                        "title": {"type": "string", "minLength": 1, "maxLength": 80, "description": "What the person sees, in plain words (\"Lo-fi tape version\")."},
                        "description": {"type": "string", "minLength": 1, "maxLength": MOST_DESCRIPTION, "description": "What it does and when to use it, for an assistant (\"... Use when the person asks for ...\")."},
                        "summary": {"type": "string", "maxLength": 120, "description": "One plain line of what it gives (the list's second line); the description's first sentence when omitted."},
                        "say": {"type": "string", "maxLength": 120, "description": "The phrase the person says to an assistant to use it (\"Give this song the lo-fi tape treatment\")."},
                        "icon": {"enum": ICONS, "description": "Its pictogram (spark when omitted)."},
                        "body": {"type": "string", "minLength": 1, "maxLength": 65536, "description": "The recipe in Markdown, after the heading: intro, numbered steps, notes."},
                        "replace": {"type": "boolean", "description": "Overwrite the person's own skill of this name (default false: a new name)."}
                    }),
                    &["title", "description", "body"],
                )
            },
            read_only: false,
            destructive: true,
            idempotent: false,
            long: false,
            run: save_skill,
        },
    ]
}

fn name_schema(description: &str) -> Value {
    json!({"type": "string", "minLength": 1, "maxLength": MOST_NAME, "pattern": "^[a-z0-9]+(-[a-z0-9]+)*$", "description": description})
}

/// The support folder the skills and their runs live in.
pub fn support() -> ToolResult<PathBuf> {
    crate::usage::support_dir().ok_or_else(|| ToolError::new("NOTE could not find its support folder (no home folder)."))
}

/// A skill's list entry.
pub fn summary(s: &Skill) -> Value {
    json!({"name": s.name, "title": s.title, "summary": s.summary, "description": s.description,
           "say": s.say, "icon": s.icon, "built_in": s.built_in})
}

fn list_skills(_: &mut Ctx, _: &Value) -> ToolResult<Output> {
    let all = skills::list(&support()?);
    let text = all
        .iter()
        .map(|s| format!("- {} ({}{}): {}", s.title, s.name, if s.built_in { ", NOTE's own" } else { "" }, s.description))
        .collect::<Vec<_>>()
        .join("\n");
    Ok(Output::new(
        format!("{} skills. Read one with get_skill before the job it fits.\n{text}", all.len()),
        json!({"skills": all.iter().map(summary).collect::<Vec<_>>()}),
    ))
}

/// A skill in full, as `get_skill` and the MCP prompts give it.
pub fn full(s: &Skill) -> Value {
    let parts = s.sections();
    let mut v = summary(s);
    v["text"] = json!(s.text);
    v["intro"] = json!(parts.intro);
    v["steps"] = json!(parts.steps);
    v["notes"] = json!(parts.notes.iter().map(|n| json!({"kind": n.kind, "text": n.text})).collect::<Vec<_>>());
    v["path"] = json!(s.path());
    v
}

fn get_skill(_: &mut Ctx, args: &Value) -> ToolResult<Output> {
    let name = req_str(args, "name")?;
    let skill = skills::find(&support()?, name).map_err(|m| ToolError::arg("name", m))?;
    crate::usage::note_skill(&skill.name, &skill.title);
    Ok(Output::new(format!("{}\n\n{}", skill.title, skill.text), full(&skill)))
}

fn save_skill(_: &mut Ctx, args: &Value) -> ToolResult<Output> {
    let text = |k: &str| opt_str(args, k).map(str::to_owned);
    let draft = Draft {
        name: text("name"),
        title: req_str(args, "title")?.to_owned(),
        description: req_str(args, "description")?.to_owned(),
        summary: text("summary"),
        say: text("say"),
        icon: text("icon"),
        body: req_str(args, "body")?.to_owned(),
    };
    let replace = bool_or(args, "replace", false);
    let skill = skills::save(&support()?, &draft, replace).map_err(ToolError::new)?;
    let wanted = draft.name.as_deref().map(str::to_owned).unwrap_or_else(|| skills::slug(&draft.title));
    let renamed = if skill.name == wanted { String::new() } else { format!(" (as {}: {wanted} was taken)", skill.name) };
    let path = skill.path().map(|p| p.display().to_string()).unwrap_or_default();
    let mut data = full(&skill);
    data["saved_as"] = json!(skill.name);
    Ok(Output::new(
        format!("Saved the skill “{}”{renamed} at {path}. The person finds it in NOTE under Settings → Skills → Yours.", skill.title),
        data,
    ))
}
