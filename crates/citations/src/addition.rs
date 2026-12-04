//! A new entry for the project's own bibliography, as an add-on brings it:
//! checked against what is there, given a key once, and written in the fields
//! the backend reads. Entries already in the file are never changed; when the
//! same work is there, its key is the answer.

use std::path::Path;

use crate::{
    bib,
    dialect,
    index::CitationIndex,
    project::Backend,
    keygen::{self, Parts},
    text::{clean, fold},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// `text` goes at the end of the bibliography.
    Added { key: String, text: String },
    /// The same work is there already, under `key`.
    Existing { key: String, reason: &'static str },
}

/// The bibliography new entries go into: the first `.bib` the project
/// declares that exists, is not `managed` and is not a system one.
pub fn target<'a>(index: &'a CitationIndex, root: &Path, managed: &dyn Fn(&Path) -> bool) -> Result<&'a Path, String> {
    let declared: Vec<&Path> = index.project.bibliographies.iter().filter(|bibliography| !bibliography.elsewhere).filter_map(|bibliography| bibliography.path.as_deref()).collect();
    let mut bibs = declared.iter().copied().filter(|path| path.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("bib")));
    if let Some(path) = bibs.find(|path| path.starts_with(root) && !managed(path)) {
        return Ok(path);
    }
    if declared.iter().any(|path| path.extension().is_some_and(|extension| extension == "yml" || extension == "yaml")) {
        return Err("This project's bibliography is a Hayagriva .yml file. Add a .bib file to #bibliography for new entries.".to_string());
    }
    if index.project.every_bib {
        return index
            .bib_files
            .iter()
            .map(|(path, _)| path.as_path())
            .find(|path| path.starts_with(root) && !managed(path) && path.extension().is_some_and(|extension| extension == "bib"))
            .ok_or_else(|| "The project declares no bibliography to add entries to.".to_string());
    }
    Err("The project declares no .bib file of its own to add entries to.".to_string())
}

/// The first line of a bibliography an add-on keeps, such as `zotero.bib`.
/// It tells the editor to dim its bookkeeping lines and to add nothing to it,
/// also while the add-on is off.
pub const MANAGED_MARK: &str = "% editor:managed";

/// Whether the bibliography with this text is one an add-on keeps.
pub fn is_managed(text: &str) -> bool {
    text.trim_start_matches('\u{feff}').starts_with(MANAGED_MARK)
}

/// `bibtex` under the line that marks it as kept by `addon`, with `note` for
/// whoever opens the file.
pub fn managed_text(addon: &str, note: &str, bibtex: &str) -> String {
    let note: String = note.chars().map(|ch| if ch.is_control() { ' ' } else { ch }).collect();
    format!("{MANAGED_MARK} by {addon}. {note}\n\n{}", bibtex.trim_start())
}

fn doi_of(text: &str) -> String {
    let doi = clean(text).trim().to_lowercase();
    ["https://doi.org/", "http://doi.org/", "https://dx.doi.org/", "http://dx.doi.org/", "doi:"].iter().fold(doi, |doi, prefix| doi.strip_prefix(prefix).map(str::to_string).unwrap_or(doi))
}

fn title_of(text: &str) -> String {
    fold(&clean(text)).chars().filter(|ch| ch.is_alphanumeric()).collect()
}

/// What makes two entries the same work.
struct Work {
    key: String,
    /// Whether a linked bibliography being written gives this key up to
    /// the entry here, so that no key is in the project twice.
    claims: bool,
    doi: String,
    title: String,
    year: String,
}

/// The entries a new one is checked against: the index, and the target file
/// as it is now, which may be newer than the index.
#[derive(Default)]
pub struct Known {
    works: Vec<Work>,
    /// Source ids (`% source:` marks) other linked bibliographies hold, the
    /// key each has there, and whether that file wins them, as `claims`
    /// decides for keys.
    sources: Vec<(String, String, bool)>,
}

impl Known {
    pub fn of_index(index: &CitationIndex) -> Self {
        Self::of_index_except(index, None)
    }

    /// As `of_index`, without the entries of the file `except`, such as a
    /// bibliography that is being written anew.
    pub fn of_index_except(index: &CitationIndex, except: Option<&Path>) -> Self {
        let works = index
            .entries
            .iter()
            .filter(|entry| except.is_none_or(|except| entry.path.as_path() != except))
            .map(|entry| Work { key: entry.key.clone(), claims: true, doi: doi_of(&entry.doi), title: title_of(&entry.title), year: entry.year.chars().take(4).collect() })
            .collect();
        Self { works, sources: Vec::new() }
    }

