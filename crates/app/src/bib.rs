//! The citation picker's view of the bibliographies, on top of the
//! `citations` crate, which reads them.

use std::{collections::HashMap, sync::Arc};

use citations::index::{CitationIndex, IndexedEntry};
pub use citations::text::{clean, fold};

use crate::picker::PickerItem;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Entry {
    pub key: String,
    /// `Müller`, `Müller and Schmidt` or `Müller et al.`, as natbib writes them.
    pub authors: String,
    pub year: String,
    pub title: String,
    pub venue: String,
    /// Such as `article`, in lowercase.
    pub kind: String,
    pub doi: String,
    pub url: String,
    /// The entry as written, from `@` to its closing brace.
    pub raw: String,
}

/// The entries of one `.bib` file, with its own `@string`s resolved.
pub fn parse(text: &str) -> Vec<Entry> {
    let bib = citations::bib::parse(text);
    let mut macros: HashMap<String, String> = HashMap::new();
    let mut strings = bib.strings.iter().peekable();
    let mut entries = Vec::new();
    for entry in bib.entries.iter().filter(|entry| !entry.key.is_empty()) {
        while let Some(string) = strings.next_if(|string| string.range.start < entry.range.start) {
            let value = string.value.resolve(&macros, &mut Vec::new());
            macros.insert(string.name.clone(), value);
        }
        let fields: HashMap<&str, String> = entry.fields.iter().map(|field| (field.name.as_str(), field.value.resolve(&macros, &mut Vec::new()))).collect();
        let field = |names: &[&str]| names.iter().find_map(|name| fields.get(name).cloned()).unwrap_or_default();
        let year = match field(&["year"]) {
            year if year.is_empty() => field(&["date"]).chars().take(4).collect(),
            year => clean(&year),
        };
        entries.push(Entry {
            key: entry.key.clone(),
            authors: citations::text::authors(&field(&["author", "editor"])),
            year,
            title: clean(&field(&["title"])),
            venue: clean(&field(&["journal", "journaltitle", "booktitle", "publisher", "school", "institution"])),
            doi: field(&["doi"]).trim().to_string(),
            url: field(&["url"]).trim().to_string(),
            kind: entry.kind.clone(),
            raw: text[entry.range.clone()].to_string(),
        });
    }
    entries
}

/// One entry of the index as a picker row.
pub fn item(entry: &IndexedEntry) -> PickerItem {
    let summary = entry.summary();
    let detail = entry.detail();
    PickerItem {
        path: entry.path.to_path_buf(),
        label: entry.key.clone(),
        position: None,
        summary: (!summary.is_empty()).then_some(summary),
        detail: (!detail.is_empty()).then_some(detail),
    }
}

/// What the citation picker lists: every entry of the index, in its order,
/// with what add-ons offer and the labels Typst cites with `@`.
pub struct CitationRows {
    index: Arc<CitationIndex>,
    pub rows: Vec<PickerItem>,
    /// Where each key of the index is among the rows.
    positions: HashMap<String, usize>,
    /// Rows the index does not know, searched on their own.
    others: Vec<PickerItem>,
    /// Their key and detail folded for search, once.
    others_folded: Vec<String>,
    /// Where each of them is, by label.
    others_position: HashMap<String, usize>,
    /// Which of them add-ons offer: matched by whole words, never loosely.
    offered_labels: std::collections::HashSet<String>,
    /// For a source an add-on offers: the key it will get, which the row
    /// shows, and the key the add-on knows it by.
    offered_by_label: HashMap<String, String>,
    label_by_offered: HashMap<String, String>,
    /// Sources an add-on offers that the project has already, by the
    /// add-on's key: the key the project has them under.
    in_project: HashMap<String, String>,
    /// What kind of work an offered row is, in the add-on's words, by label.
    offered_kinds: HashMap<String, String>,
    /// What an add-on says of a source the project lacks, by label.
    offered_works: HashMap<String, OfferedWork>,
}

/// The details of a source the project lacks, as the picker shows them.
#[derive(Clone, Debug, Default)]
pub struct OfferedWork {
    /// As BibTeX writes them: `Last, First and Last, First`.
    pub authors: String,
    pub title: String,
    pub year: String,
    pub doi: String,
}

