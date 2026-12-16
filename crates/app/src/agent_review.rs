//! Feedback from supervisors, professors and reviewers, for an agent: the
//! comments and suggestions of the project's review state and the markers
//! people leave in the text (`\todo{}`, `% TODO`, `% REVIEWER:`, Typst `//`,
//! Markdown `<!-- -->`), each with a stable id and the address of the text it
//! is about, so that the agent can work them in without losing who said what.
//!
//! Read only: nothing here resolves, deletes or writes feedback. Work runs
//! only when the agent asks.

use std::{collections::HashMap, path::Path};

use editor_core::Language;
use gpui::Context;
use serde_json::{Value, json};

use super::{
    Workspace,
    agent::within,
};
use super::collab_session::ReviewSnapshot;

const LIST_LIMIT: usize = 30;
const LIST_LIMIT_MAX: usize = 200;
/// A line of the list shows at most this much of a text.
const LINE_TEXT: usize = 160;
const CONTEXT_CHARS: usize = 6_000;

/// Words that start a marker comment. Capitals only, so that prose such as
/// "note that" is not taken for one.
const TAGS: &[&str] = &["TODO", "FIXME", "XXX", "NOTE", "REVIEWER", "REVIEW", "PROF", "SUPERVISOR", "ADVISOR"];
/// Tags that need no colon.
const BARE_TAGS: &[&str] = &["TODO", "FIXME", "XXX"];

/// A marker in the text of a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Marker {
    /// From 1.
    pub line: usize,
    /// `todonote` for `\todo{}`, else the lowercase tag.
    pub kind: String,
    pub author: Option<String>,
    pub text: String,
}

fn squeeze(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The marker a comment holds, if it starts with a tag: `TODO: x`,
/// `REVIEWER 2: x`, `PROF(Meyer): x`, `NOTE @anna: x`, `TODO fix this`.
fn tagged(comment: &str) -> Option<(String, Option<String>, String)> {
    let rest = comment.trim_start_matches(['%', '/', '*', '-', '!', ' ', '\t']).trim();
    let tag = TAGS.iter().filter(|tag| rest.starts_with(**tag)).max_by_key(|tag| tag.len())?;
    let mut rest = &rest[tag.len()..];
    if rest.chars().next().is_some_and(|ch| ch.is_alphanumeric() || ch == '_') {
        return None;
    }
    let mut author = None;
    let mut explicit = false;
    // `REVIEWER 2`
    let trimmed = rest.trim_start();
    let digits = trimmed.chars().take_while(char::is_ascii_digit).count();
    if digits > 0 && !BARE_TAGS.contains(tag) {
        let mut name = tag.to_lowercase();
        name[..1].make_ascii_uppercase();
        author = Some(format!("{name} {}", &trimmed[..digits]));
        rest = &trimmed[digits..];
        explicit = true;
    }
    let trimmed = rest.trim_start();
    for (open, close) in [('(', ')'), ('[', ']')] {
        if let Some(inner) = trimmed.strip_prefix(open).and_then(|inner| inner.split_once(close)) {
            author = Some(inner.0.trim().to_string()).filter(|name| !name.is_empty());
            rest = inner.1;
            explicit = true;
            break;
        }
    }
    if let Some(inner) = rest.trim_start().strip_prefix('@') {
        let name: String = inner.chars().take_while(|ch| ch.is_alphanumeric() || matches!(ch, '_' | '.' | '-')).collect();
        if !name.is_empty() {
            rest = &inner[name.len()..];
            author = Some(name);
            explicit = true;
        }
    }
    let rest = rest.trim_start();
    let (colon, rest) = match rest.strip_prefix(':') {
        Some(after) => (true, after),
        None => (false, rest),
    };
    if !colon && !explicit && !BARE_TAGS.contains(tag) {
        return None;
    }
    let text = squeeze(rest.trim_end_matches(['-', '*', '/', ' ']));
    (!text.is_empty()).then(|| (tag.to_lowercase(), author, text))
}

/// The end (exclusive) of a balanced `{...}` that starts at `open`, in
/// `text`. Escaped braces do not count.
fn braced(text: &str, open: usize) -> Option<usize> {
    let mut depth = 0usize;
    let mut chars = text[open..].char_indices();
    while let Some((at, ch)) = chars.next() {
        match ch {
            '\\' => {
                chars.next();
            }
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(open + at + 1);
                }
            }
            _ => {}
        }
    }
    None
}

