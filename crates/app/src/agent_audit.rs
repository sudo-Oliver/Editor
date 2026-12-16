//! `paper_audit`: the mechanical mistakes of a paper that an agent (or the
//! author) can find without judging the content. Every finding has a file,
//! a line and the exact text; nothing is guessed, no model, no network. When
//! a check is unsure it says nothing: false positives cost more than misses.
//!
//! The checks are plain functions over the text of the project's files, so
//! they are tested without a window. The `Workspace` part at the end only
//! gathers the texts, the bibliography and the scope. Nothing here runs
//! unless the agent asks.

use std::collections::{HashMap, HashSet};

use editor_core::Language;
use gpui::App;
use serde_json::{Value, json};

use super::{
    Workspace,
    agent::Section,
    agent_context::{cut, plain},
};

pub(crate) const CHECKS: [&str; 7] = ["uncited", "acronyms", "refs", "bib", "numbers", "style", "budget"];
const LIMIT: usize = 40;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Kind {
    Latex,
    Typst,
    Markdown,
}

pub(crate) struct Source {
    /// As the map writes it, relative to the project.
    pub file: String,
    pub text: String,
    pub kind: Kind,
}

pub(crate) struct BibEntry {
    pub key: String,
    pub kind: String,
    pub file: String,
    /// From 1.
    pub line: usize,
    pub managed: bool,
    pub fields: Vec<(String, String)>,
}

impl BibEntry {
    fn field(&self, names: &[&str]) -> Option<&str> {
        names.iter().find_map(|name| self.fields.iter().find(|(field, value)| field.eq_ignore_ascii_case(name) && !value.trim().is_empty()).map(|(_, value)| value.trim()))
    }
}

/// A heading and what stands under it, up to the next of its rank or higher.
pub(crate) struct Span {
    pub file: String,
    pub title: String,
    pub level: usize,
    /// From 0, `end` not included.
    pub start: usize,
    pub end: usize,
}

pub(crate) struct Input<'a> {
    pub sources: Vec<Source>,
    pub bibs: Vec<BibEntry>,
    pub spans: Vec<Span>,
    pub knows_label: &'a dyn Fn(&str) -> bool,
    pub has_entry: &'a dyn Fn(&str) -> bool,
    /// Whether the bibliography has been read; without it nothing about keys can be said.
    pub index_ready: bool,
    pub year: i32,
    pub max_words: Option<usize>,
    /// What the last build said about undefined references: file, line, message.
    pub log: Vec<(String, usize, String)>,
}

#[derive(Default)]
pub(crate) struct Scope {
    pub file: Option<String>,
    /// From 1, both included.
    pub lines: Option<(usize, usize)>,
}

pub(crate) struct Finding {
    pub check: &'static str,
    pub file: String,
    pub line: usize,
    /// 1 is the most serious.
    pub rank: u8,
    pub message: String,
    pub text: String,
}

pub(crate) struct Report {
    pub findings: Vec<Finding>,
    pub ran: Vec<&'static str>,
    pub skipped: Vec<String>,
}

// ---------------------------------------------------------------------------
// Preparing the text

fn skip_group(c: &[char], i: usize) -> usize {
    let (open, close) = if c[i] == '{' { ('{', '}') } else { ('[', ']') };
    let (mut depth, mut j) = (0, i);
    while j < c.len() {
        match c[j] {
            '\\' => j += 1,
            ch if ch == open => depth += 1,
            ch if ch == close => {
                depth -= 1;
                if depth == 0 {
                    return j + 1;
                }
            }
            _ => {}
        }
        j += 1;
    }
    i + 1
}

fn blank(out: &mut [char], from: usize, to: usize) {
    let to = to.min(out.len());
    for ch in &mut out[from.min(to)..to] {
        if *ch != '\n' {
            *ch = ' ';
        }
    }
}

fn find_from(c: &[char], from: usize, needle: &str) -> Option<usize> {
    let needle: Vec<char> = needle.chars().collect();
    (from..c.len().saturating_sub(needle.len().saturating_sub(1))).find(|&at| c[at..].starts_with(&needle))
}

/// The closing `$` of inline math at `i`, in the same paragraph.
fn math_end(c: &[char], i: usize) -> Option<usize> {
    let mut j = i + 1;
    let mut line_blank = false;
    while j < c.len() {
        match c[j] {
            '\\' => j += 1,
            '\n' => {
                if line_blank {
                    return None;
                }
                line_blank = true;
            }
            '$' => return Some(j),
            ch if !ch.is_whitespace() => line_blank = false,
            _ => {}
        }
        j += 1;
    }
    None
}

const MATH_ENVS: &[&str] = &["equation", "align", "alignat", "gather", "multline", "eqnarray", "displaymath", "math", "flalign"];
const BLANK_ENVS: &[&str] = &[
    "verbatim", "Verbatim", "lstlisting", "minted", "figure", "table", "tabular", "tabularx", "longtable", "algorithm", "algorithmic", "algorithm2e", "tikzpicture", "abstract", "thebibliography", "filecontents", "comment", "wrapfigure", "wraptable", "subfigure", "sidewaystable",
    "sidewaysfigure", "listing", "titlepage", "tabulary", "Abstract",
];
/// Commands whose arguments are not prose: headings, captions, names, setup.
const DROP: &[&str] = &[
    "section", "subsection", "subsubsection", "chapter", "part", "paragraph", "subparagraph", "caption", "captionof", "label", "title", "author", "date", "thanks", "usepackage", "documentclass", "input", "include", "includegraphics", "vspace", "hspace", "newcommand", "renewcommand",
    "providecommand", "DeclareMathOperator", "setlength", "bibliographystyle", "bibliography", "addbibresource", "pagestyle", "thispagestyle", "geometry", "hypersetup", "newacronym", "acro", "DeclareAcronym", "newabbreviation", "newglossaryentry", "sisetup", "numberwithin", "newtheorem",
    // Code, paths and the like: identifiers there are not acronyms of the prose.
    "texttt", "lstinline", "mintinline", "code", "path", "inlinecode", "keyword", "cmd",
    "theoremstyle", "newenvironment", "renewenvironment", "setcounter", "addtocounter", "graphicspath", "pagenumbering", "url", "keywords", "def", "let", "usetikzlibrary", "setacronymstyle", "lstdefinelanguage", "lstset", "lstdefinestyle", "definecolor", "colorlet", "tcbset", "newtcolorbox", "newcounter", "newlength", "lstinputlisting", "tikzset", "pgfplotsset", "captionsetup", "setlist", "titleformat", "titlespacing", "fancyhead", "fancyfoot", "makeatletter",
];

/// The text with what is not prose blanked out, newlines kept so that lines
/// stay the same. Math becomes `\u{2}`.
fn mask(text: &str, kind: Kind) -> String {
    let c: Vec<char> = text.chars().collect();
    let mut out = c.clone();
    match kind {
        Kind::Latex => mask_latex(&c, &mut out),
        _ => mask_other(&c, &mut out, kind),
    }
    out.into_iter().collect()
}

fn math(out: &mut [char], from: usize, to: usize) {
    blank(out, from, to);
    if from < out.len() {
        out[from] = '\u{2}';
    }
}

fn mask_latex(c: &[char], out: &mut [char]) {
    let n = c.len();
    if let Some(at) = find_from(c, 0, "\\begin{document}") {
        blank(out, 0, at + "\\begin{document}".chars().count());
    }
    let mut i = 0;
    while i < n {
        if out[i] == ' ' && c[i] != ' ' {
            // Already blanked.
            i += 1;
            continue;
        }
        match c[i] {
            '%' => {
                let end = c[i..].iter().position(|ch| *ch == '\n').map_or(n, |at| i + at);
                blank(out, i, end);
                i = end;
            }
            '$' => {
                let found = if c.get(i + 1) == Some(&'$') { find_from(c, i + 2, "$$").map(|at| at + 1) } else { math_end(c, i) };
                match found {
                    Some(end) => {
                        math(out, i, end + 1);
                        i = end + 1;
                    }
                    None => i += 1,
                }
            }
            '\\' => {
                let Some(&next) = c.get(i + 1) else {
                    break;
                };
                if !next.is_ascii_alphabetic() {
                    let close = match next {
                        '[' => Some("\\]"),
                        '(' => Some("\\)"),
                        _ => None,
                    };
                    if let Some(close) = close
                        && let Some(end) = find_from(c, i + 2, close)
                    {
                        math(out, i, end + 2);
                        i = end + 2;
                        continue;
                    }
                    i += 2;
                    continue;
                }
                let mut j = i + 1;
                while j < n && (c[j].is_ascii_alphabetic() || c[j] == '*') {
                    j += 1;
                }
                let name: String = c[i + 1..j].iter().collect();
                let base = name.trim_end_matches('*');
                if name == "begin" || name == "end" {
                    let mut k = j;
                    while k < n && c[k] == ' ' {
                        k += 1;
                    }
                    if k < n && c[k] == '{' {
                        let after = skip_group(c, k);
                        let env: String = c[k + 1..after - 1].iter().collect();
                        let env_base = env.trim_end_matches('*').to_string();
                        if name == "begin" && (MATH_ENVS.contains(&env_base.as_str()) || BLANK_ENVS.contains(&env_base.as_str())) {
                            let closer = format!("\\end{{{env}}}");
                            if let Some(end) = find_from(c, after, &closer) {
                                let stop = end + closer.chars().count();
                                if MATH_ENVS.contains(&env_base.as_str()) {
                                    math(out, i, stop);
                                } else {
                                    blank(out, i, stop);
                                }
                                i = stop;
                                continue;
                            }
                        }
                        let mut stop = after;
                        while name == "begin" && stop < n && c[stop] == '[' {
                            stop = skip_group(c, stop);
                        }
                        blank(out, i, stop);
                        i = stop;
                        continue;
                    }
                } else if (base == "verb" || base == "lstinline") && j < n && !matches!(c[j], '{' | '[' | ' ') {
                    // `\verb|code|`: up to the same sign again.
                    let delimiter = c[j];
                    let end = c[j + 1..].iter().position(|ch| *ch == delimiter || *ch == '\n').map_or(n, |at| j + 1 + at + 1).min(n);
                    blank(out, i, end);
                    i = end;
                    continue;
                } else if DROP.contains(&base) {
                    let mut k = j;
                    while k < n && (c[k] == '[' || c[k] == '{') {
                        k = skip_group(c, k);
                    }
                    blank(out, i, k);
                    i = k.max(j);
                    continue;
                } else if name == "item" {
                    let mut k = j;
                    while k < n && c[k] == ' ' {
                        k += 1;
                    }
                    if k < n && c[k] == '[' {
                        let after = skip_group(c, k);
                        blank(out, k, after);
                        i = after;
                        continue;
                    }
                }
                i = j;
            }
            _ => i += 1,
        }
    }
}

