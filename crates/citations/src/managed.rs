//! A bibliography that a reference manager keeps in step, such as
//! `references.bib` from a Zotero collection, which the user may still edit.
//! Overleaf writes such a file anew on every refresh and loses the user's
//! corrections; here an entry the user changed is never overwritten again.
//!
//! Each kept entry has a line above it, `% source: <id> <hash>`: the id the
//! manager knows the work by, and a hash of the entry as last written. An
//! entry whose text still has that hash is the manager's and is updated; one
//! whose text differs was edited and stays exactly as it is.
//!
//! What was in the file at the last write, and what the user removed from
//! it, is kept beside it by the caller (`Ledger`), so that an entry the user
//! deleted does not come back.

use std::collections::{BTreeMap, HashSet};

use crate::{
    addition::{Known, MANAGED_MARK},
    bib, dialect,
    keygen::{self, Parts},
    project::Backend,
};

const SOURCE_MARK: &str = "% source: ";

/// A work as the reference manager describes it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SourceEntry {
    /// Stable across syncs, such as `zotero:user:ABCD1234`.
    pub id: String,
    /// One BibTeX or BibLaTeX entry; its key does not matter.
    pub bibtex: String,
    /// Use the entry's key as written, as a manager that keeps keys wants.
    pub keep_key: bool,
    pub doi: String,
    pub title: String,
    pub year: String,
}

/// What a sync did, for the user to see.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    pub added: Vec<String>,
    pub updated: Vec<String>,
    /// Edited by hand and kept; `true` when the source changed since.
    pub kept_edits: Vec<(String, bool)>,
    /// Gone from the source but cited, so kept.
    pub kept_cited: Vec<String>,
    pub removed: Vec<String>,
    /// Not written because the project has the work already, under this key.
    pub elsewhere: Vec<String>,
}

/// What the caller keeps beside the file between syncs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Ledger {
    /// The ids the file held after the last write.
    pub written: HashSet<String>,
    /// The ids the user removed from the file, which stay out.
    pub excluded: HashSet<String>,
}