/// A `\todo[options]{text}` at `at` (which starts with `\todo`): where it
/// ends, the author option and the text.
fn todo_at(text: &str, at: usize) -> Option<(usize, Option<String>, String)> {
    let mut pos = at + "\\todo".len();
    if text[pos..].starts_with('*') {
        pos += 1;
    }
    if text[pos..].chars().next().is_some_and(char::is_alphabetic) {
        return None;
    }
    let mut author = None;
    if text[pos..].starts_with('[') {
        let mut depth = 0i32;
        let mut end = None;
        for (offset, ch) in text[pos..].char_indices() {
            match ch {
                '[' | '{' => depth += 1,
                ']' | '}' => {
                    depth -= 1;
                    if depth == 0 {
                        end = Some(pos + offset + 1);
                        break;
                    }
                }
                '\n' if text[pos..pos + offset].matches('\n').count() > 3 => return None,
                _ => {}
            }
        }
        let end = end?;
        let options = &text[pos + 1..end - 1];
        author = options.split(',').find_map(|option| option.trim().strip_prefix("author=")).map(|name| name.trim().trim_matches(['{', '}']).to_string()).filter(|name| !name.is_empty());
        pos = end;
    }
    let after = text[pos..].trim_start_matches([' ', '\t', '\n']);
    let open = text.len() - after.len();
    if !after.starts_with('{') {
        return None;
    }
    let end = braced(text, open)?;
    Some((end, author, squeeze(&text[open + 1..end - 1])))
}

/// Every marker of a file, in the order of the text. Pure: the language
/// decides which comment syntax counts.
pub(super) fn markers(language: Language, source: &str) -> Vec<Marker> {
    let mut out = Vec::new();
    let mut line = 1usize;
    let mut pos = 0usize;
    let bytes = source.as_bytes();
    let push = |out: &mut Vec<Marker>, line: usize, comment: &str| {
        if let Some((kind, author, text)) = tagged(comment) {
            out.push(Marker { line, kind, author, text });
        }
    };
    while pos < source.len() {
        let rest = &source[pos..];
        let ch = rest.chars().next().unwrap_or(' ');
        let step = ch.len_utf8();
        match (language, ch) {
            (_, '\n') => line += 1,
            (Language::Latex, '\\') => {
                if rest.starts_with("\\todo") {
                    if let Some((end, author, text)) = todo_at(source, pos) {
                        if !text.is_empty() {
                            out.push(Marker { line, kind: "todonote".to_string(), author, text });
                        }
                        line += source[pos..end].matches('\n').count();
                        pos = end;
                        continue;
                    }
                }
                let next = rest[1..].chars().next().map_or(0, char::len_utf8);
                if rest[1..].starts_with('\n') {
                    line += 1;
                }
                pos += 1 + next;
                continue;
            }
            (Language::Latex, '%') => {
                let end = rest.find('\n').unwrap_or(rest.len());
                // `%\todo{...}`: a note the author hid from the PDF, still a note.
                let body = rest[1..end].trim_start_matches(['%', ' ', '\t']);
                if body.starts_with("\\todo")
                    && let Some((_, author, text)) = todo_at(body, 0)
                    && !text.is_empty()
                {
                    out.push(Marker { line, kind: "todonote (commented out)".to_string(), author, text });
                    pos += end;
                    continue;
                }
                push(&mut out, line, &rest[1..end]);
                pos += end;
                continue;
            }
            (Language::Typst, '\\') => {
                if rest[1..].starts_with('\n') {
                    line += 1;
                }
                pos += 1 + rest[1..].chars().next().map_or(0, char::len_utf8);
                continue;
            }
            (Language::Typst, '/') if rest.starts_with("//") && (pos == 0 || bytes[pos - 1] != b':') => {
                let end = rest.find('\n').unwrap_or(rest.len());
                push(&mut out, line, &rest[2..end]);
                pos += end;
                continue;
            }
            (Language::Typst, '/') if rest.starts_with("/*") => {
                let end = rest.find("*/").map_or(rest.len(), |end| end + 2);
                push(&mut out, line, rest[2..end.saturating_sub(2).max(2)].trim());
                line += rest[..end].matches('\n').count();
                pos += end;
                continue;
            }
            (Language::Markdown, '<') if rest.starts_with("<!--") => {
                let end = rest.find("-->").map_or(rest.len(), |end| end + 3);
                push(&mut out, line, rest[4..end.saturating_sub(3).max(4)].trim());
                line += rest[..end].matches('\n').count();
                pos += end;
                continue;
            }
            _ => {}
        }
        pos += step;
    }
    out
}

