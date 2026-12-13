//! What an agent reads of the project, in as few words as can say it: the
//! map, one unit (a section, some lines, a source), a search of the
//! bibliography and the build's errors. Every answer is plain text, so the
//! agent spends no tokens on JSON, and every unit has an address (`sec:`,
//! `lines:`, `bib:`, `file:`) that a later edit can use, so it need not read
//! a file whole to find a place in it.
//!
//! Open documents count with their unsaved text. Nothing here runs unless
//! the agent asks.

use std::{
    collections::HashSet,
    path::{Component, Path, PathBuf},
};

use build::{Severity, find_main};
use editor_core::{HeadingKind, Language, outline_of};
use gpui::App;
use serde_json::{Value, json};

use super::Workspace;
use crate::{file_tree, outline};

/// What `read` returns at most, unless the agent asks for more.
const READ_CHARS: usize = 12_000;
const CITE_LIMIT: usize = 8;
const CITE_LIMIT_MAX: usize = 50;

fn is_source(path: &Path) -> bool {
    path.extension().and_then(|extension| extension.to_str()).is_some_and(|extension| matches!(extension, "tex" | "latex" | "typ" | "md" | "markdown"))
}

fn text(body: String) -> Result<Value, String> {
    Ok(json!({ "text": body }))
}

/// A section of a file: the heading's line to the line before the next
/// heading of the same or a higher rank, both from 0, `end` not included.
struct Section {
    title: String,
    level: usize,
    start: usize,
    end: usize,
}

fn sections(path: &Path, source: &str) -> Vec<Section> {
    let language = Language::from_path(path);
    let (headings, _) = outline_of(language, source);
    let lines = source.lines().count();
    let items: Vec<_> = outline::outline(&headings, language).into_iter().filter(|item| item.kind == HeadingKind::Section).collect();
    items
        .iter()
        .enumerate()
        .map(|(position, item)| {
            let end = items[position + 1..].iter().find(|next| next.level <= item.level).map_or(lines, |next| next.line);
            Section { title: item.title.clone(), level: item.level, start: item.line, end: end.max(item.line + 1).min(lines.max(item.line + 1)) }
        })
        .collect()
}

/// The first `limit` characters, cut at a line, and what was left out.
fn within(body: &str, limit: usize, hint: &str) -> String {
    let total = body.chars().count();
    if total <= limit {
        return body.to_string();
    }
    let cut: String = body.chars().take(limit).collect();
    let cut = cut.rfind('\n').map_or(cut.as_str(), |at| &cut[..at]);
    format!("{cut}\n[cut at {} of {total} chars; {hint}]", cut.chars().count())
}

impl Workspace {
    /// The text of a file as the editor has it, unsaved changes included.
    fn agent_text(&self, path: &Path, cx: &App) -> Option<String> {
        match self.document_at(path, cx) {
            Some(index) => Some(self.documents[index].view.read(cx).state.buffer().to_string()),
            None => std::fs::read_to_string(path).ok(),
        }
    }

    /// A path of the project, as the map writes it. Nothing outside the
    /// project is reachable.
    fn agent_path(&self, name: &str) -> Result<PathBuf, String> {
        let root = self.root.clone().ok_or("No project is open.")?;
        let name = name.trim();
        let path = if Path::new(name).is_absolute() { PathBuf::from(name) } else { root.join(name) };
        if path.components().any(|part| part == Component::ParentDir) || !path.starts_with(&root) {
            return Err(format!("{name} is not in the project."));
        }
        Ok(path)
    }

    /// The project's text files, the main file first.
    fn agent_files(&self, cx: &App) -> Vec<PathBuf> {
        let Some(root) = self.root.clone() else {
            return Vec::new();
        };
        let active = self.active_view().and_then(|view| view.read(cx).path.clone());
        let main = find_main(&root, &self.config, active.as_deref());
        let mut files: Vec<PathBuf> = file_tree::scan(&root, &HashSet::new()).into_iter().filter(|entry| !entry.is_dir && is_source(&entry.path)).map(|entry| entry.path).collect();
        files.sort_by_key(|path| (Some(path) != main.as_ref(), path.clone()));
        files
    }

