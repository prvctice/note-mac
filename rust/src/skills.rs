//! Skills: short plain-language recipes an assistant follows with NOTE's
//! tools. Shared by the app (Settings → Skills, src-tauri/src/skills.rs) and
//! the MCP server (note-mcp: `list_skills`, `get_skill`, `save_skill` and
//! one MCP prompt per skill).
//!
//! A skill is the open Agent Skills layout, so one made for NOTE works as a
//! skill elsewhere and skills from elsewhere can be added:
//!
//! ```text
//! <name>/SKILL.md
//! ---
//! name: drums-from-a-song
//! description: Analyze a reference groove ... Use when ...
//! metadata:
//!   title: Build a drum groove
//!   summary: Hear the rhythm and sketch it on your kit
//!   say: Build a groove with my kit
//!   icon: drums
//! ---
//! An intro paragraph.
//!
//! 1. A step, one plain sentence.
//!
//! Notes for the assistant (tool names, limits).
//! ```
//!
//! - **Built in**: NOTE's own five (`rust/skills/<name>/SKILL.md`, compiled
//!   in), read-only, in a fixed order.
//! - **Yours**: `<support folder>/Skills/<name>/SKILL.md`, sorted by title.
//!   The folder name is the skill's id. The folder is reread on every ask,
//!   so an edit in any text editor shows at once.
//! - **Last run**: `skill-runs.json` in the support folder, each skill's last
//!   run in ms since 1970 (written under `skill-runs.lock`, atomically).
use std::collections::{BTreeMap, HashSet};
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

/// Yours, in the support folder.
pub const DIR: &str = "Skills";
/// A skill's file in its folder.
pub const FILE: &str = "SKILL.md";
/// Each skill's last run (ms since 1970), in the support folder.
pub const RUNS: &str = "skill-runs.json";
/// The lock every writer of the run records holds (note-mcp's usage record too).
pub const LOCK: &str = "skill-runs.lock";
/// The pictograms a skill may wear; any other word is `spark`.
pub const ICONS: [&str; 8] = ["drums", "keys", "record", "master", "arrange", "tape", "mic", "spark"];
/// The longest SKILL.md read.
pub const MOST_BYTES: u64 = 256 * 1024;
/// The most a folder brought in may hold.
const MOST_FILES: usize = 1000;
const MOST_FOLDER_BYTES: u64 = 64 * 1024 * 1024;
/// The longest description (Agent Skills' limit) and name.
pub const MOST_DESCRIPTION: usize = 1024;
pub const MOST_NAME: usize = 64;

/// NOTE's own skills, in the order Settings shows them.
const BUILT_IN: [&str; 5] = [
    include_str!("../skills/drums-from-a-song/SKILL.md"),
    include_str!("../skills/make-an-instrument/SKILL.md"),
    include_str!("../skills/instrument-from-a-record/SKILL.md"),
    include_str!("../skills/master-my-song/SKILL.md"),
    include_str!("../skills/edit-my-arrangement/SKILL.md"),
];

/// One skill, read and filled in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Skill {
    /// The id: lowercase letters, digits and hyphens.
    pub name: String,
    /// What the person sees (`metadata.title`, else from the name).
    pub title: String,
    /// The row's second line (`metadata.summary`, else the description's first sentence).
    pub summary: String,
    /// When to use it (for the assistant).
    pub description: String,
    /// The phrase to say to an assistant (`metadata.say`), if any.
    pub say: Option<String>,
    /// One of [`ICONS`].
    pub icon: String,
    pub built_in: bool,
    /// The whole SKILL.md.
    pub text: String,
    /// The recipe: everything after the heading.
    pub body: String,
    /// Yours: the skill's folder.
    pub folder: Option<PathBuf>,
}

impl Skill {
    /// Yours: its SKILL.md.
    pub fn path(&self) -> Option<PathBuf> {
        self.folder.as_ref().map(|f| f.join(FILE))
    }
    /// The recipe in its three parts.
    pub fn sections(&self) -> Sections {
        sections(&self.body)
    }
}

/// A SKILL.md's heading fields, as written (nothing filled in).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Heading {
    pub name: Option<String>,
    pub description: Option<String>,
    pub title: Option<String>,
    pub summary: Option<String>,
    pub say: Option<String>,
    pub icon: Option<String>,
}

// ===== Reading the heading (the small part of YAML a skill's heading uses)

fn indent(line: &str) -> usize {
    line.len() - line.trim_start_matches([' ', '\t']).len()
}
fn blank_or_comment(line: &str) -> bool {
    let t = line.trim();
    t.is_empty() || t.starts_with('#')
}