/// FNV-1a, so that an id is the same on every run and every machine.
fn fnv(parts: &[&str]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for part in parts {
        for byte in part.bytes().chain(std::iter::once(0)) {
            hash = (hash ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3);
        }
    }
    hash
}

/// Days since 1970-01-01 as `YYYY-MM-DD`.
fn date(seconds: u64) -> String {
    let days = (seconds / 86_400) as i64 + 719_468;
    let era = days.div_euclid(146_097);
    let day_of_era = days.rem_euclid(146_097);
    let year_of_era = (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_part = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_part + 2) / 5 + 1;
    let month = if month_part < 10 { month_part + 3 } else { month_part - 9 };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

/// The line (from 1) a byte offset is on.
fn line_at(text: &str, offset: usize) -> usize {
    let mut end = offset.min(text.len());
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end].matches('\n').count() + 1
}

/// One piece of feedback, whatever its source.
struct Item {
    id: String,
    kind: String,
    /// `name (role, date)` or `-`.
    author: String,
    file: String,
    first: usize,
    last: usize,
    text: String,
    /// The text it is about, short.
    quote: String,
    open: bool,
    /// For a reply: the comment it answers.
    parent: Option<String>,
    review: bool,
}

impl Item {
    fn address(&self) -> String {
        if self.first == self.last { format!("lines:{}:{}", self.file, self.first) } else { format!("lines:{}:{}-{}", self.file, self.first, self.last) }
    }

    fn line(&self, limit: usize) -> String {
        let quote = if self.quote.is_empty() { String::new() } else { format!(" [on: \"{}\"]", self.quote) };
        format!("{} | {} | {} | {} | {}{quote}", self.id, self.kind, self.author, self.address(), super::agent_context::cut(&self.text, limit))
    }
}

impl Workspace {
    /// Everything the project holds as feedback, and what was read for it.
    fn review_items(&self, cx: &Context<Self>) -> (Vec<Item>, Vec<String>) {
        let mut items = Vec::new();
        let mut sources = Vec::new();
        let root = self.root.clone().unwrap_or_default();
        match self.review_snapshot(cx) {
            Some(snapshot) => {
                sources.push(format!("review state: {}, {} comments, {} suggestions", snapshot.source, snapshot.comments.len(), snapshot.suggestions.len()));
                self.review_state_items(&snapshot, &root, cx, &mut items);
            }
            None => sources.push("review state: none (no session, no .editor/review.ydoc)".to_string()),
        }
        let mut files = 0;
        let mut found = 0;
        let mut seen: HashMap<u64, usize> = HashMap::new();
        for path in self.agent_files(cx) {
            let Ok(source) = self.agent_text(&path, cx) else {
                continue;
            };
            files += 1;
            let file = self.relative_to_project(&path);
            for marker in markers(Language::from_path(&path), &source) {
                let base = fnv(&[&file, &marker.kind, &marker.text]);
                let count = seen.entry(base).or_insert(0);
                *count += 1;
                found += 1;
                items.push(Item {
                    id: format!("m-{:08x}{}", base as u32, if *count > 1 { format!("-{count}") } else { String::new() }),
                    kind: marker.kind,
                    author: marker.author.unwrap_or_else(|| "-".to_string()),
                    file: file.clone(),
                    first: marker.line,
                    last: marker.line,
                    text: marker.text,
                    quote: String::new(),
                    open: true,
                    parent: None,
                    review: false,
                });
            }
        }
        sources.push(format!("text markers: {found} in {files} files (\\todo, % TODO/NOTE/REVIEWER/PROF, // and <!-- --> alike)"));
        (items, sources)
    }