/// The drawn icon for a kind of work, in BibTeX's words (`article`) or
/// Zotero's (`journalArticle`).
pub fn item_icon(kind: &str) -> &'static str {
    match kind.to_ascii_lowercase().as_str() {
        "article" | "journalarticle" | "magazinearticle" | "newspaperarticle" | "periodical" | "suppperiodical" | "preprint" => "item-article",
        "book" | "mvbook" | "booklet" | "collection" | "mvcollection" | "proceedings" | "mvproceedings" | "reference" | "mvreference" => "book",
        "incollection" | "inbook" | "booksection" | "bookinbook" | "suppbook" | "suppcollection" | "inreference" | "encyclopediaarticle" | "dictionaryentry" => "item-chapter",
        "thesis" | "phdthesis" | "mastersthesis" => "item-thesis",
        "inproceedings" | "conference" | "conferencepaper" | "presentation" | "report" | "techreport" | "manual" | "standard" | "patent" => "item-paper",
        "online" | "www" | "electronic" | "webpage" | "blogpost" | "forumpost" => "item-web",
        "dataset" | "software" | "computerprogram" => "item-data",
        _ => "file",
    }
}

/// Whether `text` holds `query` as it is, or each of its words at the start
/// of a word, as `kim data` finds `Kim 2020. Data and its discontents`.
fn holds_words(text: &str, query: &str) -> bool {
    text.contains(query)
        || query.split_whitespace().all(|word| text.match_indices(word).any(|(at, _)| at == 0 || !text[..at].ends_with(|ch: char| ch.is_alphanumeric())))
}

impl CitationRows {
    /// `offered` are the add-ons' sources. One the project has already shows
    /// once, as the project's entry. A new one shows the key it will get
    /// under `schema`, unless the add-on keeps its own keys.
    pub fn new(index: Arc<CitationIndex>, offered: Vec<addon_api::CitationEntry>, labels: Vec<PickerItem>, schema: &str) -> Self {
        let indexed: Vec<PickerItem> = index.search("", usize::MAX).into_iter().map(item).collect();
        let known = indexed.len();
        let project = citations::addition::Known::of_index(&index);
        let (mut offered_by_label, mut label_by_offered, mut in_project) = (HashMap::new(), HashMap::new(), HashMap::new());
        let mut plain = Vec::new();
        let mut offered_kinds = HashMap::new();
        let mut offered_works = HashMap::new();
        for entry in offered {
            let kind = entry.item_type.clone();
            let described = !entry.title.is_empty() || !entry.doi.is_empty();
            if entry.bibtex.is_none() || !described {
                // A key the add-on knows the project by, or one to cite as it is.
                if !kind.is_empty() {
                    offered_kinds.insert(entry.key.clone(), kind);
                }
                plain.push((entry.key, entry.detail));
                continue;
            }
            if let Some(existing) = project.same_work(&entry.doi, &entry.title, &entry.year) {
                in_project.insert(entry.key, existing.to_string());
                continue;
            }
            // A key in use by another work is never shown for this one.
            let taken = |candidate: &str| project.is_taken(candidate) || offered_by_label.contains_key(candidate);
            let label = if entry.keep_key {
                citations::keygen::make(&entry.key, &citations::keygen::Parts::default(), taken)
            } else {
                let parts = citations::keygen::Parts::from_fields(&entry.authors, &entry.year, &entry.title);
                citations::keygen::make(schema, &parts, taken)
            };
            offered_by_label.insert(label.clone(), entry.key.clone());
            label_by_offered.insert(entry.key, label.clone());
            offered_works.insert(
                label.clone(),
                OfferedWork { authors: entry.authors.clone(), title: entry.title.clone(), year: entry.year.clone(), doi: entry.doi.clone() },
            );
            if !kind.is_empty() {
                offered_kinds.insert(label.clone(), kind);
            }
            plain.push((label, entry.detail));
        }
        let offered_labels = plain.iter().map(|(label, _)| label.clone()).collect();
        let mut rows = crate::picker::merge_citations(indexed, plain);
        rows.extend(labels);
        let positions = rows[..known].iter().enumerate().map(|(position, row)| (row.label.clone(), position)).collect();
        let others = rows[known..].to_vec();
        let others_folded = others.iter().map(|row| citations::text::fold(&format!("{} {}", row.label, row.detail.as_deref().unwrap_or("")))).collect();
        let others_position = others.iter().enumerate().map(|(position, row)| (row.label.clone(), position)).collect();
        Self { index, rows, positions, others, others_folded, others_position, offered_labels, offered_by_label, label_by_offered, in_project, offered_kinds, offered_works }
    }

