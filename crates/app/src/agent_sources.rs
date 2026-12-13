//! What an agent knows of the sources the paper works with: the add-on's
//! notes and highlights of one source, a search through the library's full
//! text, and where the project's bibliographies stand. Part of the feature
//! `agent`. Nothing here runs unless the agent asks, and a wait polls only
//! while it lasts.

use std::{collections::HashSet, time::Duration};

use addon_api::{CitationHit, EventKind, HostMessage, InfoAction, InfoSection};
use citations::index::IndexedEntry;
use gpui::{AsyncApp, WindowHandle};
use serde_json::{Value, json};

use super::Workspace;
use crate::file_tree;

/// How long an add-on has to answer.
const WAIT: Duration = Duration::from_secs(3);
const POLL: Duration = Duration::from_millis(100);
const INFO_CHARS: usize = 12_000;
const ABSTRACT_CHARS: usize = 1_500;
const SEARCH_LIMIT: usize = 10;
const SEARCH_LIMIT_MAX: usize = 50;
const NO_ADDON: &str = "no source add-on answered; only the bibliography entry is available";

/// Hits an add-on sent for the query an agent waits on.
pub(super) struct Hits {
    pub(super) query: String,
    pub(super) hits: Vec<CitationHit>,
    pub(super) answered: usize,
}

impl Workspace {
    /// Called when an add-on answers a citation query: kept only while an
    /// agent waits for exactly this query.
    pub(super) fn agent_note_hits(&mut self, query: &str, hits: &[CitationHit]) {
        if let Some(waiting) = self.agent_hits.as_mut().filter(|waiting| waiting.query == query) {
            waiting.hits.extend(hits.iter().cloned());
            waiting.answered += 1;
        }
    }

    /// Panels that run and asked for `kind`.
    pub(super) fn agent_panels_wanting(&self, kind: EventKind, cx: &gpui::App) -> Vec<gpui::Entity<crate::addon_panel::AddonPanel>> {
        self.addon_panels.iter().filter(|entry| entry.panel.read(cx).wants(kind)).map(|entry| entry.panel.clone()).collect()
    }

    /// The source lines of `workspace_map`: which add-on serves sources, each
    /// bibliography with who keeps it and what is cited, and the cited keys
    /// the bibliography lacks.
    pub(super) fn agent_source_lines(&self, root: &std::path::Path, cx: &gpui::App) -> String {
        let serving: Vec<String> = self
            .addon_panels
            .iter()
            .filter(|entry| {
                let panel = entry.panel.read(cx);
                panel.wants(EventKind::CitationFocus) || panel.wants(EventKind::CitationQuery)
            })
            .map(|entry| entry.panel.read(cx).add_on.manifest.id.clone())
            .collect();
        let mut files = Vec::new();
        let mut bibs = Vec::new();
        for entry in file_tree::scan(root, &HashSet::new()).into_iter().filter(|entry| !entry.is_dir) {
            let extension = entry.path.extension().and_then(|extension| extension.to_str());
            let Ok(text) = self.agent_text(&entry.path, cx) else {
                continue;
            };
            let relative = entry.path.strip_prefix(root).unwrap_or(&entry.path).to_string_lossy().into_owned();
            match extension {
                Some("tex" | "latex" | "typ") => files.push((relative, text)),
                Some("bib") => bibs.push((entry.path, relative, text)),
                _ => {}
            }
        }
        let keys: Vec<String> = self.citations.entries.iter().map(|entry| entry.key.clone()).collect();
        let report = crate::addon_reports::references(&files, &keys);
        let cited: HashSet<&str> = report.citations.iter().map(|citation| citation.key.as_str()).collect();
        let mut missing: Vec<&str> = report.undefined_citations.iter().map(|name| name.name.as_str()).collect();
        missing.sort_unstable();
        missing.dedup();
        let per_file: Vec<BibLine> = bibs
            .iter()
            .map(|(path, relative, text)| {
                let own: Vec<&str> = self.citations.entries.iter().filter(|entry| *entry.path == *path).map(|entry| entry.key.as_str()).collect();
                BibLine { file: relative.clone(), managed: citations::addition::is_managed(text), entries: own.len(), cited: own.iter().filter(|key| report.unused_entries.is_empty() || cited.contains(**key)).count() }
            })
            .collect();
        source_lines(&serving, &per_file, &missing, self.citations_ready)
    }
}