    fn review_state_items(&self, snapshot: &ReviewSnapshot, root: &Path, cx: &Context<Self>, items: &mut Vec<Item>) {
        let role_of = |name: &str| snapshot.roles.iter().find(|(known, _)| known == name).map_or("role unknown", |(_, role)| *role);
        let mut cache: HashMap<String, Option<String>> = HashMap::new();
        let mut text_of = |path: &str| -> Option<String> {
            cache
                .entry(path.to_string())
                .or_insert_with(|| match &snapshot.texts {
                    Some(texts) => texts.get(path).cloned(),
                    None => self.agent_text(&root.join(path), cx).ok(),
                })
                .clone()
        };
        let mut place = |path: &str, range: &std::ops::Range<usize>| -> (usize, usize, String) {
            match text_of(path) {
                Some(text) => {
                    let quote = text.get(range.clone()).map(|slice| super::agent_context::cut(&squeeze(slice), 60)).unwrap_or_default();
                    (line_at(&text, range.start), line_at(&text, range.end.saturating_sub(usize::from(range.end > range.start))), quote)
                }
                None => (1, 1, String::new()),
            }
        };
        let resolved: HashMap<&str, bool> = snapshot.comments.iter().map(|comment| (comment.id.as_str(), comment.resolved)).collect();
        for comment in &snapshot.comments {
            let (first, last, quote) = place(&comment.path, &comment.range);
            let parent_resolved = comment.parent.as_deref().and_then(|parent| resolved.get(parent)).copied().unwrap_or(false);
            items.push(Item {
                id: comment.id.clone(),
                kind: if comment.parent.is_some() { "reply" } else { "comment" }.to_string(),
                author: format!("{} ({}, {})", comment.author, role_of(&comment.author), date(comment.created)),
                file: comment.path.clone(),
                first,
                last,
                text: squeeze(&comment.text),
                quote: if comment.parent.is_some() { String::new() } else { quote },
                open: !(comment.resolved || parent_resolved),
                parent: comment.parent.clone(),
                review: true,
            });
        }
        for suggestion in &snapshot.suggestions {
            let (first, last, quote) = place(&suggestion.path, &suggestion.range);
            let (kind, text) = match &suggestion.kind {
                collab::SuggestionKind::Inserted => ("suggest-insert", format!("insert: {quote}")),
                collab::SuggestionKind::Deleted(removed) => ("suggest-delete", format!("delete: {}", super::agent_context::cut(&squeeze(&removed), 100))),
            };
            items.push(Item {
                id: suggestion.id.clone(),
                kind: kind.to_string(),
                author: format!("{} ({}, {})", suggestion.author, role_of(&suggestion.author), date(suggestion.created)),
                file: suggestion.path.clone(),
                first,
                last,
                text,
                quote: String::new(),
                open: true,
                parent: None,
                review: true,
            });
        }
    }