fn mask_other(c: &[char], out: &mut [char], kind: Kind) {
    let n = c.len();
    let mut i = 0;
    let mut line_start = true;
    let mut depth: i32 = 0;
    while i < n {
        let ch = c[i];
        if depth > 0 {
            // Inside a `#figure(...)`-like call spread over lines.
            match ch {
                '(' | '[' | '{' => depth += 1,
                ')' | ']' | '}' => depth -= 1,
                _ => {}
            }
            if ch != '\n' {
                out[i] = ' ';
            }
            i += 1;
            continue;
        }
        if line_start {
            let end = c[i..].iter().position(|x| *x == '\n').map_or(n, |at| i + at);
            let line: String = c[i..end].iter().collect();
            let trimmed = line.trim_start();
            let head = trimmed.starts_with('#') || trimmed.starts_with('=') || (kind == Kind::Markdown && trimmed.starts_with("---"));
            if trimmed.starts_with("```") {
                let stop = find_from(c, end, "```").map_or(n, |at| at + 3);
                blank(out, i, stop);
                i = stop;
                continue;
            }
            if head {
                blank(out, i, end);
                if kind == Kind::Typst && trimmed.starts_with('#') {
                    let open = line.matches(['(', '[', '{']).count() as i32 - line.matches([')', ']', '}']).count() as i32;
                    if open > 0 {
                        depth = open;
                    }
                }
                i = end;
                line_start = false;
                continue;
            }
            line_start = false;
        }
        match ch {
            '\n' => line_start = true,
            '/' if c.get(i + 1) == Some(&'/') && !(i > 0 && c[i - 1] == ':') => {
                let end = c[i..].iter().position(|x| *x == '\n').map_or(n, |at| i + at);
                blank(out, i, end);
                i = end;
                continue;
            }
            '/' if c.get(i + 1) == Some(&'*') => {
                let end = find_from(c, i + 2, "*/").map_or(n, |at| at + 2);
                blank(out, i, end);
                i = end;
                continue;
            }
            '$' => {
                let end = c[i + 1..].iter().position(|x| *x == '$' || *x == '\n').filter(|at| c[i + 1 + at] == '$');
                if let Some(at) = end {
                    math(out, i, i + at + 2);
                    i += at + 2;
                    continue;
                }
            }
            _ => {}
        }
        i += 1;
    }
}

/// Citations become `\u{1}`, references `\u{4}`, so that a sentence can be
/// asked whether it cites and `plain` still strips the rest.
fn mark(masked: &str, kind: Kind) -> String {
    let c: Vec<char> = masked.chars().collect();
    let n = c.len();
    let mut out = String::with_capacity(masked.len());
    let mut i = 0;
    while i < n {
        if kind == Kind::Latex && c[i] == '\\' && c.get(i + 1).is_some_and(|x| x.is_ascii_alphabetic()) {
            let mut j = i + 1;
            while j < n && c[j].is_ascii_alphabetic() {
                j += 1;
            }
            let name: String = c[i + 1..j].iter().collect();
            let cite = citations::tex::is_cite(&name);
            if cite || citations::tex::is_ref(&name) {
                if j < n && c[j] == '*' {
                    j += 1;
                }
                while j < n && (c[j] == '[' || c[j] == '{') {
                    j = skip_group(&c, j);
                }
                out.push(if cite { '\u{1}' } else { '\u{4}' });
                out.extend(c[i..j].iter().filter(|ch| **ch == '\n'));
                i = j;
                continue;
            }
        }
        if kind != Kind::Latex && c[i] == '@' && c.get(i + 1).is_some_and(|x| x.is_alphabetic()) && (i == 0 || !c[i - 1].is_alphanumeric()) {
            let mut j = i + 1;
            while j < n && (c[j].is_alphanumeric() || matches!(c[j], '_' | '-' | ':' | '\'')) {
                j += 1;
            }
            let key: String = c[i + 1..j].iter().collect();
            let reference = ["fig", "tab", "eq", "sec", "lst", "app"].iter().any(|prefix| key.starts_with(prefix) && key[prefix.len()..].starts_with(['-', ':', '_']));
            out.push(if reference { '\u{4}' } else { '\u{1}' });
            i = j;
            continue;
        }
        out.push(c[i]);
        i += 1;
    }
    out
}

/// The prose of a file on one string, paragraphs apart by `\u{3}`, with the
/// line each part came from.
struct Flat {
    text: String,
    starts: Vec<(usize, usize)>,
}

impl Flat {
    fn line(&self, at: usize) -> usize {
        let position = self.starts.partition_point(|(offset, _)| *offset <= at);
        self.starts.get(position.saturating_sub(1)).map_or(1, |(_, line)| *line)
    }
}

fn flatten(raw: &str, marked: &str) -> Flat {
    let raw_lines: Vec<&str> = raw.lines().collect();
    let mut flat = Flat { text: String::new(), starts: Vec::new() };
    for (number, line) in marked.lines().enumerate() {
        let comment = raw_lines.get(number).is_some_and(|raw| raw.trim_start().starts_with('%'));
        if line.trim().is_empty() && !comment {
            if !flat.text.ends_with('\u{3}') {
                flat.text.push('\u{3}');
            }
            continue;
        }
        let prose = plain(line);
        if prose.is_empty() {
            continue;
        }
        flat.starts.push((flat.text.len(), number + 1));
        flat.text.push_str(&prose);
        flat.text.push(' ');
    }
    flat
}

struct Sent {
    start: usize,
    end: usize,
    para: usize,
}

const ABBREVIATIONS: &[&str] = &["cf", "vs", "fig", "figs", "tab", "eq", "eqs", "sec", "no", "vol", "pp", "al", "dr", "prof", "ca", "bzw", "vgl", "abb", "nr", "bspw", "ggf", "inkl", "approx", "resp", "evtl", "sog", "ed", "eds", "st", "mr", "mrs"];

fn sentences(text: &str) -> Vec<Sent> {
    let mut out = Vec::new();
    let (mut begin, mut para) = (None::<usize>, 0);
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    for (position, &(at, ch)) in chars.iter().enumerate() {
        if ch == '\u{3}' {
            if let Some(start) = begin.take() {
                out.push(Sent { start, end: at, para });
            }
            para += 1;
            continue;
        }
        if begin.is_none() {
            if ch.is_whitespace() {
                continue;
            }
            begin = Some(at);
        }
        if !matches!(ch, '.' | '!' | '?') {
            continue;
        }
        let mut next = position + 1;
        while chars.get(next).is_some_and(|(_, x)| matches!(x, ')' | ']' | '"' | '\'' | '”' | '’' | '\u{1}' | '\u{4}')) {
            next += 1;
        }
        match chars.get(next) {
            None => {}
            Some((_, x)) if *x == '\u{3}' => {}
            Some((_, x)) if x.is_whitespace() => {
                let following = chars[next..].iter().map(|(_, x)| *x).find(|x| !x.is_whitespace());
                if !following.is_none_or(|x| x.is_uppercase() || x.is_ascii_digit() || x == '\u{2}' || x == '\u{3}') {
                    continue;
                }
                if ch == '.' {
                    let token: String = text[..at].chars().rev().take_while(|x| x.is_alphabetic() || *x == '.').collect::<Vec<_>>().into_iter().rev().collect();
                    let last = token.rsplit('.').next().unwrap_or("").to_lowercase();
                    if (!token.is_empty() && last.chars().count() <= 1) || ABBREVIATIONS.contains(&last.as_str()) {
                        continue;
                    }
                }
            }
            Some(_) => continue,
        }
        let end = chars.get(position + 1).map_or(text.len(), |(offset, _)| *offset);
        if let Some(start) = begin.take() {
            out.push(Sent { start, end, para });
        }
    }
    if let Some(start) = begin {
        out.push(Sent { start, end: text.len(), para });
    }
    out
}

/// A sentence as the finding quotes it.
fn show(sentence: &str) -> String {
    let shown = sentence.replace('\u{1}', "\\cite").replace('\u{2}', "$..$").replace('\u{4}', "\\ref").replace('\u{3}', " ");
    shown.split_whitespace().collect::<Vec<_>>().join(" ")
}

struct Prep<'a> {
    src: &'a Source,
    masked: String,
    flat: Flat,
    sents: Vec<Sent>,
    scan: citations::scan::Scan,
}

fn prepare(src: &Source) -> Prep<'_> {
    let masked = mask(&src.text, src.kind);
    let flat = flatten(&src.text, &mark(&masked, src.kind));
    let sents = sentences(&flat.text);
    let scan = match src.kind {
        Kind::Latex => citations::tex::scan(&src.text),
        Kind::Typst => citations::typst::scan(&src.text),
        Kind::Markdown => citations::markdown::scan(&src.text),
    };
    Prep { src, masked, flat, sents, scan }
}

/// Up to 90 characters of `text` from `back` bytes before `at`.
fn around(text: &str, at: usize, back: usize) -> &str {
    let mut from = at.saturating_sub(back).min(text.len());
    while !text.is_char_boundary(from) {
        from -= 1;
    }
    let rest = &text[from..];
    let end = rest.char_indices().nth(90).map_or(rest.len(), |(end, _)| end);
    &rest[..end]
}

fn line_of(text: &str, byte: usize) -> usize {
    let mut end = byte.min(text.len());
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end].matches('\n').count() + 1
}

fn finding(check: &'static str, file: &str, line: usize, rank: u8, message: impl Into<String>, text: impl AsRef<str>) -> Finding {
    Finding { check, file: file.to_string(), line, rank, message: message.into(), text: cut(text.as_ref(), 120) }
}

/// The documents in the order a reader meets them: the main file, with each
/// `\input` or `\include` where it stands.
fn reading_order(preps: &[Prep]) -> Vec<usize> {
    fn resolve(preps: &[Prep], path: &str) -> Option<usize> {
        let path = path.trim().trim_start_matches("./");
        [path.to_string(), format!("{path}.tex"), format!("{path}.typ")].iter().find_map(|name| preps.iter().position(|prep| prep.src.file == *name || prep.src.file.ends_with(&format!("/{name}"))))
    }
    fn visit(preps: &[Prep], at: usize, seen: &mut Vec<bool>, order: &mut Vec<usize>) {
        if std::mem::replace(&mut seen[at], true) {
            return;
        }
        order.push(at);
        let mut includes: Vec<_> = preps[at].scan.includes.iter().collect();
        includes.sort_by_key(|include| include.range.start);
        for include in includes {
            if let Some(next) = resolve(preps, &include.path) {
                visit(preps, next, seen, order);
            }
        }
    }
    let mut seen = vec![false; preps.len()];
    let mut order = Vec::new();
    for at in 0..preps.len() {
        visit(preps, at, &mut seen, &mut order);
    }
    order
}