/// One bibliography file, for `source_lines`.
pub(super) struct BibLine {
    pub file: String,
    pub managed: bool,
    pub entries: usize,
    pub cited: usize,
}

/// The text for the map. Pure.
pub(super) fn source_lines(serving: &[String], bibs: &[BibLine], missing: &[&str], ready: bool) -> String {
    let mut out = String::new();
    if serving.is_empty() {
        out.push_str("source add-on: none running (source_info and source_search see only the bibliography)\n");
    } else {
        out.push_str(&format!("source add-on: running ({}); source_info and source_search reach its library\n", serving.join(", ")));
    }
    for bib in bibs {
        let kept = if bib.managed { "managed by an add-on, edit in its library" } else { "your own file" };
        out.push_str(&format!("bib {}: {kept}; {} entries, {} cited in the text, {} in the library only\n", bib.file, bib.entries, bib.cited, bib.entries - bib.cited));
    }
    if !ready {
        out.push_str("citations: still being read, counts may be low\n");
    }
    if missing.is_empty() {
        out.push_str("cited but missing from the bibliography: none\n");
    } else {
        out.push_str(&format!("cited but missing from the bibliography: {}\n", missing.join(", ")));
    }
    out
}

fn cut(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        return text.to_string();
    }
    format!("{}... [cut at {limit} chars]", text.chars().take(limit).collect::<String>())
}

/// `key | authors (year) | title`.
fn headline(key: &str, entry: Option<&IndexedEntry>) -> String {
    match entry {
        Some(entry) => format!("{key} | {} ({}) | {}", entry.authors, entry.year, entry.title),
        None => format!("{key} | not in the project's bibliography"),
    }
}

/// What the agent gets for one source. Pure.
pub(super) fn format_info(key: &str, entry: Option<&IndexedEntry>, answer: Option<(&[InfoSection], &[InfoAction])>) -> String {
    let mut out = headline(key, entry);
    out.push('\n');
    if let Some(entry) = entry {
        for (name, value) in [("doi", entry.doi.as_str()), ("venue", entry.venue.as_str())] {
            if !value.is_empty() {
                out.push_str(&format!("{name}: {value}\n"));
            }
        }
        if !entry.abstract_text.is_empty() {
            out.push_str(&format!("abstract: {}\n", cut(entry.abstract_text.trim(), ABSTRACT_CHARS)));
        }
    }
    let Some((sections, actions)) = answer else {
        out.push_str(NO_ADDON);
        return out;
    };
    if sections.is_empty() && actions.is_empty() {
        out.push_str("the source add-on knows nothing more of this source\n");
    }
    for section in sections {
        out.push_str(&format!("[{}]\n", section.title));
        if !section.text.trim().is_empty() {
            out.push_str(&format!("{}\n", section.text.trim()));
        }
        for mark in &section.marks {
            let page = if mark.page.is_empty() { "?" } else { &mark.page };
            let color = if mark.color.is_empty() { String::new() } else { format!(" [{}]", mark.color) };
            let comment = if mark.comment.trim().is_empty() { String::new() } else { format!(" -- {}", mark.comment.trim()) };
            out.push_str(&format!("p.{page}{color} \"{}\"{comment}\n", mark.text.trim()));
        }
    }
    if !actions.is_empty() {
        out.push_str(&format!("actions: {}\n", actions.iter().map(|action| action.label.as_str()).collect::<Vec<_>>().join(", ")));
    }
    cut(out.trim_end(), INFO_CHARS)
}