    /// As `of_index_except` for the linked bibliography `this`: another
    /// linked one (`linked` says which) keeps a key both have only when its
    /// path sorts first, so two of them never take a work from each other.
    pub fn for_linked(index: &CitationIndex, this: &Path, linked: impl Fn(&Path) -> bool) -> Self {
        let mut known = Self::of_index_except(index, Some(this));
        for (work, entry) in known.works.iter_mut().zip(index.entries.iter().filter(|entry| entry.path.as_path() != this)) {
            work.claims = !linked(&entry.path) || entry.path.as_path() < this;
        }
        known
    }

    /// The sources (id and key) another linked bibliography holds; `first`
    /// when it wins them, as its path sorts first.
    pub fn add_linked_sources(&mut self, marks: impl IntoIterator<Item = (String, String)>, first: bool) {
        self.sources.extend(marks.into_iter().map(|(id, key)| (id, key, first)));
    }

    /// The key under which another linked bibliography holds the source
    /// `id`, so that a new entry for it does not go here.
    pub fn holds_source(&self, id: &str) -> Option<&str> {
        self.sources.iter().find(|(held, ..)| held == id).map(|(_, key, _)| key.as_str())
    }

    /// Whether this one must give the source `id` up to another that holds
    /// it and wins.
    pub fn claims_source(&self, id: &str) -> bool {
        self.sources.iter().any(|(held, _, first)| *first && held == id)
    }

    /// Whether a linked bibliography must give `key` up: another file has
    /// it, and that file wins.
    pub fn claims(&self, key: &str) -> bool {
        self.works.iter().any(|work| work.claims && work.key.eq_ignore_ascii_case(key))
    }

    /// Adds the entries of a bibliography's text.
    pub fn add_text(&mut self, text: &str) {
        for entry in bib::parse(text).entries {
            let work = work_of(&entry, text);
            if !self.works.iter().any(|known| known.key == work.key) {
                self.works.push(work);
            }
        }
    }

    /// As `add_text` for another linked bibliography, which wins a key only
    /// when `first`.
    #[cfg(test)]
    pub(crate) fn add_linked_text(&mut self, text: &str, first: bool) {
        for entry in bib::parse(text).entries {
            self.works.push(Work { claims: first, ..work_of(&entry, text) });
        }
    }

    fn has_key(&self, key: &str) -> Option<&Work> {
        self.works.iter().find(|work| work.key.eq_ignore_ascii_case(key))
    }

    /// Whether a key is in use, ignoring case as BibTeX does.
    pub fn is_taken(&self, key: &str) -> bool {
        self.has_key(key).is_some()
    }

    /// The key of the same work, if the project has it: by DOI, else by
    /// title and year, as `add` decides.
    pub fn same_work(&self, doi: &str, title: &str, year: &str) -> Option<&str> {
        let (doi, title) = (doi_of(doi), title_of(title));
        let year: String = year.chars().take(4).collect();
        self.works
            .iter()
            .find(|work| !doi.is_empty() && work.doi == doi)
            .or_else(|| (title.len() >= 12 && !year.is_empty()).then(|| self.works.iter().find(|work| work.year == year && work.title == title)).flatten())
            .map(|work| work.key.as_str())
    }
}

fn work_of(entry: &bib::Entry, text: &str) -> Work {
    let field = |name: &str| entry.field(name).map(|field| text[field.value_range.clone()].trim().trim_matches(['{', '}', '"']).to_string()).unwrap_or_default();
    Work { key: entry.key.clone(), claims: true, doi: doi_of(&field("doi")), title: title_of(&field("title")), year: Parts::of(entry, text).year }
}

