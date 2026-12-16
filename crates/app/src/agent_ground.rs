//! Academic integrity for an agent that writes: `check_claims` says whether
//! the user's own library backs a statement the agent wants to attribute to a
//! source, and `similarity_check` finds sentences that copy a source without
//! quotation marks and quotations that cite nobody. Part of the feature
//! `agent`. Deterministic: plain string matching, no model, no network. It
//! runs only while the agent asks, and waits by polling only while it waits.
//!
//! Matching, for both tools:
//! - Text is normalised: LaTeX commands go (`agent_context::plain`), letters
//!   go lowercase, ligatures are spelled out, and words are the runs of
//!   letters and digits, so punctuation and spacing never decide a match.
//! - A quote is SUPPORTED only when its words stand in a passage as one exact
//!   run. A snippet of the full text is cut at about 100 characters, so a
//!   longer quote counts when at least `QUOTE_PREFIX` of its first words fill
//!   the snippet to its end.
//! - A claim without a quote is compared by its distinctive content words
//!   (stop words of English and German out, stems as `terms` makes them):
//!   SUPPORTED when one passage holds at least `SUPPORT_SHARE` of them and at
//!   least `SUPPORT_MIN` words, WEAK from `WEAK_SHARE` and `WEAK_MIN`.
//! - Similarity is word 5-gram containment, `|S ∩ P| / min(|S|, |P|)`: S the
//!   sentence's 5-grams outside quotation marks, P the passage's. Measured
//!   against the smaller set, because a snippet covers only part of a
//!   sentence. `CLOSE_SHARE` and up is close.

use std::{
    collections::{HashMap, HashSet},
    ops::Range,
    time::Duration,
};

use addon_api::{CitationHit, EventKind, HostMessage, InfoSection};
use gpui::{AsyncApp, WindowHandle};
use serde_json::{Value, json};

use super::{Workspace, agent_context, agent_sources::Hits};

const WAIT: Duration = Duration::from_secs(3);
const POLL: Duration = Duration::from_millis(100);
/// A claim is backed when one passage holds 60 % of its content words, and at least 3.
pub(super) const SUPPORT_SHARE: f64 = 0.6;
pub(super) const SUPPORT_MIN: usize = 3;
/// Some backing: 30 % of the content words, and at least 2.
pub(super) const WEAK_SHARE: f64 = 0.3;
pub(super) const WEAK_MIN: usize = 2;
/// A long quote is verified by this many first words when the snippet ends first.
pub(super) const QUOTE_PREFIX: usize = 6;
/// A sentence is close to a passage from this 5-gram containment on.
pub(super) const CLOSE_SHARE: f64 = 0.5;
const GRAM: usize = 5;
/// Sentences shorter than this are not searched.
const MIN_WORDS: usize = 8;
const WINDOW: usize = 6;
const MAX_SEARCHES: usize = 40;
const MAX_CLAIMS: usize = 20;
/// A quotation this long or longer needs a citation; shorter ones are terms.
const QUOTE_WORDS: usize = 5;
const PASSAGE_CHARS: usize = 200;
/// Characters around each match when a claim is checked against the source's text.
const TEXT_AROUND: usize = 1500;

const STOP_EN: &[&str] = &[
    "a", "about", "above", "after", "again", "against", "all", "also", "am", "an", "and", "any", "are", "as", "at", "be", "because", "been", "before", "being", "below", "between", "both", "but", "by", "can", "could", "did", "do", "does", "doing", "down", "during", "each", "et", "al", "few", "for", "from", "further", "had", "has", "have", "having", "he", "her", "here", "hers", "him", "his", "how", "however", "i", "if", "in", "into", "is", "it", "its", "itself", "just", "may", "might", "more", "most", "much", "must", "my", "no", "nor", "not", "now", "of", "off", "on", "once", "one", "only", "or", "other", "our", "out", "over", "own", "same", "she", "should", "so", "some", "such", "than", "that", "the", "their", "them", "then", "there", "these", "they", "this", "those", "through", "thus", "to", "too", "under", "until", "up", "upon", "us", "use", "used", "using", "very", "was", "we", "were", "what", "when", "where", "which", "while", "who", "whom", "why", "will", "with", "within", "without", "would", "you", "your",
];
const STOP_DE: &[&str] = &[
    "aber", "alle", "allem", "allen", "aller", "alles", "als", "also", "am", "an", "ander", "andere", "anderen", "auch", "auf", "aus", "bei", "beim", "bereits", "bis", "bzw", "da", "dabei", "dadurch", "dafür", "dagegen", "damit", "dann", "daran", "darauf", "darin", "das", "dass", "davon", "dazu", "dem", "den", "denen", "denn", "der", "deren", "des", "dessen", "die", "dies", "diese", "diesem", "diesen", "dieser", "dieses", "doch", "dort", "durch", "ein", "eine", "einem", "einen", "einer", "eines", "einige", "er", "es", "etwa", "etwas", "für", "gegen", "hat", "hatte", "hier", "ihr", "ihre", "ihrem", "ihren", "ihrer", "im", "in", "indem", "ins", "ist", "je", "jedoch", "kann", "kein", "keine", "können", "man", "mehr", "mit", "muss", "nach", "nicht", "noch", "nur", "ob", "oder", "ohne", "sehr", "sein", "seine", "seinem", "seinen", "seiner", "sich", "sie", "sind", "so", "sodass", "solche", "sowie", "sowohl", "um", "und", "uns", "unter", "vom", "von", "vor", "wann", "war", "waren", "was", "weil", "welche", "welchem", "welchen", "welcher", "wenn", "werden", "wie", "wird", "wo", "wurde", "wurden", "zu", "zum", "zur", "zwischen",
];
const ABBREVIATIONS: &[&str] = &["al", "ca", "vs", "cf", "pp", "ed", "nr", "bd", "hg", "hrsg", "eg", "ie", "bzw", "usw", "vgl", "etc", "ggf", "sog", "inkl", "evtl", "abb", "tab", "kap", "fig", "figs", "sec", "chap", "vol", "eds", "resp", "ibid", "approx"];
const QUOTE_COMMANDS: &[&str] = &["enquote", "textquote", "foreignquote", "hyphenquote", "foreigntextquote", "hyphentextquote", "blockquote", "foreignblockquote", "hyphenblockquote", "mkbegdispquote"];
const QUOTE_ENVS: &[&str] = &["quote", "quotation", "displayquote", "foreigndisplayquote", "hyphendisplayquote", "verse"];

/// Whether a lowercase word says nothing about content, in English or German.
pub(super) fn is_stop(word: &str) -> bool {
    STOP_EN.contains(&word) || STOP_DE.contains(&word)
}