/// Files that only the preamble inputs: setup, no prose.
fn preamble_files(preps: &[Prep]) -> HashSet<usize> {
    fn resolve(preps: &[Prep], path: &str) -> Option<usize> {
        let path = path.trim().trim_start_matches("./");
        [path.to_string(), format!("{path}.tex")].iter().find_map(|name| preps.iter().position(|prep| prep.src.file == *name || prep.src.file.ends_with(&format!("/{name}"))))
    }
    fn add(preps: &[Prep], at: usize, out: &mut HashSet<usize>) {
        if out.insert(at) {
            for include in &preps[at].scan.includes {
                if let Some(next) = resolve(preps, &include.path) {
                    add(preps, next, out);
                }
            }
        }
    }
    let mut out = HashSet::new();
    for prep in preps {
        if let Some(begin) = prep.src.text.find("\\begin{document}") {
            for include in prep.scan.includes.iter().filter(|include| include.range.start < begin) {
                if let Some(next) = resolve(preps, &include.path) {
                    add(preps, next, &mut out);
                }
            }
        }
    }
    out
}

// ---------------------------------------------------------------------------
// uncited

const OWN: &[&str] = &["we", "our", "ours", "i", "my", "wir", "unser", "unsere", "unseren", "unserer", "unserem", "ich", "mein", "meine", "meinen", "meiner", "mir", "uns"];
const OWN_PHRASES: &[&str] = &["this thesis", "this paper", "diese arbeit", "dieser arbeit", "dieser untersuchung", "this study"];
const PHRASES: &[&str] = &[
    "studies show",
    "studies have shown",
    "studies suggest",
    "studies indicate",
    "studies demonstrate",
    "studies found",
    "research shows",
    "research has shown",
    "research indicates",
    "research suggests",
    "it is known",
    "it is well known",
    "it is well-known",
    "it is widely",
    "is widely known",
    "is widely accepted",
    "it has been shown",
    "it was shown",
    "has been shown",
    "have been shown",
    "according to",
    "significantly",
    "state of the art",
    "state-of-the-art",
    "outperform*",
    "most studies",
    "most researchers",
    "most authors",
    "most approaches",
    "most methods",
    "most users",
    "most people",
    "most experts",
    "most companies",
    "most papers",
    "the first to",
    "the first study",
    "the first work",
    "the first approach",
    "experts agree",
    "studien zeigen",
    "studien belegen",
    "studien haben gezeigt",
    "studien legen nahe",
    "forschung zeigt",
    "forschungen zeigen",
    "untersuchungen zeigen",
    "es ist bekannt",
    "bekanntlich",
    "bekannt ist",
    "laut",
    "nach angaben",
    "signifikant*",
    "erstmals",
    "stand der technik",
    "übertrifft",
    "übertreffen",
    "die meisten studien",
    "die meisten autoren",
    "die meisten forscher",
    "die meisten ansätze",
    "die meisten menschen",
    "die meisten nutzer",
    "es wurde gezeigt",
    "wurde gezeigt",
    "erwiesenermaßen",
];
const UNITS: &[&str] = &[
    "million", "millions", "billion", "billions", "millionen", "milliarden", "mio", "mrd", "patients", "participants", "respondents", "users", "people", "patienten", "teilnehmer", "probanden", "personen", "nutzer", "einwohner", "km", "kg", "gb", "tb", "kwh", "fold", "prozentpunkte",
];

fn find_phrase(lower: &str, phrase: &str) -> Option<usize> {
    let (pattern, prefix) = match phrase.strip_suffix('*') {
        Some(pattern) => (pattern, true),
        None => (phrase, false),
    };
    let mut from = 0;
    while let Some(found) = lower[from..].find(pattern) {
        let at = from + found;
        let end = at + pattern.len();
        let before = lower[..at].chars().next_back().is_none_or(|ch| !ch.is_alphanumeric());
        let after = prefix || lower[end..].chars().next().is_none_or(|ch| !ch.is_alphanumeric());
        if before && after {
            return Some(at);
        }
        from = end;
    }
    None
}

fn is_numeric(ch: char) -> bool {
    ch.is_ascii_digit()
}

/// A number with a percent sign or word, or with a unit, as written.
fn quantity(lower: &str) -> Option<String> {
    let chars: Vec<char> = lower.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if !is_numeric(chars[i]) || (i > 0 && (chars[i - 1].is_alphanumeric() || chars[i - 1] == '.' && i > 1 && is_numeric(chars[i - 2]))) {
            i += 1;
            continue;
        }
        let mut j = i;
        while j < chars.len() && (is_numeric(chars[j]) || (matches!(chars[j], '.' | ',') && chars.get(j + 1).is_some_and(|x| is_numeric(*x)))) {
            j += 1;
        }
        let mut k = j;
        while chars.get(k).is_some_and(|x| matches!(x, ' ' | '\u{a0}' | '-')) && k < j + 2 {
            k += 1;
        }
        let mut w = k;
        while w < chars.len() && (chars[w].is_alphabetic() || chars[w] == '%') {
            w += 1;
        }
        let word: String = chars[k..w].iter().collect();
        let trimmed: String = chars[i..w].iter().collect();
        if word.starts_with('%') && w > k {
            return Some(trimmed.trim().to_string());
        }
        if matches!(word.as_str(), "percent" | "prozent") || (word == "per" && lower.contains("per cent")) {
            return Some(trimmed);
        }
        if UNITS.contains(&word.as_str()) {
            return Some(trimmed);
        }
        i = j.max(i + 1);
    }
    None
}

/// What makes a sentence a claim that needs a source: the trigger, or none.
fn claim_trigger(sentence: &str) -> Option<String> {
    let lower = sentence.to_lowercase();
    if lower.contains('\u{4}') || OWN_PHRASES.iter().any(|phrase| lower.contains(phrase)) {
        return None;
    }
    if lower.split(|ch: char| !ch.is_alphanumeric()).any(|word| OWN.contains(&word)) {
        return None;
    }
    if let Some(found) = quantity(&lower) {
        return Some(found);
    }
    PHRASES.iter().find(|phrase| find_phrase(&lower, phrase).is_some()).map(|phrase| phrase.trim_end_matches('*').to_string())
}

fn uncited(preps: &[Prep], out: &mut Vec<Finding>) {
    let setup = preamble_files(preps);
    for (at, prep) in preps.iter().enumerate() {
        if setup.contains(&at) {
            continue;
        }
        let sents = &prep.sents;
        let cites = |at: usize| prep.flat.text[sents[at].start..sents[at].end].contains('\u{1}');
        for (at, sent) in sents.iter().enumerate() {
            let text = &prep.flat.text[sent.start..sent.end];
            if text.chars().count() < 25 {
                continue;
            }
            let near = (at > 0 && sents[at - 1].para == sent.para && cites(at - 1)) || cites(at) || (at + 1 < sents.len() && sents[at + 1].para == sent.para && cites(at + 1));
            if near {
                continue;
            }
            if let Some(trigger) = claim_trigger(text) {
                out.push(finding("uncited", &prep.src.file, prep.flat.line(sent.start), 2, format!("claim without citation (trigger: \"{trigger}\")"), show(text)));
            }
        }
    }
}

// ---------------------------------------------------------------------------
// acronyms

const KNOWN_ACRONYMS: &[&str] = &["PDF", "URL", "HTML", "XML", "JSON", "CSS", "USB", "CPU", "GPU", "RAM", "DNA", "RNA", "USA", "UK", "EU", "US", "IEEE", "ACM", "ISO", "DIN", "HTTP", "HTTPS", "SQL", "ID", "PC", "TV", "AD", "BC", "II", "III", "IV", "VI", "VII", "VIII", "IX", "XI", "XII", "OK"];

/// The acronyms of a text: key (plural `s` cut), start, end.
fn acronym_tokens(text: &str) -> Vec<(String, usize, usize)> {
    let mut out = Vec::new();
    let mut run: Option<usize> = None;
    let flush = |start: usize, end: usize, out: &mut Vec<(String, usize, usize)>| {
        let word = &text[start..end];
        let word_plain = word.strip_suffix('s').filter(|rest| rest.chars().count() >= 2 && rest.chars().all(char::is_uppercase)).unwrap_or(word);
        let letters: Vec<char> = word_plain.chars().collect();
        if letters.len() >= 2 && letters[0].is_uppercase() && letters[1].is_uppercase() && letters.iter().all(|ch| ch.is_uppercase()) && !text[..start].ends_with(['\\', '_']) && !text[end..].starts_with('_') {
            out.push((word_plain.to_string(), start, end));
        }
    };
    for (at, ch) in text.char_indices() {
        if ch.is_alphanumeric() {
            run.get_or_insert(at);
        } else if let Some(start) = run.take() {
            flush(start, at, &mut out);
        }
    }
    if let Some(start) = run {
        flush(start, text.len(), &mut out);
    }
    out
}

/// Whether the letters of `acronym` are the initials, in order, of the words.
fn initials_match(acronym: &str, words: &[&str]) -> bool {
    let letters: Vec<char> = acronym.chars().filter(|ch| ch.is_alphabetic()).flat_map(char::to_lowercase).collect();
    if letters.is_empty() {
        return false;
    }
    let initials: Vec<char> = words.iter().flat_map(|word| word.split('-')).filter_map(|part| part.chars().find(|ch| ch.is_alphabetic())).flat_map(char::to_lowercase).collect();
    let mut position = 0;
    let mut misses = 0;
    for (index, letter) in letters.iter().enumerate() {
        match initials[position..].iter().position(|initial| initial == letter) {
            Some(found) => position += found + 1,
            None => {
                if index == 0 {
                    return false;
                }
                misses += 1;
            }
        }
    }
    misses <= usize::from(letters.len() >= 4)
}

struct Def {
    acronym: String,
    source: usize,
    at: usize,
    line: usize,
}

