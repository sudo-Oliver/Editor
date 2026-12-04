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
    /// Never in the source on this computer, so kept as they are: the source
    /// here has not caught up, such as a Zotero still to sync.
    pub not_here: Vec<String>,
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

/// The source ids a managed bibliography's marks name.
pub fn source_ids(text: &str) -> impl Iterator<Item = String> + '_ {
    text.lines().filter_map(|line| line.strip_prefix(SOURCE_MARK)?.split_whitespace().next().map(str::to_string))
}

/// The source id and key of each marked entry of a managed bibliography.
pub fn source_marks(text: &str) -> Vec<(String, String)> {
    present_entries(text).0.into_iter().filter_map(|entry| Some((entry.source?.0, entry.key))).collect()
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
    // What `merge` wrote itself, such as the header of a file without
    // entries, it writes again where it belongs.
    let trailing: String = current[from.min(current.len())..]
        .lines()
        .map(|line| line.trim_end_matches('\r'))
        .filter(|line| !line.trim().is_empty() && !line.starts_with(MANAGED_MARK) && !line.starts_with("% Not in the source any more"))
        .map(|line| format!("{line}\n"))
        .collect();
    (out, trailing)
}

/// The file anew from `current`, the manager's `entries` and `ledger`.
/// `others` knows the project's other bibliographies; `cited` says whether
/// the documents cite a key; `held` whether the source on this computer has
/// held an id before. Returns the text, what changed, and the ledger to keep
/// for the next time.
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
    held: &dyn Fn(&str) -> bool,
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
        // Another bibliography has the key now, such as the user's own or a
        // linked one that came first: a key twice breaks the build, so the
        // entry goes here (the user's edits stay). It comes back when the
        // other one drops it.
        if !edited && (others.claims(&entry.key) || others.claims_source(&id)) {
            report.elsewhere.push(entry.key);
            continue;
        }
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
            // Never in the source on this computer, such as a Zotero that has
            // not synced yet after a clone of the project: no reason to drop it.
            None if !held(&id) => {
                taken.insert(entry.key.to_lowercase());
                report.not_here.push(entry.key.clone());
                blocks.push((entry.key, Some(format!("{SOURCE_MARK}{id} {stored}")), entry.text, entry.lead));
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
        // Another linked bibliography has this source already, under
        // whatever key: the same work twice would cite apart.
        if let Some(key) = others.holds_source(&source.id) {
            report.elsewhere.push(key.to_string());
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
    // Two sources of one work name the same key there: count it once.
    let mut seen_elsewhere = HashSet::new();
    report.elsewhere.retain(|key| seen_elsewhere.insert(key.to_lowercase()));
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
        merge(current, "by Zotero. Edit here; your edits stay.", entries, ledger, keygen::DEFAULT_SCHEMA, Backend::Biber, &Known::default(), &|key| cited.contains(&key), &|_| true)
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
    fn a_computer_whose_source_lacks_entries_changes_nothing() {
        let entries = [source("z:A", "Graphs in Practice", ""), source("z:B", "Graphs at Scale", "")];
        let (first, _, ledger) = run("", &entries, &Ledger::default(), &["kim2020graphsa"]);
        // A clone of the project on a second computer, whose Zotero has not
        // synced yet: it holds neither source, and the file stays as it is.
        let never = |_: &str| false;
        let schema = keygen::DEFAULT_SCHEMA;
        let (second, report, ledger) = merge(&first, "by Zotero. Edit here; your edits stay.", &[], &ledger, schema, Backend::Biber, &Known::default(), &|_| false, &never);
        assert_eq!(second, first);
        assert_eq!(report, Report { not_here: vec!["kim2020graphs".into(), "kim2020graphsa".into()], ..Report::default() });
        // Once it held z:A, deleting z:A in Zotero removes the entry there too.
        let held_a = |id: &str| id == "z:A";
        let (third, report, _) = merge(&second, "by Zotero. Edit here; your edits stay.", &entries[1..], &ledger, schema, Backend::Biber, &Known::default(), &|_| false, &held_a);
        assert_eq!(report.removed, ["kim2020graphs"]);
        assert!(third.contains("kim2020graphsa") && !third.contains("@article{kim2020graphs,"));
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
        let (text, report, _) = merge("", "h", &entries, &Ledger::default(), keygen::DEFAULT_SCHEMA, Backend::Biber, &others, &|_| false, &|_| true);
        assert_eq!(report.elsewhere, ["mine2020"]);
        assert!(!text.contains("@article"));
        // And a key the project uses is never given again.
        let entries = [source("z:B", "Mine Too", "")];
        others.add_text("@misc{kim2020mine, title = {X}}");
        let (_, report, _) = merge("", "h", &entries, &Ledger::default(), keygen::DEFAULT_SCHEMA, Backend::Biber, &others, &|_| false, &|_| true);
        assert_eq!(report.added, ["kim2020minea"]);
    }

    #[test]
    fn bibtex_projects_get_bibtex_fields() {
        let entries = [source("z:A", "Graphs", ", journaltitle = {J}")];
        let (text, ..) = merge("", "h", &entries, &Ledger::default(), keygen::DEFAULT_SCHEMA, Backend::Bibtex, &Known::default(), &|_| false, &|_| true);
        assert!(text.contains("journal = {J}") && text.contains("year    = {2020}"), "{text}");
    }

    /// Five hundred random changes on both sides, as months of work bring:
    /// Zotero adds, changes and drops sources, the user edits, deletes and
    /// cites. After each sync the file says the same when synced again, a
    /// key never changes, edits stay byte for byte, deleted entries stay
    /// out and cited ones stay in.
    #[test]
    fn months_of_changes_on_both_sides_converge() {
        let mut seed: u64 = 0x5eed;
        let mut next = move |below: usize| {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            ((seed >> 33) as usize) % below.max(1)
        };
        let words = ["Graphs", "Kernels", "Proofs", "Lattices", "Agents", "Fluids", "Codes", "Spectra"];
        let mut sources: BTreeMap<String, String> = BTreeMap::new();
        let mut made = 0;
        let (mut text, mut ledger) = (String::new(), Ledger::default());
        let mut keys: BTreeMap<String, String> = BTreeMap::new();
        let mut edited: Vec<(String, String)> = Vec::new();
        let mut deleted: HashSet<String> = HashSet::new();
        let mut cited: HashSet<String> = HashSet::new();
        let marks = |text: &str| -> Vec<(String, String)> {
            let (present, _) = present_entries(text);
            present.into_iter().filter_map(|entry| entry.source.map(|(id, _)| (id, entry.key))).collect()
        };
        for step in 0..500 {
            match next(6) {
                0 | 1 => {
                    made += 1;
                    sources.insert(format!("z:{made}"), format!("{} of {} {made}", words[next(words.len())], words[next(words.len())]));
                }
                2 if !sources.is_empty() => {
                    let id = sources.keys().nth(next(sources.len())).unwrap().clone();
                    sources.get_mut(&id).unwrap().push_str(" Revised");
                }
                3 if !sources.is_empty() => {
                    let id = sources.keys().nth(next(sources.len())).unwrap().clone();
                    sources.remove(&id);
                }
                4 => {
                    // The user edits or deletes an entry the file has, or cites it.
                    let present = marks(&text);
                    if present.is_empty() {
                        continue;
                    }
                    let (id, key) = present[next(present.len())].clone();
                    let entry = bib::parse(&text).entries.into_iter().find(|entry| entry.key == key).unwrap();
                    match next(3) {
                        0 => {
                            let old = text[entry.range.clone()].to_string();
                            let new = old.replacen("title", "note = {checked},\n  title", 1);
                            text = text.replacen(&old, &new, 1);
                            edited.retain(|(known, _)| *known != key);
                            edited.push((key, new));
                        }
                        1 if !cited.contains(&key) => {
                            let mark = text.find(&format!("% source: {id} ")).unwrap();
                            text = format!("{}{}", &text[..mark], &text[entry.range.end..]);
                            edited.retain(|(known, _)| *known != key);
                            deleted.insert(id);
                        }
                        _ => {
                            cited.insert(key);
                        }
                    }
                }
                _ => {}
            }
            let entries: Vec<SourceEntry> = sources.iter().map(|(id, title)| source(id, title, "")).collect();
            let cited_list: Vec<&str> = cited.iter().map(String::as_str).collect();
            let (merged, _, new_ledger) = run(&text, &entries, &ledger, &cited_list);
            let (again, report, _) = run(&merged, &entries, &new_ledger, &cited_list);
            assert_eq!(again, merged, "step {step}: a second sync changes the file");
            // Kept edits and cited entries are told each time; nothing changes.
            assert!(report.added.is_empty() && report.updated.is_empty() && report.removed.is_empty(), "step {step}: {report:?}");
            (text, ledger) = (merged, new_ledger);

            let parsed = bib::parse(&text);
            let mut seen = HashSet::new();
            assert!(parsed.entries.iter().all(|entry| seen.insert(entry.key.clone())), "step {step}: a key twice");
            for (id, key) in marks(&text) {
                assert_eq!(keys.entry(id.clone()).or_insert(key.clone()), &key, "step {step}: the key of {id} changed");
                assert!(!deleted.contains(&id), "step {step}: {id} came back after the user deleted it");
            }
            for (key, entry) in &edited {
                assert!(text.contains(entry.as_str()), "step {step}: the edit of {key} is gone");
            }
            for key in &cited {
                assert!(parsed.entries.iter().any(|entry| entry.key == *key), "step {step}: cited {key} is gone");
            }
        }
        assert!(marks(&text).len() > 20, "{text}");
    }

    #[test]
    fn a_key_in_another_file_goes_here_and_comes_back() {
        let entries = [SourceEntry { doi: "10.1/a".into(), ..source("z:A", "Graphs in Practice", ", doi = {10.1/a}") }];
        let (first, _, ledger) = run("", &entries, &Ledger::default(), &[]);
        assert!(first.contains("@article{kim2020graphs,"));
        // The user puts the same key into their own bibliography.
        let mut own = Known::default();
        own.add_text("@article{kim2020graphs, title = {Graphs in Practice}, doi = {10.1/a}, year = 2020}");
        let (second, report, ledger) = merge(&first, "h", &entries, &ledger, keygen::DEFAULT_SCHEMA, Backend::Biber, &own, &|_| true, &|_| true);
        assert!(!second.contains("@article{kim2020graphs"), "{second}");
        assert_eq!(report.elsewhere, ["kim2020graphs"]);
        // Still there: stays out, without being marked as deleted by the user.
        let (third, _, ledger) = merge(&second, "h", &entries, &ledger, keygen::DEFAULT_SCHEMA, Backend::Biber, &own, &|_| true, &|_| true);
        assert!(!third.contains("@article{kim2020graphs"));
        assert!(!ledger.excluded.contains("z:A"));
        // Gone from the user's file: back under its key.
        let (fourth, _, _) = run(&third, &entries, &ledger, &[]);
        assert!(fourth.contains("@article{kim2020graphs,"), "{fourth}");
    }

    #[test]
    fn two_linked_files_share_no_key_even_with_a_stale_index() {
        let shared = SourceEntry { doi: "10.1/s".into(), ..source("z:S", "Shared Work", ", doi = {10.1/s}") };
        let only_b = source("z:B", "Only in B", "");
        let a_entries = [shared.clone()];
        let b_entries = [shared, only_b];
        let (mut a, mut b) = (String::new(), String::new());
        let (mut a_ledger, mut b_ledger) = (Ledger::default(), Ledger::default());
        // Both written in one round from an index that knows neither.
        (a, _, a_ledger) = merge(&a, "h", &a_entries, &a_ledger, keygen::DEFAULT_SCHEMA, Backend::Biber, &Known::default(), &|_| false, &|_| true);
        (b, _, b_ledger) = merge(&b, "h", &b_entries, &b_ledger, keygen::DEFAULT_SCHEMA, Backend::Biber, &Known::default(), &|_| false, &|_| true);
        for _ in 0..4 {
            let mut for_a = Known::default();
            for_a.add_linked_text(&b, false);
            (a, _, a_ledger) = merge(&a, "h", &a_entries, &a_ledger, keygen::DEFAULT_SCHEMA, Backend::Biber, &for_a, &|_| false, &|_| true);
            let mut for_b = Known::default();
            for_b.add_linked_text(&a, true);
            (b, _, b_ledger) = merge(&b, "h", &b_entries, &b_ledger, keygen::DEFAULT_SCHEMA, Backend::Biber, &for_b, &|_| false, &|_| true);
        }
        let keys = |text: &str| bib::parse(text).entries.into_iter().map(|entry| entry.key).collect::<Vec<_>>();
        // The shared work lives in the file whose path sorts first, once.
        assert_eq!(keys(&a), ["kim2020shared"]);
        assert_eq!(keys(&b).len(), 1, "{b}");
        assert!(!keys(&b).contains(&"kim2020shared".to_string()), "{b}");
        let _ = (a_ledger, b_ledger);
    }

    #[test]
    fn a_source_another_linked_file_holds_goes_there_only() {
        // No DOI, no year: only the source id says it is the same work.
        let shared = source("z:S", "Shared Work", "");
        let entries = [shared.clone(), source("z:B", "Only in B", "")];
        let (a, _, _) = merge("", "h", &[shared], &Ledger::default(), keygen::DEFAULT_SCHEMA, Backend::Biber, &Known::default(), &|_| false, &|_| true);
        // b written first from a stale view, so it holds z:S too.
        let (b, _, b_ledger) = merge("", "h", &entries, &Ledger::default(), keygen::DEFAULT_SCHEMA, Backend::Biber, &Known::default(), &|_| false, &|_| true);
        let mut others = Known::default();
        // Under another key, as when b came second: only the id matches.
        others.add_linked_sources(source_marks(&a), true);
        let (b, _, b_ledger) = merge(&b, "h", &entries, &b_ledger, keygen::DEFAULT_SCHEMA, Backend::Biber, &others, &|_| false, &|_| true);
        let ids: Vec<String> = source_ids(&b).collect();
        assert_eq!(ids, ["z:B"], "{b}");
        // Stays out on the next round, and is not counted as deleted.
        let (b, _, b_ledger) = merge(&b, "h", &entries, &b_ledger, keygen::DEFAULT_SCHEMA, Backend::Biber, &others, &|_| false, &|_| true);
        assert_eq!(source_ids(&b).collect::<Vec<_>>(), ["z:B"]);
        assert!(!b_ledger.excluded.contains("z:S"));
    }

    #[test]
    fn five_hundred_changes_converge_and_keep_the_user_edit() {
        // A small deterministic generator: no crate for randomness.
        let mut seed: u64 = 7;
        let mut next = |below: u64| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) % below
        };
        let mut library: Vec<(usize, u32)> = (0..20).map(|n| (n, 0)).collect();
        let mut text = String::new();
        let mut ledger = Ledger::default();
        let to_entries = |library: &[(usize, u32)]| -> Vec<SourceEntry> {
            library.iter().map(|(n, version)| source(&format!("z:{n}"), &format!("Work number {n} version {version}"), "")).collect()
        };
        (text, _, ledger) = run(&text, &to_entries(&library), &ledger, &[]);
        // The user edits one entry once; it must never be overwritten.
        let edited_key = bib::parse(&text).entries[0].key.clone();
        text = text.replacen("author = {Kim, Ji}", "author = {Kim, Ji and Mine, My}", 1);
        let mut next_id = 20;
        for _ in 0..500 {
            match next(3) {
                0 => {
                    library.push((next_id, 0));
                    next_id += 1;
                }
                1 if library.len() > 5 => {
                    // Never the edited one, which the user keeps.
                    let at = 1 + next(library.len() as u64 - 1) as usize;
                    library.remove(at);
                }
                _ => {
                    let at = next(library.len() as u64) as usize;
                    library[at].1 += 1;
                }
            }
            (text, _, ledger) = run(&text, &to_entries(&library), &ledger, &[]);
        }
        let ids: HashSet<String> = source_ids(&text).collect();
        let want: HashSet<String> = library.iter().map(|(n, _)| format!("z:{n}")).collect();
        assert_eq!(ids, want);
        // Each entry is the newest version, except the one the user edited.
        let parsed = bib::parse(&text);
        assert_eq!(parsed.entries.len(), library.len());
        for (n, version) in &library[1..] {
            assert!(text.contains(&format!("Work number {n} version {version}}}")), "z:{n} at {version}");
        }
        assert!(text.contains("Kim, Ji and Mine, My"));
        assert!(parsed.entries.iter().any(|entry| entry.key == edited_key));
        // Settled: one more round changes nothing.
        let (again, ..) = run(&text, &to_entries(&library), &ledger, &[]);
        assert_eq!(again, text);
        let keys: HashSet<String> = parsed.entries.iter().map(|entry| entry.key.to_lowercase()).collect();
        assert_eq!(keys.len(), parsed.entries.len());
    }
}