/// `bibtex` holds one entry. `key` keeps the key it is cited under, else the
/// schema makes one.
pub fn add(known: &Known, backend: Backend, bibtex: &str, key: Option<&str>, schema: &str) -> Result<Outcome, String> {
    let parsed = bib::parse(bibtex);
    let entry = parsed.entries.first().ok_or_else(|| "No BibTeX entry in what the add-on sent.".to_string())?;
    let new = work_of(entry, bibtex);
    if let Some(existing) = key.and_then(|key| known.has_key(key)) {
        // The key is there: the same work, or one the new entry cannot be told
        // from, is cited by it. Another work keeps it, and this one gets a key
        // of its own.
        let same_doi = !new.doi.is_empty() && existing.doi == new.doi;
        let other_doi = !new.doi.is_empty() && !existing.doi.is_empty() && existing.doi != new.doi;
        let other_title = new.title.len() >= 12 && !existing.title.is_empty() && existing.title != new.title;
        if same_doi || !(other_doi || other_title) {
            return Ok(Outcome::Existing { key: existing.key.clone(), reason: "key" });
        }
        let key = keygen::make(schema, &Parts::of(entry, bibtex), |candidate| known.has_key(candidate).is_some());
        let text = dialect::write(entry, bibtex, &key, backend);
        return Ok(Outcome::Added { key, text });
    }
    if let Some(existing) = known.works.iter().find(|work| !new.doi.is_empty() && work.doi == new.doi) {
        return Ok(Outcome::Existing { key: existing.key.clone(), reason: "DOI" });
    }
    if new.title.len() >= 12
        && !new.year.is_empty()
        && let Some(existing) = known.works.iter().find(|work| work.year == new.year && work.title == new.title)
    {
        return Ok(Outcome::Existing { key: existing.key.clone(), reason: "title and year" });
    }
    let key = match key {
        Some(key) => key.to_string(),
        None => keygen::make(schema, &Parts::of(entry, bibtex), |candidate| known.has_key(candidate).is_some()),
    };
    let text = dialect::write(entry, bibtex, &key, backend);
    Ok(Outcome::Added { key, text })
}