    /// The icon of a row: the kind of work of the project's entry, or what
    /// the add-on says, and a quote for a Typst label.
    pub fn icon(&self, label: &str) -> &'static str {
        match self.index.entry(label) {
            Some(entry) => item_icon(&entry.kind),
            None => self.offered_kinds.get(label).map_or(if self.offered_labels.contains(label) { "file" } else { "link" }, |kind| item_icon(kind)),
        }
    }

    /// What an add-on says of the source of this row, when the project lacks it.
    pub fn offered_work(&self, label: &str) -> Option<&OfferedWork> {
        self.offered_works.get(label)
    }

    /// Whether this row is a source an add-on offers that the project lacks.
    pub fn is_offered(&self, label: &str) -> bool {
        self.offered_by_label.contains_key(label)
    }

    /// The key an add-on knows the source of this row by, if an add-on
    /// offers it and the project lacks it.
    pub fn offered_key(&self, label: &str) -> Option<&str> {
        self.offered_by_label.get(label).map(String::as_str)
    }

    /// The rows that match `query`, without the keys in `cited`: the index's
    /// search first, then what add-ons found for the query elsewhere, such as
    /// in a PDF, then looser matches. At most as many as the list shows.
    pub fn matches_with(&self, query: &str, cited: &[String], hits: &[(String, String)]) -> Vec<PickerItem> {
        let wanted = |row: &&PickerItem| !cited.contains(&row.label);
        let limit = crate::picker::MAX_RESULTS;
        if query.trim().is_empty() {
            return self.rows.iter().filter(wanted).take(limit).cloned().collect();
        }
        let mut seen: std::collections::HashSet<&str> = cited.iter().map(String::as_str).collect();
        let mut found: Vec<PickerItem> = Vec::with_capacity(limit);
        let add = |row: &PickerItem, found: &mut Vec<PickerItem>, seen: &mut std::collections::HashSet<&str>| -> bool {
            // `seen` borrows labels of rows that live as long as `self`.
            if found.len() < limit && !seen.contains(row.label.as_str()) {
                found.push(row.clone());
                return true;
            }
            false
        };
        for entry in self.index.search(query, limit + cited.len()) {
            if let Some(&position) = self.positions.get(&entry.key) {
                let row = &self.rows[position];
                if add(row, &mut found, &mut seen) {
                    seen.insert(row.label.as_str());
                }
            }
        }
        // Offered rows whose key, authors or title hold the query word for
        // word come before sources that hold it only in their PDF, which keep
        // some room of their own.
        let room = limit - hits.len().min(limit / 4);
        let folded = citations::text::fold(query.trim());
        if !folded.is_empty() {
            for (row, text) in self.others.iter().zip(&self.others_folded) {
                if found.len() >= room {
                    break;
                }
                if holds_words(text, &folded) && add(row, &mut found, &mut seen) {
                    seen.insert(row.label.as_str());
                }
            }
        }
        for (offered, snippet) in hits {
            // The row of that source: the project's entry, or the offered one.
            let row = match self.in_project.get(offered) {
                Some(key) => self.positions.get(key).map(|position| &self.rows[*position]),
                None => self.label_by_offered.get(offered).and_then(|label| self.others_position.get(label)).map(|position| &self.others[*position]),
            };
            let Some(row) = row else {
                continue;
            };
            if found.len() >= limit || seen.contains(row.label.as_str()) {
                continue;
            }
            let mut shown = row.clone();
            if !snippet.is_empty() {
                shown.summary = shown.detail.take();
                shown.detail = Some(snippet.clone());
            }
            found.push(shown);
            seen.insert(row.label.as_str());
        }
        if found.len() < limit {
            // Letters in order find a Typst label; for sources they find noise.
            for row in crate::picker::match_entries(&self.others, query) {
                if found.len() >= limit {
                    break;
                }
                if !seen.contains(row.label.as_str()) && !self.offered_labels.contains(&row.label) {
                    found.push(row);
                }
            }
        }
        found
    }

    /// The entry behind a row, for the details beside the list.
    pub fn entry(&self, key: &str) -> Option<&IndexedEntry> {
        self.index.entry(key)
    }

    /// How many rows there are in all.
    pub fn len(&self) -> usize {
        self.rows.len()
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    fn offered(count: usize) -> Vec<addon_api::CitationEntry> {
        (0..count)
            .map(|number| addon_api::CitationEntry {
                key: format!("zotero:K{number}"),
                detail: format!("Author{} et al. 20{:02}. Knowledge graphs in practice volume {number}. Journal", number % 300, number % 30),
                bibtex: Some(format!("@article{{x{number}, title = {{Knowledge graphs in practice volume {number}}}}}")),
                keep_key: false,
                doi: if number % 3 == 0 { format!("10.1/{number}") } else { String::new() },
                title: format!("Knowledge graphs in practice volume {number}"),
                year: format!("20{:02}", number % 30),
                authors: format!("Author{}, Ann and Other, Bo", number % 300),
                item_type: "journalArticle".into(),
            })
            .collect()
    }

    #[test]
    fn offered_sources_show_the_key_they_will_get_and_the_project_entry_once() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("main.tex"), "\\addbibresource{refs.bib}\\cite{kim2020data}").unwrap();
        std::fs::write(dir.path().join("refs.bib"), "@article{kim2020data, author = {Kim, Ji}, title = {Data and Its Discontents}, doi = {10.1/abc}, year = 2020}").unwrap();
        let open = HashMap::new();
        let tree = || vec![dir.path().join("main.tex"), dir.path().join("refs.bib")];
        let inputs = citations::index::Inputs { root: dir.path(), main: Some(dir.path().join("main.tex")), active: None, open: &open, tree: &tree, system_bib: &|_| None };
        let index = Arc::new(citations::index::build(&mut citations::index::Cache::default(), &inputs));
        let entry = |key: &str, title: &str, doi: &str| addon_api::CitationEntry {
            key: key.into(),
            detail: title.into(),
            bibtex: Some("@article{x,}".into()),
            keep_key: false,
            doi: doi.into(),
            title: title.into(),
            year: "2020".into(),
            authors: "Kim, Ji".into(),
            item_type: if title == "Data Again" { "bookSection".into() } else { String::new() },
        };
        let rows = CitationRows::new(
            index,
            vec![entry("zotero:A", "Data and its discontents", "https://doi.org/10.1/ABC"), entry("zotero:B", "Data Again", ""), entry("zotero:C", "Data Once More", "")],
            Vec::new(),
            citations::keygen::DEFAULT_SCHEMA,
        );
        let labels: Vec<&str> = rows.rows.iter().map(|row| row.label.as_str()).collect();
        assert_eq!(labels, ["kim2020data", "kim2020dataa", "kim2020datab"]);
        assert_eq!(rows.offered_key("kim2020datab"), Some("zotero:C"));
        // Each row shows what kind of work it is, and which come from an add-on.
        assert_eq!(rows.icon("kim2020data"), "item-article");
        assert_eq!(rows.icon("kim2020dataa"), "item-chapter");
        assert_eq!(rows.icon("kim2020datab"), "file");
        assert!(rows.is_offered("kim2020dataa") && !rows.is_offered("kim2020data"));
        assert_eq!(rows.offered_work("kim2020dataa").map(|work| work.title.as_str()), Some("Data Again"));
        // A full-text hit on the source the project has leads to its entry.
        let found = rows.matches_with("zzz", &[], &[("zotero:A".into(), "PDF: here".into())]);
        assert_eq!(found.iter().map(|row| row.label.as_str()).collect::<Vec<_>>(), ["kim2020data"]);
    }

    #[test]
    fn offered_sources_match_by_words_not_by_scattered_letters() {
        let index = Arc::new(CitationIndex::default());
        let entry = |key: &str, detail: &str| addon_api::CitationEntry { key: key.into(), detail: detail.into(), bibtex: Some("@misc{x,}".into()), title: detail.into(), ..Default::default() };
        let rows = CitationRows::new(index, vec![entry("zotero:A", "Erickson et al. 2025. LLM experimentation"), entry("zotero:B", "Corallo et al. 2023. Understanding Dark Data for the manufacturing industry")], Vec::new(), citations::keygen::DEFAULT_SCHEMA);
        let labels = |query: &str| rows.matches_with(query, &[], &[]).into_iter().map(|row| row.label).collect::<Vec<_>>();
        assert_eq!(labels("erickson").len(), 1);
        assert_eq!(labels("dark manu").len(), 1);
        assert!(labels("erck").is_empty());
    }

    /// `cargo test -p app --release offered_timings -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn offered_timings() {
        let index = Arc::new(CitationIndex::default());
        let entries = offered(10_000);
        let start = std::time::Instant::now();
        let rows = CitationRows::new(index, entries, Vec::new(), citations::keygen::DEFAULT_SCHEMA);
        println!("rows for 10000 offered: {:?}", start.elapsed());
        for query in ["k", "know", "author12 2021", "volume 9999", "zzzz"] {
            let start = std::time::Instant::now();
            let found = rows.matches_with(query, &[], &[]);
            println!("{query:?}: {} rows in {:?}", found.len(), start.elapsed());
        }
    }

    const BIB: &str = r#"