/// The definitions in a text: `Long Form (ABC)` and `ABC (Long Form)`, with
/// the byte ranges of the acronym in them.
fn definitions(text: &str, tokens: &[(String, usize, usize)]) -> Vec<(String, usize, usize)> {
    let mut out = Vec::new();
    for (acronym, start, end) in tokens {
        let before = text[..*start].trim_end_matches(' ');
        let after = text[*end..].trim_start_matches(['s', ' ']);
        // `Long Form (ABC)`
        if before.ends_with('(') && text[*end..].trim_start_matches('s').starts_with([')', ',', ';']) {
            let head = &before[..before.len() - 1];
            let head = head.rsplit('\u{3}').next().unwrap_or(head);
            let words: Vec<&str> = head.split_whitespace().rev().take(acronym.chars().count() + 3).collect::<Vec<_>>().into_iter().rev().collect();
            if initials_match(acronym, &words) {
                out.push((acronym.clone(), *start, *end));
                continue;
            }
        }
        // `ABC (Long Form)`
        if after.starts_with('(')
            && let Some(close) = after.find(')')
            && close < 100
        {
            let words: Vec<&str> = after[1..close].split_whitespace().collect();
            if words.len() >= 2 && initials_match(acronym, &words) {
                out.push((acronym.clone(), *start, *end));
            }
        }
    }
    out
}

fn code_part(line: &str) -> &str {
    let mut escaped = false;
    for (at, ch) in line.char_indices() {
        match ch {
            '\\' => escaped = !escaped,
            '%' if !escaped => return &line[..at],
            _ => escaped = false,
        }
    }
    line
}

/// Glossary ids and short forms the project declares with `acro`,
/// `acronym`, `glossaries` or `glossaries-extra`.
fn glossary(sources: &[Source]) -> (HashSet<String>, HashSet<String>, Vec<(String, usize, String, String)>) {
    let (mut ids, mut shorts, mut uses) = (HashSet::new(), HashSet::new(), Vec::new());
    for source in sources.iter().filter(|source| source.kind == Kind::Latex) {
        let code: String = source.text.lines().map(code_part).collect::<Vec<_>>().join("\n");
        let c: Vec<char> = code.chars().collect();
        let mut i = 0;
        while i < c.len() {
            if c[i] != '\\' || !c.get(i + 1).is_some_and(|ch| ch.is_ascii_alphabetic()) {
                i += 1;
                continue;
            }
            let mut j = i + 1;
            while j < c.len() && (c[j].is_ascii_alphabetic() || c[j] == '*') {
                j += 1;
            }
            let name: String = c[i + 1..j].iter().collect();
            let mut groups: Vec<(char, String)> = Vec::new();
            let mut k = j;
            while k < c.len() && (c[k] == '{' || c[k] == '[') && groups.len() < 4 {
                let after = skip_group(&c, k);
                groups.push((c[k], c[k + 1..after.saturating_sub(1).max(k + 1)].iter().collect()));
                k = after;
            }
            let braces: Vec<&str> = groups.iter().filter(|(open, _)| *open == '{').map(|(_, text)| text.as_str()).collect();
            let line = c[..i].iter().filter(|ch| **ch == '\n').count() + 1;
            match name.trim_end_matches('*') {
                "newacronym" | "newabbreviation" if braces.len() >= 2 => {
                    ids.insert(braces[0].trim().to_string());
                    shorts.insert(braces[1].trim().to_string());
                }
                "newglossaryentry" if !braces.is_empty() => {
                    ids.insert(braces[0].trim().to_string());
                }
                "acro" if !braces.is_empty() => {
                    ids.insert(braces[0].trim().to_string());
                    let short = groups.iter().find(|(open, _)| *open == '[').map_or(braces[0], |(_, text)| text.as_str());
                    shorts.insert(short.trim().to_string());
                }
                "DeclareAcronym" if braces.len() >= 2 => {
                    ids.insert(braces[0].trim().to_string());
                    if let Some(at) = braces[1].find("short") {
                        let value = braces[1][at + 5..].trim_start().trim_start_matches('=');
                        shorts.insert(value.split(',').next().unwrap_or("").trim().to_string());
                    }
                }
                "ac" | "Ac" | "acs" | "acl" | "acf" | "acp" | "acsp" | "aclp" | "acfp" | "gls" | "Gls" | "glspl" | "acrshort" | "acrlong" | "acrfull" if !braces.is_empty() => {
                    uses.push((braces[0].trim().to_string(), line, source.file.clone(), format!("\\{name}{{{}}}", braces[0])));
                }
                _ => {}
            }
            i = j;
        }
    }
    (ids, shorts, uses)
}

fn acronyms(preps: &[Prep], sources: &[Source], out: &mut Vec<Finding>) {
    let (ids, shorts, glossary_uses) = glossary(sources);
    if !ids.is_empty() {
        for (id, line, file, text) in &glossary_uses {
            if !ids.contains(id) {
                out.push(finding("acronyms", file, *line, 2, format!("glossary entry {id} is not defined"), text));
            }
        }
    }
    let order = reading_order(preps);
    let mut defs: Vec<Def> = Vec::new();
    let mut uses: HashMap<String, (usize, usize, usize)> = HashMap::new();
    let setup = preamble_files(preps);
    for (rank, &index) in order.iter().enumerate() {
        let prep = &preps[index];
        if setup.contains(&index) {
            continue;
        }
        let tokens = acronym_tokens(&prep.flat.text);
        let defined = definitions(&prep.flat.text, &tokens);
        let in_def: HashSet<usize> = defined.iter().map(|(_, start, _)| *start).collect();
        for (acronym, start, _) in &defined {
            defs.push(Def { acronym: acronym.clone(), source: rank, at: *start, line: prep.flat.line(*start) });
        }
        for (acronym, start, _) in &tokens {
            if in_def.contains(start) || KNOWN_ACRONYMS.contains(&acronym.as_str()) || shorts.contains(acronym) {
                continue;
            }
            uses.entry(acronym.clone()).and_modify(|first| *first = (*first).min((rank, *start, prep.flat.line(*start)))).or_insert((rank, *start, prep.flat.line(*start)));
        }
    }
    let file_at = |rank: usize| preps[order[rank]].src.file.as_str();
    let flat_at = |rank: usize| &preps[order[rank]].flat.text;
    let mut seen: HashMap<&str, &Def> = HashMap::new();
    let mut first_def: HashMap<&str, (usize, usize)> = HashMap::new();
    for def in &defs {
        if shorts.contains(&def.acronym) || KNOWN_ACRONYMS.contains(&def.acronym.as_str()) {
            continue;
        }
        first_def.entry(&def.acronym).and_modify(|first| *first = (*first).min((def.source, def.at))).or_insert((def.source, def.at));
        if let Some(first) = seen.get(def.acronym.as_str()) {
            let text = around(flat_at(def.source), def.at, 40);
            out.push(finding("acronyms", file_at(def.source), def.line, 3, format!("{} defined twice (first at {}:{})", def.acronym, file_at(first.source), first.line), show(&text)));
        } else {
            seen.insert(&def.acronym, def);
        }
    }
    let mut late: Vec<(&String, &(usize, usize, usize))> = uses.iter().collect();
    late.sort_by_key(|(_, (rank, at, _))| (*rank, *at));
    for (acronym, (rank, at, line)) in late {
        let context: String = flat_at(*rank)[*at..].chars().take(80).collect();
        let text = show(&context);
        match first_def.get(acronym.as_str()) {
            None => out.push(finding("acronyms", file_at(*rank), *line, 3, format!("{acronym} is used but never defined"), text)),
            Some((def_rank, def_at)) if (*def_rank, *def_at) > (*rank, *at) => {
                let def_line = defs.iter().find(|def| def.acronym == *acronym && def.source == *def_rank && def.at == *def_at).map_or(0, |def| def.line);
                out.push(finding("acronyms", file_at(*rank), *line, 3, format!("{acronym} is used before its definition at {}:{def_line}", file_at(*def_rank)), text));
            }
            _ => {}
        }
    }
}

// ---------------------------------------------------------------------------
// refs

const FLOATS: &[&str] = &["figure", "table", "subfigure", "longtable", "sidewaystable", "sidewaysfigure", "wrapfigure", "wraptable"];
const PREFIXES: &[&str] = &["figure", "fig.", "fig", "table", "tab.", "tab", "section", "sec.", "abbildung", "abb.", "abb", "tabelle", "kapitel", "abschnitt", "equation", "eq.", "gleichung", "chapter", "appendix", "anhang"];

fn refs(preps: &[Prep], input: &Input, out: &mut Vec<Finding>) {
    let mut referenced: HashSet<&str> = HashSet::new();
    let mut defined: HashMap<&str, (&str, usize)> = HashMap::new();
    for prep in preps {
        referenced.extend(prep.scan.refs.iter().chain(&prep.scan.either).map(|key| key.name.as_str()));
        referenced.extend(prep.scan.cites.iter().map(|key| key.name.as_str()));
    }
    for prep in preps {
        let file = prep.src.file.as_str();
        if input.index_ready {
            for key in &prep.scan.refs {
                if key.name != "*" && !(input.knows_label)(&key.name) {
                    let line = line_of(&prep.src.text, key.range.start);
                    out.push(finding("refs", file, line, 1, format!("undefined label {}: the PDF shows ??", key.name), prep.src.text.lines().nth(line - 1).unwrap_or("").trim()));
                }
            }
        }
        for label in &prep.scan.labels {
            let line = label.line + 1;
            let text = prep.src.text.lines().nth(label.line).unwrap_or("").trim().to_string();
            if let Some((other_file, other_line)) = defined.get(label.name.as_str()) {
                out.push(finding("refs", file, line, 1, format!("duplicate label {} (first at {other_file}:{other_line})", label.name), &text));
            } else {
                defined.insert(&label.name, (file, line));
            }
            let env = label.env.trim_end_matches('*');
            if FLOATS.contains(&env) && !referenced.contains(label.name.as_str()) {
                out.push(finding("refs", file, line, 3, format!("{env} {} is never referenced", label.name), &text));
            }
        }
    }
    // Hand-written "Figure~\ref" next to \autoref and \cref in one document.
    let mut manual: Vec<(&str, usize, String)> = Vec::new();
    let mut automatic: Vec<(&str, usize, String)> = Vec::new();
    for prep in preps.iter().filter(|prep| prep.src.kind == Kind::Latex) {
        let m = &prep.masked;
        for (at, _) in m.match_indices("\\ref{") {
            let before = m[..at].trim_end_matches(['~', ' ', '\u{a0}']);
            let before = before.strip_suffix("\\").unwrap_or(before).trim_end_matches(['~', ' ']);
            let word: String = before.chars().rev().take_while(|ch| ch.is_alphabetic() || *ch == '.').collect::<Vec<_>>().into_iter().rev().collect();
            if PREFIXES.contains(&word.to_lowercase().as_str()) {
                manual.push((&prep.src.file, line_of(m, at), m.lines().nth(line_of(m, at) - 1).unwrap_or("").trim().to_string()));
            }
        }
        for command in ["\\autoref{", "\\cref{", "\\Cref{", "\\vref{", "\\autoref*{", "\\cref*{"] {
            for (at, _) in m.match_indices(command) {
                automatic.push((&prep.src.file, line_of(m, at), m.lines().nth(line_of(m, at) - 1).unwrap_or("").trim().to_string()));
            }
        }
    }
    if !manual.is_empty() && !automatic.is_empty() {
        let (minority, other, name, other_name) = if manual.len() <= automatic.len() { (&manual, &automatic, "Figure~\\ref", "\\autoref/\\cref") } else { (&automatic, &manual, "\\autoref/\\cref", "Figure~\\ref") };
        let (file, line, text) = &minority[0];
        out.push(finding("refs", file, *line, 3, format!("mixed reference forms: {} x {name} and {} x {other_name}", minority.len(), other.len()), text));
    }
}