/// The words of a text as the checks compare them: LaTeX left out,
/// lowercase, ligatures spelled out, punctuation gone.
pub(super) fn norm_words(text: &str) -> Vec<String> {
    let plain = agent_context::plain(text).to_lowercase().replace('\u{fb01}', "fi").replace('\u{fb02}', "fl").replace('\u{fb00}', "ff").replace('\u{fb03}', "ffi").replace('\u{fb04}', "ffl").replace('\u{ad}', "");
    plain.split(|ch: char| !ch.is_alphanumeric()).filter(|word| !word.is_empty()).map(str::to_string).collect()
}

/// The distinctive words of a claim, as stems: no stop words, three letters
/// or more, cut to six letters as `agent_context::terms` does. Sorted, once each.
pub(super) fn content_terms(text: &str) -> Vec<String> {
    let mut out: Vec<String> = norm_words(text).into_iter().filter(|word| word.chars().count() >= 3 && !is_stop(word)).map(|word| word.chars().take(6).collect()).collect();
    out.sort();
    out.dedup();
    out
}

/// How many of `wanted` stand in `passage`, and their share.
pub(super) fn word_share(wanted: &[String], passage: &str) -> (usize, f64) {
    if wanted.is_empty() {
        return (0, 0.0);
    }
    let have: HashSet<String> = content_terms(passage).into_iter().collect();
    let shared = wanted.iter().filter(|word| have.contains(*word)).count();
    (shared, shared as f64 / wanted.len() as f64)
}

#[derive(Debug, PartialEq)]
pub(super) enum QuoteMatch {
    /// The whole quote stands in the passage.
    Full,
    /// Its first `0` of `1` words fill the passage to its end.
    Cut(usize, usize),
    None,
}

/// Whether the quote's words stand in the passage as one run.
pub(super) fn quote_match(quote: &str, passage: &str) -> QuoteMatch {
    let (quote, passage) = (norm_words(quote), norm_words(passage));
    if quote.is_empty() || passage.is_empty() {
        return QuoteMatch::None;
    }
    if passage.windows(quote.len()).any(|window| window == quote.as_slice()) {
        return QuoteMatch::Full;
    }
    // A snippet that ends while the quote still matches.
    for start in 0..passage.len() {
        let run = passage[start..].iter().zip(&quote).take_while(|(left, right)| left == right).count();
        if run >= QUOTE_PREFIX && start + run == passage.len() {
            return QuoteMatch::Cut(run, quote.len());
        }
    }
    QuoteMatch::None
}

/// The word 5-grams of a text.
pub(super) fn grams(words: &[String]) -> HashSet<String> {
    words.windows(GRAM).map(|window| window.join(" ")).collect()
}

/// `|S ∩ P| / min(|S|, |P|)`, 0 when either is empty.
/// The one key behind most close matches, when it is behind so many that the
/// library more likely holds this text itself than a source it copies: at
/// least 3 sentences and half of those checked.
pub(super) fn likely_self(found: &[(Option<String>, String)], checked: usize) -> Option<(String, usize)> {
    let mut counts: HashMap<&str, usize> = HashMap::new();
    for key in found.iter().filter_map(|(key, _)| key.as_deref()) {
        *counts.entry(key).or_insert(0) += 1;
    }
    let (key, count) = counts.into_iter().max_by_key(|(key, count)| (*count, std::cmp::Reverse(*key)))?;
    (count >= 3 && count * 2 >= checked).then(|| (key.to_string(), count))
}

pub(super) fn containment(sentence: &HashSet<String>, passage: &HashSet<String>) -> f64 {
    let smaller = sentence.len().min(passage.len());
    if smaller == 0 {
        return 0.0;
    }
    sentence.intersection(passage).count() as f64 / smaller as f64
}

/// A snippet without its `PDF:` mark and without the cut words at an edge marked `…`.
fn snippet_text(snippet: &str) -> String {
    let mut text = snippet.trim().strip_prefix("PDF:").unwrap_or(snippet.trim()).trim();
    if let Some(rest) = text.strip_prefix('…') {
        text = rest.trim_start().split_once(char::is_whitespace).map_or("", |(_, rest)| rest);
    }
    if let Some(rest) = text.strip_suffix('…') {
        text = rest.trim_end().rsplit_once(char::is_whitespace).map_or("", |(rest, _)| rest);
    }
    text.trim().to_string()
}

fn snippet_words(snippet: &str) -> Vec<String> {
    norm_words(&snippet_text(snippet))
}

/// Where the closing `close` of the group opened at `open_at` is, past
/// escaped braces; the end of the text when it is not closed.
fn matching(raw: &str, open_at: usize, open: char, close: char) -> usize {
    let mut depth = 0;
    let mut escaped = false;
    for (at, ch) in raw[open_at..].char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if ch == '\\' {
            escaped = true;
        } else if ch == open {
            depth += 1;
        } else if ch == close {
            depth -= 1;
            if depth == 0 {
                return open_at + at;
            }
        }
    }
    raw.len()
}