@comment{ignored, author = {Nobody}}
@string{tug = "TUGBoat"}
@article{mueller2024b,
  author = {M{\"u}ller, Anna and Schmidt, Ben and Ott, Carl},
  title  = {GPUI Rendering
            Pipelines},
  year   = 2024,
  journal = tug # " Extra",
}
@inproceedings(mueller2024a,
  author = "Anna M{\"u}ller and Ben Schmidt and others",
  title = "Efficient {Rust} Architectures",
  date = {2024-03-01},
  booktitle = {Proc. of {RustConf}},
)
@book{rossum, author = {Guido {van Rossum}}, title = {Python}, year = {1995}}
@misc{beethoven, author = {Ludwig van Beethoven and {Barnes and Noble}}, title = {Op.~1 --- Trios}}
"#;

    #[test]
    fn entries_have_authors_years_titles_and_venues() {
        let entries = parse(BIB);
        let keys: Vec<&str> = entries.iter().map(|entry| entry.key.as_str()).collect();
        assert_eq!(keys, ["mueller2024b", "mueller2024a", "rossum", "beethoven"]);
        assert_eq!(entries[0].authors, "Müller et al.");
        assert_eq!(entries[0].title, "GPUI Rendering Pipelines");
        assert_eq!(entries[0].year, "2024");
        assert_eq!(entries[0].venue, "TUGBoat Extra");
        assert_eq!((entries[1].authors.as_str(), entries[1].year.as_str()), ("Müller et al.", "2024"));
        assert_eq!(entries[1].venue, "Proc. of RustConf");
        assert_eq!(entries[2].authors, "van Rossum");
        assert_eq!(entries[3].authors, "van Beethoven and Barnes and Noble");
        assert_eq!(entries[3].title, "Op. 1 — Trios");
        assert_eq!(entries[2].kind, "book");
        assert_eq!(entries[2].raw, "@book{rossum, author = {Guido {van Rossum}}, title = {Python}, year = {1995}}");
    }

    #[test]
    fn entries_keep_their_doi_and_url() {
        let entries = parse("@article{a, doi = {10.1000/x1}, url = \"https://example.org/a\"}\n@misc(b, title = {B})");
        assert_eq!((entries[0].doi.as_str(), entries[0].url.as_str()), ("10.1000/x1", "https://example.org/a"));
        assert_eq!(entries[1].raw, "@misc(b, title = {B})");
    }

    /// One entry without its closing brace must not take the rest of the file with it.
    #[test]
    fn an_unclosed_entry_loses_only_itself() {
        let text = "@article{first, title = {One}, year = 2001}\n@article{broken, title = {Never closed, year = 2002\n\n@book{after, title = {Two}, year = 2003}\n@misc{last, title = {Three}}\n";
        let keys: Vec<String> = parse(text).into_iter().map(|entry| entry.key).collect();
        assert_eq!(keys, ["first", "broken", "after", "last"]);
    }
}
