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
    cell::RefCell,
    collections::{HashMap, HashSet},
    path::{Component, Path, PathBuf},
    sync::Arc,
};

use build::{Severity, find_main};
use editor_core::{Heading, HeadingKind, Language, outline_of};
use gpui::App;
use serde_json::{Value, json};

use super::{
    Workspace, agent_log,
    agent_context::{self, Unit},
};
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
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Section {
    pub(super) title: String,
    pub(super) level: usize,
    pub(super) start: usize,
    pub(super) end: usize,
}

/// The sections of a file as last found, with the fingerprint of its text.
pub(super) type SectionsEntry = ((usize, u64), Arc<[Section]>);

/// A cheap stand-in for a text: its length and a hash of its bytes.
fn fingerprint(source: &str) -> (usize, u64) {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    source.hash(&mut hasher);
    (source.len(), hasher.finish())
}

#[cfg(test)]
pub(super) fn sections(path: &Path, source: &str) -> Vec<Section> {
    let language = Language::from_path(path);
    let (headings, _) = outline_of(language, source);
    sections_from(&headings, language, source.lines().count())
}

/// The sections of `source` from `cache`, else from `parsed` (the
/// headings of an up-to-date parse of it) or a parse of its own, kept.
fn cached_sections(cache: &RefCell<HashMap<PathBuf, SectionsEntry>>, path: &Path, source: &str, parsed: Option<&[Heading]>) -> Arc<[Section]> {
    let print = fingerprint(source);
    if let Some((seen, found)) = cache.borrow().get(path)
        && *seen == print
    {
        return found.clone();
    }
    let language = Language::from_path(path);
    let lines = source.lines().count();
    let found: Arc<[Section]> = match parsed {
        Some(headings) => sections_from(headings, language, lines).into(),
        None => sections_from(&outline_of(language, source).0, language, lines).into(),
    };
    cache.borrow_mut().insert(path.to_path_buf(), (print, found.clone()));
    found
}

