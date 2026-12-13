//! What lets an agent work on a long text without reading it whole and
//! without inventing what stands in it: a lexical search over the sections,
//! the first sentence of each as a summary, a packer that fits both into a
//! budget and says what it left out, and a test that a quote is in the text.
//!
//! Plain functions over strings. Nothing is kept between calls, so nothing
//! runs while the agent is away.

use std::{collections::HashMap, ops::Range, sync::Arc};

/// A section's own text, up to the next heading of any rank.
pub(crate) struct Unit {
    /// `sec:<file>#<title>`.
    pub address: String,
    /// From 1, as the map writes them.
    pub first_line: usize,
    pub last_line: usize,
    /// The file's text, shared by all of its sections; nothing is copied per section.
    pub source: Arc<str>,
    pub span: Range<usize>,
}

impl Unit {
    pub fn text(&self) -> &str {
        self.source.get(self.span.clone()).unwrap_or("")
    }
}

/// Words as the search sees them: lowercase, LaTeX commands left out, and
/// long words cut to six letters, which is a crude stem that also joins the
/// halves of German compounds with their stems.
pub(crate) fn terms(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut word = String::new();
    let mut after_backslash = false;
    let flush = |word: &mut String, out: &mut Vec<String>| {
        if word.chars().count() >= 2 {
            out.push(word.chars().take(6).collect());
        }
        word.clear();
    };
    for ch in text.chars() {
        if ch.is_alphanumeric() && !after_backslash {
            word.extend(ch.to_lowercase());
        } else if ch.is_alphabetic() && after_backslash {
            // The name of a command.
        } else {
            flush(&mut word, &mut out);
            after_backslash = ch == '\\';
        }
    }
    flush(&mut word, &mut out);
    out
}

/// Okapi BM25 of each unit for `query`, best first, only those with a score.
pub(crate) fn rank(units: &[Unit], query: &str) -> Vec<(usize, f64)> {
    const K1: f64 = 1.2;
    const B: f64 = 0.75;
    let wanted: Vec<String> = {
        let mut wanted = terms(query);
        wanted.sort();
        wanted.dedup();
        wanted
    };
    if wanted.is_empty() || units.is_empty() {
        return Vec::new();
    }
    let counted: Vec<(HashMap<String, usize>, usize)> = units
        .iter()
        .map(|unit| {
            let words = terms(unit.text());
            let length = words.len();
            let mut counts = HashMap::new();
            for word in words {
                *counts.entry(word).or_insert(0) += 1;
            }
            (counts, length)
        })
        .collect();
    let average = counted.iter().map(|(_, length)| *length).sum::<usize>() as f64 / units.len() as f64;
    let documents = units.len() as f64;
    let mut scored: Vec<(usize, f64)> = Vec::new();
    for (position, (counts, length)) in counted.iter().enumerate() {
        let mut score = 0.0;
        for term in &wanted {
            let Some(&frequency) = counts.get(term) else {
                continue;
            };
            let holding = counted.iter().filter(|(other, _)| other.contains_key(term)).count() as f64;
            let idf = ((documents - holding + 0.5) / (holding + 0.5) + 1.0).ln();
            let frequency = frequency as f64;
            score += idf * frequency * (K1 + 1.0) / (frequency + K1 * (1.0 - B + B * *length as f64 / average.max(1.0)));
        }
        if score > 0.0 {
            scored.push((position, score));
        }
    }
    scored.sort_by(|left, right| right.1.total_cmp(&left.1).then(left.0.cmp(&right.0)));
    scored
}

/// The text without LaTeX commands, comments and braces, on one line.
pub(crate) fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for line in text.lines() {
        let line = match line.find('%') {
            Some(at) if !line[..at].ends_with('\\') => &line[..at],
            _ => line,
        };
        let mut chars = line.chars().peekable();
        while let Some(ch) = chars.next() {
            match ch {
                '\\' => {
                    if chars.peek().is_some_and(|next| next.is_alphabetic()) {
                        let mut name = String::new();
                        while let Some(next) = chars.next_if(|next| next.is_alphabetic() || *next == '*') {
                            name.push(next);
                        }
                        // What these point to is no prose: keys, labels, ids.
                        let lower = name.to_lowercase();
                        if ["cite", "ref", "label", "toc", "bibliography", "addbibresource", "input", "include", "usepackage", "url", "hypertarget"].iter().any(|part| lower.contains(part)) {
                            while chars.peek().is_some_and(|next| *next == '[' || *next == '{') {
                                let (open, close) = if chars.next() == Some('[') { ('[', ']') } else { ('{', '}') };
                                let mut depth = 1;
                                for inner in chars.by_ref() {
                                    if inner == open {
                                        depth += 1;
                                    } else if inner == close {
                                        depth -= 1;
                                        if depth == 0 {
                                            break;
                                        }
                                    }
                                }
                            }
                        }
                    } else {
                        // `\&`, `\,` and the like: the sign, or a thin space.
                        if let Some(next) = chars.next() {
                            out.push(if next == ',' { ' ' } else { next });
                        }
                    }
                }
                '{' | '}' | '~' => out.push(if ch == '~' { ' ' } else { '\u{0}' }),
                _ => out.push(ch),
            }
        }
        out.push(' ');
    }
    let squeezed: String = out.chars().filter(|ch| *ch != '\u{0}').collect();
    squeezed.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The first sentence of the prose of a unit, at most `limit` characters.