    /// The whole project in a screenful: where the text is and what is
    /// wrong with it. Sections are `L<line> <level> <title>`; the address of
    /// one is `sec:<file>#<title>`.
    pub(super) fn agent_map(&self, command: &Value, cx: &App) -> Result<Value, String> {
        let root = self.root.clone().ok_or("No project is open.")?;
        let files = command.get("detail").and_then(Value::as_str) == Some("files");
        let mut out = String::new();
        let mut bibs = Vec::new();
        for path in self.agent_files(cx) {
            let relative = path.strip_prefix(&root).unwrap_or(&path).to_string_lossy().into_owned();
            let Some(source) = self.agent_text(&path, cx) else {
                continue;
            };
            let words = source.split_whitespace().count();
            out.push_str(&format!("{relative} {}L {words}w\n", source.lines().count()));
            if files {
                continue;
            }
            let language = Language::from_path(&path);
            let (headings, _) = outline_of(language, &source);
            for item in outline::outline(&headings, language) {
                let (tag, level) = match item.kind {
                    HeadingKind::Section => ("", item.level.to_string()),
                    HeadingKind::Figure => ("fig", String::new()),
                    HeadingKind::Table => ("tab", String::new()),
                    HeadingKind::References => ("refs", String::new()),
                    HeadingKind::Slide => ("slide", String::new()),
                };
                out.push_str(&format!("  L{} {tag}{level} {}\n", item.line + 1, item.title));
            }
        }
        for entry in file_tree::scan(&root, &HashSet::new()).into_iter().filter(|entry| !entry.is_dir && entry.path.extension().is_some_and(|extension| extension == "bib")) {
            let relative = entry.path.strip_prefix(&root).unwrap_or(&entry.path).to_string_lossy().into_owned();
            let entries = self.citations.entries.iter().filter(|candidate| *candidate.path == entry.path).count();
            bibs.push(format!("{relative} {entries} entries"));
        }
        if !bibs.is_empty() {
            out.push_str(&format!("bib: {}\n", bibs.join(", ")));
        }
        let errors = self.diagnostics.iter().filter(|diagnostic| diagnostic.severity == Severity::Error).count();
        out.push_str(&format!("build: {errors} errors, {} warnings{}\n", self.diagnostics.len() - errors, if self.building { ", building" } else { "" }));
        text(out)
    }

    /// One unit by its address: `sec:<file>#<title>` (or `sec:<title>`),
    /// `lines:<file>:<from>-<to>`, `bib:<key>`, `file:<path>` or `preamble`.
    pub(super) fn agent_read(&self, command: &Value, cx: &App) -> Result<Value, String> {
        let target = command.get("target").and_then(Value::as_str).ok_or("`target` is missing")?.trim();
        let limit = command.get("max_chars").and_then(Value::as_u64).map_or(READ_CHARS, |chars| (chars as usize).clamp(200, 200_000));
        if target == "preamble" {
            let root = self.root.clone().ok_or("No project is open.")?;
            let main = self.agent_files(cx).into_iter().next().ok_or("The project has no text file.")?;
            let source = self.agent_text(&main, cx).ok_or("Cannot read the main file.")?;
            let end = source.find("\\begin{document}").map_or(source.len(), |at| source[..at].matches('\n').count().min(usize::MAX) + 1);
            let body: String = source.lines().take(end).collect::<Vec<_>>().join("\n");
            let relative = main.strip_prefix(&root).unwrap_or(&main).to_string_lossy().into_owned();
            return text(format!("preamble {relative} L1-{end}\n{}", within(&body, limit, "ask for lines:")));
        }
        let (kind, rest) = target.split_once(':').ok_or("`target` is `sec:<file>#<title>`, `lines:<file>:<from>-<to>`, `bib:<key>`, `file:<path>` or `preamble`.")?;
        match kind {
            "bib" => {
                let wanted = rest.trim();
                let entry = self.citations.entries.iter().find(|entry| entry.key == wanted).ok_or_else(|| format!("No source with the key {wanted}. `cite` finds real keys."))?;
                let mut out = format!("bib:{} @{} {}\n", entry.key, entry.kind, self.relative_to_project(&entry.path));
                for (name, value) in &entry.fields {
                    out.push_str(&format!("{name} = {}\n", value.trim()));
                }
                text(within(&out, limit, "fields cut"))
            }
            "file" => {
                let path = self.agent_path(rest)?;
                let source = self.agent_text(&path, cx).ok_or_else(|| format!("Cannot read {rest}."))?;
                text(format!("file:{rest} {}L\n{}", source.lines().count(), within(&source, limit, "read lines:<file>:<from>-<to> for the rest")))
            }
            "lines" => {
                let (file, range) = rest.rsplit_once(':').ok_or("`lines:<file>:<from>-<to>`")?;
                let (from, to) = range.split_once('-').map_or((range, range), |parts| parts);
                let (from, to): (usize, usize) = (from.trim().parse().map_err(|_| "from is a line number")?, to.trim().parse().map_err(|_| "to is a line number")?);
                if from == 0 || to < from {
                    return Err("Lines start at 1 and `to` is not before `from`.".to_string());
                }
                let path = self.agent_path(file)?;
                let source = self.agent_text(&path, cx).ok_or_else(|| format!("Cannot read {file}."))?;
                let body: String = source.lines().skip(from - 1).take(to - from + 1).collect::<Vec<_>>().join("\n");
                text(format!("lines:{file}:{from}-{to}\n{}", within(&body, limit, "ask for fewer lines")))
            }
            "sec" => {
                let (file, title) = match rest.split_once('#') {
                    Some((file, title)) => (Some(file), title.trim()),
                    None => (None, rest.trim()),
                };
                let paths = match file {
                    Some(file) => vec![self.agent_path(file)?],
                    None => self.agent_files(cx),
                };
                let wanted = title.to_lowercase();
                let mut found: Vec<(PathBuf, String, Section)> = Vec::new();
                for path in paths {
                    let Some(source) = self.agent_text(&path, cx) else {
                        continue;
                    };
                    for section in sections(&path, &source) {
                        if section.title.to_lowercase() == wanted {
                            found.insert(0, (path.clone(), source.clone(), section));
                        } else if section.title.to_lowercase().contains(&wanted) {
                            found.push((path.clone(), source.clone(), section));
                        }
                    }
                }
                let exact = found.first().is_some_and(|(_, _, section)| section.title.to_lowercase() == wanted);
                let Some((path, source, section)) = found.first() else {
                    return Err(format!("No section {title}. `map` lists them."));
                };
                if !exact && found.len() > 1 {
                    let names: Vec<String> = found.iter().take(8).map(|(path, _, section)| format!("sec:{}#{}", self.relative_to_project(path), section.title)).collect();
                    return Err(format!("{title} is ambiguous: {}", names.join(" | ")));
                }
                let body: String = source.lines().skip(section.start).take(section.end - section.start).collect::<Vec<_>>().join("\n");
                let relative = self.relative_to_project(path);
                text(format!("sec:{relative}#{} L{}-{} level {}\n{}", section.title, section.start + 1, section.end, section.level, within(&body, limit, "read lines: for the rest")))
            }
            other => Err(format!("Unknown address kind `{other}`; known: sec, lines, bib, file, preamble.")),
        }
    }