/// The heading's lines and the body, or None when the text has no heading.
fn split(text: &str) -> Option<(Vec<&str>, &str)> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut rest = text.trim_start_matches(['\n', '\r']);
    let first = rest.split_inclusive('\n').next()?;
    if first.trim_end() != "---" {
        return None;
    }
    rest = &rest[first.len()..];
    let mut lines = Vec::new();
    let mut offset = 0;
    for line in rest.split_inclusive('\n') {
        offset += line.len();
        let bare = line.trim_end_matches(['\n', '\r']);
        if bare.trim_end() == "---" {
            return Some((lines, &rest[offset..]));
        }
        lines.push(bare);
    }
    None
}

/// A scalar that starts as `rest` on line `*i`, with what follows it more
/// indented than `base` (continuations, block scalars). Leaves `*i` on its last line.
fn scalar(lines: &[&str], i: &mut usize, rest: &str, base: usize) -> String {
    let rest = rest.trim();
    let more = |i: &mut usize| -> Vec<String> {
        let mut out = Vec::new();
        while *i + 1 < lines.len() {
            let next = lines[*i + 1];
            if !next.trim().is_empty() && indent(next) <= base {
                break;
            }
            *i += 1;
            out.push(next.to_string());
        }
        while out.last().is_some_and(|l| l.trim().is_empty()) {
            out.pop();
        }
        out
    };
    if let Some(style) = rest.chars().next().filter(|c| *c == '|' || *c == '>') {
        let block = more(i);
        let cut = block.iter().filter(|l| !l.trim().is_empty()).map(|l| indent(l)).min().unwrap_or(0);
        let lines: Vec<&str> = block.iter().map(|l| if l.len() >= cut { &l[cut..] } else { "" }).collect();
        if style == '|' {
            return lines.join("\n").trim_end().to_string();
        }
        let mut out = String::new();
        for line in lines {
            if line.trim().is_empty() {
                out.push('\n');
            } else {
                if !out.is_empty() && !out.ends_with('\n') {
                    out.push(' ');
                }
                out.push_str(line.trim());
            }
        }
        return out.trim().to_string();
    }
    if let Some(quote) = rest.chars().next().filter(|c| *c == '"' || *c == '\'') {
        let mut raw = rest[1..].to_string();
        // A quoted value may run over lines until it closes.
        while closing(&raw, quote).is_none() && *i + 1 < lines.len() {
            *i += 1;
            raw.push(' ');
            raw.push_str(lines[*i].trim());
        }
        let end = closing(&raw, quote).unwrap_or(raw.len());
        return unquote(&raw[..end], quote);
    }
    let mut value = plain(rest).to_string();
    for line in more(i) {
        let line = line.trim();
        if line.is_empty() {
            value.push('\n');
        } else if !line.starts_with('#') {
            if !value.is_empty() && !value.ends_with('\n') {
                value.push(' ');
            }
            value.push_str(plain(line));
        }
    }
    value.trim().to_string()
}
/// A plain scalar without its trailing comment.
fn plain(text: &str) -> &str {
    match text.find(" #") {
        Some(at) => text[..at].trim_end(),
        None if text.starts_with('#') => "",
        None => text,
    }
}
/// Where a quoted value closes (the index of its closing quote).
fn closing(raw: &str, quote: char) -> Option<usize> {
    let bytes: Vec<char> = raw.chars().collect();
    let mut at = 0;
    let mut k = 0;
    while k < bytes.len() {
        let c = bytes[k];
        if quote == '"' && c == '\\' {
            at += c.len_utf8() + bytes.get(k + 1).map_or(0, |n| n.len_utf8());
            k += 2;
            continue;
        }
        if c == quote {
            if quote == '\'' && bytes.get(k + 1) == Some(&'\'') {
                at += 2;
                k += 2;
                continue;
            }
            return Some(at);
        }
        at += c.len_utf8();
        k += 1;
    }
    None
}
fn unquote(inner: &str, quote: char) -> String {
    if quote == '\'' {
        return inner.replace("''", "'");
    }
    let mut out = String::new();
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => {}
            Some(other) => out.push(other),
            None => {}
        }
    }
    out
}

/// The heading's top-level keys and `metadata`'s keys.
fn fields(lines: &[&str]) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        if blank_or_comment(line) || indent(line) > 0 {
            i += 1;
            continue;
        }
        let Some((key, rest)) = line.split_once(':') else {
            i += 1;
            continue;
        };
        let key = key.trim();
        if rest.trim().is_empty() {
            // A nested map (metadata), a list or nothing.
            let mut child = None;
            while i + 1 < lines.len() {
                let next = lines[i + 1];
                if !next.trim().is_empty() && indent(next) == 0 {
                    break;
                }
                i += 1;
                if blank_or_comment(next) || next.trim_start().starts_with('-') {
                    continue;
                }
                let at = indent(next);
                if child.is_some_and(|c| at > c) {
                    continue;
                }
                child = Some(at);
                if let Some((k, r)) = next.trim_start().split_once(':') {
                    let v = scalar(lines, &mut i, r, at);
                    out.insert(format!("{key}.{}", k.trim()), v);
                }
            }
        } else {
            let v = scalar(lines, &mut i, rest, 0);
            out.insert(key.to_string(), v);
        }
        i += 1;
    }
    out
}