/// The parts of a text inside quotation marks or a quote environment, as
/// byte ranges: `"…"`, `“…”`, `„…“`, `«…»`, ``` ``…'' ```, `"\`…"'`,
/// `\enquote{}`, `\textquote[…]{}` and their kin, `\begin{quote}` and its
/// kin, Typst's `#quote[…]`, Markdown's `>` lines.
pub(super) fn quoted_ranges(raw: &str) -> Vec<Range<usize>> {
    let mut out: Vec<Range<usize>> = Vec::new();
    let mut at = 0;
    while at < raw.len() {
        let rest = &raw[at..];
        let Some(ch) = rest.chars().next() else { break };
        let line_start = at == 0 || raw[..at].ends_with('\n');
        if line_start && rest.trim_start_matches([' ', '\t']).starts_with('>') {
            let end = rest.find('\n').map_or(raw.len(), |end| at + end);
            out.push(at..end);
            at = end;
            continue;
        }
        if ch == '\\' {
            let name: String = rest[1..].chars().take_while(char::is_ascii_alphabetic).collect();
            let mut after = at + 1 + name.len();
            if name == "begin" && raw[after..].starts_with('{') {
                let close = matching(raw, after, '{', '}');
                let env = raw[after + 1..close.min(raw.len())].trim_end_matches('*');
                if QUOTE_ENVS.contains(&env) {
                    let body = (close + 1).min(raw.len());
                    let tag = format!("\\end{{{}", env);
                    let end = raw[body..].find(&tag).map_or(raw.len(), |end| body + end);
                    out.push(body..end);
                    at = end.max(at + 1);
                    continue;
                }
            }
            if QUOTE_COMMANDS.contains(&name.as_str()) {
                if raw[after..].starts_with('*') {
                    after += 1;
                }
                let mut skipped_language = false;
                loop {
                    let next = &raw[after..];
                    if next.starts_with('[') {
                        after = (matching(raw, after, '[', ']') + 1).min(raw.len());
                    } else if next.starts_with('{') && (name.starts_with("foreign") || name.starts_with("hyphen")) && !skipped_language {
                        after = (matching(raw, after, '{', '}') + 1).min(raw.len());
                        skipped_language = true;
                    } else {
                        break;
                    }
                }
                if raw[after..].starts_with('{') {
                    let end = matching(raw, after, '{', '}');
                    out.push(after + 1..end);
                    at = (end + 1).min(raw.len()).max(at + 1);
                    continue;
                }
            }
            // A command, or an escaped sign such as `\"` or `\%`.
            at = if name.is_empty() { at + 1 + rest[1..].chars().next().map_or(0, char::len_utf8) } else { after };
            continue;
        }
        if rest.starts_with("#quote") {
            let mut after = at + "#quote".len();
            if raw[after..].starts_with('(') {
                after = (matching(raw, after, '(', ')') + 1).min(raw.len());
            }
            if raw[after..].starts_with('[') {
                let end = matching(raw, after, '[', ']');
                out.push(after + 1..end);
                at = (end + 1).min(raw.len());
                continue;
            }
        }
        let pair: Option<(usize, &[&str])> = if rest.starts_with("``") {
            Some((2, &["''"]))
        } else if rest.starts_with("\"`") {
            Some((2, &["\"'"]))
        } else if ch == '"' && !rest[1..].starts_with(['-', '=', '|', '~', '"', '\'']) {
            Some((1, &["\""]))
        } else if ch == '\u{201c}' {
            Some((ch.len_utf8(), &["\u{201d}"]))
        } else if ch == '\u{201e}' {
            Some((ch.len_utf8(), &["\u{201c}", "\u{201d}"]))
        } else if ch == '\u{ab}' {
            Some((ch.len_utf8(), &["\u{bb}"]))
        } else if ch == '\u{bb}' {
            Some((ch.len_utf8(), &["\u{ab}"]))
        } else {
            None
        };
        if let Some((open, closers)) = pair {
            let body = at + open;
            let end = closers.iter().filter_map(|closer| raw[body..].find(closer).map(|end| (body + end, closer.len()))).min();
            if let Some((end, close)) = end {
                out.push(body..end);
                at = end + close;
                continue;
            }
        }
        at += ch.len_utf8();
    }
    out.sort_by_key(|range| range.start);
    let mut merged: Vec<Range<usize>> = Vec::new();
    for range in out {
        match merged.last_mut() {
            Some(last) if range.start <= last.end => last.end = last.end.max(range.end),
            _ => merged.push(range),
        }
    }
    merged
}

/// The sentences of a raw text as byte ranges: a full stop, `!` or `?`
/// before a space and a capital, a command or the end, but not the dot of
/// `z. B.`, `vgl.` or `et al.`; and blank lines.
pub(super) fn sentences(raw: &str) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut start = 0;
    let push = |from: usize, to: usize, out: &mut Vec<Range<usize>>| {
        if !raw[from..to].trim().is_empty() {
            out.push(from..to);
        }
    };
    for (at, ch) in raw.char_indices() {
        if at < start {
            continue;
        }
        if ch == '\n' && raw[at + 1..].trim_start_matches([' ', '\t', '\r']).starts_with('\n') {
            push(start, at, &mut out);
            start = at + 1;
            continue;
        }
        // A heading is a sentence of its own.
        if ch == '\n' {
            let line = raw[..at].rsplit('\n').next().unwrap_or("").trim_start();
            if ["\\chapter", "\\section", "\\subsection", "\\subsubsection", "\\paragraph", "#", "="].iter().any(|start| line.starts_with(start)) {
                push(start, at, &mut out);
                start = at + 1;
            }
            continue;
        }
        if !matches!(ch, '.' | '!' | '?') {
            continue;
        }
        let next = &raw[at + 1..];
        if !(next.is_empty() || next.starts_with(char::is_whitespace)) {
            continue;
        }
        let following = next.trim_start().chars().next();
        if !following.is_none_or(|next| next.is_uppercase() || matches!(next, '\\' | '"' | '\u{201e}' | '\u{201c}' | '\u{ab}' | '\u{bb}' | '`' | '#' | '@' | '[')) {
            continue;
        }
        if ch == '.' {
            let word: String = raw[..at].chars().rev().take_while(|letter| letter.is_alphabetic()).collect::<Vec<_>>().into_iter().rev().collect();
            if !word.is_empty() && (word.chars().count() < 2 || ABBREVIATIONS.contains(&word.to_lowercase().as_str())) {
                continue;
            }
        }
        push(start, at + 1, &mut out);
        start = at + 1;
    }
    push(start, raw.len(), &mut out);
    out
}

/// Every key a text cites, in LaTeX, Typst (`@key`, `#cite`) or Markdown (`[@key]`).
pub(super) fn cited_keys(raw: &str) -> HashSet<String> {
    let mut keys: HashSet<String> = citations::tex::scan(raw).cites.into_iter().map(|key| key.name).collect();
    let typst = citations::typst::scan(raw);
    keys.extend(typst.cites.into_iter().chain(typst.either).map(|key| key.name));
    keys.extend(citations::markdown::scan(raw).cites.into_iter().map(|key| key.name));
    keys
}

/// The text with its quoted parts blanked out, same length.
fn unquoted(raw: &str, quoted: &[Range<usize>]) -> String {
    let mut out = String::with_capacity(raw.len());
    for (at, ch) in raw.char_indices() {
        if quoted.iter().any(|range| range.contains(&at)) {
            out.push(' ');
        } else {
            out.push(ch);
        }
    }
    out
}

/// The most distinctive `WINDOW` words of a sentence for a full-text search:
/// long words that are no stop words, no punctuation inside the window (the
/// add-on finds a phrase only as it is written), near the middle, so that
/// the snippet around it stays inside the sentence.
pub(super) fn search_window(plain: &str) -> Option<String> {
    let tokens: Vec<&str> = plain.split_whitespace().collect();
    if tokens.len() < WINDOW {
        return None;
    }
    let bare = |token: &str| token.trim_matches(|ch: char| !ch.is_alphanumeric()).to_string();
    let middle = (tokens.len() - WINDOW) as f64 / 2.0;
    let mut best: Option<(f64, usize)> = None;
    for start in 0..=tokens.len() - WINDOW {
        let window = &tokens[start..start + WINDOW];
        let mut score = 0.0;
        for word in window {
            let word = bare(word).to_lowercase();
            if !is_stop(&word) {
                score += word.chars().count().min(12) as f64;
            }
        }
        // A sign inside the window breaks the phrase as the PDF has it.
        score -= 30.0 * window[..WINDOW - 1].iter().filter(|word| word.ends_with(|ch: char| !ch.is_alphanumeric())).count() as f64;
        score -= 30.0 * window.iter().filter(|word| word.starts_with(|ch: char| !ch.is_alphanumeric())).count() as f64;
        score -= (start as f64 - middle).abs() * 0.5;
        if best.is_none_or(|(top, _)| score > top) {
            best = Some((score, start));
        }
    }
    let (_, start) = best?;
    let words: Vec<String> = tokens[start..start + WINDOW].iter().map(|word| bare(word)).filter(|word| !word.is_empty()).collect();
    (!words.is_empty()).then(|| words.join(" "))
}