/// Its heading and `\label` do not count, nor do lines that only hold
/// commands.
pub(crate) fn first_sentence(text: &str, limit: usize) -> String {
    let body: Vec<&str> = text
        .lines()
        .filter(|line| {
            let line = line.trim_start();
            !(line.is_empty() || line.starts_with('%') || ["\\section", "\\subsection", "\\subsubsection", "\\chapter", "\\paragraph", "\\label", "#", "="].iter().any(|start| line.starts_with(start)))
        })
        .collect();
    let prose = plain(&body.join("\n"));
    let mut end = prose.len();
    let bytes = prose.as_bytes();
    for (at, ch) in prose.char_indices() {
        // A full stop that ends a sentence: followed by a space and a capital,
        // not the dot of `z. B.` or `Abb. 3`.
        if matches!(ch, '.' | '!' | '?') && bytes.get(at + 1) == Some(&b' ') && prose[at + 2..].chars().next().is_some_and(char::is_uppercase) && prose[..at].chars().rev().take_while(|c| c.is_alphabetic()).count() > 3 {
            end = at + 1;
            break;
        }
    }
    cut(&prose[..end], limit)
}

pub(crate) fn cut(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        return text.to_string();
    }
    let kept: String = text.chars().take(limit.saturating_sub(1)).collect();
    format!("{}…", kept.trim_end())
}

/// A line of `unit` that holds the most terms of the query, shortened.
pub(crate) fn snippet(unit: &Unit, query: &str, limit: usize) -> String {
    let wanted = terms(query);
    let best = unit
        .text()
        .lines()
        .map(|line| (terms(line).iter().filter(|word| wanted.contains(word)).count(), plain(line)))
        .filter(|(_, line)| !line.is_empty())
        .max_by_key(|(hits, _)| *hits)
        .map(|(_, line)| line);
    match best {
        Some(line) => cut(&line, limit),
        None => first_sentence(unit.text(), limit),
    }
}

/// Fits the context of a question into `budget` characters: the sections
/// that match `query` in full, best first, and every section as one line
/// (its address and first sentence). What does not fit is said, never
/// dropped quietly.
pub(crate) fn pack(units: &[Unit], query: &str, budget: usize) -> String {
    let ranked = rank(units, query);
    // The overview gets at most a third, so that the matches have room.
    // Without matches the overview is all there is to say.
    let overview_budget = if ranked.is_empty() { budget } else { budget / 3 };
    // One line per section with its first sentence; when those do not all fit,
    // the addresses alone, which is what finds a section.
    let lines = |sentences: bool| -> Vec<String> {
        units
            .iter()
            .map(|unit| {
                let place = format!("{} L{}-{}", unit.address, unit.first_line, unit.last_line);
                match sentences {
                    true => format!("{place}: {}\n", first_sentence(unit.text(), 100)),
                    false => format!("{place}\n"),
                }
            })
            .collect()
    };
    let mut candidates = lines(true);
    if candidates.iter().map(|line| line.chars().count()).sum::<usize>() > overview_budget {
        candidates = lines(false);
    }
    let mut overview = String::new();
    let mut listed = 0;
    for line in &candidates {
        if overview.chars().count() + line.chars().count() > overview_budget {
            break;
        }
        overview.push_str(line);
        listed += 1;
    }
    if listed < units.len() {
        overview.push_str(&format!("[{} more sections not listed: the budget is {budget} chars]\n", units.len() - listed));
    }
    let mut left = budget.saturating_sub(overview.chars().count());
    let mut full = String::new();
    let (mut whole, mut cut_short, mut skipped) = (0, 0, 0);
    for (position, _) in &ranked {
        let unit = &units[*position];
        let header = format!("--- {} L{}-{}\n", unit.address, unit.first_line, unit.last_line);
        // No one match takes more than half of what is left, so that the next
        // best has room too.
        let room = (left / 2).max(600).min(left);
        let text_room = room.saturating_sub(header.chars().count() + 60);
        if left < header.chars().count() + 200 {
            skipped += 1;
            continue;
        }
        let need = header.chars().count() + unit.text().chars().count() + 1;
        if need <= room {
            full.push_str(&header);
            full.push_str(unit.text());
            full.push('\n');
            left -= need;
            whole += 1;
        } else {
            let kept: String = unit.text().chars().take(text_room).collect();
            let kept = kept.rfind('\n').map_or(kept.as_str(), |at| &kept[..at]);
            full.push_str(&header);
            full.push_str(kept);
            full.push_str("\n[cut: read this section for the rest]\n");
            left -= (header.chars().count() + kept.chars().count() + 40).min(left);
            cut_short += 1;
        }
    }
    let mut out = format!("context {budget} chars: {whole} sections in full, {cut_short} cut, {} only in the overview", units.len() - whole - cut_short);
    if skipped > 0 {
        out.push_str(&format!(", {skipped} more matches left out"));
    }
    out.push('\n');
    if ranked.is_empty() && !query.trim().is_empty() {
        out.push_str(&format!("nothing matches `{query}`\n"));
    }
    out.push_str(&full);
    out.push_str("=== overview ===\n");
    out.push_str(&overview);
    out
}