/// A SKILL.md's heading and body. Err: the text has no heading.
pub fn heading(text: &str) -> Result<(Heading, String), String> {
    let (lines, body) = split(text).ok_or(
        "It doesn't start with a skill heading (a block between two --- lines with its name and description).",
    )?;
    let f = fields(&lines);
    let get = |k: &str| f.get(k).map(|v| v.trim().to_string()).filter(|v| !v.is_empty());
    Ok((
        Heading {
            name: get("name"),
            description: get("description"),
            title: get("metadata.title"),
            summary: get("metadata.summary"),
            say: get("metadata.say"),
            icon: get("metadata.icon"),
        },
        body.trim_matches(['\n', '\r']).to_string(),
    ))
}

/// Why `name` cannot be a skill's name, if it can't.
pub fn bad_name(name: &str) -> Option<String> {
    let ok = !name.is_empty()
        && name.len() <= MOST_NAME
        && name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        && !name.starts_with('-')
        && !name.ends_with('-')
        && !name.contains("--");
    (!ok).then(|| {
        format!(
            "Its name, “{name}”, isn't a skill name: use 1 to {MOST_NAME} lowercase letters, digits and single hyphens (like drums-from-a-song)."
        )
    })
}

/// A word made into a name: lowercase letters, digits and single hyphens.
pub fn slug(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars().flat_map(char::to_lowercase) {
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            out.push(c);
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    let mut out = out.trim_end_matches('-').to_string();
    if out.len() > MOST_NAME {
        out.truncate(MOST_NAME);
        out = out.trim_end_matches('-').to_string();
    }
    if out.is_empty() {
        "skill".into()
    } else {
        out
    }
}

/// `name`, or the first of `name-2`, `name-3` ... not in `taken`.
pub fn unique(name: &str, taken: &HashSet<String>) -> String {
    if !taken.contains(name) {
        return name.to_string();
    }
    for n in 2u32.. {
        let tail = format!("-{n}");
        let mut base = name.to_string();
        base.truncate(MOST_NAME - tail.len());
        let candidate = format!("{}{tail}", base.trim_end_matches('-'));
        if !taken.contains(&candidate) {
            return candidate;
        }
    }
    unreachable!()
}

/// A title from a name: hyphens to spaces, the first letter a capital.
pub fn title_of(name: &str) -> String {
    let words = name.replace('-', " ");
    let mut chars = words.trim().chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}
/// A description's first sentence, without its full stop.
pub fn first_sentence(text: &str) -> String {
    let text = text.trim();
    let mut end = text.len();
    for (at, c) in text.char_indices() {
        if matches!(c, '.' | '!' | '?') {
            let next = text[at + c.len_utf8()..].chars().next();
            if next.is_none_or(char::is_whitespace) {
                end = if c == '.' { at } else { at + c.len_utf8() };
                break;
            }
        }
    }
    text[..end].trim().to_string()
}

/// A skill from its text, filled in. `strict`: a name and a description,
/// both valid (what NOTE writes and brings in); otherwise only a description.
pub fn parse(text: &str, strict: bool) -> Result<Skill, String> {
    let (h, body) = heading(text)?;
    // Yours' folder is its id: there a missing or odd name is only a title.
    let name = match (h.name, strict) {
        (Some(n), true) => {
            if let Some(why) = bad_name(&n) {
                return Err(why);
            }
            n
        }
        (Some(n), false) if bad_name(&n).is_none() => n,
        (None, true) => return Err("It has no name (the heading's name: line).".into()),
        _ => String::new(),
    };
    let description = h.description.ok_or("It has no description (the heading's description: line).")?;
    if description.chars().count() > MOST_DESCRIPTION {
        return Err(format!("Its description is longer than {MOST_DESCRIPTION} characters."));
    }
    let icon = h.icon.filter(|i| ICONS.contains(&i.as_str())).unwrap_or_else(|| "spark".into());
    Ok(Skill {
        title: h.title.unwrap_or_else(|| title_of(&name)),
        summary: h.summary.unwrap_or_else(|| first_sentence(&description)),
        say: h.say,
        icon,
        description,
        name,
        built_in: false,
        text: text.to_string(),
        body,
        folder: None,
    })
}

// ===== Writing a heading

/// A value as YAML reads it back: plain when that is safe, else in double quotes.
pub fn yaml(value: &str) -> String {
    let special = value.is_empty()
        || value != value.trim()
        || value.contains(": ")
        || value.contains(" #")
        || value.ends_with(':')
        || value.contains(['\n', '\t', '"', '\\'])
        || value.starts_with([
            '-', '?', ':', ',', '[', ']', '{', '}', '#', '&', '*', '!', '|', '>', '\'', '%', '@', '`',
        ])
        || matches!(value.to_ascii_lowercase().as_str(), "true" | "false" | "null" | "yes" | "no" | "on" | "off" | "~")
        || value.parse::<f64>().is_ok();
    if !special {
        return value.to_string();
    }
    let mut out = String::from("\"");
    for c in value.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// What a skill says, to be written.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Draft {
    /// The id; None: made from the title.
    pub name: Option<String>,
    pub title: String,
    pub description: String,
    pub summary: Option<String>,
    pub say: Option<String>,
    pub icon: Option<String>,
    /// The recipe (intro, numbered steps, notes) in Markdown.
    pub body: String,
}

/// A SKILL.md for `draft` under `name`.
pub fn render(name: &str, draft: &Draft) -> String {
    let mut text = format!("---\nname: {name}\ndescription: {}\nmetadata:\n  title: {}\n", yaml(draft.description.trim()), yaml(draft.title.trim()));
    if let Some(s) = draft.summary.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        text.push_str(&format!("  summary: {}\n", yaml(s)));
    }
    if let Some(s) = draft.say.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        text.push_str(&format!("  say: {}\n", yaml(s)));
    }
    if let Some(i) = draft.icon.as_deref().map(str::trim).filter(|i| !i.is_empty()) {
        text.push_str(&format!("  icon: {}\n", yaml(i)));
    }
    text.push_str("---\n");
    text.push_str(draft.body.trim_matches(['\n', '\r']));
    text.push('\n');
    text
}