/// Up to `count` longest content words of a claim, as written, for a search.
fn search_words(text: &str, count: usize) -> String {
    let mut words: Vec<String> = norm_words(text).into_iter().filter(|word| word.chars().count() >= 4 && !is_stop(word) && !word.chars().all(|ch| ch.is_ascii_digit())).collect();
    words.sort_by_key(|word| std::cmp::Reverse(word.chars().count()));
    let mut seen = HashSet::new();
    words.retain(|word| seen.insert(word.clone()));
    words.truncate(count);
    words.join(" ")
}

/// Sentences of plain prose and each pair of neighbours, as passages to compare a claim with.
fn passages(text: &str) -> Vec<String> {
    let parts: Vec<String> = sentences(text).into_iter().map(|range| agent_context::plain(&text[range])).filter(|part| !part.is_empty()).collect();
    let mut out = parts.clone();
    out.extend(parts.windows(2).map(|pair| format!("{} {}", pair[0], pair[1])));
    out
}

fn short(text: &str) -> String {
    agent_context::cut(&text.split_whitespace().collect::<Vec<_>>().join(" "), PASSAGE_CHARS)
}

/// One place a claim might be backed: where, which page, the passage.
pub(super) struct Passage {
    pub place: String,
    pub page: String,
    pub text: String,
}

#[derive(Debug, PartialEq)]
pub(super) enum Verdict {
    Supported(String),
    Weak(String),
    NotFound,
}

/// The best backing of a claim among passages, as a verdict. Pure.
/// Words of the source's title count for nothing but a title match: every
/// passage of a paper on knowledge graphs says "knowledge graph".
pub(super) fn judge(text: &str, quote: Option<&str>, title: &str, passages: &[Passage]) -> Verdict {
    let all = content_terms(text);
    let topic = content_terms(title);
    let narrowed: Vec<String> = all.iter().filter(|word| !topic.contains(word)).cloned().collect();
    let wanted = if narrowed.is_empty() { all.clone() } else { narrowed };
    let mut weak: Option<String> = None;
    let page = |passage: &Passage| if passage.page.is_empty() { String::new() } else { format!(", p.{}", passage.page) };
    for passage in passages {
        match quote {
            Some(quote) => match quote_match(quote, &passage.text) {
                QuoteMatch::Full => return Verdict::Supported(format!("{}{}: \"{}\"", passage.place, page(passage), short(&passage.text))),
                QuoteMatch::Cut(run, of) => return Verdict::Supported(format!("{}{}: first {run} of {of} words verified, the passage is cut there: \"{}\"", passage.place, page(passage), short(&passage.text))),
                QuoteMatch::None => {
                    let (shared, share) = word_share(&content_terms(quote), &passage.text);
                    if weak.is_none() && shared >= WEAK_MIN && share >= WEAK_SHARE {
                        weak = Some(format!("the quote is not in {} as written; {shared} of its content words are: \"{}\"", passage.place, short(&passage.text)));
                    }
                }
            },
            None => {
                let words = if passage.place == "title" { &all } else { &wanted };
                let (shared, share) = word_share(words, &passage.text);
                if shared >= SUPPORT_MIN && share >= SUPPORT_SHARE && passage.place != "title" {
                    return Verdict::Supported(format!("{}{} ({shared} of {} content words): \"{}\"", passage.place, page(passage), wanted.len(), short(&passage.text)));
                }
                // A title says what a work is about, never what it found: words
                // shared with it alone back no claim, not even weakly.
                if weak.is_none() && passage.place != "title" && shared >= WEAK_MIN && share >= WEAK_SHARE {
                    weak = Some(format!("only {shared} of {} content words (beyond the title's) in {}: \"{}\"", wanted.len(), passage.place, short(&passage.text)));
                }
            }
        }
    }
    weak.map_or(Verdict::NotFound, Verdict::Weak)
}

/// The note for `patch_unit` when new text cites keys it did not before.
pub(super) fn claims_hint(language: editor_core::Language, removed: &str, new: &str) -> Option<String> {
    if !matches!(language, editor_core::Language::Latex | editor_core::Language::Typst | editor_core::Language::Markdown) {
        return None;
    }
    let before = cited_keys(removed);
    let mut added: Vec<String> = cited_keys(new).into_iter().filter(|key| key != "*" && !before.contains(key)).collect();
    added.sort();
    (!added.is_empty()).then(|| format!("run check_claims for: {}", added.join(", ")))
}

/// The add-on's keys of its sources, each with the key the project has the
/// same work under (by DOI, or title and year), else `None`.
fn library_keys(workspace: &Workspace, cx: &gpui::App) -> HashMap<String, (Option<String>, String)> {
    let known = citations::addition::Known::of_index(&workspace.citations);
    workspace
        .offered_citations(cx)
        .into_iter()
        .map(|entry| {
            let project = if workspace.citations.entry(&entry.key).is_some() { Some(entry.key.clone()) } else { known.same_work(&entry.doi, &entry.title, &entry.year).map(str::to_string) };
            (entry.key, (project, entry.title))
        })
        .collect()
}

/// The project's key for a hit, or the add-on's key with the title.
fn hit_key(keys: &HashMap<String, (Option<String>, String)>, key: &str) -> (String, bool) {
    match keys.get(key) {
        Some((Some(project), _)) => (project.clone(), true),
        Some((None, title)) if !title.is_empty() => (format!("{key} ({}, not in the bibliography)", agent_context::cut(title, 60)), false),
        _ => (key.to_string(), false),
    }
}

/// Wakes the add-ons and waits until one that asked for `kind` runs.
async fn ready(window: WindowHandle<Workspace>, kind: EventKind, cx: &mut AsyncApp) -> gpui::Result<bool> {
    let any = window.update(cx, |workspace, _, cx| {
        for entry in &workspace.addon_panels {
            entry.panel.update(cx, |panel, cx| panel.wake_for_citations(cx));
        }
        !workspace.addon_panels.is_empty()
    })?;
    let mut waited = Duration::ZERO;
    loop {
        if window.read_with(cx, |workspace, cx| !workspace.agent_panels_wanting(kind, cx).is_empty())? {
            return Ok(true);
        }
        if !any || waited >= WAIT {
            return Ok(false);
        }
        cx.background_executor().timer(POLL).await;
        waited += POLL;
    }
}