// ---------------------------------------------------------------------------
// bib

fn normalized_doi(doi: &str) -> String {
    let doi = doi.trim().to_lowercase();
    doi.trim_start_matches("https://doi.org/").trim_start_matches("http://dx.doi.org/").trim_start_matches("https://dx.doi.org/").trim_start_matches("doi:").to_string()
}

fn bib(preps: &[Prep], input: &Input, out: &mut Vec<Finding>) {
    let mut cited: HashSet<&str> = HashSet::new();
    let mut all = false;
    for prep in preps {
        all |= prep.scan.cite_all;
        cited.extend(prep.scan.cites.iter().chain(&prep.scan.either).map(|key| key.name.as_str()));
        cited.extend(prep.scan.bibitems.iter().map(|key| key.name.as_str()));
    }
    for prep in preps {
        for key in prep.scan.cites.iter().filter(|key| key.name != "*" && !(input.has_entry)(&key.name)) {
            let line = line_of(&prep.src.text, key.range.start);
            out.push(finding("bib", &prep.src.file, line, 1, format!("cited key {} is not in any bibliography", key.name), prep.src.text.lines().nth(line - 1).unwrap_or("").trim()));
        }
    }
    let mut by_doi: HashMap<String, &BibEntry> = HashMap::new();
    let mut by_title: HashMap<String, &BibEntry> = HashMap::new();
    for entry in &input.bibs {
        let place = |what: &str| format!("@{}{{{}, {what}", entry.kind, entry.key);
        let kind = entry.kind.to_lowercase();
        let needs: &[(&str, &[&str])] = match kind.as_str() {
            "article" => &[("author", &["author"]), ("title", &["title"]), ("journal", &["journal", "journaltitle"]), ("year", &["year", "date"])],
            "inproceedings" | "conference" => &[("author", &["author"]), ("title", &["title"]), ("booktitle", &["booktitle"]), ("year", &["year", "date"])],
            "book" => &[("author or editor", &["author", "editor"]), ("title", &["title"]), ("publisher", &["publisher"]), ("year", &["year", "date"])],
            _ => &[],
        };
        let missing: Vec<&str> = needs.iter().filter(|(_, names)| entry.field(names).is_none()).map(|(name, _)| *name).collect();
        if !missing.is_empty() {
            out.push(finding("bib", &entry.file, entry.line, 1, format!("{} {} lacks {}", kind, entry.key, missing.join(", ")), place("")));
        }
        if matches!(kind.as_str(), "article" | "inproceedings") && entry.field(&["doi", "url", "eprint"]).is_none() {
            out.push(finding("bib", &entry.file, entry.line, 5, format!("{} {} has no doi or url", kind, entry.key), place("")));
        }
        if let Some(year) = entry.field(&["year", "date"]).and_then(|value| value.get(..4)).and_then(|digits| digits.parse::<i32>().ok())
            && year > input.year
        {
            out.push(finding("bib", &entry.file, entry.line, 1, format!("{} {} has the year {year}, which is in the future", kind, entry.key), place("")));
        }
        let doi = entry.field(&["doi"]).map(normalized_doi).unwrap_or_default();
        let title: String = entry.field(&["title"]).unwrap_or("").to_lowercase().chars().filter(|ch| ch.is_alphanumeric()).collect();
        let twin = (!doi.is_empty()).then(|| by_doi.get(&doi).map(|other| (*other, "doi"))).flatten().or_else(|| (title.chars().count() >= 12).then(|| by_title.get(&title).map(|other| (*other, "title"))).flatten());
        if let Some((other, what)) = twin
            && other.key != entry.key
        {
            out.push(finding("bib", &entry.file, entry.line, 1, format!("same {what} as {} ({}:{})", other.key, other.file, other.line), place("")));
        }
        if !doi.is_empty() {
            by_doi.entry(doi).or_insert(entry);
        }
        if title.chars().count() >= 12 {
            by_title.entry(title).or_insert(entry);
        }
        if !all && !entry.managed && !cited.contains(entry.key.as_str()) {
            out.push(finding("bib", &entry.file, entry.line, 4, format!("{} is never cited", entry.key), place("")));
        }
    }
}

// ---------------------------------------------------------------------------
// numbers

struct Number {
    value: String,
    class: &'static str,
    shown: String,
}

/// Numbers of four digits or more with their separators.
fn numbers_in(text: &str) -> Vec<(usize, Number)> {
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        if !chars[i].1.is_ascii_digit() || (i > 0 && (chars[i - 1].1.is_alphanumeric() || matches!(chars[i - 1].1, '.' | ',' | '-' | '_' | '/'))) {
            i += 1;
            continue;
        }
        let mut j = i;
        let mut value = String::new();
        let mut class = "plain";
                while j < chars.len() && chars[j].1.is_ascii_digit() {
            value.push(chars[j].1);
            j += 1;
        }
        let first_group = j - i;
        let mut valid = true;
        while j + 3 < chars.len() && matches!(chars[j].1, ',' | '.' | ' ' | '\u{a0}' | '\u{202f}') && chars[j + 1..j + 4].iter().all(|(_, ch)| ch.is_ascii_digit()) && first_group <= 3 {
            let sep = match chars[j].1 {
                ',' => "comma",
                '.' => "dot",
                _ => "space",
            };
            if chars.get(j + 4).is_some_and(|(_, ch)| ch.is_ascii_digit()) {
                break;
            }
            if class != "plain" && class != sep {
                valid = false;
            }
            class = sep;
            value.extend(chars[j + 1..j + 4].iter().map(|(_, ch)| *ch));
            j += 4;
        }
        // A decimal part makes it no thousands group.
        if chars.get(j).is_some_and(|(_, ch)| matches!(ch, '.' | ',')) && chars.get(j + 1).is_some_and(|(_, ch)| ch.is_ascii_digit()) {
            while j < chars.len() && (chars[j].1.is_ascii_digit() || (matches!(chars[j].1, '.' | ',') && chars.get(j + 1).is_some_and(|(_, ch)| ch.is_ascii_digit()))) {
                j += 1;
            }
            i = j;
            continue;
        }
        if class == "dot" && value.len() <= 4 {
            valid = false;
        }
        let end = chars.get(j).map_or(text.len(), |(at, _)| *at);
        if valid && value.len() >= 4 {
            out.push((chars[i].0, Number { value, class, shown: text[chars[i].0..end].to_string() }));
        }
        i = j.max(i + 1);
    }
    out
}

fn numbers(preps: &[Prep], out: &mut Vec<Finding>) {
    // The same value, written in different ways. Plain four-digit numbers
    // starting with 1 or 2 are years more often than quantities, so they only
    // count as one way when another way of that value exists.
    let mut seen: HashMap<String, Vec<(&'static str, String, &str, usize)>> = HashMap::new();
    let mut plain_years: HashMap<String, ()> = HashMap::new();
    for prep in preps {
        for (at, number) in numbers_in(&prep.flat.text) {
            let line = prep.flat.line(at);
            seen.entry(number.value.clone()).or_default().push((number.class, number.shown.clone(), &prep.src.file, line));
        }
        for (_, number) in four_digit_years(&prep.flat.text) {
            plain_years.insert(number, ());
        }
    }
    let mut values: Vec<_> = seen.into_iter().collect();
    values.sort_by(|left, right| left.0.cmp(&right.0));
    for (value, forms) in values {
        let mut classes: Vec<&str> = forms.iter().map(|form| form.0).collect();
        if plain_years.contains_key(&value) {
            classes.push("plain");
        }
        classes.sort_unstable();
        classes.dedup();
        if classes.len() < 2 {
            continue;
        }
        let first = &forms[0];
        let other = forms.iter().find(|form| form.0 != first.0).unwrap_or(&forms[forms.len() - 1]);
        out.push(finding("numbers", other.2, other.3, 3, format!("{value} is written {} and {} (first at {}:{})", first.1, other.1, first.2, first.3), format!("{} / {}", first.1, other.1)));
    }
    for prep in preps {
        for sent in &prep.sents {
            let text = &prep.flat.text[sent.start..sent.end];
            let found = percentages(text);
            let decimals: HashSet<usize> = found.iter().filter(|(shown, _)| !matches!(shown.as_str(), "0" | "100")).map(|(_, decimals)| *decimals).collect();
            if found.len() >= 2 && decimals.len() >= 2 {
                let list: Vec<String> = found.iter().map(|(shown, _)| format!("{shown}%")).collect();
                out.push(finding("numbers", &prep.src.file, prep.flat.line(sent.start), 3, format!("percentages with different decimals: {}", list.join(", ")), show(text)));
            }
        }
    }
}

/// Plain four-digit numbers that may be quantities, e.g. 2000, with offsets.
fn four_digit_years(text: &str) -> Vec<(usize, String)> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i].is_ascii_digit() && (i == 0 || !(bytes[i - 1].is_ascii_alphanumeric() || matches!(bytes[i - 1], b'.' | b',' | b'-' | b'_' | b'/'))) {
            let mut j = i;
            while j < bytes.len() && bytes[j].is_ascii_digit() {
                j += 1;
            }
            let decimal = j < bytes.len() && matches!(bytes[j], b'.' | b',') && bytes.get(j + 1).is_some_and(|b| b.is_ascii_digit());
            if j - i == 4 && !decimal && !(j < bytes.len() && bytes[j].is_ascii_alphanumeric()) {
                out.push((i, text[i..j].to_string()));
            }
            i = j.max(i + 1);
        } else {
            i += 1;
        }
    }
    out
}