/// The span `[start, end)` of the entry whose key line is `start` (its
/// continuation lines are those more indented than it, blank lines inside).
fn entry_end(lines: &[String], start: usize) -> usize {
    let base = indent(&lines[start]);
    let mut end = start + 1;
    let mut last = start + 1;
    while end < lines.len() {
        let l = &lines[end];
        if !l.trim().is_empty() {
            if indent(l) <= base {
                break;
            }
            last = end + 1;
        }
        end += 1;
    }
    last
}

/// `text` with the heading's `name` and `metadata.title` set; every other
/// line kept as it was.
pub fn rename(text: &str, name: &str, title: Option<&str>) -> Result<String, String> {
    let (lines, body) = split(text).ok_or("It has no skill heading.")?;
    let mut lines: Vec<String> = lines.iter().map(|l| l.to_string()).collect();
    let top = |lines: &[String], key: &str| {
        lines.iter().position(|l| indent(l) == 0 && l.split_once(':').is_some_and(|(k, _)| k.trim() == key))
    };
    match top(&lines, "name") {
        Some(at) => {
            let end = entry_end(&lines, at);
            lines.splice(at..end, [format!("name: {name}")]);
        }
        None => lines.insert(0, format!("name: {name}")),
    }
    if let Some(title) = title {
        let line = format!("title: {}", yaml(title));
        match top(&lines, "metadata") {
            Some(at) if lines[at].split_once(':').is_some_and(|(_, r)| plain(r.trim()).is_empty()) => {
                let end = entry_end(&lines, at);
                let child = lines[at + 1..end].iter().filter(|l| !blank_or_comment(l)).map(|l| indent(l)).min().unwrap_or(2);
                let found = (at + 1..end).find(|&k| {
                    indent(&lines[k]) == child && lines[k].trim_start().split_once(':').is_some_and(|(k, _)| k.trim() == "title")
                });
                let pad = " ".repeat(child);
                match found {
                    Some(k) => {
                        let e = entry_end(&lines, k);
                        lines.splice(k..e, [format!("{pad}{line}")]);
                    }
                    None => lines.insert(at + 1, format!("{pad}{line}")),
                }
            }
            Some(at) => {
                // An inline map: replaced by one NOTE can add to.
                let end = entry_end(&lines, at);
                lines.splice(at..end, ["metadata:".to_string(), format!("  {line}")]);
            }
            None => {
                lines.push("metadata:".into());
                lines.push(format!("  {line}"));
            }
        }
    }
    Ok(format!("---\n{}\n---\n{}", lines.join("\n"), body))
}

// ===== The recipe's parts (for the skill's window)

/// One paragraph, bullet or heading of a recipe's notes, as plain text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Note {
    /// `paragraph`, `bullet` or `heading`.
    pub kind: &'static str,
    pub text: String,
}
/// A recipe: the text before its first numbered list, that list's items and the rest.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Sections {
    pub intro: String,
    pub steps: Vec<String>,
    pub notes: Vec<Note>,
}