    /// `review` (a list) or `review_context` (one item with its text).
    pub(super) fn agent_review(&self, command: &Value, context: bool, cx: &mut Context<Self>) -> Result<Value, String> {
        self.root.as_ref().ok_or("No project is open.")?;
        let (items, sources) = self.review_items(cx);
        if context {
            return self.review_context(command, &items, cx);
        }
        let all = command.get("status").and_then(Value::as_str) == Some("all");
        if let Some(other) = command.get("status").and_then(Value::as_str).filter(|status| !matches!(*status, "open" | "all")) {
            return Err(format!("`status` is open or all, not {other}."));
        }
        let limit = command.get("limit").and_then(Value::as_u64).map_or(LIST_LIMIT, |limit| (limit as usize).clamp(1, LIST_LIMIT_MAX));
        let open = items.iter().filter(|item| item.open).count();
        let shown: Vec<&Item> = items.iter().filter(|item| all || item.open).collect();
        let mut out = String::new();
        for item in shown.iter().take(limit) {
            out.push_str(&item.line(LINE_TEXT));
            out.push('\n');
        }
        if shown.len() > limit {
            out.push_str(&format!("[{} more not shown; raise `limit` (max {LIST_LIMIT_MAX})]\n", shown.len() - limit));
        }
        out.push_str(&format!("{} open of {} in all; shown {} ({}). Read: {}.", open, items.len(), shown.len().min(limit), if all { "all" } else { "open only" }, sources.join("; ")));
        // The agent's own suggestions that wait for the person: until they
        // decide, patch_unit refuses that file.
        let root = self.root.clone().unwrap_or_default();
        for (path, waiting, blocks) in self.open_suggestions() {
            let file = path.strip_prefix(&root).unwrap_or(&path).to_string_lossy().into_owned();
            out.push_str(&format!("\nyour suggestion in {file}: {waiting} of {blocks} blocks wait for the person's decision; patch_unit refuses this file until then"));
        }
        Ok(json!({ "text": out }))
    }