    /// Sources of the bibliography that match, as `key | authors (year) | title`.
    /// Only these keys exist; a key that is not here must not be cited.
    pub(super) fn agent_cite(&self, command: &Value) -> Result<Value, String> {
        if !self.citations_ready {
            return Err("The bibliography is still being read. Try again in a moment.".to_string());
        }
        let query = command.get("query").and_then(Value::as_str).unwrap_or("");
        let limit = command.get("limit").and_then(Value::as_u64).map_or(CITE_LIMIT, |limit| (limit as usize).clamp(1, CITE_LIMIT_MAX));
        let hits = self.citations.search(query, limit);
        if hits.is_empty() {
            return text(format!("none for `{query}`. The project has {} sources.", self.citations.entries.len()));
        }
        text(hits.iter().map(|entry| format!("{} | {} ({}) | {}", entry.key, entry.authors, entry.year, entry.title)).collect::<Vec<_>>().join("\n"))
    }

    /// The last build's errors and warnings, one line each, no log.
    pub(super) fn agent_diagnostics(&self) -> Value {
        if self.diagnostics.is_empty() {
            return json!({ "text": if self.building { "building" } else { "OK, no errors or warnings" } });
        }
        let mut out = String::new();
        for diagnostic in &self.diagnostics {
            let place = match (&diagnostic.file, diagnostic.line) {
                (Some(file), Some(line)) => format!("{}:{line}", self.relative_to_project(file)),
                (Some(file), None) => self.relative_to_project(file),
                _ => "-".to_string(),
            };
            let kind = if diagnostic.severity == Severity::Error { "ERR" } else { "WARN" };
            out.push_str(&format!("{kind} {place} {}\n", diagnostic.message.lines().next().unwrap_or("")));
        }
        json!({ "text": out })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_section_ends_where_one_of_its_rank_or_higher_begins() {
        let source = "\\section{A}\ntext\n\\subsection{B}\nmore\n\\section{C}\nend\n";
        let found = sections(Path::new("a.tex"), source);
        assert_eq!(found.iter().map(|section| (section.title.as_str(), section.start, section.end)).collect::<Vec<_>>(), [("A", 0, 4), ("B", 2, 4), ("C", 4, 6)]);
    }

    #[test]
    fn a_long_unit_is_cut_at_a_line_and_says_so() {
        let body = "one\ntwo\nthree\n";
        assert_eq!(within(body, 100, "x"), body);
        assert_eq!(within(body, 9, "ask"), "one\ntwo\n[cut at 7 of 14 chars; ask]");
    }

    #[test]
    fn nothing_outside_the_project_is_reachable() {
        assert!(is_source(Path::new("a/b.tex")) && !is_source(Path::new("a/b.pdf")));
    }
}