/// The add-on's notes and highlights of a source; `None` when none answered.
async fn info(window: WindowHandle<Workspace>, key: &str, cx: &mut AsyncApp) -> gpui::Result<Option<Vec<InfoSection>>> {
    if !ready(window, EventKind::CitationFocus, cx).await? {
        return Ok(None);
    }
    window.update(cx, |workspace, _, cx| {
        workspace.citation_info.remove(key);
        let (doi, title) = workspace.citations.entry(key).map(|entry| (entry.doi.clone(), entry.title.clone())).unwrap_or_default();
        for panel in workspace.agent_panels_wanting(EventKind::CitationFocus, cx) {
            panel.read(cx).send_event(HostMessage::CitationFocus { key: key.to_string(), doi: doi.clone(), title: title.clone() });
        }
    })?;
    let mut waited = Duration::ZERO;
    while waited < WAIT {
        if let Some(sections) = window.read_with(cx, |workspace, _| workspace.citation_info.get(key).map(|(_, sections, _)| sections.clone()))? {
            return Ok(Some(sections));
        }
        cx.background_executor().timer(POLL).await;
        waited += POLL;
    }
    Ok(None)
}

/// The library's full-text hits for a query; `None` when no add-on answered.
async fn search(window: WindowHandle<Workspace>, query: &str, cx: &mut AsyncApp) -> gpui::Result<Option<Vec<CitationHit>>> {
    if !ready(window, EventKind::CitationQuery, cx).await? {
        return Ok(None);
    }
    let asked = window.update(cx, |workspace, _, cx| {
        let panels = workspace.agent_panels_wanting(EventKind::CitationQuery, cx);
        workspace.agent_hits = Some(Hits { query: query.to_string(), hits: Vec::new(), answered: 0 });
        for panel in &panels {
            panel.read(cx).send_event(HostMessage::CitationQuery { query: query.to_string() });
        }
        panels.len()
    })?;
    let mut waited = Duration::ZERO;
    while waited < WAIT && !window.read_with(cx, |workspace, _| workspace.agent_hits.as_ref().is_some_and(|hits| hits.answered >= asked))? {
        cx.background_executor().timer(POLL).await;
        waited += POLL;
    }
    window.update(cx, |workspace, _, _| workspace.agent_hits.take().filter(|hits| hits.answered > 0).map(|hits| hits.hits))
}

/// `{"cmd":"claims","claims":[…]}` and `{"cmd":"similar","text"|"target":…}`.
pub(super) async fn answer(window: WindowHandle<Workspace>, command: &Value, cx: &mut AsyncApp) -> gpui::Result<Result<Value, String>> {
    if command.get("cmd").and_then(Value::as_str) == Some("similar") {
        return similar(window, command, cx).await;
    }
    let Some(claims) = command.get("claims").and_then(Value::as_array).filter(|claims| !claims.is_empty()) else {
        return Ok(Err("`claims` is missing: a list of {text, key, quote?, page?}".to_string()));
    };
    if !window.read_with(cx, |workspace, _| workspace.citations_ready)? {
        return Ok(Err("The bibliography is still being read. Try again in a moment.".to_string()));
    }
    let mut out = Vec::new();
    let (mut supported, mut weak, mut missing, mut unknown) = (0, 0, 0, 0);
    let mut not_found: Vec<String> = Vec::new();
    let mut infos: HashMap<String, Option<Vec<InfoSection>>> = HashMap::new();
    let mut library = false;
    let mut keys: Option<HashMap<String, (Option<String>, String)>> = None;
    for (index, claim) in claims.iter().take(MAX_CLAIMS).enumerate() {
        let field = |name: &str| claim.get(name).and_then(Value::as_str).map(str::trim).filter(|value| !value.is_empty()).map(str::to_string);
        let page = claim.get("page").and_then(|page| page.as_str().map(str::to_string).or_else(|| page.as_u64().map(|page| page.to_string()))).unwrap_or_default();
        let (Some(text), Some(key)) = (field("text"), field("key")) else {
            out.push(format!("[{}] needs `text` and `key`", index + 1));
            continue;
        };
        let quote = field("quote");
        let entry = window.read_with(cx, |workspace, _| workspace.citations.entry(&key).map(|entry| (entry.title.clone(), entry.abstract_text.clone())).ok_or_else(|| workspace.citations.entry_ignoring_case(&key).map(|entry| entry.key.clone())))?;
        let (title, abstract_text) = match entry {
            Ok(found) => found,
            Err(near) => {
                unknown += 1;
                out.push(format!("[{}] {key}: NOT IN THE BIBLIOGRAPHY{}; do not cite it", index + 1, near.map(|near| format!(" (did you mean {near}?)")).unwrap_or_default()));
                continue;
            }
        };
        // (a) the add-on's notes and highlights of this source.
        if !infos.contains_key(&key) {
            let got = info(window, &key, cx).await?;
            infos.insert(key.clone(), got);
        }
        let mut found: Vec<Verdict> = Vec::new();
        if let Some(sections) = infos.get(&key).and_then(Option::as_ref) {
            library = true;
            let mut places = Vec::new();
            for section in sections {
                for mark in &section.marks {
                    places.push(Passage { place: format!("highlight in {}", section.title), page: mark.page.clone(), text: mark.text.clone() });
                }
                for part in passages(&section.text) {
                    places.push(Passage { place: section.title.clone(), page: String::new(), text: part });
                }
            }
            found.push(judge(&text, quote.as_deref(), &title, &places));
        }
        // (b) the library's full text of this source.
        if !matches!(found.last(), Some(Verdict::Supported(_))) {
            let query = match &quote {
                Some(quote) => norm_words(quote).into_iter().take(10).collect::<Vec<_>>().join(" "),
                None => search_words(&text, 4),
            };
            if !query.is_empty()
                && let Some(hits) = search(window, &query, cx).await?
            {
                library = true;
                if keys.is_none() {
                    keys = Some(window.read_with(cx, |workspace, cx| library_keys(workspace, cx))?);
                }
                let known = keys.as_ref().expect("filled above");
                let own: Vec<&CitationHit> = hits.iter().filter(|hit| hit.key == key || hit_key(known, &hit.key).0 == key).collect();
                let places: Vec<Passage> = own.iter().filter(|hit| !hit.snippet.is_empty()).map(|hit| Passage { place: "full text".to_string(), page: String::new(), text: snippet_text(&hit.snippet) }).collect();
                let verdict = judge(&text, quote.as_deref(), &title, &places);
                found.push(match verdict {
                    Verdict::NotFound if !own.is_empty() => Verdict::Weak(format!("the full text holds the words `{query}`, but no passage shown matches")),
                    other => other,
                });
            }
        }
        // (b2) the source's own text, read around the query, when the
        // library's search showed no backing passage of it.
        if !matches!(found.last(), Some(Verdict::Supported(_))) {
            let query = match &quote {
                Some(quote) => norm_words(quote).into_iter().take(10).collect::<Vec<_>>().join(" "),
                None => search_words(&text, 4),
            };
            if !query.is_empty()
                && let Some(answer) = super::agent_sources::source_text(window, &key, &query, TEXT_AROUND, cx).await?
                && !answer.passages.is_empty()
            {
                library = true;
                let mut places = Vec::new();
                for passage in &answer.passages {
                    if quote.is_some() {
                        places.push(Passage { place: "the source's text".to_string(), page: passage.page.clone(), text: passage.text.clone() });
                    }
                    places.extend(passages(&passage.text).into_iter().map(|part| Passage { place: "the source's text".to_string(), page: passage.page.clone(), text: part }));
                }
                found.push(judge(&text, quote.as_deref(), &title, &places));
            }
        }
        // (c) the bibliography entry.
        if !found.iter().any(|verdict| matches!(verdict, Verdict::Supported(_))) {
            let mut places: Vec<Passage> = passages(&abstract_text).into_iter().map(|text| Passage { place: "abstract in the bib entry".to_string(), page: String::new(), text }).collect();
            places.push(Passage { place: "title".to_string(), page: String::new(), text: title.clone() });
            found.push(judge(&text, quote.as_deref(), &title, &places));
        }
        let verdict = found.iter().find(|verdict| matches!(verdict, Verdict::Supported(_))).or_else(|| found.iter().find(|verdict| matches!(verdict, Verdict::Weak(_)))).unwrap_or(&Verdict::NotFound);
        let claim_short = agent_context::cut(&text, 80);
        let line = match verdict {
            Verdict::Supported(where_) => {
                supported += 1;
                let page_note = if page.is_empty() || where_.contains(&format!("p.{page}")) { String::new() } else { format!(" (you gave p.{page}; check the page)") };
                format!("SUPPORTED {where_}{page_note}")
            }
            Verdict::Weak(why) => {
                weak += 1;
                format!("WEAK {why}")
            }
            Verdict::NotFound => {
                missing += 1;
                if !not_found.contains(&key) {
                    not_found.push(key.clone());
                }
                "NOT FOUND in the library".to_string()
            }
        };
        out.push(format!("[{}] {key} `{claim_short}`: {line}", index + 1));
    }
    if claims.len() > MAX_CLAIMS {
        out.push(format!("only the first {MAX_CLAIMS} of {} claims were checked; send the rest again", claims.len()));
    }
    out.push(format!(
        "claims: {supported} supported, {weak} weak, {missing} not found, {unknown} unknown keys; searched: {}",
        if library { "the user's library (notes, highlights, full text, the source's text) and the bib entries" } else { "no source add-on answered, only the bib entries (abstract, title)" }
    ));
    for key in &not_found {
        out.push(format!("NOT FOUND means: do not attribute this to {key}"));
    }
    Ok(Ok(json!({ "text": out.join("\n") })))
}

