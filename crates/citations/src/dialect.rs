//! Writes an entry back out under a new key, in the fields the project's
//! backend reads. biber knows BibTeX's names (`journal`, `address`, `school`)
//! as aliases, so entries for biblatex stay as they are. BibTeX styles know
//! nothing of biblatex's `journaltitle`, `location` or `date`, so those are
//! renamed for them, or the bibliography would leave them out.

use crate::{
    bib::{Entry, Part},
    project::Backend,
};

const BIBTEX_NAMES: &[(&str, &str)] = &[("journaltitle", "journal"), ("location", "address")];

const MONTHS: [&str; 12] = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];

/// `entry` from `source`, written anew with `key`. Values stay exactly as
/// written, braces, `@string` names and all.
pub fn write(entry: &Entry, source: &str, key: &str, backend: Backend) -> String {
    let mut fields: Vec<(String, String)> = entry.fields.iter().map(|field| (field.name.clone(), source[field.value_range.clone()].trim().to_string())).collect();
    let mut kind = entry.kind.clone();
    if backend == Backend::Bibtex {
        for (name, _) in &mut fields {
            if let Some((_, plain)) = BIBTEX_NAMES.iter().find(|(biblatex, _)| biblatex == name) {
                *name = plain.to_string();
            }
            if name == "institution" && matches!(kind.as_str(), "phdthesis" | "mastersthesis" | "thesis") {
                *name = "school".to_string();
            }
        }
        if kind == "online" {
            kind = "misc".to_string();
        }
        let has = |fields: &[(String, String)], name: &str| fields.iter().any(|(field, _)| field == name);
        if let Some(position) = fields.iter().position(|(name, _)| name == "date") {
            let date = plain_text(entry, "date", &fields[position].1);
            let mut parts = date.split(['-', '/']);
            let year = parts.next().filter(|year| year.len() == 4 && year.chars().all(|ch| ch.is_ascii_digit())).map(str::to_string);
            let month = parts.next().and_then(|month| month.parse::<usize>().ok()).filter(|month| (1..=12).contains(month));
            if let Some(year) = year {
                fields.remove(position);
                if !has(&fields, "year") {
                    fields.insert(position, ("year".to_string(), format!("{{{year}}}")));
                }
                if let Some(month) = month.filter(|_| !has(&fields, "month")) {
                    fields.insert(position + 1, ("month".to_string(), MONTHS[month - 1].to_string()));
                }
            }
        }
    }
    let width = fields.iter().map(|(name, _)| name.len()).max().unwrap_or(0);
    let mut out = format!("@{kind}{{{key},\n");
    for (name, value) in &fields {
        out.push_str(&format!("  {name:width$} = {value},\n"));
    }
    out.push_str("}\n");
    out
}

/// The text of a value for reading a date: braces and quotes gone.
fn plain_text(entry: &Entry, name: &str, written: &str) -> String {
    match entry.field(name).map(|field| field.value.parts.as_slice()) {
        Some([Part::Text(text)]) => text.trim().to_string(),
        _ => written.trim_matches(['{', '}', '"', ' ']).to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bib;

    fn rewrite(text: &str, backend: Backend) -> String {
        let bib = bib::parse(text);
        write(&bib.entries[0], text, "new2024", backend)
    }

    #[test]
    fn biblatex_keeps_every_field_as_written() {
        let text = "@article{old, journal = jss, title = {The {DNA} of \"Things\"}, year = 2024}";
        assert_eq!(rewrite(text, Backend::Biber), "@article{new2024,\n  journal = jss,\n  title   = {The {DNA} of \"Things\"},\n  year    = 2024,\n}\n");
        assert_eq!(rewrite(text, Backend::Typst), rewrite(text, Backend::Biber));
    }

    #[test]
    fn bibtex_gets_its_own_names_and_a_year() {
        let text = "@online{old, journaltitle = {J}, location = {Bonn}, date = {2021-03-04}, url = {https://x.org}}";
        assert_eq!(rewrite(text, Backend::Bibtex), "@misc{new2024,\n  journal = {J},\n  address = {Bonn},\n  year    = {2021},\n  month   = mar,\n  url     = {https://x.org},\n}\n");
    }

    #[test]
    fn bibtex_keeps_a_year_that_is_there_and_school_for_theses() {
        let text = "@phdthesis{old, institution = {MIT}, year = {2020}, date = {2020}}";
        assert_eq!(rewrite(text, Backend::Bibtex), "@phdthesis{new2024,\n  school = {MIT},\n  year   = {2020},\n}\n");
    }
}