/// Markdown's inline marks taken out: emphasis, code ticks, links (their words kept).
pub fn plain_text(text: &str) -> String {
    let mut out = String::new();
    let chars: Vec<char> = text.chars().collect();
    let mut k = 0;
    while k < chars.len() {
        let c = chars[k];
        match c {
            '`' => {}
            '*' | '_' if k + 1 < chars.len() && chars[k + 1] == c => k += 1,
            '*' => {}
            '_' if (k == 0 || !chars[k - 1].is_alphanumeric()) || (k + 1 == chars.len() || !chars[k + 1].is_alphanumeric()) => {}
            '[' => {
                // [words](link) → words
                let close = chars[k..].iter().position(|&c| c == ']').map(|p| p + k);
                if let Some(close) = close.filter(|&e| chars.get(e + 1) == Some(&'(')) {
                    if let Some(end) = chars[close..].iter().position(|&c| c == ')').map(|p| p + close) {
                        out.push_str(&plain_text(&chars[k + 1..close].iter().collect::<String>()));
                        k = end + 1;
                        continue;
                    }
                }
                out.push(c);
            }
            c => out.push(c),
        }
        k += 1;
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// `1. text` or `1) text`: the text.
fn numbered(line: &str) -> Option<&str> {
    let t = line.trim_start();
    let digits = t.chars().take_while(char::is_ascii_digit).count();
    if digits == 0 || digits > 3 {
        return None;
    }
    let rest = &t[digits..];
    let rest = rest.strip_prefix('.').or_else(|| rest.strip_prefix(')'))?;
    rest.strip_prefix(' ').or_else(|| rest.strip_prefix('\t')).or(rest.is_empty().then_some(""))
}
fn bullet(line: &str) -> Option<&str> {
    let t = line.trim_start();
    ["- ", "* ", "+ "].iter().find_map(|m| t.strip_prefix(m))
}

/// The recipe's intro, steps and notes.
pub fn sections(body: &str) -> Sections {
    #[derive(PartialEq)]
    enum Block {
        Para(String),
        Step(String),
        Bullet(String),
        Heading(String),
    }
    let mut blocks: Vec<Block> = Vec::new();
    let mut open = false; // the last block takes continuation lines
    let mut fence = false;
    for line in body.lines() {
        if line.trim_start().starts_with("```") {
            fence = !fence;
            open = false;
            continue;
        }
        let t = line.trim();
        if t.is_empty() {
            open = false;
            continue;
        }
        if fence {
            blocks.push(Block::Para(t.to_string()));
            continue;
        }
        if let Some(h) = t.strip_prefix('#') {
            blocks.push(Block::Heading(h.trim_start_matches('#').trim().to_string()));
            open = false;
        } else if let Some(s) = numbered(line).filter(|_| indent(line) < 4) {
            blocks.push(Block::Step(s.to_string()));
            open = true;
        } else if let Some(b) = bullet(line).filter(|_| indent(line) < 4) {
            blocks.push(Block::Bullet(b.to_string()));
            open = true;
        } else if open || matches!(blocks.last(), Some(Block::Step(_) | Block::Bullet(_)) if indent(line) > 0) {
            match blocks.last_mut() {
                Some(Block::Para(p) | Block::Step(p) | Block::Bullet(p)) => {
                    p.push(' ');
                    p.push_str(t);
                }
                _ => blocks.push(Block::Para(t.to_string())),
            }
            open = true;
        } else {
            blocks.push(Block::Para(t.to_string()));
            open = true;
        }
    }
    let first = blocks.iter().position(|b| matches!(b, Block::Step(_)));
    let mut out = Sections::default();
    let (intro_end, steps_end) = match first {
        Some(at) => {
            let end = blocks[at..].iter().position(|b| !matches!(b, Block::Step(_))).map_or(blocks.len(), |p| p + at);
            (at, end)
        }
        None => {
            let end = blocks.iter().position(|b| matches!(b, Block::Para(_))).map_or(0, |p| p + 1);
            (end, end)
        }
    };
    let intro: Vec<String> = blocks[..intro_end]
        .iter()
        .map(|b| match b {
            Block::Para(t) | Block::Heading(t) | Block::Bullet(t) | Block::Step(t) => plain_text(t),
        })
        .filter(|t| !t.is_empty())
        .collect();
    out.intro = intro.join("\n\n");
    for b in &blocks[intro_end..steps_end] {
        if let Block::Step(t) = b {
            out.steps.push(plain_text(t));
        }
    }
    for b in &blocks[steps_end..] {
        let (kind, t) = match b {
            Block::Para(t) => ("paragraph", t),
            Block::Heading(t) => ("heading", t),
            Block::Bullet(t) | Block::Step(t) => ("bullet", t),
        };
        let text = plain_text(t);
        if !text.is_empty() {
            out.notes.push(Note { kind, text });
        }
    }
    out
}

// ===== The store

/// NOTE's own skills, in order.
pub fn built_in() -> Vec<Skill> {
    BUILT_IN
        .iter()
        .map(|text| {
            let mut s = parse(text, true).expect("NOTE's own skills parse (tests/skills.rs)");
            s.built_in = true;
            s
        })
        .collect()
}

/// Yours: `<support>/Skills`.
pub fn folder(support: &Path) -> PathBuf {
    support.join(DIR)
}
/// Yours, made if missing.
pub fn ensure_folder(support: &Path) -> Result<PathBuf, String> {
    let dir = folder(support);
    fs::create_dir_all(&dir).map_err(|e| format!("NOTE couldn't make your skills folder: {e}"))?;
    Ok(dir)
}

fn hidden(name: &str) -> bool {
    name.starts_with('.')
}

/// A file read whole, refused past `MOST_BYTES`.
fn read_text(path: &Path) -> Result<String, String> {
    let meta = fs::metadata(path).map_err(|e| format!("NOTE couldn't read {}: {e}", path.display()))?;
    if meta.len() > MOST_BYTES {
        return Err(format!("It's larger than {} KB, too long for a skill.", MOST_BYTES / 1024));
    }
    let bytes = fs::read(path).map_err(|e| format!("NOTE couldn't read {}: {e}", path.display()))?;
    String::from_utf8(bytes).map_err(|_| "It isn't text NOTE can read (UTF-8).".into())
}

/// The SKILL.md in `dir` (any letter case), if there is one.
fn skill_file(dir: &Path) -> Option<PathBuf> {
    let exact = dir.join(FILE);
    if exact.is_file() {
        return Some(exact);
    }
    fs::read_dir(dir).ok()?.flatten().map(|e| e.path()).find(|p| {
        p.is_file() && p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.eq_ignore_ascii_case(FILE))
    })
}

/// Yours, each with its id (the folder's name, made a name and kept apart
/// from the built-ins and each other), or the reason it can't be read.
fn yours_with_problems(support: &Path) -> Vec<(String, PathBuf, Result<Skill, String>)> {
    let mut taken: HashSet<String> = BUILT_IN.iter().filter_map(|t| heading(t).ok()?.0.name).collect();
    let Ok(entries) = fs::read_dir(folder(support)) else { return Vec::new() };
    let mut dirs: Vec<(String, PathBuf)> = entries
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_str()?.to_string();
            (!hidden(&name) && e.file_type().ok()?.is_dir()).then(|| (name, e.path()))
        })
        .collect();
    dirs.retain(|(_, dir)| skill_file(dir).is_some());
    dirs.sort();
    // Folders already named as a skill keep their names; the others are fitted around them.
    let named: HashSet<String> = dirs
        .iter()
        .map(|(n, _)| n.clone())
        .filter(|n| bad_name(n).is_none() && !taken.contains(n))
        .collect();
    taken.extend(named.iter().cloned());
    let mut out = Vec::new();
    for (dir_name, dir) in dirs {
        let Some(file) = skill_file(&dir) else { continue };
        let id = if named.contains(&dir_name) { dir_name.clone() } else { unique(&slug(&dir_name), &taken) };
        taken.insert(id.clone());
        let skill = read_text(&file).and_then(|text| parse(&text, false)).map(|mut s| {
            // The folder is the id; a heading with no title and no usable name takes the id's.
            s.name = id.clone();
            if s.title.is_empty() {
                s.title = title_of(&id);
            }
            s.folder = Some(dir.clone());
            s
        });
        out.push((id, dir, skill));
    }
    out
}