async fn similar(window: WindowHandle<Workspace>, command: &Value, cx: &mut AsyncApp) -> gpui::Result<Result<Value, String>> {
    let raw = match (command.get("text").and_then(Value::as_str), command.get("target").and_then(Value::as_str)) {
        (Some(text), _) if !text.trim().is_empty() => text.to_string(),
        (_, Some(target)) => match window.read_with(cx, |workspace, cx| workspace.agent_read(&json!({ "target": target, "max_chars": 200_000 }), cx))? {
            Ok(value) => {
                let body = value.get("text").and_then(Value::as_str).unwrap_or("");
                body.split_once('\n').map_or("", |(_, rest)| rest).to_string()
            }
            Err(error) => return Ok(Err(error)),
        },
        _ => return Ok(Err("Give `text` or `target` (an address such as sec:<file>#<title>).".to_string())),
    };
    // Keys the person says to leave out, such as their own paper in the library.
    let exclude: HashSet<String> = command.get("exclude").and_then(Value::as_array).map(|keys| keys.iter().filter_map(|key| key.as_str().map(str::to_string)).collect()).unwrap_or_default();
    let quoted = quoted_ranges(&raw);
    let ranges = sentences(&raw);
    let abstracts: Vec<(String, HashSet<String>)> = window.read_with(cx, |workspace, _| {
        workspace.citations.entries.iter().filter(|entry| !entry.abstract_text.trim().is_empty()).map(|entry| (entry.key.clone(), grams(&norm_words(&entry.abstract_text)))).collect()
    })?;
    let mut out: Vec<(Option<String>, String)> = Vec::new();
    let mut notes = Vec::new();
    let (mut checked, mut searches, mut long) = (0, 0, 0);
    // None: not known yet; Some(false): no add-on answered, compare abstracts only.
    let mut library: Option<bool> = None;
    let mut capped_at: Option<usize> = None;
    // Read once the add-on answered: before, it may not have sent its sources yet.
    let mut keys = HashMap::new();
    for (number, range) in ranges.iter().enumerate() {
        let sentence = &raw[range.clone()];
        let inside: Vec<Range<usize>> = quoted.iter().filter(|quote| quote.start < range.end && quote.end > range.start).map(|quote| quote.start.max(range.start) - range.start..quote.end.min(range.end) - range.start).collect();
        let plain = agent_context::plain(&unquoted(sentence, &inside));
        let words = norm_words(&plain);
        if words.len() < MIN_WORDS {
            continue;
        }
        long += 1;
        let mine = grams(&words);
        let cites = cited_keys(sentence);
        let mut candidates: Vec<(String, f64, String)> = Vec::new();
        if library != Some(false) {
            if searches >= MAX_SEARCHES {
                capped_at.get_or_insert(number + 1);
                continue;
            }
            let Some(query) = search_window(&plain) else { continue };
            searches += 1;
            match search(window, &query, cx).await? {
                Some(hits) => {
                    if library.is_none() {
                        keys = window.read_with(cx, |workspace, cx| library_keys(workspace, cx))?;
                    }
                    library = Some(true);
                    for hit in hits.iter().filter(|hit| !hit.snippet.is_empty()) {
                        let theirs = grams(&snippet_words(&hit.snippet));
                        candidates.push((hit_key(&keys, &hit.key).0, containment(&mine, &theirs), short(&snippet_text(&hit.snippet))));
                    }
                }
                None => library = Some(false),
            }
        }
        if library == Some(false) {
            for (key, theirs) in &abstracts {
                candidates.push((key.clone(), containment(&mine, theirs), "(abstract in the bib entry)".to_string()));
            }
        }
        checked += 1;
        let Some((key, share, snippet)) = candidates.into_iter().filter(|(key, share, _)| *share >= CLOSE_SHARE && !exclude.contains(key)).max_by(|left, right| left.1.total_cmp(&right.1)) else {
            continue;
        };
        let start = agent_context::cut(&agent_context::plain(sentence), 70);
        if cites.contains(&key) {
            notes.push(format!("note: sentence {} is close to {key} ({share:.2}) and cites it; quote it if these are the source's words", number + 1));
        } else {
            out.push((Some(key.clone()), format!("CLOSE to {key} ({share:.2}): \"{snippet}\" | sentence {}: \"{start}\"", number + 1)));
        }
    }
    // Quotations that cite nobody: a citation must stand in a sentence the quote touches.
    for quote in &quoted {
        let text = agent_context::plain(&raw[quote.clone()]);
        if norm_words(&text).len() < QUOTE_WORDS {
            continue;
        }
        let around: Vec<&Range<usize>> = ranges.iter().filter(|range| range.start <= quote.end && range.end >= quote.start).collect();
        let (from, to) = (around.iter().map(|range| range.start).min().unwrap_or(quote.start).min(quote.start), around.iter().map(|range| range.end).max().unwrap_or(quote.end).max(quote.end));
        // Also the bracket right after the closing mark: `“…” [@key]`, `''~\cite{k}`.
        let tail_end = raw[to..].char_indices().nth(40).map_or(raw.len(), |(at, _)| to + at);
        if cited_keys(&raw[from..tail_end]).is_empty() {
            out.push((None, format!("QUOTE without citation: \"{}\"", agent_context::cut(&text, 80))));
        }
    }
    let mut report = vec![format!("similarity_check: {} sentences, {long} of {MIN_WORDS}+ words, {checked} checked, {searches} library searches", ranges.len())];
    if out.is_empty() {
        report.push("no close passages, no uncited quotes".to_string());
    }
    if let Some((key, count)) = likely_self(&out, checked) {
        report.push(format!(
            "note: {key} matches {count} of {checked} checked sentences. That is what a copy of this very text in the library looks like (an earlier PDF of the paper). If {key} is your own work, run again with exclude: [\"{key}\"]; the matches are listed below all the same"
        ));
    }
    if !exclude.is_empty() {
        report.push(format!("left out on request: {}", exclude.iter().cloned().collect::<Vec<_>>().join(", ")));
    }
    report.extend(out.into_iter().map(|(_, line)| line));
    report.extend(notes);
    if let Some(at) = capped_at {
        report.push(format!("cut short: the cap of {MAX_SEARCHES} searches was reached at sentence {at}; check the rest in another call"));
    }
    report.push(match library {
        Some(true) => "scope: the full text of the user's library through the source add-on (snippets of the best hits only); not the internet, not works outside the library".to_string(),
        Some(false) => "scope: no source add-on answered, so only the abstracts in the project's bibliography were compared; this is no plagiarism check of the library or the internet".to_string(),
        None => "scope: nothing searched".to_string(),
    });
    Ok(Ok(json!({ "text": report.join("\n") })))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(text: &str) -> Vec<String> {
        norm_words(text)
    }

    #[test]
    fn normalising_drops_latex_case_punctuation_and_ligatures() {
        assert_eq!(words("Der \\textbf{Wissens\u{fb01}lter}, \\cite{x} sagt: OK!"), ["der", "wissensfilter", "sagt", "ok"]);
        assert_eq!(words("Knowledge  graphs~(KGs) \\emph{represent}"), ["knowledge", "graphs", "kgs", "represent"]);
        assert!(words("\\cite{a} % comment").is_empty());
    }

    #[test]
    fn content_words_leave_out_english_and_german_stop_words() {
        assert_eq!(content_terms("The graph is used for the data of a system"), ["data", "graph", "system"]);
        assert_eq!(content_terms("Die Graphen werden in der Industrie eingesetzt"), ["einges", "graphe", "indust"]);
        assert!(content_terms("und oder the of").is_empty());
    }

    #[test]
    fn a_claim_is_backed_from_sixty_percent_of_its_words() {
        let wanted = content_terms("Knowledge graphs represent entities and their relations");
        assert_eq!(wanted.len(), 5);
        let (shared, share) = word_share(&wanted, "A knowledge graph represents real-world entities and relations between them.");
        assert!(shared >= SUPPORT_MIN && share >= SUPPORT_SHARE, "{shared} {share}");
        let (shared, share) = word_share(&wanted, "Graphs are drawn on paper.");
        assert!(share < WEAK_SHARE, "{shared} {share}");
        let german = content_terms("Wissensgraphen verknüpfen Entitäten über Relationen");
        let (_, share) = word_share(&german, "Ein Wissensgraph verknüpft Entitäten durch typisierte Relationen.");
        assert!(share >= SUPPORT_SHARE, "{share}");
        assert_eq!(word_share(&[], "x"), (0, 0.0));
    }

    #[test]
    fn a_quote_must_stand_as_one_run() {
        assert_eq!(quote_match("graphs of data", "We define \u{201c}graphs of data\u{201d} here."), QuoteMatch::Full);
        assert_eq!(quote_match("Graphen   von Daten", "… sind Graphen von Daten, die …"), QuoteMatch::Full);
        assert_eq!(quote_match("data of graphs", "graphs of data"), QuoteMatch::None);
        assert_eq!(quote_match("one two three four five six seven eight", "zero one two three four five six"), QuoteMatch::Cut(6, 8));
        assert_eq!(quote_match("one two three four five six seven eight", "zero one two three four five"), QuoteMatch::None);
        assert_eq!(quote_match("", "x"), QuoteMatch::None);
    }

    #[test]
    fn judging_says_where_and_never_guesses() {
        let places = [Passage { place: "highlight in Annotations".into(), page: "3".into(), text: "Knowledge graphs use a graph-based data model to capture knowledge.".into() }, Passage { place: "title".into(), page: String::new(), text: "Knowledge Graphs".into() }];
        let verdict = judge("x", Some("graph-based data model"), "Knowledge Graphs", &places);
        assert!(matches!(&verdict, Verdict::Supported(text) if text.starts_with("highlight in Annotations, p.3")), "{verdict:?}");
        assert!(matches!(judge("Knowledge graphs capture knowledge with a graph-based model", None, "Knowledge Graphs", &places), Verdict::Supported(_)));
        assert_eq!(judge("Knowledge graphs cure cancer in mice", None, "Knowledge Graphs", &places[1..]), Verdict::NotFound);
        assert_eq!(judge("Quantum computers break every cipher", None, "Knowledge Graphs", &places), Verdict::NotFound);
        assert_eq!(judge("x", Some("Quantencomputer brechen jede Verschlüsselung"), "Knowledge Graphs", &places), Verdict::NotFound);
        // The words of the title alone back nothing.
        assert_eq!(judge("Knowledge graphs reduce hallucinations in banking", None, "Knowledge Graphs", &places[..1]), Verdict::NotFound);
        let german = [Passage { place: "Notes".into(), page: String::new(), text: "Wissensgraphen verknüpfen Entitäten über typisierte Relationen.".into() }];
        assert!(matches!(judge("Ein Wissensgraph verknüpft Entitäten durch Relationen", None, "Wissensgraphen", &german), Verdict::Supported(_)));
        assert_eq!(judge("Wissensgraphen senken die Kosten im Bankwesen", None, "Wissensgraphen", &german), Verdict::NotFound);
    }

    #[test]
    fn a_claim_that_only_shares_the_title_is_not_found() {
        let title = Passage { place: "title".to_string(), page: String::new(), text: "Knowledge Graphs".to_string() };
        let verdict = judge("Knowledge graphs reduce hallucinations by 40 percent in banking", None, "Knowledge Graphs", &[title]);
        assert!(matches!(verdict, Verdict::NotFound), "{verdict:?}");
    }

    #[test]
    fn a_source_behind_most_matches_is_likely_the_text_itself() {
        let line = |key: &str| (Some(key.to_string()), String::new());
        assert_eq!(likely_self(&[line("Me2025"), line("Me2025"), line("Me2025"), line("Hogan2021")], 6), Some(("Me2025".to_string(), 3)));
        assert_eq!(likely_self(&[line("Me2025"), line("Me2025"), line("Me2025")], 20), None);
        assert_eq!(likely_self(&[line("Me2025"), line("Me2025"), (None, String::new())], 2), None);
    }

    #[test]
    fn five_grams_and_containment() {
        let sentence = grams(&words("knowledge graphs use a graph based data model to capture knowledge"));
        assert_eq!(sentence.len(), 7);
        let snippet = grams(&snippet_words("PDF: … wledge graphs use a graph based data model to capture knowledge in …"));
        assert!(containment(&sentence, &snippet) >= CLOSE_SHARE);
        let other = grams(&words("a model of data is used by graphs to capture what we know about the world"));
        assert!(containment(&sentence, &other) < CLOSE_SHARE);
        assert_eq!(containment(&sentence, &HashSet::new()), 0.0);
        assert_eq!(snippet_text("PDF: … wledge graphs use a model …"), "graphs use a");
        let de = grams(&words("Wissensgraphen nutzen ein graphbasiertes Datenmodell um Wissen abzubilden"));
        let de_snippet = grams(&words("… Wissensgraphen nutzen ein graphbasiertes Datenmodell um Wissen abzubilden und zu …"));
        assert_eq!(containment(&de, &de_snippet), 1.0);
    }

    #[test]
    fn quotes_are_found_in_latex() {
        let text = "As \\enquote{a graph of data} shows, ``two words here'' and \\textquote[\\cite{k}][]{cited words} end.";
        let found: Vec<&str> = quoted_ranges(text).into_iter().map(|range| &text[range]).collect();
        assert_eq!(found, ["a graph of data", "two words here", "cited words"]);
        let env = "Before\n\\begin{quote}\nLong words\n\\end{quote}\nafter \\foreignquote{english}{in English}.";
        let found: Vec<&str> = quoted_ranges(env).into_iter().map(|range| env[range].trim()).collect();
        assert_eq!(found, ["Long words", "in English"]);
        assert!(quoted_ranges("Ein \\\"{o} und \"-Strich, plain text.").is_empty());
        let german = "Er sagt \u{201e}Graphen helfen\u{201c} und \"`so\"' weiter.";
        let found: Vec<&str> = quoted_ranges(german).into_iter().map(|range| &german[range]).collect();
        assert_eq!(found, ["Graphen helfen", "so"]);
    }

    #[test]
    fn quotes_are_found_in_typst_and_markdown() {
        let typst = "Text #quote(attribution: [X])[the quoted part] and \"smart quote\" @key.";
        let found: Vec<&str> = quoted_ranges(typst).into_iter().map(|range| &typst[range]).collect();
        assert_eq!(found, ["the quoted part", "smart quote"]);
        let markdown = "Intro.\n> a block quote line\n> second line\nNot quoted.";
        let found: Vec<&str> = quoted_ranges(markdown).into_iter().map(|range| &markdown[range]).collect();
        assert_eq!(found, ["> a block quote line", "> second line"]);
        assert!(quoted_ranges("No quotes at all > here.").is_empty());
    }

    #[test]
    fn sentences_split_at_full_stops_not_abbreviations() {
        let text = "Graphen sind z.\\,B. nützlich, vgl. Kap. 3. Das ist so. Hogan et al. \\cite{h} zeigen es \\cite{x}. End";
        let found: Vec<&str> = sentences(text).into_iter().map(|range| text[range].trim()).collect();
        assert_eq!(found, ["Graphen sind z.\\,B. nützlich, vgl. Kap. 3.", "Das ist so.", "Hogan et al. \\cite{h} zeigen es \\cite{x}.", "End"]);
        let english = "Graphs help. They link data.\n\nNew paragraph";
        assert_eq!(sentences(english).len(), 3);
        let headed = "\\section{Knowledge Graphs}\nDie Grenzen sind klar. Mehr";
        assert_eq!(sentences(headed).into_iter().map(|range| headed[range].trim()).collect::<Vec<_>>(), ["\\section{Knowledge Graphs}", "Die Grenzen sind klar.", "Mehr"]);
    }

    #[test]
    fn citations_count_in_every_dialect() {
        assert!(cited_keys("text \\parencite[S. 3]{Hogan2021}.").contains("Hogan2021"));
        assert!(cited_keys("text @Hogan2021.").contains("Hogan2021"));
        assert!(cited_keys("text [@Hogan2021, p. 3].").contains("Hogan2021"));
        assert!(cited_keys("no citation here.").is_empty());
    }

    #[test]
    fn the_search_window_avoids_punctuation_and_stop_words() {
        let window = search_window("In this work, the knowledge graph represents heterogeneous enterprise data for analysis tasks").unwrap();
        assert_eq!(window.split(' ').count(), WINDOW);
        assert!(!window.contains(','));
        assert!(window.contains("heterogeneous"), "{window}");
        assert!(search_window("too short").is_none());
    }

    #[test]
    fn a_patch_with_a_new_key_asks_for_check_claims() {
        use editor_core::Language;
        assert_eq!(claims_hint(Language::Latex, "old \\cite{a}", "new \\cite{a,b} \\cite{c}").as_deref(), Some("run check_claims for: b, c"));
        assert_eq!(claims_hint(Language::Latex, "old \\cite{a}", "new \\cite{a}"), None);
        assert_eq!(claims_hint(Language::Typst, "", "see @b").as_deref(), Some("run check_claims for: b"));
    }
}