/// `text` with `entry` at its end, one empty line between, and nothing before
/// it changed.
pub fn append(text: &str, entry: &str) -> String {
    let mut out = String::with_capacity(text.len() + entry.len() + 2);
    out.push_str(text);
    if !out.is_empty() {
        let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
        if !out.ends_with('\n') {
            out.push_str(newline);
        }
        if !out.ends_with("\n\n") && !out.ends_with("\r\n\r\n") {
            out.push_str(newline);
        }
        out.push_str(&if newline == "\r\n" { entry.replace('\n', "\r\n") } else { entry.to_string() });
    } else {
        out.push_str(entry);
    }
    out
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;
    use crate::index::{self, Cache, Inputs};

    fn index_of(dir: &Path, main: &str, bib: &str) -> CitationIndex {
        std::fs::write(dir.join("main.tex"), main).unwrap();
        std::fs::write(dir.join("refs.bib"), bib).unwrap();
        let open = HashMap::new();
        let tree = || vec![dir.join("main.tex"), dir.join("refs.bib")];
        let inputs = Inputs { root: dir, main: Some(dir.join("main.tex")), active: None, open: &open, tree: &tree, system_bib: &|_| None };
        index::build(&mut Cache::default(), &inputs)
    }

    const MAIN: &str = "\\documentclass{article}\\usepackage[style=apa]{biblatex}\\addbibresource{refs.bib}\\begin{document}\\parencite{kim2020data}\\end{document}";
    const BIB: &str = "@article{kim2020data,\n  author = {Kim, Ji},\n  title = {Data and Its Discontents},\n  doi = {10.1/ABC},\n  year = {2020},\n}\n";

    #[test]
    fn new_work_gets_a_schema_key_and_biblatex_fields_stay() {
        let dir = tempfile::tempdir().unwrap();
        let index = index_of(dir.path(), MAIN, BIB);
        let outcome = add(&Known::of_index(&index), Backend::Biber, "@article{ZOTERO123, author = {Kim, Ji}, title = {Data Again}, journaltitle = {J}, date = {2020}}", None, keygen::DEFAULT_SCHEMA).unwrap();
        assert_eq!(outcome, Outcome::Added { key: "kim2020dataa".into(), text: "@article{kim2020dataa,\n  author       = {Kim, Ji},\n  title        = {Data Again},\n  journaltitle = {J},\n  date         = {2020},\n}\n".into() });
    }

    #[test]
    fn the_same_work_answers_with_the_key_it_has() {
        let dir = tempfile::tempdir().unwrap();
        let index = index_of(dir.path(), MAIN, BIB);
        let by_doi = add(&Known::of_index(&index), Backend::Biber, "@article{x, title = {Other}, doi = {https://doi.org/10.1/abc}}", None, keygen::DEFAULT_SCHEMA).unwrap();
        assert_eq!(by_doi, Outcome::Existing { key: "kim2020data".into(), reason: "DOI" });
        let by_title = add(&Known::of_index(&index), Backend::Biber, "@article{x, title = {Data and its {D}iscontents}, year = 2020}", None, keygen::DEFAULT_SCHEMA).unwrap();
        assert_eq!(by_title, Outcome::Existing { key: "kim2020data".into(), reason: "title and year" });
        let by_key = add(&Known::of_index(&index), Backend::Biber, "@article{x, title = {New}}", Some("KIM2020DATA"), keygen::DEFAULT_SCHEMA).unwrap();
        assert_eq!(by_key, Outcome::Existing { key: "kim2020data".into(), reason: "key" });
    }

    #[test]
    fn a_key_of_another_work_is_never_reused() {
        let dir = tempfile::tempdir().unwrap();
        let index = index_of(dir.path(), MAIN, BIB);
        let outcome = add(&Known::of_index(&index), Backend::Biber, "@article{z, author = {Kim, Ji}, title = {Something Else Entirely}, doi = {10.9/other}, year = 2020}", Some("kim2020data"), keygen::DEFAULT_SCHEMA).unwrap();
        assert!(matches!(&outcome, Outcome::Added { key, .. } if key == "kim2020something"), "{outcome:?}");
        let same = add(&Known::of_index(&index), Backend::Biber, "@article{z, title = {Data and Its Discontents}, doi = {10.1/abc}}", Some("kim2020data"), keygen::DEFAULT_SCHEMA).unwrap();
        assert_eq!(same, Outcome::Existing { key: "kim2020data".into(), reason: "key" });
    }

    #[test]
    fn a_missing_key_is_kept_as_cited() {
        let dir = tempfile::tempdir().unwrap();
        let index = index_of(dir.path(), MAIN, BIB);
        let outcome = add(&Known::of_index(&index), Backend::Biber, "@book{x, title = {Fresh}, year = 2001}", Some("fehlt2024"), keygen::DEFAULT_SCHEMA).unwrap();
        assert!(matches!(outcome, Outcome::Added { key, .. } if key == "fehlt2024"));
    }

    #[test]
    fn the_target_is_the_declared_bib_unless_managed() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let index = index_of(&root, MAIN, BIB);
        assert_eq!(target(&index, &root, &|_| false).unwrap(), root.join("refs.bib"));
        assert!(target(&index, &root, &|path: &Path| path.ends_with("refs.bib")).is_err());
    }

    #[test]
    fn the_file_on_disk_counts_before_the_index_knows_it() {
        let dir = tempfile::tempdir().unwrap();
        let index = index_of(dir.path(), MAIN, BIB);
        let mut known = Known::of_index(&index);
        known.add_text("@article{kim2020dataa, title = {Data Again and Again}, date = {2020}}");
        let outcome = add(&known, Backend::Biber, "@article{z, author = {Kim, Ji}, title = {Data again and again}, date = {2020}}", None, keygen::DEFAULT_SCHEMA).unwrap();
        assert_eq!(outcome, Outcome::Existing { key: "kim2020dataa".into(), reason: "title and year" });
    }

    #[test]
    fn managed_files_are_marked_in_their_first_line() {
        let text = managed_text("editor-zotero", "Edit in Zotero.\nNot here.", "\n@book{x,}\n");
        assert_eq!(text, "% editor:managed by editor-zotero. Edit in Zotero. Not here.\n\n@book{x,}\n");
        assert!(is_managed(&text));
        assert!(is_managed(&format!("\u{feff}{text}")));
        assert!(!is_managed("@book{x,}\n% editor:managed"));
        assert_eq!(bib::parse(&text).entries.len(), 1);
    }

    #[test]
    fn appending_changes_nothing_before() {
        assert_eq!(append("@a{x,}", "@b{y,}\n"), "@a{x,}\n\n@b{y,}\n");
        assert_eq!(append("@a{x,}\n\n", "@b{y,}\n"), "@a{x,}\n\n@b{y,}\n");
        assert_eq!(append("@a{x,}\r\n", "@b{y,\n}\n"), "@a{x,}\r\n\r\n@b{y,\r\n}\r\n");
        assert_eq!(append("", "@b{y,}\n"), "@b{y,}\n");
        let before = "% mine\n@a{x, title = {Hand {Made}}}";
        assert!(append(before, "@b{y,}\n").starts_with(before));
    }
}