/// `key | snippet` lines and the scope. Pure.
pub(super) fn format_hits(hits: &[(String, String)], limit: usize) -> String {
    let mut seen = HashSet::new();
    let mut out: Vec<String> = hits
        .iter()
        .filter(|(key, snippet)| seen.insert((key.clone(), snippet.clone())))
        .take(limit)
        .map(|(key, snippet)| format!("{key} | {}", snippet.split_whitespace().collect::<Vec<_>>().join(" ")))
        .collect();
    if out.is_empty() {
        out.push("no hits in the library's full text".to_string());
    }
    out.push("scope: library full text (Zotero add-on)".to_string());
    out.join("\n")
}

/// The bibliography's own search, when no add-on answered. Pure.
pub(super) fn bib_search(entries: &[IndexedEntry], query: &str, limit: usize) -> Vec<String> {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    if words.is_empty() {
        return Vec::new();
    }
    entries
        .iter()
        .filter(|entry| {
            let mut hay = format!("{} {} {} {} {}", entry.key, entry.authors, entry.title, entry.venue, entry.abstract_text);
            for (_, value) in &entry.fields {
                hay.push(' ');
                hay.push_str(value);
            }
            let hay = hay.to_lowercase();
            words.iter().all(|word| hay.contains(word))
        })
        .take(limit)
        .map(|entry| format!("{} | {}", entry.key, entry.title))
        .collect()
}

/// `{"cmd":"source_info","key":k}` and `{"cmd":"source_search","query":q,"limit":n}`.
pub(super) async fn answer(window: WindowHandle<Workspace>, command: &Value, cx: &mut AsyncApp) -> gpui::Result<Result<Value, String>> {
    let search = command.get("cmd").and_then(Value::as_str) == Some("source_search");
    let argument = command.get(if search { "query" } else { "key" }).and_then(Value::as_str).map(str::trim).unwrap_or("").to_string();
    if argument.is_empty() {
        return Ok(Err(format!("`{}` is missing", if search { "query" } else { "key" })));
    }
    let limit = command.get("limit").and_then(Value::as_u64).map_or(SEARCH_LIMIT, |limit| (limit as usize).clamp(1, SEARCH_LIMIT_MAX));
    // A sleeping add-on starts as the picker opens; an agent opens it the same way.
    let kind = if search { EventKind::CitationQuery } else { EventKind::CitationFocus };
    let sleeping = window.update(cx, |workspace, _, cx| {
        let any = !workspace.addon_panels.is_empty();
        for entry in &workspace.addon_panels {
            entry.panel.update(cx, |panel, cx| panel.wake_for_citations(cx));
        }
        any
    })?;
    let mut waited = Duration::ZERO;
    while sleeping && waited < WAIT && !window.read_with(cx, |workspace, cx| !workspace.agent_panels_wanting(kind, cx).is_empty())? {
        cx.background_executor().timer(POLL).await;
        waited += POLL;
    }
    let asked = window.update(cx, |workspace, _, cx| {
        let panels = workspace.agent_panels_wanting(kind, cx);
        if search {
            workspace.agent_hits = Some(Hits { query: argument.clone(), hits: Vec::new(), answered: 0 });
            for panel in &panels {
                panel.read(cx).send_event(HostMessage::CitationQuery { query: argument.clone() });
            }
        } else {
            // Notes may have changed since the card was last looked at.
            workspace.citation_info.remove(&argument);
            let (doi, title) = workspace.citations.entry(&argument).map(|entry| (entry.doi.clone(), entry.title.clone())).unwrap_or_default();
            for panel in &panels {
                panel.read(cx).send_event(HostMessage::CitationFocus { key: argument.clone(), doi: doi.clone(), title: title.clone() });
            }
        }
        panels.len()
    })?;
    waited = Duration::ZERO;
    while asked > 0 && waited < WAIT {
        let done = window.read_with(cx, |workspace, _| {
            if search { workspace.agent_hits.as_ref().is_some_and(|hits| hits.answered >= asked) } else { workspace.citation_info.contains_key(&argument) }
        })?;
        if done {
            break;
        }
        cx.background_executor().timer(POLL).await;
        waited += POLL;
    }
    let text = window.update(cx, |workspace, _, _| {
        if search {
            let heard = workspace.agent_hits.take().filter(|hits| hits.answered > 0);
            match heard {
                Some(heard) => format_hits(&heard.hits.iter().map(|hit| (hit.key.clone(), hit.snippet.clone())).collect::<Vec<_>>(), limit),
                None => {
                    let own = bib_search(&workspace.citations.entries, &argument, limit);
                    let body = if own.is_empty() { "no match".to_string() } else { own.join("\n") };
                    format!("no source add-on answered: the library was not searched.\n{body}\nscope: this project's bibliography entries only (key, authors, title, venue, abstract, fields)")
                }
            }
        } else {
            let entry = workspace.citations.entry(&argument);
            let known = workspace.citation_info.get(&argument).map(|(_, sections, actions)| (sections.as_slice(), actions.as_slice()));
            format_info(&argument, entry, known)
        }
    })?;
    Ok(Ok(json!({ "text": text })))
}