/// FNV-1a over the entry with line ends made plain, as 16 hex digits.
pub fn hash(entry: &str) -> String {
    let mut value: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in entry.trim().bytes().filter(|byte| *byte != b'\r') {
        value ^= u64::from(byte);
        value = value.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{value:016x}")
}

/// One entry of the file as it is now.
struct Present {
    key: String,
    /// The entry from `@` to its closing brace.
    text: String,
    /// Comments and `@string`s the user wrote above it.
    lead: String,
    /// The id and hash of its source mark, if it has one.
    source: Option<(String, String)>,
}

fn present_entries(current: &str) -> (Vec<Present>, String) {
    let parsed = bib::parse(current);
    let mut out = Vec::new();
    let mut from = 0;
    for entry in &parsed.entries {
        let between = &current[from.min(entry.range.start)..entry.range.start];
        let mut source = None;
        let mut lead = String::new();
        for line in between.lines() {
            let line = line.trim_end_matches('\r');
            if let Some(rest) = line.strip_prefix(SOURCE_MARK) {
                let mut parts = rest.split_whitespace();
                source = parts.next().map(|id| (id.to_string(), parts.next().unwrap_or("").to_string()));
            } else if line.starts_with(MANAGED_MARK) || line.trim().is_empty() || line.starts_with("% Not in the source any more") {
                // Written by `merge`, which writes it again where it belongs.
            } else {
                lead.push_str(line);
                lead.push('\n');
            }
        }
        out.push(Present { key: entry.key.clone(), text: current[entry.range.clone()].to_string(), lead, source });
        from = entry.range.end;
    }
    let trailing: String = current[from.min(current.len())..].lines().filter(|line| !line.trim().is_empty()).map(|line| format!("{line}\n")).collect();
    (out, trailing)
}

/// The file anew from `current`, the manager's `entries` and `ledger`.
/// `others` knows the project's other bibliographies; `cited` says whether
/// the documents cite a key. Returns the text, what changed, and the ledger
/// to keep for the next time.
#[allow(clippy::too_many_arguments)]
pub fn merge(
    current: &str,
    header: &str,
    entries: &[SourceEntry],
    ledger: &Ledger,
    schema: &str,
    backend: Backend,
    others: &Known,
    cited: &dyn Fn(&str) -> bool,
) -> (String, Report, Ledger) {
    let (present, trailing) = present_entries(current);
    let mut report = Report::default();
    let mut excluded = ledger.excluded.clone();
    // Entries of the source the user deleted from the file stay out.
    let in_file: HashSet<&str> = present.iter().filter_map(|entry| entry.source.as_ref().map(|(id, _)| id.as_str())).collect();
    for id in &ledger.written {
        if !in_file.contains(id.as_str()) {
            excluded.insert(id.clone());
        }
    }
    let wanted: BTreeMap<&str, &SourceEntry> = entries.iter().map(|entry| (entry.id.as_str(), entry)).collect();
    let mut taken: HashSet<String> = HashSet::new();
    // (key, mark line or none, text, lead)
    let mut blocks: Vec<(String, Option<String>, String, String)> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();

    let write = |source: &SourceEntry, key: &str| -> Option<String> {
        let parsed = bib::parse(&source.bibtex);
        parsed.entries.first().map(|entry| dialect::write(entry, &source.bibtex, key, backend).trim_end().to_string())
    };

    for entry in present {
        let Some((id, stored)) = entry.source.clone() else {
            // Written by the user: stays as it is.
            taken.insert(entry.key.to_lowercase());
            blocks.push((entry.key, None, entry.text, entry.lead));
            continue;
        };
        seen.insert(id.clone());
        let edited = hash(&entry.text) != stored;
        match wanted.get(id.as_str()) {
            Some(source) => {
                taken.insert(entry.key.to_lowercase());
                if edited {
                    let changed = write(source, &entry.key).is_some_and(|text| hash(&text) != stored);
                    report.kept_edits.push((entry.key.clone(), changed));
                    blocks.push((entry.key, Some(format!("{SOURCE_MARK}{id} {stored}")), entry.text, entry.lead));
                } else if let Some(text) = write(source, &entry.key) {
                    if hash(&text) != stored {
                        report.updated.push(entry.key.clone());
                    }
                    blocks.push((entry.key, Some(format!("{SOURCE_MARK}{id} {}", hash(&text))), text, entry.lead));
                }
            }
            None if cited(&entry.key) || edited => {
                taken.insert(entry.key.to_lowercase());
                if cited(&entry.key) {
                    report.kept_cited.push(entry.key.clone());
                } else {
                    report.kept_edits.push((entry.key.clone(), true));
                }
                let lead = format!("{}% Not in the source any more; kept because it is cited or was edited.\n", entry.lead);
                blocks.push((entry.key, Some(format!("{SOURCE_MARK}{id} {stored}")), entry.text, lead));
            }
            None => report.removed.push(entry.key),
        }
    }

    for source in entries {
        if seen.contains(&source.id) || excluded.contains(&source.id) {
            continue;
        }
        if let Some(existing) = others.same_work(&source.doi, &source.title, &source.year) {
            report.elsewhere.push(existing.to_string());
            continue;
        }
        let parsed = bib::parse(&source.bibtex);
        let Some(entry) = parsed.entries.first() else {
            continue;
        };
        let is_taken = |candidate: &str| taken.contains(&candidate.to_lowercase()) || others.is_taken(candidate);
        let key = if source.keep_key { keygen::make(&entry.key, &Parts::default(), is_taken) } else { keygen::make(schema, &Parts::of(entry, &source.bibtex), is_taken) };
        let text = dialect::write(entry, &source.bibtex, &key, backend).trim_end().to_string();
        taken.insert(key.to_lowercase());
        report.added.push(key.clone());
        blocks.push((key, Some(format!("{SOURCE_MARK}{} {}", source.id, hash(&text))), text, String::new()));
    }

    blocks.sort_by(|left, right| left.0.to_lowercase().cmp(&right.0.to_lowercase()).then(left.0.cmp(&right.0)));
    let mut out = format!("{MANAGED_MARK} {header}\n");
    for (_, mark, text, lead) in &blocks {
        out.push('\n');
        out.push_str(lead);
        if let Some(mark) = mark {
            out.push_str(mark);
            out.push('\n');
        }
        out.push_str(text.trim_end());
        out.push('\n');
    }
    if !trailing.is_empty() {
        out.push('\n');
        out.push_str(&trailing);
    }
    let written = blocks.iter().filter_map(|(_, mark, ..)| mark.as_ref()?.strip_prefix(SOURCE_MARK)?.split_whitespace().next().map(str::to_string)).collect();
    (out, report, Ledger { written, excluded })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source(id: &str, title: &str, extra: &str) -> SourceEntry {
        SourceEntry {
            id: id.into(),
            bibtex: format!("@article{{x, author = {{Kim, Ji}}, title = {{{title}}}, date = {{2020}}{extra}}}"),
            title: title.into(),
            year: "2020".into(),
            ..SourceEntry::default()
        }
    }

    fn run(current: &str, entries: &[SourceEntry], ledger: &Ledger, cited: &[&str]) -> (String, Report, Ledger) {
        merge(current, "by Zotero. Edit here; your edits stay.", entries, ledger, keygen::DEFAULT_SCHEMA, Backend::Biber, &Known::default(), &|key| cited.contains(&key))
    }

    #[test]
    fn new_untouched_and_stable_keys() {
        let entries = [source("z:A", "Graphs in Practice", ""), source("z:B", "Graphs at Scale", "")];
        let (first, report, ledger) = run("", &entries, &Ledger::default(), &[]);
        assert_eq!(report.added, ["kim2020graphs", "kim2020graphsa"]);
        assert!(first.starts_with("% editor:managed by Zotero."));
        assert!(first.contains("% source: z:A "));
        // Nothing changed: nothing to write.
        let (second, report, ledger) = run(&first, &entries, &ledger, &[]);
        assert_eq!((second.as_str(), report), (first.as_str(), Report::default()));
        // The source changes its title: updated in place, the key stays.
        let changed = [source("z:A", "Graphs in Practice, Revised", ""), entries[1].clone()];
        let (third, report, _) = run(&second, &changed, &ledger, &[]);
        assert_eq!(report.updated, ["kim2020graphs"]);
        assert!(third.contains("@article{kim2020graphs,") && third.contains("Revised"));
    }

    #[test]
    fn edits_by_hand_stay_byte_for_byte() {
        let entries = [source("z:A", "GPU Kernels", "")];
        let (first, _, ledger) = run("", &entries, &Ledger::default(), &[]);
        let edited = first.replace("{GPU Kernels}", "{{GPU} Kernels}");
        let changed = [source("z:A", "GPU Kernels Again", "")];
        let (second, report, _) = run(&edited, &changed, &ledger, &[]);
        assert!(second.contains("{{GPU} Kernels}"));
        assert!(!second.contains("Again"));
        assert_eq!(report.kept_edits, [("kim2020gpu".to_string(), true)]);
    }

    #[test]
    fn gone_from_the_source_goes_unless_cited() {
        let entries = [source("z:A", "Graphs in Practice", ""), source("z:B", "Other Things Entirely", "")];
        let (first, _, ledger) = run("", &entries, &Ledger::default(), &[]);
        let (second, report, _) = run(&first, &entries[1..], &ledger, &["kim2020graphs"]);
        assert_eq!(report.kept_cited, ["kim2020graphs"]);
        assert!(second.contains("Not in the source any more"));
        let (third, report, _) = run(&first, &entries[1..], &ledger, &[]);
        assert_eq!(report.removed, ["kim2020graphs"]);
        assert!(!third.contains("Graphs in Practice"));
    }

    #[test]
    fn deleted_by_the_user_stays_out_and_own_entries_stay() {
        let entries = [source("z:A", "Graphs in Practice", ""), source("z:B", "Other Things Entirely", "")];
        let (first, _, ledger) = run("", &entries, &Ledger::default(), &[]);
        // The user removes one entry with its mark and adds one of their own.
        let start = first.find("% source: z:A").unwrap();
        let end = first[start..].find("}\n").unwrap() + start + 2;
        let edited = format!("{}{}\n% mine\n@misc{{own2021, title = {{Mine}}}}\n", &first[..start], &first[end..]);
        let (second, report, ledger) = run(&edited, &entries, &ledger, &[]);
        assert!(report.added.is_empty(), "{report:?}");
        assert!(ledger.excluded.contains("z:A"));
        assert!(second.contains("% mine\n@misc{own2021, title = {Mine}}"));
        assert!(!second.contains("Graphs in Practice"));
    }

    #[test]
    fn works_the_project_has_are_not_written_twice() {
        let mut others = Known::default();
        others.add_text("@article{mine2020, title = {Graphs in Practice Today}, doi = {10.1/x}, year = 2020}");
        let entries = [SourceEntry { doi: "https://doi.org/10.1/X".into(), ..source("z:A", "Graphs in Practice Today", ", doi = {10.1/x}") }];
        let (text, report, _) = merge("", "h", &entries, &Ledger::default(), keygen::DEFAULT_SCHEMA, Backend::Biber, &others, &|_| false);
        assert_eq!(report.elsewhere, ["mine2020"]);
        assert!(!text.contains("@article"));
        // And a key the project uses is never given again.
        let entries = [source("z:B", "Mine Too", "")];
        others.add_text("@misc{kim2020mine, title = {X}}");
        let (_, report, _) = merge("", "h", &entries, &Ledger::default(), keygen::DEFAULT_SCHEMA, Backend::Biber, &others, &|_| false);
        assert_eq!(report.added, ["kim2020minea"]);
    }

    #[test]
    fn bibtex_projects_get_bibtex_fields() {
        let entries = [source("z:A", "Graphs", ", journaltitle = {J}")];
        let (text, ..) = merge("", "h", &entries, &Ledger::default(), keygen::DEFAULT_SCHEMA, Backend::Bibtex, &Known::default(), &|_| false);
        assert!(text.contains("journal = {J}") && text.contains("year    = {2020}"), "{text}");
    }
}