/// The sections that `headings`, parsed from a text of `lines` lines, make.
fn sections_from(headings: &[Heading], language: Language, lines: usize) -> Vec<Section> {
    let items: Vec<_> = outline::outline(headings, language).into_iter().filter(|item| item.kind == HeadingKind::Section).collect();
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
pub(super) fn within(body: &str, limit: usize, hint: &str) -> String {
    let total = body.chars().count();
    if total <= limit {
        return body.to_string();
    }
    let cut: String = body.chars().take(limit).collect();
    let cut = cut.rfind('\n').map_or(cut.as_str(), |at| &cut[..at]);
    format!("{cut}\n[cut at {} of {total} chars; {hint}]", cut.chars().count())
}

/// What braces, environments and `$` of a piece of text leave open.
#[derive(Debug, Default, PartialEq, Eq)]
struct Balance {
    braces: i64,
    brackets: i64,
    envs: i64,
    dollars: bool,
}

fn balance(language: Language, text: &str) -> Balance {
    let mut out = Balance::default();
    let latex = language == Language::Latex;
    let mut chars = text.char_indices().peekable();
    while let Some((at, ch)) = chars.next() {
        match ch {
            '\\' => {
                if latex && text[at..].starts_with("\\begin{") {
                    out.envs += 1;
                } else if latex && text[at..].starts_with("\\end{") {
                    out.envs -= 1;
                }
                chars.next();
            }
            '%' if latex => {
                while chars.next_if(|(_, next)| *next != '\n').is_some() {}
            }
            '/' if !latex && text[at..].starts_with("//") => {
                while chars.next_if(|(_, next)| *next != '\n').is_some() {}
            }
            '{' => out.braces += 1,
            '}' => out.braces -= 1,
            '[' if !latex => out.brackets += 1,
            ']' if !latex => out.brackets -= 1,
            '$' => out.dollars = !out.dollars,
            _ => {}
        }
    }
    out
}

/// The most of a file the agent bridge reads.
const FILE_CAP: u64 = 8 * 1024 * 1024;

/// A file read whole, but never more than `FILE_CAP` bytes, and only text.
fn read_capped(path: &Path) -> Result<String, String> {
    use std::io::Read;
    let name = path.file_name().map_or_else(String::new, |name| name.to_string_lossy().into_owned());
    let file = std::fs::File::open(path).map_err(|_| format!("Cannot read {name}."))?;
    let meta = file.metadata().map_err(|_| format!("Cannot read {name}."))?;
    if !meta.is_file() {
        return Err(format!("{name} is not a regular file."));
    }
    let too_big = || format!("{name} is larger than {} MiB; the agent does not read it.", FILE_CAP / 1024 / 1024);
    if meta.len() > FILE_CAP {
        return Err(too_big());
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    file.take(FILE_CAP + 1).read_to_end(&mut bytes).map_err(|_| format!("Cannot read {name}."))?;
    if bytes.len() as u64 > FILE_CAP {
        return Err(too_big());
    }
    String::from_utf8(bytes).map_err(|_| format!("{name} is not text (not UTF-8)."))
}

/// The sections of one file as units that borrow the file's text.
fn units_of(relative: &str, source: Arc<str>, found: &[Section], units: &mut Vec<Unit>) {
    // Where each line starts, and the end of the text after the last.
    let mut starts: Vec<usize> = Vec::new();
    let mut at = 0;
    for line in source.split_inclusive('\n') {
        starts.push(at);
        at += line.len();
    }
    let count = starts.len();
    starts.push(source.len());
    for (position, section) in found.iter().enumerate() {
        let end = found.get(position + 1).map_or(count, |next| next.start).max(section.start + 1).min(count.max(section.start + 1));
        let from = starts.get(section.start).copied().unwrap_or(source.len());
        let to = starts.get(end).copied().unwrap_or(source.len()).max(from);
        let body = &source[from..to];
        let to = from + body.trim_end_matches(['\n', '\r']).len();
        units.push(Unit { address: format!("sec:{relative}#{}", section.title), first_line: section.start + 1, last_line: end, source: source.clone(), span: from..to });
    }
}

/// A change may not leave more or less open than what it replaces.
fn guard(language: Language, old: &str, new: &str) -> Result<(), String> {
    if !matches!(language, Language::Latex | Language::Typst) {
        return Ok(());
    }
    let (before, after) = (balance(language, old), balance(language, new));
    for (name, was, now) in [("{ and }", before.braces, after.braces), ("[ and ]", before.brackets, after.brackets), ("\\begin and \\end", before.envs, after.envs)] {
        if was != now {
            return Err(format!("{name} do not match in the new text (open {now}, the replaced text had {was}). Nothing changed."));
        }
    }
    if before.dollars != after.dollars {
        return Err("A $ is left open in the new text. Nothing changed.".to_string());
    }
    Ok(())
}

impl Workspace {
    /// The sections of `source`, the text of `path` as `agent_text` gave it.
    /// An open document whose parse is up to date lends its headings; any
    /// other text is parsed once and kept until it changes.
    pub(super) fn agent_sections(&self, path: &Path, source: &str, cx: &App) -> Arc<[Section]> {
        let language = Language::from_path(path);
        let parsed = self.document_at(path, cx).map(|index| &self.documents[index].view.read(cx).state).filter(|state| {
            let syntax = state.syntax();
            syntax.has_tree() && syntax.applied_version() == state.version() && state.language() == language && *state.buffer().rope() == source
        });
        cached_sections(&self.agent_sections, path, source, parsed.map(|state| state.syntax().headings()))
    }

    /// The text of a file as the editor has it, unsaved changes included.
    /// A file on disk over `FILE_CAP` bytes, or one that is not UTF-8 text,
    /// is refused with a reason.
    pub(super) fn agent_text(&self, path: &Path, cx: &App) -> Result<String, String> {
        match self.document_at(path, cx) {
            Some(index) => Ok(self.documents[index].view.read(cx).state.buffer().to_string()),
            None => read_capped(path),
        }
    }

    /// A path of the project, as the map writes it. Nothing outside the
    /// project is reachable.
    pub(super) fn agent_path(&self, name: &str) -> Result<PathBuf, String> {
        let root = self.root.clone().ok_or("No project is open.")?;
        let name = name.trim();
        let path = if Path::new(name).is_absolute() { PathBuf::from(name) } else { root.join(name) };
        let inside = path.strip_prefix(&root).map_err(|_| format!("{name} is not in the project."))?;
        // Hidden folders hold git's config, the editor's own state, build output.
        if inside.components().any(|part| matches!(part, Component::ParentDir) || matches!(part, Component::Normal(name) if name.to_string_lossy().starts_with('.'))) {
            return Err(format!("{name} is not a file the agent may reach."));
        }
        let text = path.extension().and_then(|extension| extension.to_str()).is_some_and(|extension| matches!(extension, "tex" | "latex" | "typ" | "md" | "markdown" | "bib" | "sty" | "cls" | "bst"));
        if !text {
            return Err(format!("{name} is not a text file of the project (tex, typ, md, bib, sty, cls)."));
        }
        // A link must not lead out of the project.
        let (real, real_root) = (path.canonicalize().map_err(|_| format!("{name} does not exist."))?, root.canonicalize().map_err(|error| error.to_string())?);
        if !real.starts_with(&real_root) {
            return Err(format!("{name} is not in the project."));
        }
        Ok(path)
    }

    /// The project's text files, the main file first.
    pub(super) fn agent_files(&self, cx: &App) -> Vec<PathBuf> {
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
            let Ok(source) = self.agent_text(&path, cx) else {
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
        if !files {
            out.push_str(&self.agent_source_lines(&root, cx));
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
            let source = self.agent_text(&main, cx)?;
            let end = source.find("\\begin{document}").map_or(source.len(), |at| source[..at].matches('\n').count().min(usize::MAX) + 1);
            let body: String = source.lines().take(end).collect::<Vec<_>>().join("\n");
            let relative = main.strip_prefix(&root).unwrap_or(&main).to_string_lossy().into_owned();
            return text(format!("preamble {relative} L1-{end}\n{}", within(&body, limit, "ask for lines:")));
        }
        let (kind, rest) = target.split_once(':').ok_or("`target` is `sec:<file>#<title>`, `lines:<file>:<from>-<to>`, `bib:<key>`, `file:<path>` or `preamble`.")?;
        match kind {
            "bib" => {
                let wanted = rest.trim();
                let entry = self.citations.entries.iter().find(|entry| entry.key == wanted).ok_or_else(|| format!("No source with the key {wanted}. `cite_search` finds real keys."))?;
                let mut out = format!("bib:{} @{} {}\n", entry.key, entry.kind, self.relative_to_project(&entry.path));
                for (name, value) in &entry.fields {
                    out.push_str(&format!("{name} = {}\n", value.trim()));
                }
                text(within(&out, limit, "fields cut"))
            }
            "file" => {
                let path = self.agent_path(rest)?;
                let source = self.agent_text(&path, cx)?;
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
                let source = self.agent_text(&path, cx)?;
                let body: String = source.lines().skip(from - 1).take(to - from + 1).collect::<Vec<_>>().join("\n");
                text(format!("lines:{file}:{from}-{to}\n{}", within(&body, limit, "ask for fewer lines")))
            }
            "sec" => {
                let (path, source, section) = self.agent_section(rest, cx)?;
                let body: String = source.lines().skip(section.start).take(section.end - section.start).collect::<Vec<_>>().join("\n");
                let relative = self.relative_to_project(&path);
                text(format!("sec:{relative}#{} L{}-{} level {}\n{}", section.title, section.start + 1, section.end, section.level, within(&body, limit, "read lines: for the rest")))
            }
            other => Err(format!("Unknown address kind `{other}`; known: sec, lines, bib, file, preamble.")),
        }
    }

    /// The section `<file>#<title>` or `<title>` names: an exact title, else
    /// the only one that contains it.
    pub(super) fn agent_section(&self, rest: &str, cx: &App) -> Result<(PathBuf, String, Section), String> {
        let (file, title) = match rest.split_once('#') {
            Some((file, title)) => (Some(file), title.trim()),
            None => (None, rest.trim()),
        };
        let paths = match file {
            Some(file) => vec![self.agent_path(file)?],
            None => self.agent_files(cx),
        };
        let wanted = title.to_lowercase();
        let (mut exact, mut partial) = (Vec::new(), Vec::new());
        for path in paths {
            let Ok(source) = self.agent_text(&path, cx) else {
                continue;
            };
            for section in self.agent_sections(&path, &source, cx).iter().cloned() {
                let name = section.title.to_lowercase();
                if name == wanted {
                    exact.push((path.clone(), source.clone(), section));
                } else if name.contains(&wanted) {
                    partial.push((path.clone(), source.clone(), section));
                }
            }
        }
        let mut found = if exact.is_empty() { partial } else { exact };
        if found.len() > 1 {
            let names: Vec<String> = found.iter().take(8).map(|(path, _, section)| format!("sec:{}#{}", self.relative_to_project(path), section.title)).collect();
            return Err(format!("{title} is ambiguous: {}", names.join(" | ")));
        }
        found.pop().ok_or_else(|| format!("No section {title}. `workspace_map` lists them."))
    }

    /// Replaces, or adds before or after, one unit by its address
    /// (`sec:` or `lines:`). It is one step of undo and stays unsaved, so
    /// the person sees it and takes it back with Cmd+Z. Nothing lands that
    /// unbalances braces, environments or `$`, or cites a key the
    /// bibliography lacks.
    pub(super) fn agent_patch(&mut self, command: &Value, cx: &mut gpui::Context<Self>) -> Result<Value, String> {
        let target = command.get("target").and_then(Value::as_str).ok_or("`target` is missing")?.trim().to_string();
        let mode = command.get("mode").and_then(Value::as_str).unwrap_or("replace");
        let content = command.get("content").and_then(Value::as_str).ok_or("`content` is missing")?;
        let dry_run = command.get("dry_run").and_then(Value::as_bool).unwrap_or(false);
        let suggest = command.get("suggest").and_then(Value::as_bool).unwrap_or(false);
        let why = if dry_run { None } else { Some(agent_log::Why::from_command(command)?) };
        let (kind, rest) = target.split_once(':').ok_or("`target` is `sec:<file>#<title>` or `lines:<file>:<from>-<to>`.")?;
        let (path, source, first, end) = match kind {
            "sec" => {
                let (path, source, section) = self.agent_section(rest, cx)?;
                (path, source, section.start, section.end)
            }
            "lines" => {
                let (file, range) = rest.rsplit_once(':').ok_or("`lines:<file>:<from>-<to>`")?;
                let (from, to) = range.split_once('-').unwrap_or((range, range));
                let (from, to): (usize, usize) = (from.trim().parse().map_err(|_| "from is a line number")?, to.trim().parse().map_err(|_| "to is a line number")?);
                let path = self.agent_path(file)?;
                let source = self.agent_text(&path, cx)?;
                if from == 0 || to < from || to > source.lines().count() {
                    return Err(format!("{file} has {} lines; {from}-{to} is not among them.", source.lines().count()));
                }
                (path, source, from - 1, to)
            }
            other => return Err(format!("Cannot patch `{other}:`; use sec: or lines:.")),
        };
        let starts: Vec<usize> = std::iter::once(0).chain(source.match_indices('\n').map(|(at, _)| at + 1)).collect();
        let offset = |line: usize| starts.get(line).copied().unwrap_or(source.len());
        let (start, stop) = (offset(first), offset(end));
        let mut new = content.to_string();
        let (range, removed) = match mode {
            "replace" => {
                if !new.is_empty() && !new.ends_with('\n') && source[start..stop].ends_with('\n') {
                    new.push('\n');
                }
                (start..stop, &source[start..stop])
            }
            "append" | "insert_after" => {
                if !source[..stop].is_empty() && !source[..stop].ends_with('\n') {
                    new.insert(0, '\n');
                }
                if stop < source.len() && !new.ends_with('\n') {
                    new.push('\n');
                }
                (stop..stop, "")
            }
            "insert_before" => {
                if !new.ends_with('\n') {
                    new.push('\n');
                }
                (start..start, "")
            }
            other => return Err(format!("Unknown mode `{other}`; known: replace, append, insert_before, insert_after.")),
        };
        let language = Language::from_path(&path);
        guard(language, removed, &new)?;
        let hint = super::agent_ground::claims_hint(language, removed, &new);
        let warnings: Vec<&str> = hint.iter().map(String::as_str).collect();
        let scan = match language {
            Language::Latex => Some(citations::tex::scan(&new)),
            Language::Typst => Some(citations::typst::scan(&new)),
            _ => None,
        };
        if let Some(scan) = scan.filter(|scan| !scan.cites.is_empty()) {
            if self.citations_ready {
                let before: Vec<String> = match language {
                    Language::Latex => citations::tex::scan(removed).cites,
                    _ => citations::typst::scan(removed).cites,
                }
                .into_iter()
                .map(|key| key.name)
                .collect();
                let mut unknown: Vec<&str> = scan.cites.iter().map(|key| key.name.as_str()).filter(|name| *name != "*" && self.citations.entry(name).is_none() && !before.iter().any(|old| old == name)).collect();
                unknown.sort_unstable();
                unknown.dedup();
                if !unknown.is_empty() {
                    return Err(format!("Not in the bibliography: {}. Nothing changed. `cite_search` finds real keys; never invent one.", unknown.join(", ")));
                }
            } else {
                return Err("The bibliography is still being read, so the cite keys cannot be checked yet. Nothing changed. Try again in a moment.".to_string());
            }
        }
        if let Some(why) = &why {
            self.check_sources(&why.sources, cx)?;
        }
        let added = new.lines().count();
        let gone = removed.lines().count();
        let summary = format!("{mode} {target} L{}: -{gone} +{added} lines", first + 1);
        if dry_run {
            return text(format!("dry run, ok: {summary}{}", if warnings.is_empty() { String::new() } else { format!("\nnote: {}", warnings.join("; ")) }));
        }
        let index = match self.document_at(&path, cx) {
            Some(index) => index,
            None => {
                self.add_document(path.clone(), &source, cx);
                self.documents.len() - 1
            }
        };
        let view = self.documents[index].view.clone();
        if view.read(cx).state.is_read_only() {
            return Err("The file is read-only.".to_string());
        }
        if view.read(cx).state.buffer().to_string() != source {
            return Err("The file changed meanwhile. Read the unit again.".to_string());
        }
        let why = why.ok_or("internal: no reason")?;
        let root = self.root.clone().ok_or("No project is open.")?;
        let entry = agent_log::line(&agent_log::timestamp(std::time::SystemTime::now()), &target, mode, suggest, &why, gone, added, removed, &new);
        if suggest {
            let mut proposed = source.clone();
            proposed.replace_range(range, &new);
            let blocks = self.start_suggestion(path, source, &proposed, cx)?;
            if let Err(error) = agent_log::append(&root, &entry) {
                self.proposals.pop();
                cx.notify();
                return Err(error);
            }
            if let Some(review) = self.proposals.last_mut() {
                review.title = format!("Agent: {}", why.reason);
            }
            return text(format!("suggested: {summary}, {blocks} block(s) shown for review; the file is unchanged until the person accepts (y / Accept) or rejects (n / Reject) in the editor. Do not patch this file again until they decide{}", if warnings.is_empty() { String::new() } else { format!("\nnote: {}", warnings.join("; ")) }));
        }
        agent_log::append(&root, &entry)?;
        view.update(cx, |view, cx| view.edit_from_outside(range, &new, cx));
        self.set_status(format!("agent: {}", why.reason), cx);
        if self.active.is_none() {
            self.active = Some(index);
        }
        cx.notify();
        text(format!("done: {summary}, unsaved (Cmd+Z undoes){}", if warnings.is_empty() { String::new() } else { format!("\nnote: {}", warnings.join("; ")) }))
    }

    /// Every source an agent names for a change exists: a cite key in the
    /// bibliography, a section, a file and lines.
    fn check_sources(&self, sources: &[String], cx: &App) -> Result<(), String> {
        let mut missing = Vec::new();
        for source in sources {
            let found = match source.split_once(':') {
                Some(("sec", rest)) => self.agent_section(rest, cx).is_ok(),
                Some(("lines", rest)) => rest.rsplit_once(':').is_some_and(|(file, _)| self.agent_path(file).is_ok_and(|path| self.agent_text(&path, cx).is_ok())),
                _ => self.citations_ready && self.citations.entry(source).is_some(),
            };
            if !found {
                missing.push(source.as_str());
            }
        }
        if missing.is_empty() {
            return Ok(());
        }
        Err(format!("Sources not found: {}. Cite keys must be in the bibliography (`cite_search`), sections and lines must exist. Nothing changed.", missing.join(", ")))
    }

    /// The newest entries of the agent log, compact.
    pub(super) fn agent_log(&self, command: &Value) -> Result<Value, String> {
        let root = self.root.as_deref().ok_or("No project is open.")?;
        let limit = command.get("limit").and_then(Value::as_u64).map_or(10, |limit| (limit as usize).clamp(1, 200));
        text(agent_log::recent(root, limit, command.get("target").and_then(Value::as_str)))
    }

    /// Every section of the project with its own text (up to the next
    /// heading of any rank), in reading order.
    fn agent_units(&self, cx: &App) -> Vec<Unit> {
        let mut units = Vec::new();
        for path in self.agent_files(cx) {
            let Ok(source) = self.agent_text(&path, cx) else {
                continue;
            };
            let found = self.agent_sections(&path, &source, cx);
            units_of(&self.relative_to_project(&path), Arc::from(source), &found, &mut units);
        }
        units
    }

    /// The sections that speak of the words, best first, each with the line
    /// that matches: where to read, not what to read.
    pub(super) fn agent_find(&self, command: &Value, cx: &App) -> Result<Value, String> {
        let query = command.get("query").and_then(Value::as_str).ok_or("`query` is missing")?;
        let limit = command.get("limit").and_then(Value::as_u64).map_or(6, |limit| (limit as usize).clamp(1, 30));
        let units = self.agent_units(cx);
        let ranked = agent_context::rank(&units, query);
        if ranked.is_empty() {
            return text(format!("nothing in {} sections matches `{query}`", units.len()));
        }
        text(
            ranked
                .iter()
                .take(limit)
                .map(|(position, _)| {
                    let unit = &units[*position];
                    format!("{} L{}-{} | {}", unit.address, unit.first_line, unit.last_line, agent_context::snippet(unit, query, 140))
                })
                .collect::<Vec<_>>()
                .join("\n"),
        )
    }

    /// The context for a question in a budget: matching sections in full,
    /// every section as one line, and what did not fit, said.
    pub(super) fn agent_context(&self, command: &Value, cx: &App) -> Result<Value, String> {
        let query = command.get("query").and_then(Value::as_str).unwrap_or("");
        let budget = command.get("budget_chars").and_then(Value::as_u64).map_or(8_000, |budget| (budget as usize).clamp(1_000, 100_000));
        let units = self.agent_units(cx);
        if units.is_empty() {
            return Err("The project has no sections.".to_string());
        }
        text(agent_context::pack(&units, query, budget))
    }

    /// Whether what an agent is about to write is in the project: a quote in
    /// the text (or in one section), keys in the bibliography, labels.
    pub(super) fn agent_verify(&self, command: &Value, cx: &App) -> Result<Value, String> {
        let strings = |name: &str| -> Vec<String> { command.get(name).and_then(Value::as_array).map(|list| list.iter().filter_map(|item| item.as_str().map(str::to_string)).collect()).unwrap_or_default() };
        let (quotes, keys, labels) = (strings("quotes"), strings("keys"), strings("labels"));
        if quotes.is_empty() && keys.is_empty() && labels.is_empty() {
            return Err("Give `quotes`, `keys` or `labels` to check.".to_string());
        }
        let mut out = Vec::new();
        if !quotes.is_empty() {
            let mut units = self.agent_units(cx);
            if let Some(target) = command.get("target").and_then(Value::as_str) {
                let wanted = target.strip_prefix("sec:").unwrap_or(target).to_lowercase();
                units.retain(|unit| unit.address.to_lowercase().contains(&wanted));
            }
            for quote in &quotes {
                let short = agent_context::cut(quote, 50);
                match units.iter().find(|unit| agent_context::contains_quote(unit.text(), quote)) {
                    Some(unit) => out.push(format!("quote `{short}`: FOUND {} L{}-{}", unit.address, unit.first_line, unit.last_line)),
                    None => {
                        let near = agent_context::rank(&units, quote).first().map(|(position, _)| units[*position].address.clone());
                        out.push(format!("quote `{short}`: NOT IN THE TEXT{}", near.map(|address| format!("; nearest {address}")).unwrap_or_default()));
                    }
                }
            }
        }
        if !keys.is_empty() {
            if !self.citations_ready {
                return Err("The bibliography is still being read. Try again in a moment.".to_string());
            }
            for key in &keys {
                match self.citations.entry(key) {
                    Some(entry) => out.push(format!("key {key}: ok, {} ({})", entry.authors, entry.year)),
                    None => out.push(format!("key {key}: NOT IN THE BIBLIOGRAPHY{}", self.citations.entry_ignoring_case(key).map(|entry| format!("; did you mean {}", entry.key)).unwrap_or_default())),
                }
            }
        }
        for label in &labels {
            out.push(format!("label {label}: {}", if self.citations.knows_label(label) { "ok" } else { "NOT DEFINED" }));
        }
        text(out.join("\n"))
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
    fn a_change_may_not_leave_braces_or_environments_open() {
        let tex = Language::Latex;
        assert!(guard(tex, "\\textbf{a}", "\\emph{b} and $x$").is_ok());
        assert!(guard(tex, "", "\\emph{b").unwrap_err().contains("{ and }"));
        assert!(guard(tex, "", "\\begin{itemize}\n\\item a").unwrap_err().contains("begin"));
        assert!(guard(tex, "", "costs $5").is_err());
        assert!(guard(tex, "", "costs \\$5 % { comment").is_ok());
        assert!(guard(tex, "\\begin{a}", "\\begin{b}").is_ok());
    }

    #[test]
    fn nothing_outside_the_project_is_reachable() {
        assert!(is_source(Path::new("a/b.tex")) && !is_source(Path::new("a/b.pdf")));
    }

    #[test]
    fn units_borrow_the_text_of_their_sections() {
        let source = "\\section{A}\ntext\n\\subsection{B}\nmore\n\\section{C}\nend\n";
        let mut units = Vec::new();
        units_of("a.tex", Arc::from(source), &sections(Path::new("a.tex"), source), &mut units);
        let seen: Vec<_> = units.iter().map(|unit| (unit.address.as_str(), unit.first_line, unit.last_line, unit.text())).collect();
        assert_eq!(seen, [("sec:a.tex#A", 1, 2, "\\section{A}\ntext"), ("sec:a.tex#B", 3, 4, "\\subsection{B}\nmore"), ("sec:a.tex#C", 5, 6, "\\section{C}\nend")]);
    }

    #[test]
    fn a_big_or_binary_file_is_refused() {
        let dir = std::env::temp_dir().join(format!("agent-cap-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (text, binary, big) = (dir.join("a.tex"), dir.join("b.tex"), dir.join("c.tex"));
        std::fs::write(&text, "hello").unwrap();
        std::fs::write(&binary, [0xff, 0xfe, 0, 1]).unwrap();
        std::fs::write(&big, vec![b'a'; FILE_CAP as usize + 1]).unwrap();
        assert_eq!(read_capped(&text).unwrap(), "hello");
        assert!(read_capped(&binary).unwrap_err().contains("not text"));
        assert!(read_capped(&big).unwrap_err().contains("larger than 8 MiB"));
        assert!(read_capped(&dir).is_err());
        std::fs::remove_dir_all(&dir).ok();
    }
}

#[cfg(test)]
mod timing {
    use super::*;

    fn synthetic() -> String {
        let mut source = String::from("\\documentclass{article}\n\\begin{document}\n");
        let paragraph = "Lorem ipsum dolor sit amet, \\emph{consectetur} adipiscing elit, sed do eiusmod $x^2 + y$ tempor incididunt ut labore~\\cite{key}.\n";
        for section in 0..2000 {
            source.push_str(&format!("\\section{{Section {section}}}\n"));
            if section % 4 == 1 {
                source.push_str("\\subsection{Part}\n");
            }
            while source.len() < (section + 1) * 2600 {
                source.push_str(paragraph);
            }
        }
        source.push_str("\\end{document}\n");
        source
    }

    fn units(source: &str, found: &[Section]) -> Vec<(String, usize, usize, String)> {
        let mut units = Vec::new();
        units_of("big.tex", Arc::from(source), found, &mut units);
        units.iter().map(|unit| (unit.address.clone(), unit.first_line, unit.last_line, unit.text().to_string())).collect()
    }

    #[test]
    fn the_cache_and_an_open_parse_give_the_same_units() {
        let source = synthetic();
        let path = Path::new("big.tex");
        let plain = units(&source, &sections(path, &source));
        let cache = RefCell::default();
        let first = units(&source, &cached_sections(&cache, path, &source, None));
        let again = units(&source, &cached_sections(&cache, path, &source, None));
        let (headings, _) = outline_of(Language::Latex, &source);
        let open = units(&source, &cached_sections(&RefCell::default(), path, &source, Some(&headings)));
        assert!(plain.len() > 2000);
        assert!(plain == first && plain == again && plain == open);
        // A changed text is parsed again, not served from the cache.
        let changed = source.replacen("\\section{Section 7}", "\\section{Seven}", 1);
        let fresh = units(&changed, &cached_sections(&cache, path, &changed, None));
        assert!(fresh == units(&changed, &sections(path, &changed)) && fresh != plain);
    }

    #[test]
    #[ignore]
    fn time_sections() {
        let source = synthetic();
        let path = Path::new("big.tex");
        for round in 0..2 {
            let start = std::time::Instant::now();
            let text: Arc<str> = Arc::from(source.clone());
            let found = sections(path, &text);
            let mut units = Vec::new();
            units_of("big.tex", text, &found, &mut units);
            eprintln!("uncached {round}: {} units in {:?}", units.len(), start.elapsed());
        }
        let cache = RefCell::default();
        let mut last = Vec::new();
        for round in 0..3 {
            let start = std::time::Instant::now();
            let text: Arc<str> = Arc::from(source.clone());
            let found = cached_sections(&cache, path, &text, None);
            let mut units = Vec::new();
            units_of("big.tex", text, &found, &mut units);
            eprintln!("round {round}: {} bytes, {} units in {:?}", source.len(), units.len(), start.elapsed());
            last = units;
        }
        let start = std::time::Instant::now();
        let (headings, _) = outline_of(Language::Latex, &source);
        let parsed = start.elapsed();
        let found = sections_from(&headings, Language::Latex, source.lines().count());
        eprintln!("outline_of {parsed:?}, sections_from {:?}, {} sections, {} units", start.elapsed() - parsed, found.len(), last.len());
    }
}