#[cfg(test)]
mod tests {
    use addon_api::InfoMark;

    use super::*;

    fn entry() -> IndexedEntry {
        IndexedEntry { key: "kahn11".into(), authors: "Kahneman".into(), year: "2011".into(), title: "Thinking, Fast and Slow".into(), doi: "10.1/x".into(), abstract_text: "About two systems.".into(), ..IndexedEntry::default() }
    }

    #[test]
    fn info_lists_marks_with_page_color_and_comment() {
        let sections = [InfoSection { title: "Annotations".into(), text: String::new(), marks: vec![InfoMark { text: "System 1 is fast".into(), comment: "use in ch. 2".into(), page: "12".into(), color: "#ffd400".into() }] }];
        let actions = [InfoAction { id: "pdf".into(), label: "Open PDF".into(), icon: String::new() }];
        let out = format_info("kahn11", Some(&entry()), Some((&sections, &actions)));
        assert_eq!(
            out,
            "kahn11 | Kahneman (2011) | Thinking, Fast and Slow\ndoi: 10.1/x\nabstract: About two systems.\n[Annotations]\np.12 [#ffd400] \"System 1 is fast\" -- use in ch. 2\nactions: Open PDF"
        );
    }

    #[test]
    fn info_without_an_add_on_says_so_and_keeps_the_entry() {
        let out = format_info("kahn11", Some(&entry()), None);
        assert!(out.contains("Thinking, Fast and Slow") && out.ends_with(NO_ADDON));
        assert!(format_info("zzz", None, None).starts_with("zzz | not in the project's bibliography"));
    }

    #[test]
    fn hits_are_lines_with_a_scope_and_no_repeats() {
        let hits = vec![("a".to_string(), "PDF: the  effect\nof noise".to_string()), ("a".to_string(), "PDF: the  effect\nof noise".to_string()), ("b".to_string(), "PDF: other".to_string())];
        assert_eq!(format_hits(&hits, 10), "a | PDF: the effect of noise\nb | PDF: other\nscope: library full text (Zotero add-on)");
        assert!(format_hits(&[], 10).starts_with("no hits"));
    }

    #[test]
    fn the_fallback_search_reads_title_abstract_and_fields() {
        let entries = [entry()];
        assert_eq!(bib_search(&entries, "systems KAHNEMAN", 5), ["kahn11 | Thinking, Fast and Slow"]);
        assert!(bib_search(&entries, "nothing here", 5).is_empty() && bib_search(&entries, "  ", 5).is_empty());
    }

    #[test]
    fn the_map_lines_tell_who_keeps_what() {
        let bibs = [BibLine { file: "zotero.bib".into(), managed: true, entries: 10, cited: 4 }];
        let out = source_lines(&["editor-zotero".to_string()], &bibs, &["gone"], true);
        assert_eq!(
            out,
            "source add-on: running (editor-zotero); source_info and source_search reach its library\nbib zotero.bib: managed by an add-on, edit in its library; 10 entries, 4 cited in the text, 6 in the library only\ncited but missing from the bibliography: gone\n"
        );
        assert!(source_lines(&[], &[], &[], true).starts_with("source add-on: none running"));
    }
}