/// Percentages of a sentence: the number as written and its decimals.
fn percentages(text: &str) -> Vec<(String, usize)> {
    let mut out = Vec::new();
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i].is_ascii_digit() && (i == 0 || !(chars[i - 1].is_alphanumeric() || matches!(chars[i - 1], '.' | ','))) {
            let mut j = i;
            while j < chars.len() && (chars[j].is_ascii_digit() || (matches!(chars[j], '.' | ',') && chars.get(j + 1).is_some_and(|ch| ch.is_ascii_digit()))) {
                j += 1;
            }
            let number: String = chars[i..j].iter().collect();
            let mut k = j;
            while chars.get(k).is_some_and(|ch| matches!(ch, ' ' | '\u{a0}')) {
                k += 1;
            }
            if chars.get(k) == Some(&'%') {
                let decimals = number.split(['.', ',']).nth(1).map_or(0, str::len);
                out.push((number, decimals));
            }
            i = j;
        } else {
            i += 1;
        }
    }
    out
}

// ---------------------------------------------------------------------------
// style

const CONTRACTIONS: &[&str] = &["it's", "that's", "there's", "here's", "what's", "let's", "we've", "we're", "they're", "they've", "you're", "i'm", "i've", "we'll", "it'll", "i'll", "he's", "she's", "who's"];

fn style(preps: &[Prep], input: &Input, out: &mut Vec<Finding>) {
    for prep in preps {
        let file = prep.src.file.as_str();
        let latex = prep.src.kind == Kind::Latex;
        for (number, (raw, masked)) in prep.src.text.lines().zip(prep.masked.lines()).enumerate() {
            let line = number + 1;
            let code = if latex { code_part(raw) } else { raw };
            let lower = raw.to_lowercase();
            if code.contains("\\todo") || code.contains("\\TODO") {
                out.push(finding("style", file, line, 1, "unresolved \\todo", raw.trim()));
            }
            if let Some(word) = ["TODO", "FIXME", "XXX"].iter().find(|word| find_phrase(raw, &word.to_lowercase()).is_none() && has_word(raw, word)) {
                let in_comment = code.len() < raw.len() && !code.contains(word);
                out.push(finding("style", file, line, 1, if in_comment { format!("{word} in a comment") } else { format!("{word} left in the text") }, raw.trim()));
            }
            if lower.contains("lorem ipsum") {
                out.push(finding("style", file, line, 1, "placeholder text (Lorem ipsum)", raw.trim()));
            }
            if masked.contains("??") && !masked.contains("\\url") {
                out.push(finding("style", file, line, 1, "?? in the text", raw.trim()));
            }
            let body = masked.trim_start();
            if let Some(at) = double_space(body) {
                out.push(finding("style", file, line, 6, "double space after a sentence", around(body, at, 20)));
            }
            let flat = masked.replace("\\,", " ").replace("\\ ", " ").replace('~', " ");
            let lowered = flat.to_lowercase();
            for form in ["e.g.", "i.e.", "e. g.", "i. e."] {
                let mut from = 0;
                while let Some(found) = lowered[from..].find(form) {
                    let at = from + found;
                    let end = at + form.len();
                    from = end;
                    if lowered[..at].chars().next_back().is_some_and(char::is_alphanumeric) {
                        continue;
                    }
                    let rest = lowered[end..].trim_start_matches(' ');
                    let comma = lowered[end..].starts_with(',');
                    if !comma && rest.chars().next().is_some_and(|ch| ch.is_alphanumeric()) {
                        out.push(finding("style", file, line, 5, format!("{} without a comma after it", &lowered[at..end]), flat.trim()));
                    }
                }
            }
            if let Some(at) = find_phrase(&lowered, "etc.") {
                out.push(finding("style", file, line, 5, "etc. in formal text", around(&lowered, at, 30)));
            }
            let apostrophes = lowered.replace(['’', '´', '`'], "'");
            if let Some(word) = apostrophes.split(|ch: char| !(ch.is_alphabetic() || ch == '\'')).find(|word| CONTRACTIONS.contains(word) || (word.ends_with("n't") && word.chars().count() >= 5)) {
                out.push(finding("style", file, line, 5, format!("contraction {word} in prose"), flat.trim()));
            }
        }
    }
    for (file, line, message) in &input.log {
        out.push(finding("style", file, *line, 1, "the last build reports it", message));
    }
}

fn has_word(text: &str, word: &str) -> bool {
    text.match_indices(word).any(|(at, _)| {
        text[..at].chars().next_back().is_none_or(|ch| !ch.is_alphanumeric()) && text[at + word.len()..].chars().next().is_none_or(|ch| !ch.is_alphanumeric())
    })
}

/// Where two or more spaces follow the end of a sentence.
fn double_space(line: &str) -> Option<usize> {
    let bytes = line.as_bytes();
    (1..bytes.len().saturating_sub(2)).find(|&at| matches!(bytes[at - 1], b'.' | b'!' | b'?') && bytes[at] == b' ' && bytes[at + 1] == b' ' && line[at..].trim_start().chars().next().is_some_and(char::is_uppercase) && at > 3)
}

// ---------------------------------------------------------------------------
// budget

const BACK_MATTER: &[&str] = &["abstract", "zusammenfassung", "references", "literatur", "bibliograph", "appendix", "anhang", "acknowledg", "danksagung", "verzeichnis", "contents", "inhalt", "preface", "vorwort", "declaration", "erklärung", "eidesstattliche"];

fn words(text: &str) -> usize {
    plain(text).split_whitespace().count()
}

fn budget(input: &Input, out: &mut Vec<Finding>) {
    let Some(top) = input.spans.iter().map(|span| span.level).min() else {
        return;
    };
    let mut parts: Vec<(&Span, usize)> = Vec::new();
    for span in input.spans.iter().filter(|span| span.level == top) {
        let Some(source) = input.sources.iter().find(|source| source.file == span.file) else {
            continue;
        };
        let body: String = source.text.lines().skip(span.start + 1).take(span.end.saturating_sub(span.start + 1)).collect::<Vec<_>>().join("\n");
        parts.push((span, words(&mask(&body, source.kind))));
    }
    let total: usize = parts.iter().map(|(_, count)| count).sum();
    if let Some(max) = input.max_words
        && total > max
    {
        out.push(finding("budget", parts.first().map_or("", |(span, _)| span.file.as_str()), 1, 1, format!("{total} words, {} over the limit of {max}", total - max), format!("{total} words in {} top-level sections", parts.len())));
    }
    let counted: Vec<&(&Span, usize)> = parts.iter().filter(|(span, _)| !BACK_MATTER.iter().any(|name| span.title.to_lowercase().contains(name))).collect();
    let base: usize = counted.iter().map(|(_, count)| count).sum();
    if counted.len() < 4 || base == 0 {
        return;
    }
    for (span, count) in counted {
        let share = *count as f64 * 100.0 / base as f64;
        if share < 3.0 || share > 35.0 {
            out.push(finding("budget", &span.file, span.start + 1, 3, format!("section is {share:.1}% of the paper ({count} of {base} words): {}", if share < 3.0 { "under 3%" } else { "over 35%" }), &span.title));
        }
    }
}

// ---------------------------------------------------------------------------

pub(crate) fn audit(input: &Input, checks: &[&str], scope: &Scope) -> Report {
    let preps: Vec<Prep> = input.sources.iter().map(prepare).collect();
    let mut findings = Vec::new();
    let mut ran = Vec::new();
    let mut skipped: Vec<String> = CHECKS.iter().filter(|name| !checks.contains(name)).map(|name| format!("{name} (not asked)")).collect();
    for name in CHECKS.iter().filter(|name| checks.contains(name)) {
        match *name {
            "uncited" => uncited(&preps, &mut findings),
            "acronyms" => acronyms(&preps, &input.sources, &mut findings),
            "refs" => {
                refs(&preps, input, &mut findings);
                if !input.index_ready {
                    skipped.push("refs: undefined labels (bibliography still being read)".to_string());
                }
            }
            "bib" => {
                if !input.index_ready {
                    skipped.push("bib (bibliography still being read)".to_string());
                    continue;
                }
                bib(&preps, input, &mut findings);
            }
            "numbers" => numbers(&preps, &mut findings),
            "style" => style(&preps, input, &mut findings),
            _ => budget(input, &mut findings),
        }
        ran.push(*name);
    }
    findings.retain(|found| {
        scope.file.as_ref().is_none_or(|file| *file == found.file) && scope.lines.is_none_or(|(from, to)| (from..=to).contains(&found.line))
    });
    let position = |name: &str| CHECKS.iter().position(|check| *check == name).unwrap_or(0);
    let file_position = |file: &str| input.sources.iter().position(|source| source.file == file).unwrap_or(usize::MAX);
    findings.sort_by_key(|found| (found.rank, position(found.check), file_position(&found.file), found.line));
    findings.dedup_by(|a, b| a.check == b.check && a.file == b.file && a.line == b.line && a.message == b.message);
    Report { findings, ran, skipped }
}

pub(crate) fn render(report: &Report, limit: usize) -> String {
    let mut out = String::new();
    for found in report.findings.iter().take(limit) {
        out.push_str(&format!("{} {}:{} {} :: {}\n", found.check, found.file, found.line, found.message, found.text));
    }
    let counts: Vec<String> = CHECKS.iter().filter_map(|name| Some((name, report.findings.iter().filter(|found| found.check == *name).count())).filter(|_| report.ran.contains(name))).map(|(name, count)| format!("{count} {name}")).collect();
    let shown = if report.findings.len() > limit { format!("; showing the first {limit}") } else { String::new() };
    out.push_str(&format!("{} findings ({}){shown}; checked: {}; not checked: {}", report.findings.len(), counts.join(", "), report.ran.join(", "), if report.skipped.is_empty() { "none".to_string() } else { report.skipped.join(", ") }));
    out
}

fn year_now() -> i32 {
    let seconds = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |elapsed| elapsed.as_secs());
    1970 + (seconds / 31_556_952) as i32
}