/// Yours that read, sorted by title.
pub fn yours(support: &Path) -> Vec<Skill> {
    let mut list: Vec<Skill> = yours_with_problems(support).into_iter().filter_map(|(_, _, s)| s.ok()).collect();
    list.sort_by(|a, b| a.title.to_lowercase().cmp(&b.title.to_lowercase()).then(a.name.cmp(&b.name)));
    list
}

/// Every skill: the built-ins in their order, then Yours by title.
pub fn list(support: &Path) -> Vec<Skill> {
    let mut all = built_in();
    all.extend(yours(support));
    all
}

/// One skill by name.
pub fn find(support: &Path, name: &str) -> Result<Skill, String> {
    if let Some(s) = built_in().into_iter().find(|s| s.name == name) {
        return Ok(s);
    }
    match yours_with_problems(support).into_iter().find(|(id, _, _)| id == name) {
        Some((_, _, Ok(s))) => Ok(s),
        Some((_, dir, Err(why))) => Err(format!("NOTE can't read the skill in {}: {why}", dir.display())),
        None => Err(format!("NOTE has no skill named “{name}”. list_skills gives every skill's name.")),
    }
}

/// Every name in use (built-ins and Yours, readable or not).
fn taken(support: &Path) -> HashSet<String> {
    let mut t: HashSet<String> = built_in().into_iter().map(|s| s.name).collect();
    t.extend(yours_with_problems(support).into_iter().map(|(id, _, _)| id));
    // Folders the ids were made from, too (a folder may hold another's id).
    if let Ok(entries) = fs::read_dir(folder(support)) {
        t.extend(entries.flatten().filter_map(|e| e.file_name().to_str().map(str::to_lowercase)));
    }
    t
}

