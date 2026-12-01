//! Citation keys for new entries, from a schema such as `{author}{year}{word}`.
//! A key is made once, when an entry comes into a project, and never again:
//! changing it would break every `\cite` that uses it.

use crate::{
    bib::Entry,
    text::{clean, fold, last_name, split_names},
};

/// What `.editor.toml` uses when it names no `citation_key`.
pub const DEFAULT_SCHEMA: &str = "{author}{year}{word}";

/// Words a title starts with that say nothing about it.
const SMALL_WORDS: &[&str] = &[
    "a", "an", "the", "on", "of", "in", "for", "to", "and", "with", "at", "by", "from", "towards", "toward", "about", "is", "are", "how", "what", "why",
    "der", "die", "das", "ein", "eine", "einer", "zur", "zum", "und", "ueber", "von", "im", "le", "la", "les", "un", "une", "des", "du", "el", "los", "las",
];

/// The parts a schema can use.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Parts {
    /// The last name of the first author, else of the first editor.
    pub author: String,
    pub year: String,
    /// The first word of the title that says something.
    pub word: String,
}

impl Parts {
    /// From the fields of a parsed entry, as written in the file.
    pub fn of(entry: &Entry, source: &str) -> Self {
        let raw = |name: &str| entry.field(name).map(|field| strip_delimiters(&source[field.value_range.clone()]).to_string()).unwrap_or_default();
        let names = Some(raw("author")).filter(|text| !text.trim().is_empty()).unwrap_or_else(|| raw("editor"));
        let year = Some(raw("year")).filter(|text| !text.trim().is_empty()).unwrap_or_else(|| raw("date"));
        Self::from_fields(&names, &year, &raw("title"))
    }

    /// From the author (or editor) field, the year or date, and the title.
    pub fn from_fields(names: &str, year: &str, title: &str) -> Self {
        let author = split_names(names).first().map(|name| letters(&fold(&without_von(&last_name(name))))).unwrap_or_default();
        let year: String = clean(year).chars().filter(char::is_ascii_digit).take(4).collect();
        let year = if year.len() == 4 { year } else { String::new() };
        let word = clean(title).split(|ch: char| !ch.is_alphanumeric()).map(|word| letters(&fold(word))).find(|word| !word.is_empty() && !SMALL_WORDS.contains(&word.as_str())).unwrap_or_default();
        Self { author, year, word }
    }
}

/// `Beethoven` from `van Beethoven`: keys sort by the name people look for.
fn without_von(last: &str) -> String {
    let words: Vec<&str> = last.split_whitespace().collect();
    let from = words.iter().position(|word| !word.starts_with(char::is_lowercase)).unwrap_or(0);
    words[from..].join(" ")
}

/// Lowercase ASCII letters and digits only, as every BibTeX accepts in a key.
fn letters(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            'ø' => out.push('o'),
            'æ' => out.push_str("ae"),
            'œ' => out.push_str("oe"),
            'ł' => out.push('l'),
            'ð' => out.push('d'),
            'þ' => out.push_str("th"),
            ch if ch.is_ascii_alphanumeric() => out.push(ch.to_ascii_lowercase()),
            _ => {}
        }
    }
    out
}

/// A value without the braces or quotes around it.
fn strip_delimiters(value: &str) -> &str {
    let value = value.trim();
    value.strip_prefix('{').and_then(|inner| inner.strip_suffix('}')).or_else(|| value.strip_prefix('"').and_then(|inner| inner.strip_suffix('"'))).unwrap_or(value)
}

fn capitalized(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map(|first| first.to_ascii_uppercase().to_string() + chars.as_str()).unwrap_or_default()
}

/// The key the schema makes from `parts`, with `a`, `b`, … added while
/// `taken` says it is in use. `{Author}` and `{Word}` start uppercase.
pub fn make(schema: &str, parts: &Parts, taken: impl Fn(&str) -> bool) -> String {
    let mut base = schema.to_string();
    for (placeholder, value) in [
        ("{author}", parts.author.clone()),
        ("{Author}", capitalized(&parts.author)),
        ("{year}", parts.year.clone()),
        ("{word}", parts.word.clone()),
        ("{Word}", capitalized(&parts.word)),
    ] {
        base = base.replace(placeholder, &value);
    }
    // Whatever else the schema has must still be a valid key.
    base.retain(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | ':' | '.'));
    if base.is_empty() {
        base = "anon".to_string();
    }
    if !taken(&base) {
        return base;
    }
    (0usize..)
        .map(|mut number| {
            // a … z, aa … zz, as BibTeX labels count.
            let mut suffix = String::new();
            loop {
                suffix.insert(0, (b'a' + (number % 26) as u8) as char);
                if number < 26 {
                    break;
                }
                number = number / 26 - 1;
            }
            format!("{base}{suffix}")
        })
        .find(|key| !taken(key))
        .expect("an unused key")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bib;

    fn parts(text: &str) -> Parts {
        let bib = bib::parse(text);
        Parts::of(&bib.entries[0], text)
    }

    #[test]
    fn the_default_schema() {
        let parts = parts("@article{x, author = {M{\\\"u}ller, Anna and Schmidt, Bo}, title = {The Theory of Everything}, year = 2024}");
        assert_eq!(parts, Parts { author: "mueller".into(), year: "2024".into(), word: "theory".into() });
        assert_eq!(make(DEFAULT_SCHEMA, &parts, |_| false), "mueller2024theory");
    }

    #[test]
    fn first_last_names_and_von() {
        let parts = parts("@book{x, author = {Ludwig van Beethoven}, title = {Über die Musik}, date = {1810-03}}");
        assert_eq!(make(DEFAULT_SCHEMA, &parts, |_| false), "beethoven1810musik");
    }

    #[test]
    fn editor_when_no_author_and_anon_when_nothing() {
        let parts = parts("@collection{x, editor = {Øster, Kai}, title = {Essays}}");
        assert_eq!(make("{Author}{year}{Word}", &parts, |_| false), "OsterEssays");
        assert_eq!(make(DEFAULT_SCHEMA, &Parts::default(), |_| false), "anon");
    }

    #[test]
    fn collisions_count_on_like_bibtex_labels() {
        let parts = Parts { author: "kim".into(), year: "2020".into(), word: "data".into() };
        let taken = ["kim2020data", "kim2020dataa"];
        assert_eq!(make(DEFAULT_SCHEMA, &parts, |key| taken.contains(&key)), "kim2020datab");
        let all: Vec<String> = std::iter::once("kim2020data".to_string()).chain((b'a'..=b'z').map(|ch| format!("kim2020data{}", ch as char))).collect();
        assert_eq!(make(DEFAULT_SCHEMA, &parts, |key| all.iter().any(|taken| taken == key)), "kim2020dataaa");
    }

    #[test]
    fn schema_text_stays_but_not_what_keys_forbid() {
        let parts = Parts { author: "kim".into(), year: "2020".into(), word: "data".into() };
        assert_eq!(make("{author}_{year} {word}!", &parts, |_| false), "kim_2020data");
    }
}