impl Workspace {
    /// The mechanical audit of the project, a file or a section.
    pub(super) fn agent_audit(&self, command: &Value, cx: &App) -> Result<Value, String> {
        let root = self.root.clone().ok_or("No project is open.")?;
        let _ = root;
        let asked: Vec<String> = command.get("checks").and_then(Value::as_array).map(|list| list.iter().filter_map(|item| item.as_str().map(str::to_lowercase)).collect()).unwrap_or_default();
        if let Some(bad) = asked.iter().find(|name| !CHECKS.contains(&name.as_str())) {
            return Err(format!("Unknown check {bad}; known: {}.", CHECKS.join(", ")));
        }
        let checks: Vec<&str> = if asked.is_empty() { CHECKS.to_vec() } else { CHECKS.iter().copied().filter(|name| asked.iter().any(|asked| asked == name)).collect() };
        let limit = command.get("limit").and_then(Value::as_u64).map_or(LIMIT, |limit| (limit as usize).clamp(1, 500));
        let mut sources = Vec::new();
        let mut spans = Vec::new();
        for path in self.agent_files(cx) {
            let Ok(text) = self.agent_text(&path, cx) else {
                continue;
            };
            let file = self.relative_to_project(&path);
            let language = Language::from_path(&path);
            for Section { title, level, start, end, .. } in self.agent_sections(&path, &text, cx).iter().cloned() {
                spans.push(Span { file: file.clone(), title, level, start, end });
            }
            let kind = match language {
                Language::Latex => Kind::Latex,
                Language::Typst => Kind::Typst,
                _ => Kind::Markdown,
            };
            sources.push(Source { file, text, kind });
        }
        let mut managed: HashMap<std::path::PathBuf, bool> = HashMap::new();
        let mut bibs = Vec::new();
        for entry in self.citations.entries.iter().filter(|entry| entry.kind != "bibitem") {
            let is_managed = *managed.entry(entry.path.to_path_buf()).or_insert_with(|| self.agent_text(&entry.path, cx).is_ok_and(|text| text.trim_start().starts_with("% editor:managed")));
            bibs.push(BibEntry { key: entry.key.clone(), kind: entry.kind.clone(), file: self.relative_to_project(&entry.path), line: entry.line + 1, managed: is_managed, fields: entry.fields.clone() });
        }
        let scope_name = command.get("scope").and_then(Value::as_str).map(str::trim).unwrap_or("project");
        let scope = if scope_name.is_empty() || scope_name == "project" {
            Scope::default()
        } else if let Some(rest) = scope_name.strip_prefix("sec:") {
            let (path, _, section) = self.agent_section(rest, cx)?;
            Scope { file: Some(self.relative_to_project(&path)), lines: Some((section.start + 1, section.end)) }
        } else {
            let path = self.agent_path(scope_name)?;
            Scope { file: Some(self.relative_to_project(&path)), lines: None }
        };
        let log = self
            .diagnostics
            .iter()
            .filter(|diagnostic| diagnostic.message.to_lowercase().contains("undefined"))
            .filter_map(|diagnostic| Some((self.relative_to_project(diagnostic.file.as_ref()?), diagnostic.line.unwrap_or(1), diagnostic.message.lines().next().unwrap_or("").to_string())))
            .collect();
        let citations = &self.citations;
        let input = Input {
            sources,
            bibs,
            spans,
            knows_label: &|name| citations.knows_label(name),
            has_entry: &|name| citations.entry(name).is_some(),
            index_ready: self.citations_ready,
            year: year_now(),
            max_words: command.get("max_words").and_then(Value::as_u64).map(|words| words as usize),
            log,
        };
        let report = audit(&input, &checks, &scope);
        Ok(json!({ "text": render(&report, limit) }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_is_no_prose() {
        let masked = mask("Die \\texttt{WHERE}-Klausel und \\verb|SELECT| sowie \\lstinline{ALLOW} gelten.", Kind::Latex);
        assert!(!masked.contains("WHERE") && !masked.contains("SELECT") && !masked.contains("ALLOW"), "{masked}");
        assert!(masked.contains("Klausel") && masked.contains("gelten"));
    }

    fn latex(text: &str) -> Source {
        Source { file: "main.tex".to_string(), text: text.to_string(), kind: Kind::Latex }
    }

    fn run(sources: Vec<Source>, bibs: Vec<BibEntry>, checks: &[&str]) -> Report {
        let input = Input { sources, bibs, spans: Vec::new(), knows_label: &|name| name != "nope", has_entry: &|name| name.starts_with("k"), index_ready: true, year: 2026, max_words: None, log: Vec::new() };
        audit(&input, checks, &Scope::default())
    }

    fn one(text: &str, check: &str) -> Vec<String> {
        let checks = [CHECKS.iter().find(|name| **name == check).copied().unwrap()];
        run(vec![latex(text)], Vec::new(), &checks).findings.iter().map(|found| format!("{}:{} {}", found.line, found.message, found.text)).collect()
    }

    fn entry(key: &str, kind: &str, fields: &[(&str, &str)]) -> BibEntry {
        BibEntry { key: key.to_string(), kind: kind.to_string(), file: "a.bib".to_string(), line: 1, managed: false, fields: fields.iter().map(|(name, value)| (name.to_string(), value.to_string())).collect() }
    }

    #[test]
    fn a_number_claim_needs_a_source() {
        let found = one("\\begin{document}\nUsers spend 45\\% of their time on this task every single day.\n", "uncited");
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].starts_with("2:claim without citation (trigger: \"45%\")"), "{found:?}");
        assert!(one("\\begin{document}\nNutzer verbringen 45 Prozent ihrer Zeit mit dieser Aufgabe jeden Tag.\n", "uncited")[0].contains("45 prozent"));
    }

    #[test]
    fn a_cite_in_the_same_or_the_next_sentence_clears_the_claim() {
        assert!(one("\\begin{document}\nUsers spend 45\\% of their time on it \\cite{k1}.\n", "uncited").is_empty());
        assert!(one("\\begin{document}\nStudies show that users leave early. This holds widely~\\cite{k1}.\n", "uncited").is_empty());
        assert!(one("\\begin{document}\nStudien zeigen, dass Nutzer früh gehen. Das gilt breit~\\citep{k1}.\n", "uncited").is_empty());
        // Another paragraph does not help.
        assert_eq!(one("\\begin{document}\nStudies show that users leave early.\n\nThis holds widely~\\cite{k1}.\n", "uncited").len(), 1);
    }

    #[test]
    fn phrases_trigger_in_both_languages() {
        assert!(one("\\begin{document}\nResearch shows that attention drifts after twenty minutes.\n", "uncited")[0].contains("research shows"));
        assert!(one("\\begin{document}\nLaut dem Bericht steigt die Nachfrage in den nächsten Jahren deutlich an.\n", "uncited")[0].contains("laut"));
        assert!(one("\\begin{document}\nDas Verfahren ist signifikant besser als frühere Ansätze im Feld.\n", "uncited")[0].contains("signifikant"));
        assert!(one("\\begin{document}\nThis approach outperforms every earlier one in the field.\n", "uncited")[0].contains("outperform"));
    }

    #[test]
    fn own_results_math_headings_captions_and_comments_are_not_claims() {
        assert!(one("\\begin{document}\nWe measured 45% of the time spent in the new interface.\n", "uncited").is_empty());
        assert!(one("\\begin{document}\nWir erreichen 45 Prozent Verbesserung gegenüber dem Ausgangswert hier.\n", "uncited").is_empty());
        assert!(one("\\begin{document}\n\\section{Studies show 45% growth in the first year}\n", "uncited").is_empty());
        assert!(one("\\begin{document}\n\\begin{figure}\n\\caption{Research shows 45% of the people leave early.}\n\\end{figure}\n", "uncited").is_empty());
        assert!(one("\\begin{document}\n% Research shows 45% of the people leave early.\n$p = 45\\%$ is the share of users here.\n", "uncited").is_empty());
        assert!(one("\\begin{document}\nAs Table~\\ref{t} shows, 45\\% of the users leave early in the trial.\n", "uncited").is_empty());
        assert!(one("\\begin{document}\nThe share is large. It rose to a high level by the end of the day.\n", "uncited").is_empty());
    }

    #[test]
    fn a_sentence_does_not_end_at_an_abbreviation() {
        let found = one("\\begin{document}\nAs shown e.g. by many authors, it is well known that most studies agree \\cite{k1}.\n", "uncited");
        assert!(found.is_empty(), "{found:?}");
    }

    #[test]
    fn an_acronym_must_be_defined_before_use() {
        let found = one("\\begin{document}\nThe CNN works well here.\n\nA Convolutional Neural Network (CNN) is used.\n", "acronyms");
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].contains("CNN is used before its definition at main.tex:4"), "{found:?}");
        assert!(one("\\begin{document}\nA Convolutional Neural Network (CNN) is used. The CNNs work.\n", "acronyms").is_empty());
        assert!(one("\\begin{document}\nDas Bundesministerium für Bildung und Forschung (BMBF) fördert es. Das BMBF zahlt.\n", "acronyms").is_empty());
        assert!(one("\\begin{document}\nDie SVM trennt die Klassen gut.\n", "acronyms")[0].contains("SVM is used but never defined"));
    }

    #[test]
    fn an_acronym_defined_twice_is_reported_and_known_ones_pass() {
        let found = one("\\begin{document}\nA Support Vector Machine (SVM) is used.\n\nLater, a Support Vector Machine (SVM) again.\n", "acronyms");
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].contains("SVM defined twice (first at main.tex:2)"));
        assert!(one("\\begin{document}\nThe PDF and the URL are fine, as is the USA.\n", "acronyms").is_empty());
        // A parenthesis that is no definition.
        assert!(one("\\begin{document}\nWe use a method (see CNN).\n", "acronyms")[0].contains("never defined"));
    }

    #[test]
    fn a_glossary_defines_acronyms() {
        let text = "\\newacronym{svm}{SVM}{Support Vector Machine}\n\\begin{document}\nThe SVM is fast, \\ac{svm}.\n";
        assert!(one(text, "acronyms").is_empty());
        let found = one("\\newacronym{svm}{SVM}{Support Vector Machine}\n\\begin{document}\n\\ac{gru} is slow.\n", "acronyms");
        assert!(found[0].contains("glossary entry gru is not defined"), "{found:?}");
    }

    #[test]
    fn definitions_are_read_in_the_order_of_the_input() {
        let main = Source { file: "main.tex".into(), text: "\\begin{document}\n\\input{b}\n\\input{a}\n".into(), kind: Kind::Latex };
        let b = Source { file: "b.tex".into(), text: "A Support Vector Machine (SVM) is used.\n".into(), kind: Kind::Latex };
        let a = Source { file: "a.tex".into(), text: "The SVM is fast.\n".into(), kind: Kind::Latex };
        assert!(run(vec![main, a, b], Vec::new(), &["acronyms"]).findings.is_empty());
    }

    #[test]
    fn labels_are_checked_for_definition_duplicates_and_use() {
        let found = one("\\begin{document}\nSee \\ref{nope}.\n\\begin{figure}\n\\caption{A}\n\\label{fig:a}\n\\end{figure}\n\\label{x}\\label{x}\n", "refs");
        assert!(found.iter().any(|line| line.starts_with("2:undefined label nope")), "{found:?}");
        assert!(found.iter().any(|line| line.contains("figure fig:a is never referenced")), "{found:?}");
        assert!(found.iter().any(|line| line.contains("duplicate label x")), "{found:?}");
        let clean = one("\\begin{document}\n\\begin{table}\n\\caption{A}\n\\label{tab:a}\n\\end{table}\nSee \\ref{tab:a}.\n", "refs");
        assert!(clean.is_empty(), "{clean:?}");
    }

    #[test]
    fn mixed_reference_forms_are_reported_once() {
        let found = one("\\begin{document}\nSee Figure~\\ref{a} and Figure~\\ref{b}.\nSee \\autoref{c}.\n", "refs");
        assert!(found.iter().any(|line| line.contains("mixed reference forms: 1 x \\autoref/\\cref and 2 x Figure~\\ref")), "{found:?}");
        assert!(!one("\\begin{document}\nSee Abbildung~\\ref{a} and Abbildung~\\ref{b}.\n", "refs").iter().any(|line| line.contains("mixed")));
        assert!(!one("\\begin{document}\nSee \\cref{a} and \\cref{b} and \\ref{c}.\n", "refs").iter().any(|line| line.contains("mixed")));
    }

    #[test]
    fn bib_entries_are_checked_for_use_fields_and_twins() {
        let bibs = vec![
            entry("k1", "article", &[("author", "A"), ("title", "A long enough title"), ("journal", "J"), ("year", "2020"), ("doi", "10.1/x")]),
            entry("k2", "article", &[("author", "A"), ("title", "Other title that is long"), ("year", "2031")]),
            entry("k3", "inproceedings", &[("author", "A"), ("title", "A long enough title"), ("booktitle", "B"), ("year", "2020"), ("url", "http://x")]),
            entry("k4", "book", &[("author", "A"), ("title", "T"), ("publisher", "P"), ("year", "2019")]),
            entry("k5", "book", &[("editor", "E"), ("title", "T"), ("publisher", "P"), ("year", "2019")]),
            BibEntry { managed: true, ..entry("k6", "misc", &[("title", "Z")]) },
        ];
        let report = run(vec![latex("\\begin{document}\nText \\cite{k1} and \\cite{k4}.\n")], bibs, &["bib"]);
        let all: Vec<String> = report.findings.iter().map(|found| found.message.clone()).collect();
        assert!(all.iter().any(|message| message.contains("article k2 lacks journal, year") || message.contains("article k2 lacks journal")), "{all:?}");
        assert!(all.iter().any(|message| message.contains("k2 has the year 2031")), "{all:?}");
        assert!(all.iter().any(|message| message.contains("same title as k1")), "{all:?}");
        assert!(all.iter().any(|message| message.contains("k2 has no doi or url")), "{all:?}");
        assert!(all.iter().any(|message| message == "k2 is never cited") && all.iter().any(|message| message == "k5 is never cited"), "{all:?}");
        assert!(!all.iter().any(|message| message.contains("k1 ") && message.contains("lacks")), "{all:?}");
        assert!(!all.iter().any(|message| message.contains("k6")), "managed entries are not reported unused: {all:?}");
        assert!(!all.iter().any(|message| message.contains("k5 lacks")), "an editor does for a book: {all:?}");
    }

    #[test]
    fn a_cited_key_the_bibliography_lacks_and_the_same_doi_are_reported() {
        let bibs = vec![entry("k1", "misc", &[("doi", "https://doi.org/10.1/X")]), entry("k2", "misc", &[("doi", "10.1/x")])];
        let report = run(vec![latex("\\begin{document}\n\\cite{k1,k2,zzz}\n")], bibs, &["bib"]);
        let all: Vec<String> = report.findings.iter().map(|found| found.message.clone()).collect();
        assert!(all.iter().any(|message| message.contains("cited key zzz")), "{all:?}");
        assert!(all.iter().any(|message| message.contains("same doi as k1")), "{all:?}");
        assert!(run(vec![latex("\\begin{document}\n\\nocite{*}\n")], vec![entry("k1", "misc", &[])], &["bib"]).findings.is_empty());
    }

    #[test]
    fn numbers_written_two_ways_are_reported() {
        let found = one("\\begin{document}\nWe had 10 000 samples. Later 10,000 samples remained.\n", "numbers");
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].contains("10000 is written 10 000 and 10,000"), "{found:?}");
        assert!(one("\\begin{document}\nWe had 10000 samples. Later 10000 samples remained, 1.5 of them 2020.\n", "numbers").is_empty());
        assert_eq!(one("\\begin{document}\nEs gab 10.000.000 Fälle und später 10000000 Fälle.\n", "numbers").len(), 1);
        assert!(one("\\begin{document}\nIn 2020 we saw 3.250 as a value, and 1,5 elsewhere.\n", "numbers").is_empty());
    }

    #[test]
    fn percentages_in_a_sentence_share_their_decimals() {
        assert!(one("\\begin{document}\nIt rose from 12.5\\% to 15\\% of all cases.\n", "numbers")[0].contains("12.5%, 15%"));
        assert!(one("\\begin{document}\nIt rose from 12.5\\% to 15.0\\% of all cases.\n", "numbers").is_empty());
        assert!(one("\\begin{document}\nEs sank von 100\\% auf 12,5\\%.\n", "numbers").is_empty());
    }

    #[test]
    fn mechanical_style_slips_are_found() {
        let text = "\\begin{document}\nUse tools, e.g. a hammer, and so on, etc.\nWe use tools, i.e. hammers.\nIt's fine and we don't mind.\nOne.  Two follows.\nThe \\todo{fix} later, see ??.\nLorem ipsum dolor.\n% TODO check\nGood, e.g., this.\n";
        let found = one(text, "style");
        for expected in ["e.g. without a comma", "i.e. without a comma", "etc. in formal text", "contraction it's", "double space", "unresolved \\todo", "?? in the text", "Lorem ipsum", "TODO in a comment"] {
            assert!(found.iter().any(|line| line.contains(expected)), "missing {expected}: {found:?}");
        }
        assert!(!found.iter().any(|line| line.starts_with("9:")), "{found:?}");
        assert!(one("\\begin{document}\nDas gilt z.B. hier, d.h. immer; wir müssen es nicht.\n", "style").is_empty());
        assert!(one("\\begin{document}\nThe author's view and John's cat.\n", "style").is_empty());
    }

    #[test]
    fn the_build_log_is_part_of_the_style_check() {
        let input = Input { sources: vec![latex("x\n")], bibs: Vec::new(), spans: Vec::new(), knows_label: &|_| true, has_entry: &|_| true, index_ready: true, year: 2026, max_words: None, log: vec![("main.tex".into(), 7, "Reference `a' on page 1 undefined".into())] };
        let report = audit(&input, &["style"], &Scope::default());
        assert_eq!(report.findings.len(), 1);
        assert_eq!(report.findings[0].line, 7);
    }

    fn make_spans(file: &str, sizes: &[(&str, usize)]) -> (Source, Vec<Span>) {
        let mut text = String::new();
        let mut spans = Vec::new();
        for (title, words) in sizes {
            let start = text.lines().count();
            text.push_str(&format!("\\section{{{title}}}\n"));
            text.push_str(&format!("{}\n", "word ".repeat(*words)));
            spans.push(Span { file: file.to_string(), title: title.to_string(), level: 1, start, end: text.lines().count() });
        }
        (latex(&text), spans)
    }

    #[test]
    fn a_section_far_from_its_share_is_flagged_in_a_paper_of_four() {
        let (source, spans) = make_spans("main.tex", &[("Introduction", 400), ("Method", 400), ("Results", 400), ("Discussion", 400), ("Outlook", 10)]);
        let input = Input { sources: vec![source], bibs: Vec::new(), spans, knows_label: &|_| true, has_entry: &|_| true, index_ready: true, year: 2026, max_words: Some(1000), log: Vec::new() };
        let report = audit(&input, &["budget"], &Scope::default());
        let all: Vec<&str> = report.findings.iter().map(|found| found.message.as_str()).collect();
        assert!(all.iter().any(|message| message.contains("over the limit of 1000")), "{all:?}");
        assert!(all.iter().any(|message| message.starts_with("section is 0.6%")), "{all:?}");
        let (source, spans) = make_spans("main.tex", &[("Introduction", 100), ("Method", 100), ("Results", 100)]);
        let input = Input { sources: vec![source], bibs: Vec::new(), spans, knows_label: &|_| true, has_entry: &|_| true, index_ready: true, year: 2026, max_words: None, log: Vec::new() };
        assert!(audit(&input, &["budget"], &Scope::default()).findings.is_empty());
    }

    #[test]
    fn the_answer_says_what_ran_and_what_did_not() {
        let report = run(vec![latex("\\begin{document}\nPlain text.\n")], Vec::new(), &["uncited", "style"]);
        let shown = render(&report, 40);
        assert!(shown.starts_with("0 findings (0 uncited, 0 style); checked: uncited, style; not checked: acronyms (not asked)"), "{shown}");
    }

    #[test]
    fn a_scope_keeps_only_its_file_and_lines() {
        let input = Input { sources: vec![latex("\\begin{document}\nLorem ipsum one.\nLorem ipsum two.\n")], bibs: Vec::new(), spans: Vec::new(), knows_label: &|_| true, has_entry: &|_| true, index_ready: true, year: 2026, max_words: None, log: Vec::new() };
        assert_eq!(audit(&input, &["style"], &Scope { file: Some("main.tex".into()), lines: Some((3, 3)) }).findings.len(), 1);
        assert!(audit(&input, &["style"], &Scope { file: Some("other.tex".into()), lines: None }).findings.is_empty());
    }

    #[test]
    fn typst_and_markdown_sources_are_read_as_prose() {
        let typst = Source { file: "a.typ".into(), text: "= Intro\n\nStudies show that 40% of users leave @k1.\n\nResearch shows that attention drifts after a while.\n".into(), kind: Kind::Typst };
        let found = run(vec![typst], Vec::new(), &["uncited"]).findings;
        assert_eq!(found.len(), 1, "{:?}", found.iter().map(|found| &found.message).collect::<Vec<_>>());
        assert_eq!(found[0].line, 5);
    }
}