    fn review_context(&self, command: &Value, items: &[Item], cx: &Context<Self>) -> Result<Value, String> {
        let id = command.get("id").and_then(Value::as_str).ok_or("`id` is missing")?.trim();
        let item = items.iter().find(|item| item.id == id).ok_or_else(|| format!("No feedback with the id {id}. `review_list` lists them."))?;
        let mut out = format!("{}\n", item.line(2_000));
        if item.review {
            // The thread: what it answers, what answers it.
            for other in items.iter().filter(|other| other.review && (item.parent.as_deref() == Some(other.id.as_str()) || other.parent.as_deref() == Some(id) || (item.parent.is_some() && other.parent == item.parent && other.id != id))) {
                out.push_str(&format!("thread: {}\n", other.line(2_000)));
            }
            if !item.open {
                out.push_str("status: resolved\n");
            }
            out.push_str("answer it with a suggestion: patch_unit with `answers` set to this id; never resolve it yourself\n");
        }
        let path = self.agent_path(&item.file).map_err(|_| format!("{} is not a file the agent may read.", item.file))?;
        let source = self.agent_text(&path, cx)?;
        let lines: Vec<&str> = source.lines().collect();
        let (first, last) = (item.first.clamp(1, lines.len().max(1)), item.last.clamp(1, lines.len().max(1)));
        let section = self.agent_sections(&path, &source, cx).iter().cloned().filter(|section| section.start < first && first <= section.end).max_by_key(|section| section.start);
        let (from, to, address) = match section {
            Some(section) => {
                let body: usize = lines.get(section.start..section.end.min(lines.len())).unwrap_or(&[]).iter().map(|line| line.len() + 1).sum();
                if body <= CONTEXT_CHARS {
                    (section.start + 1, section.end, format!("sec:{}#{}", item.file, section.title))
                } else {
                    // A long section: the lines around the item, inside it.
                    (first.saturating_sub(12).max(section.start + 1), (last + 12).min(section.end), format!("sec:{}#{} (long; around the item)", item.file, section.title))
                }
            }
            None => (first.saturating_sub(10).max(1), (last + 10).min(lines.len()), format!("file:{} (no section)", item.file)),
        };
        let body = lines.get(from.saturating_sub(1)..to.min(lines.len())).unwrap_or(&[]).join("\n");
        out.push_str(&format!("text {address} L{from}-{to}, the item at L{first}-{last}:\n{}", within(&body, CONTEXT_CHARS, "read lines: for the rest")));
        Ok(json!({ "text": out }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(language: Language, source: &str) -> Vec<(usize, String, Option<String>, String)> {
        markers(language, source).into_iter().map(|marker| (marker.line, marker.kind, marker.author, marker.text)).collect()
    }

    #[test]
    fn latex_todo_notes_with_options_and_nested_braces() {
        let source = "Text.\\todo[inline]{Cite \\textbf{Meyer} {here}} more\n\\todo{A}\\todo[author=Prof]{B}\n";
        assert_eq!(
            found(Language::Latex, source),
            [
                (1, "todonote".to_string(), None, "Cite \\textbf{Meyer} {here}".to_string()),
                (2, "todonote".to_string(), None, "A".to_string()),
                (2, "todonote".to_string(), Some("Prof".to_string()), "B".to_string()),
            ]
        );
    }

    #[test]
    fn a_todo_over_lines_counts_the_lines_after_it() {
        let source = "\\todo{one\ntwo}\n% TODO: later\n";
        assert_eq!(found(Language::Latex, source), [(1, "todonote".into(), None, "one two".into()), (3, "todo".into(), None, "later".into())]);
    }

    #[test]
    fn a_commented_out_todo_is_still_a_note() {
        let found = markers(Language::Latex, "Text\n%\\todo{Zeitform checken!}\n% \\todo[inline]{Quelle?}\n");
        assert_eq!(found.iter().map(|marker| (marker.line, marker.kind.as_str(), marker.text.as_str())).collect::<Vec<_>>(), [(2, "todonote (commented out)", "Zeitform checken!"), (3, "todonote (commented out)", "Quelle?")]);
    }

    #[test]
    fn latex_comment_tags() {
        let source = "% TODO fix\n% REVIEWER: unclear claim\n%% PROF(Meyer): add a source\n% Reviewer 2: too long\n% note that this is prose\n% REVIEWER 2: say why\n100\\% sure % NOTE: trailing\n";
        let list = found(Language::Latex, source);
        assert_eq!(list[0], (1, "todo".into(), None, "fix".into()));
        assert_eq!(list[1], (2, "reviewer".into(), None, "unclear claim".into()));
        assert_eq!(list[2], (3, "prof".into(), Some("Meyer".into()), "add a source".into()));
        assert_eq!(list[3], (6, "reviewer".into(), Some("Reviewer 2".into()), "say why".into()));
        assert_eq!(list[4], (7, "note".into(), None, "trailing".into()));
        assert_eq!(list.len(), 5);
    }

    #[test]
    fn a_todo_inside_a_comment_is_not_a_second_marker() {
        assert_eq!(found(Language::Latex, "% TODO: use \\todo{x} here\n").len(), 1);
        assert!(found(Language::Latex, "\\verb|a| and 50\\% \\todo\n").is_empty());
    }

    #[test]
    fn typst_comments() {
        let source = "see https://x.org/TODO\n// TODO: fix the figure\n#let a = 1 // NOTE(anna): why\n/* REVIEWER: wrong\nsecond */\n// plain remark\n";
        assert_eq!(
            found(Language::Typst, source),
            [(2, "todo".into(), None, "fix the figure".into()), (3, "note".into(), Some("anna".into()), "why".into()), (4, "reviewer".into(), None, "wrong second".into())]
        );
    }

    #[test]
    fn markdown_comments() {
        let source = "# A\n<!-- TODO: add data -->\ntext <!-- just a note for me -->\n<!--\nPROF @lee: rephrase\n-->\nafter\n";
        assert_eq!(found(Language::Markdown, source), [(2, "todo".into(), None, "add data".into()), (4, "prof".into(), Some("lee".into()), "rephrase".into())]);
        assert!(found(Language::Plain, "% TODO: x").is_empty());
    }

    #[test]
    fn non_ascii_text_does_not_trip_the_scan() {
        let source = "Größe \\\"{u}ber % TODO: Prüfen\n\\todo{Änderung}\n";
        assert_eq!(found(Language::Latex, source), [(1, "todo".into(), None, "Prüfen".into()), (2, "todonote".into(), None, "Änderung".into())]);
    }

    #[test]
    fn ids_and_dates_are_stable() {
        assert_eq!(fnv(&["a.tex", "todo", "x"]), fnv(&["a.tex", "todo", "x"]));
        assert_ne!(fnv(&["a", "bc"]), fnv(&["ab", "c"]));
        assert_eq!(date(0), "1970-01-01");
        assert_eq!(date(1_700_000_000), "2023-11-14");
        assert_eq!(line_at("a\nb\nc", 2), 2);
        assert_eq!(line_at("ä\nb", 1), 1);
    }
}