/// Writes `bytes` to `dir/file` whole: a temporary file, then one rename.
pub fn write_atomic(dir: &Path, file: &str, bytes: &[u8]) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    let temp = dir.join(format!(".{file}.{}.next", std::process::id()));
    let write = || -> io::Result<()> {
        let mut f = File::create(&temp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        fs::rename(&temp, dir.join(file))
    };
    write().inspect_err(|_| {
        let _ = fs::remove_file(&temp);
    })
}

/// A new skill folder `name` in Yours holding `text` as its SKILL.md, plus
/// the files of `from` (a folder brought in), made whole before it appears.
fn create(support: &Path, name: &str, text: &str, from: Option<&Path>) -> Result<PathBuf, String> {
    let dir = ensure_folder(support)?;
    let target = dir.join(name);
    let staging = dir.join(format!(".adding-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&staging);
    let failed = |e: io::Error| format!("NOTE couldn't save the skill: {e}");
    let build = || -> Result<(), String> {
        fs::create_dir_all(&staging).map_err(failed)?;
        if let Some(from) = from {
            let mut budget = (MOST_FILES, MOST_FOLDER_BYTES);
            copy_tree(from, &staging, &mut budget)?;
            // Its own SKILL.md (any case) gives way to NOTE's.
            if let Some(old) = skill_file(&staging) {
                fs::remove_file(old).map_err(failed)?;
            }
        }
        write_atomic(&staging, FILE, text.as_bytes()).map_err(failed)?;
        if target.exists() {
            return Err(format!("A skill folder named {name} is already there."));
        }
        fs::rename(&staging, &target).map_err(failed)
    };
    build().inspect_err(|_| {
        let _ = fs::remove_dir_all(&staging);
    })?;
    Ok(target)
}

/// Copies a folder's files (no links, no system clutter) within a budget.
fn copy_tree(from: &Path, to: &Path, budget: &mut (usize, u64)) -> Result<(), String> {
    let failed = |e: io::Error| format!("NOTE couldn't copy the skill's files: {e}");
    for entry in fs::read_dir(from).map_err(failed)?.flatten() {
        let name = entry.file_name();
        let Some(n) = name.to_str() else { continue };
        if n == ".DS_Store" || n.starts_with("._") || n == ".git" {
            continue;
        }
        let kind = entry.file_type().map_err(failed)?;
        if kind.is_symlink() {
            continue;
        }
        let dest = to.join(&name);
        if kind.is_dir() {
            fs::create_dir_all(&dest).map_err(failed)?;
            copy_tree(&entry.path(), &dest, budget)?;
        } else if kind.is_file() {
            let len = entry.metadata().map_err(failed)?.len();
            if budget.0 == 0 || len > budget.1 {
                return Err(format!(
                    "That folder holds more than a skill should ({MOST_FILES} files or {} MB).",
                    MOST_FOLDER_BYTES / (1024 * 1024)
                ));
            }
            budget.0 -= 1;
            budget.1 -= len;
            fs::copy(entry.path(), &dest).map_err(failed)?;
        }
    }
    Ok(())
}

/// Writes a skill into Yours. A name a built-in has, or one of Yours has
/// (unless `replace`), gets `-2`, `-3` ...; a built-in is never touched.
pub fn save(support: &Path, draft: &Draft, replace: bool) -> Result<Skill, String> {
    let title = draft.title.trim();
    if title.is_empty() {
        return Err("A skill needs a title.".into());
    }
    let description = draft.description.trim();
    if description.is_empty() {
        return Err("A skill needs a description: what it does and when to use it.".into());
    }
    if description.chars().count() > MOST_DESCRIPTION {
        return Err(format!("A description is at most {MOST_DESCRIPTION} characters."));
    }
    if draft.body.trim().is_empty() {
        return Err("A skill needs its recipe (the body: its steps and notes).".into());
    }
    if let Some(icon) = draft.icon.as_deref().filter(|i| !ICONS.contains(i)) {
        return Err(format!("“{icon}” isn't one of the pictograms: {}.", ICONS.join(", ")));
    }
    let wanted = match draft.name.as_deref() {
        Some(n) => {
            if let Some(why) = bad_name(n) {
                return Err(why);
            }
            n.to_string()
        }
        None => slug(title),
    };
    let built_ins: HashSet<String> = built_in().into_iter().map(|s| s.name).collect();
    if replace && !built_ins.contains(&wanted) {
        if let Some((_, dir, _)) = yours_with_problems(support).into_iter().find(|(id, _, _)| *id == wanted) {
            let text = render(&wanted, draft);
            parse(&text, true)?;
            write_atomic(&dir, FILE, text.as_bytes()).map_err(|e| format!("NOTE couldn't save the skill: {e}"))?;
            return find(support, &wanted);
        }
    }
    let name = unique(&wanted, &taken(support));
    let text = render(&name, draft);
    parse(&text, true)?;
    create(support, &name, &text, None)?;
    find(support, &name)
}

/// Copies a skill into Yours as `<name>-mine`, titled “<Title>, my
/// version”: independent of the original from then on.
pub fn copy(support: &Path, name: &str) -> Result<Skill, String> {
    let source = find(support, name)?;
    let new = unique(&slug(&format!("{}-mine", source.name)), &taken(support));
    let title = format!("{}, my version", source.title);
    let text = rename(&source.text, &new, Some(&title))?;
    parse(&text, false)?;
    create(support, &new, &text, source.folder.as_deref())?;
    find(support, &new)
}

/// The folder of one of Yours, to be moved to the Trash (the app does
/// that); a built-in can't be removed.
pub fn removable(support: &Path, name: &str) -> Result<PathBuf, String> {
    if built_in().iter().any(|s| s.name == name) {
        return Err("NOTE's own skills can't be removed. Copy one to Yours to change it.".into());
    }
    yours_with_problems(support)
        .into_iter()
        .find(|(id, _, _)| id == name)
        .map(|(_, dir, _)| dir)
        .ok_or_else(|| format!("You have no skill named “{name}”."))
}

/// Brings a skill into Yours: a lone `.md` file or a folder with a
/// SKILL.md, kept as a folder. Refused with a plain reason.
pub fn import(support: &Path, path: &Path) -> Result<Skill, String> {
    let meta = fs::metadata(path).map_err(|_| "NOTE can't find that file.".to_string())?;
    let (file, from) = if meta.is_dir() {
        let file = skill_file(path).ok_or("That folder has no SKILL.md, so it isn't a skill.")?;
        (file, Some(path))
    } else {
        let md = path.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("md"));
        if !md {
            return Err("A skill is a .md file, or a folder with a SKILL.md in it.".into());
        }
        (path.to_path_buf(), None)
    };
    let text = read_text(&file)?;
    let skill = parse(&text, true).map_err(|why| format!("NOTE can't add it as a skill. {why}"))?;
    let dir = folder(support);
    if from.is_some_and(|f| fs::canonicalize(f).ok().zip(fs::canonicalize(&dir).ok()).is_some_and(|(f, d)| f.starts_with(d))) {
        return Err("That skill is already in your skills folder.".into());
    }
    let name = unique(&skill.name, &taken(support));
    let text = if name == skill.name { text } else { rename(&text, &name, None)? };
    create(support, &name, &text, from)?;
    find(support, &name)
}

// ===== Last runs

/// Runs `f` holding the run records' lock (made if missing).
pub fn locked<T>(support: &Path, f: impl FnOnce() -> io::Result<T>) -> io::Result<T> {
    fs::create_dir_all(support)?;
    let lock = File::options().read(true).write(true).create(true).truncate(false).open(support.join(LOCK))?;
    lock.lock()?;
    f()
}

/// Each skill's last run, ms since 1970.
pub fn runs(support: &Path) -> BTreeMap<String, u64> {
    fs::read_to_string(support.join(RUNS))
        .ok()
        .and_then(|t| serde_json::from_str::<BTreeMap<String, serde_json::Value>>(&t).ok())
        .map(|m| m.into_iter().filter_map(|(k, v)| Some((k, v.as_u64()?))).collect())
        .unwrap_or_default()
}

/// Sets (or with None, clears) one skill's last run. Call it holding [`locked`].
pub fn set_run(support: &Path, name: &str, at: Option<u64>) -> io::Result<()> {
    let mut all = runs(support);
    match at {
        Some(at) => {
            all.insert(name.to_string(), at);
        }
        None => {
            if all.remove(name).is_none() {
                return Ok(());
            }
        }
    }
    let text = serde_json::to_string(&all).map_err(io::Error::other)? + "\n";
    write_atomic(support, RUNS, text.as_bytes())
}
