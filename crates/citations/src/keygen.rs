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
        let word = without_markup(&clean(title)).split(|ch: char| !ch.is_alphanumeric()).map(|word| letters(&fold(word))).find(|word| !word.is_empty() && !SMALL_WORDS.contains(&word.as_str())).unwrap_or_default();
        Self { author, year, word }
    }
}

/// A title without the markup Zotero keeps in it, such as `<i>Review</i>` or
/// `<span class="nocase">`: tags start with a letter or `/` and close soon.
fn without_markup(title: &str) -> String {
    let mut out = String::with_capacity(title.len());
    let mut rest = title;
    while let Some(open) = rest.find('<') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        let tag = after.starts_with(|ch: char| ch.is_ascii_alphabetic() || ch == '/');
        match after.find('>').filter(|close| tag && *close <= 60) {
            Some(close) => {
                out.push(' ');
                rest = &after[close + 1..];
            }
            None => {
                out.push('<');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// `Beethoven` from `van Beethoven`: keys sort by the name people look for.
fn without_von(last: &str) -> String {
    let words: Vec<&str> = last.split_whitespace().collect();
    let from = words.iter().position(|word| !word.starts_with(char::is_lowercase)).unwrap_or(0);
    words[from..].join(" ")
}

/// Lowercase ASCII letters and digits only, as every BibTeX accepts in a key.
/// Greek and Cyrillic are spelled in Latin letters, as names in those scripts
/// are in references (`Παπαδόπουλος` as `papadopoulos`, `Чайковский` as
/// `chaykovskiy`); scripts without a plain letter-by-letter spelling drop out.
fn letters(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().flat_map(char::to_lowercase).peekable();
    while let Some(ch) = chars.next() {
        // The Greek pairs that stand for one sound.
        if let Some(pair) = chars.peek().and_then(|next| greek_pair(ch, *next)) {
            chars.next();
            out.push_str(pair);
            continue;
        }
        match ch {
            'ø' => out.push('o'),
            'æ' => out.push_str("ae"),
            'œ' => out.push_str("oe"),
            'ł' => out.push('l'),
            'ð' | 'đ' => out.push('d'),
            'þ' => out.push_str("th"),
            'ı' => out.push('i'),
            'ħ' => out.push('h'),
            ch if ch.is_ascii_alphanumeric() => out.push(ch),
            ch => out.push_str(greek(ch).or_else(|| cyrillic(ch)).unwrap_or("")),
        }
    }
    out
}

/// `ου` as `ou`, `αυ` and `ευ` as `av` and `ev`, accents or not, and `γγ` as `ng`.
fn greek_pair(first: char, second: char) -> Option<&'static str> {
    let upsilon = matches!(second, 'υ' | 'ύ');
    match first {
        'γ' if second == 'γ' => Some("ng"),
        'ο' | 'ό' if upsilon => Some("ou"),
        'α' | 'ά' if upsilon => Some("av"),
        'ε' | 'έ' if upsilon => Some("ev"),
        _ => None,
    }
}

/// A lowercase Greek letter, also with its accents, in Latin letters.
fn greek(ch: char) -> Option<&'static str> {
    Some(match ch {
        'α' | 'ά' => "a",
        'β' => "v",
        'γ' => "g",
        'δ' => "d",
        'ε' | 'έ' => "e",
        'ζ' => "z",
        'η' | 'ή' | 'ι' | 'ί' | 'ϊ' | 'ΐ' => "i",
        'θ' => "th",
        'κ' => "k",
        'λ' => "l",
        'μ' => "m",
        'ν' => "n",
        'ξ' => "x",
        'ο' | 'ό' | 'ω' | 'ώ' => "o",
        'π' => "p",
        'ρ' => "r",
        'σ' | 'ς' => "s",
        'τ' => "t",
        'υ' | 'ύ' | 'ϋ' | 'ΰ' => "y",
        'φ' => "f",
        'χ' => "ch",
        'ψ' => "ps",
        _ => return None,
    })
}

/// A lowercase Cyrillic letter in Latin letters: Russian, Ukrainian,
/// Belarusian, Bulgarian, Serbian and Macedonian.
fn cyrillic(ch: char) -> Option<&'static str> {
    Some(match ch {
        'а' => "a",
        'б' => "b",
        'в' => "v",
        'г' | 'ґ' => "g",
        'д' => "d",
        'е' | 'ё' | 'э' => "e",
        'є' => "ye",
        'ж' => "zh",
        'з' => "z",
        'и' | 'і' => "i",
        'ї' => "yi",
        'й' | 'ы' => "y",
        'ј' => "j",
        'к' => "k",
        'л' => "l",
        'љ' => "lj",
        'м' => "m",
        'н' => "n",
        'њ' => "nj",
        'о' => "o",
        'п' => "p",
        'р' => "r",
        'с' => "s",
        'т' => "t",
        'у' | 'ў' => "u",
        'ф' => "f",
        'х' => "kh",
        'ц' => "ts",
        'ч' => "ch",
        'ш' => "sh",
        'щ' => "shch",
        'ъ' | 'ь' => "",
        'ю' => "yu",
        'я' => "ya",
        'ђ' => "dj",
        'ћ' => "c",
        'џ' | 'ѕ' => "dz",
        'ѓ' => "gj",
        'ќ' => "kj",
        _ => return None,
    })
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
/// `taken` says it is in use. `{Author}` and `{Word}` start uppercase. When
/// neither the name nor the title gives letters, as in Chinese or Arabic
/// script, the author is `anon`, as BibTeX calls a work without one, so that a
/// key is never a bare year.
pub fn make(schema: &str, parts: &Parts, taken: impl Fn(&str) -> bool) -> String {
    let author = if parts.author.is_empty() && parts.word.is_empty() { "anon".to_string() } else { parts.author.clone() };
    let mut base = schema.to_string();
    for (placeholder, value) in [
        ("{author}", author.clone()),
        ("{Author}", capitalized(&author)),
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
    fn names_in_any_script_make_a_key_with_letters() {
        let key = |names: &str, title: &str| make(DEFAULT_SCHEMA, &Parts::from_fields(names, "2021", title), |_| false);
        assert_eq!(key("Παπαδόπουλος, Γιώργος", "Σύντομη εισαγωγή στη θεωρία αριθμών"), "papadopoulos2021syntomi");
        assert_eq!(key("Ευαγγελίου, Μαρία", "Αυτόματη μετάφραση"), "evangeliou2021avtomati");
        assert_eq!(key("Чайковский, Пётр", "Щедрость"), "chaykovskiy2021shchedrost");
        assert_eq!(key("Шевченко, Тарас", "Їжак і є"), "shevchenko2021yizhak");
        assert_eq!(key("Đorđević, Ana", "Ђурђевдан"), "dordevic2021djurdjevdan");
        assert_eq!(key("Yılmaz, Ayşe", "Işık"), "yilmaz2021isik");
        assert_eq!(key("山田, 太郎", "深層学習による文書解析"), "anon2021");
        assert_eq!(key("محمد, علي", "مقدمة"), "anon2021");
        assert_eq!(key("", "Theory"), "2021theory");
        assert_eq!(key("", "深層学習"), "anon2021");
        assert_eq!(key("Alavi, Maryam", "<i>Review</i>: Knowledge Management"), "alavi2021review");
        assert_eq!(key("Kim, Bo", "<span class=\"nocase\">mRNA</span> vaccines"), "kim2021mrna");
        assert_eq!(key("Kim, Bo", "When x < y and y > z"), "kim2021when");
        assert_eq!(make("{year}{word}", &Parts::from_fields("山田", "2021", "Theory"), |_| false), "2021theory");
        for key in [key("Παπαδόπουλος", "Σ"), key("Чайковский", "Щ"), key("김민준", "한국어")] {
            assert!(key.chars().all(|ch| ch.is_ascii_alphanumeric()), "{key}");
        }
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