/// Whether `quote` stands in `text`, ignoring case, spacing and LaTeX
/// commands, which is how a person would quote it.
pub(crate) fn contains_quote(text: &str, quote: &str) -> bool {
    let quote = plain(quote).to_lowercase();
    !quote.is_empty() && plain(text).to_lowercase().contains(&quote)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unit(address: &str, text: &str) -> Unit {
        Unit { address: address.to_string(), first_line: 1, last_line: text.lines().count().max(1), source: Arc::from(text), span: 0..text.len() }
    }

    #[test]
    fn terms_skip_commands_and_join_compounds_by_their_first_letters() {
        assert_eq!(plain("Siehe \\cite[S.~3]{Pan2024} und \\autoref{sec:x} im \\ac{PoC}."), "Siehe und im PoC.");
        assert_eq!(terms("\\textbf{Graphen} und \\ac{RAG}: Wissensgraphen"), ["graphe", "und", "rag", "wissen"]);
    }

    #[test]
    fn the_section_about_the_words_ranks_first() {
        let units = [unit("sec:a#A", "Wir bauen Brücken über den Fluss."), unit("sec:a#B", "Knowledge Graphs speichern Wissen. Graphs verbinden Entitäten."), unit("sec:a#C", "Vom Wetter und vom Fluss.")];
        let ranked = rank(&units, "knowledge graphs");
        assert_eq!(ranked.first().map(|(position, _)| *position), Some(1));
        assert_eq!(ranked.len(), 1);
        assert!(rank(&units, "").is_empty());
    }

    #[test]
    fn the_first_sentence_skips_headings_and_abbreviations() {
        let text = "\\section{Limitationen}\n\\label{sec:l}\nDie Ergebnisse, z.\\,B. des \\ac{PoC}, sind begrenzt. Danach mehr.";
        assert_eq!(first_sentence(text, 200), "Die Ergebnisse, z. B. des PoC, sind begrenzt.");
        assert!(first_sentence("Ein sehr langer Satz ohne Ende", 10).ends_with('…'));
    }

    #[test]
    fn a_pack_says_what_it_cut() {
        let long = "Graphen sind wichtig. ".repeat(100);
        let units = [unit("sec:a#A", &long), unit("sec:a#B", "Nichts davon.")];
        let packed = pack(&units, "graphen", 900);
        assert!(packed.contains("1 cut"), "{packed}");
        assert!(packed.contains("[cut: read this section"));
        assert!(packed.contains("=== overview ===") && packed.contains("sec:a#B"));
        assert!(packed.chars().count() < 1100);
        let none = pack(&units, "zebra", 900);
        assert!(none.contains("nothing matches `zebra`"));
    }

    #[test]
    fn a_quote_is_found_as_a_person_would_write_it() {
        let text = "Der \\ac{PoC} zeigt,\n dass  Graphen~helfen.";
        assert!(contains_quote(text, "poc zeigt, dass graphen helfen"));
        assert!(!contains_quote(text, "Graphen schaden"));
        assert!(!contains_quote(text, ""));
    }
}
