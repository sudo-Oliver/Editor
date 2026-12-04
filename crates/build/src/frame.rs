//! Builds one Beamer frame instead of the whole deck. A lecture of 40 slides
//! has 150 pages with its overlays, and a look at the slide being written
//! should not wait for all of them.
//!
//! The copy of the main file differs only inside lines, so that its line
//! numbers, and with them the errors and SyncTeX, stay those of the main file.
//! Beamer's own `\includeonlyframes` skips the other frames, which keeps the
//! sections, the frame numbers and the theme exactly as in the deck, and the
//! main build's `.aux` and friends resolve references to other frames.

use std::{
    collections::HashMap,
    ops::Range,
    path::{Path, PathBuf},
};

use crate::{Diagnostic, Severity};

/// What the frame build's files are named after, behind the main file's name.
pub(crate) const JOB_SUFFIX: &str = "-frame";
/// How the warning about a slide that Beamer cut off starts.
pub const SLIDE_OVERFLOW: &str = "The slide runs";
/// The error of a frame that shows verbatim code without `[fragile]`.
pub const NEEDS_FRAGILE: &str = "This frame shows verbatim code and needs [fragile]";
/// What starts verbatim code, which Beamer can only take in a fragile frame.
const VERBATIM: [&str; 7] = [
    "\\begin{lstlisting}",
    "\\begin{minted}",
    "\\begin{verbatim}",
    "\\begin{verbatim*}",
    "\\begin{Verbatim}",
    "\\begin{semiverbatim}",
    "\\verb",
];
/// The label a frame gets when it has none of its own.
const LABEL: &str = "editor-frame";
const BEGIN_DOCUMENT: &str = "\\begin{document}";
const BEGIN_FRAME: &str = "\\begin{frame}";
const END_FRAME: &str = "\\end{frame}";

/// The lines of one frame, counted from 0, both included.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrameLines {
    pub first: usize,
    pub last: usize,
}

/// A build of one frame: its lines in the main file, and the copy that was
/// built, which SyncTeX names instead of the main file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FramePreview {
    pub lines: FrameLines,
    pub copy: PathBuf,
}

/// A line without its comment.
pub(crate) fn code(line: &str) -> &str {
    let bytes = line.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'\\' => index += 2,
            b'%' => return &line[..index],
            _ => index += 1,
        }
    }
    line
}

/// The line of `\begin{document}`, which must start its line.
fn begin_document(lines: &[&str]) -> Option<usize> {
    lines.iter().position(|line| code(line).contains(BEGIN_DOCUMENT)).filter(|&index| code(lines[index]).trim_start().starts_with(BEGIN_DOCUMENT))
}

/// Whether the text is a Beamer presentation: its first `\\documentclass`,
/// before `\\begin{document}`, loads the class `beamer`. Options may run over
/// several lines and hold braces or comments.
pub fn is_beamer(text: &str) -> bool {
    let lines: Vec<&str> = text.lines().collect();
    let end = begin_document(&lines).unwrap_or(lines.len());
    let preamble: String = lines[..end].iter().map(|line| code(line)).collect::<Vec<_>>().join("\n");
    let Some(at) = preamble.find("\\documentclass") else {
        return false;
    };
    let mut rest = preamble[at + "\\documentclass".len()..].trim_start();
    if rest.starts_with('[') {
        let mut depth = 0usize;
        let Some(close) = rest.char_indices().find_map(|(index, ch)| {
            match ch {
                '[' | '{' => depth += 1,
                ']' | '}' => depth = depth.saturating_sub(1),
                _ => {}
            }
            (depth == 0).then_some(index)
        }) else {
            return false;
        };
        rest = rest[close + 1..].trim_start();
    }
    rest.strip_prefix('{').and_then(|rest| rest.split_once('}')).is_some_and(|(class, _)| class.trim() == "beamer")
}

/// Typst packages that make slides, by their name on Typst Universe.
const TYPST_SLIDE_PACKAGES: [&str; 8] = ["touying", "polylux", "minideck", "slydst", "diatypst", "typslides", "presentate", "slipst"];

/// Whether Typst text makes slides: a presentation page, or a slide package
/// imported outside comments.
fn is_typst_deck(text: &str) -> bool {
    let mut in_block = false;
    text.lines().any(|line| {
        let mut code = String::new();
        let mut rest = line;
        loop {
            if in_block {
                match rest.find("*/") {
                    Some(end) => {
                        rest = &rest[end + 2..];
                        in_block = false;
                    }
                    None => break,
                }
            } else {
                let block = rest.find("/*");
                let comment = rest.find("//");
                match (block, comment) {
                    (Some(start), Some(line_comment)) if line_comment < start => {
                        code.push_str(&rest[..line_comment]);
                        break;
                    }
                    (Some(start), _) => {
                        code.push_str(&rest[..start]);
                        rest = &rest[start + 2..];
                        in_block = true;
                    }
                    (None, Some(line_comment)) => {
                        code.push_str(&rest[..line_comment]);
                        break;
                    }
                    (None, None) => {
                        code.push_str(rest);
                        break;
                    }
                }
            }
        }
        let presentation = code.find("paper").is_some_and(|at| {
            let rest = code[at + "paper".len()..].trim_start();
            rest.strip_prefix(':').is_some_and(|rest| rest.trim_start().starts_with("\"presentation-"))
        });
        let package = code.trim_start().starts_with("#import").then(|| code.split_once("\"@preview/")).flatten().is_some_and(|(_, rest)| {
            let name = rest.split(':').next().unwrap_or_default();
            TYPST_SLIDE_PACKAGES.contains(&name)
        });
        presentation || package
    })
}

/// Whether a main file is a slide deck: a Beamer document, Typst with a
/// presentation page or a slide package, or Slidev's Markdown.
pub fn is_deck(path: &Path, text: &str) -> bool {
    match path.extension().and_then(|extension| extension.to_str()) {
        Some("md" | "markdown") => crate::slidev::is_slidev(path, text),
        Some("typ") => is_typst_deck(text),
        _ => is_beamer(text),
    }
}

/// The frame of a Beamer document that holds `line`.
pub fn frame_at(text: &str, line: usize) -> Option<FrameLines> {
    if !is_beamer(text) {
        return None;
    }
    let lines: Vec<&str> = text.lines().collect();
    frame_around(&lines, begin_document(&lines)? + 1, line)
}

/// The frame that holds `line` in a file of a Beamer document, which may be a
/// part without a class of its own.
pub fn frame_in(text: &str, line: usize) -> Option<FrameLines> {
    let lines: Vec<&str> = text.lines().collect();
    frame_around(&lines, begin_document(&lines).map_or(0, |line| line + 1), line)
}

/// The frame that holds `line`, looking from the line `body` on.
fn frame_around(lines: &[&str], body: usize, line: usize) -> Option<FrameLines> {
    let mut open = None;
    for (index, source) in lines.iter().enumerate().skip(body) {
        let mut rest = code(source);
        loop {
            let begin = rest.find(BEGIN_FRAME);
            let end = rest.find(END_FRAME);
            match (begin, end) {
                (Some(begin), end) if end.is_none_or(|end| begin < end) => {
                    open = Some(index);
                    rest = &rest[begin + BEGIN_FRAME.len()..];
                }
                (_, Some(end)) => {
                    if let Some(first) = open.take()
                        && (first..=index).contains(&line)
                    {
                        return Some(FrameLines { first, last: index });
                    }
                    rest = &rest[end + END_FRAME.len()..];
                }
                _ => break,
            }
        }
        if index > line && open.is_none() {
            return None;
        }
    }
    None
}

/// Beamer cuts off a slide's content that does not fit, and TeX only notes an
/// overfull box at the frame's end. Such a note becomes one warning on the
/// frame's first line, for all its overlays together.
pub(crate) fn mark_overflows(diagnostics: &mut Vec<Diagnostic>, main: &Path) {
    let is_overflow = |diagnostic: &Diagnostic| {
        diagnostic.severity == Severity::Warning && diagnostic.message.starts_with("Overfull \\vbox (") && diagnostic.line.is_some()
    };
    if !diagnostics.iter().any(is_overflow) || !std::fs::read_to_string(main).is_ok_and(|text| is_beamer(&text)) {
        return;
    }
    let mut sources: HashMap<PathBuf, Option<String>> = HashMap::new();
    // The first warning of each frame, with the most any overlay ran over.
    let mut seen: HashMap<(PathBuf, usize), (usize, f32)> = HashMap::new();
    let mut drop = Vec::new();
    for (index, diagnostic) in diagnostics.iter_mut().enumerate() {
        if !is_overflow(diagnostic) {
            continue;
        }
        let (Some(file), Some(line)) = (diagnostic.file.clone(), diagnostic.line) else {
            continue;
        };
        let source = sources.entry(file.clone()).or_insert_with(|| std::fs::read_to_string(&file).ok());
        let Some(source) = source.as_deref() else {
            continue;
        };
        let Some(frame) = frame_in(source, line.saturating_sub(1)) else {
            continue;
        };
        let amount = diagnostic.message["Overfull \\vbox (".len()..].split("pt").next().and_then(|amount| amount.parse::<f32>().ok()).unwrap_or(0.0);
        let key = (file, frame.first);
        match seen.get_mut(&key) {
            Some((_, most)) => {
                *most = most.max(amount);
                drop.push(index);
            }
            None => {
                seen.insert(key, (index, amount));
            }
        }
    }
    for ((_, first), (index, amount)) in seen {
        let diagnostic = &mut diagnostics[index];
        diagnostic.line = Some(first + 1);
        diagnostic.column = None;
        diagnostic.message = format!("{SLIDE_OVERFLOW} {} pt past the bottom", amount.ceil().max(1.0));
    }
    let mut index = 0;
    diagnostics.retain(|_| {
        index += 1;
        !drop.contains(&(index - 1))
    });
}

/// The main file as a document of the frame alone, or None when the frame's
/// start cannot be marked safely.
pub(crate) fn frame_document(text: &str, frame: FrameLines) -> Option<String> {
    let mut lines: Vec<String> = text.split('\n').map(str::to_string).collect();
    let body = begin_document(&text.split('\n').collect::<Vec<_>>())? + 1;
    if frame.first < body || frame.last >= lines.len() {
        return None;
    }
    let (marked, label) = label_frame(&lines[frame.first])?;
    lines[frame.first] = marked;
    // In the body, because the preamble must stay as the format has it. A line
    // of its own would move every line below.
    lines[body].insert_str(0, &format!("\\includeonlyframes{{{label}}}"));
    Some(lines.join("\n"))
}

/// Where the options of a frame begin in its first line, behind
/// `\begin{frame}` at `start`: the place of their `[`, or where it would go.
fn options_at(line: &str, start: usize) -> Option<usize> {
    let skip_spaces = |at: usize| at + line[at..].len() - line[at..].trim_start().len();
    // `<overlay>` and then `[<default overlay>]` come before the options.
    let mut at = skip_spaces(start);
    if line[at..].starts_with('<') {
        at += line[at..].find('>')? + 1;
        at = skip_spaces(at);
    }
    if line[at..].starts_with("[<") {
        at += line[at..].find(']')? + 1;
        at = skip_spaces(at);
    }
    Some(at)
}

/// The frames that show verbatim code without `[fragile]`, which TeX reports
/// with puzzling errors or, for `lstlisting`, never finishes. Gives the range of
/// each frame's `\begin{frame}` and of its code.
pub fn frames_needing_fragile(text: &str) -> Vec<(Range<usize>, Vec<Range<usize>>)> {
    let lines: Vec<&str> = text.split('\n').collect();
    let body = begin_document(&lines).map_or(0, |line| line + 1);
    let mut found = Vec::new();
    // The open frame, when it is not fragile, and its code so far.
    let mut open: Option<(Range<usize>, Vec<Range<usize>>)> = None;
    let mut offset: usize = lines[..body].iter().map(|line| line.len() + 1).sum();
    for line in &lines[body..] {
        let source = code(line);
        let mut at = 0;
        loop {
            let rest = &source[at..];
            let begin = rest.find(BEGIN_FRAME).map(|found| at + found);
            let end = rest.find(END_FRAME).map(|found| at + found);
            let next = match (begin, end) {
                (Some(begin), end) if end.is_none_or(|end| begin < end) => begin,
                (_, Some(end)) => end,
                _ => source.len(),
            };
            if let Some((_, code)) = open.as_mut() {
                code.extend(verbatim_in(&source[at..next]).map(|range| offset + at + range.start..offset + at + range.end));
            }
            if next == source.len() {
                break;
            }
            if begin == Some(next) {
                let start = next + BEGIN_FRAME.len();
                open = (!is_fragile(line, start)).then(|| (offset + next..offset + start, Vec::new()));
                at = start;
            } else {
                if let Some((frame, code)) = open.take().filter(|(_, code)| !code.is_empty()) {
                    found.push((frame, code));
                }
                at = next + END_FRAME.len();
            }
        }
        offset += line.len() + 1;
    }
    found
}

/// Where verbatim code starts in a piece of a line.
fn verbatim_in(piece: &str) -> impl Iterator<Item = Range<usize>> + '_ {
    VERBATIM.iter().flat_map(move |command| {
        piece.match_indices(command).filter_map(move |(at, matched)| {
            let end = at + matched.len();
            // `\verb|x|` and `\verb*|x|`, not `\verbatiminput` or `\verbose`.
            let after = piece[end..].chars().next();
            (!matched.ends_with("verb") || after.is_some_and(|next| !next.is_ascii_alphabetic())).then_some(at..end)
        })
    })
}

/// Whether the frame begun at `start` of `line` has `fragile` among its options.
fn is_fragile(line: &str, start: usize) -> bool {
    let Some(at) = options_at(line, start) else {
        return false;
    };
    let Some(options) = line[at..].strip_prefix('[').and_then(|rest| rest.split(']').next()) else {
        return false;
    };
    options.split(',').any(|option| {
        let option = option.trim();
        option == "fragile" || option.starts_with("fragile=") || option == "containsverbatim"
    })
}

/// The edit that makes the frame whose `\begin{frame}` starts at `begin` fragile.
pub fn fragile_edit(text: &str, begin: usize) -> Option<(Range<usize>, String)> {
    if !text.get(begin..)?.starts_with(BEGIN_FRAME) {
        return None;
    }
    let line_start = text[..begin].rfind('\n').map_or(0, |at| at + 1);
    let line_end = text[begin..].find('\n').map_or(text.len(), |at| begin + at);
    let line = &text[line_start..line_end];
    let start = begin - line_start + BEGIN_FRAME.len();
    if is_fragile(line, start) {
        return None;
    }
    let at = options_at(line, start)?;
    let insert = line_start + at;
    if line[at..].starts_with("[]") {
        return Some((insert..insert + 2, "[fragile]".to_string()));
    }
    if line[at..].starts_with('[') {
        return Some((insert + 1..insert + 1, "fragile,".to_string()));
    }
    Some((insert..insert, "[fragile]".to_string()))
}

/// The frames of a Beamer main file that need `[fragile]`, as errors.
pub(crate) fn fragile_problems(main: &Path) -> Vec<Diagnostic> {
    let Ok(text) = std::fs::read_to_string(main) else {
        return Vec::new();
    };
    if !is_beamer(&text) {
        return Vec::new();
    }
    frames_needing_fragile(&text)
        .into_iter()
        .map(|(frame, _)| Diagnostic {
            file: Some(main.to_path_buf()),
            line: Some(text[..frame.start].matches('\n').count() + 1),
            severity: Severity::Error,
            message: NEEDS_FRAGILE.to_string(),
            ..Default::default()
        })
        .collect()
}

/// The first line of a frame with a label, and that label.
fn label_frame(line: &str) -> Option<(String, String)> {
    let start = code(line).find(BEGIN_FRAME)? + BEGIN_FRAME.len();
    let at = options_at(line, start)?;
    if line[at..].starts_with('[') {
        let close = at + line[at..].find(']')?;
        let options = &line[at + 1..close];
        if let Some(own) = options.split(',').find_map(|option| option.trim().strip_prefix("label=")) {
            return Some((line.to_string(), own.trim().to_string()));
        }
        let mut marked = line.to_string();
        marked.insert_str(at + 1, &format!("label={LABEL},"));
        return Some((marked, LABEL.to_string()));
    }
    let mut marked = line.to_string();
    marked.insert_str(at, &format!("[label={LABEL}]"));
    Some((marked, LABEL.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const DECK: &str = "\\documentclass[aspectratio=169]{beamer}\n\\title{T}\n\\begin{document}\n\\begin{frame}\\titlepage\\end{frame}\n\\section{A}\n\\begin{frame}{One}\n  text % \\end{frame}\n\\end{frame}\n\n\\begin{frame}[fragile]{Code}\n\\end{frame}\n\\end{document}\n";

    #[test]
    fn frames_with_verbatim_code_need_fragile() {
        let deck = "\\documentclass{beamer}\n\\begin{document}\n\\begin{frame}{A}\n\\begin{lstlisting}\nx\n\\end{lstlisting}\n\\end{frame}\n\\begin{frame}[fragile]{B}\n\\verb|x|\n\\end{frame}\n\\begin{frame}[t]{C} \\verb!y! % \\verb|z|\n\\verbatiminput{f} \\end{frame}\n\\begin{frame}<2>{D}\\begin{minted}{c}\n\\end{minted}\\end{frame}\n\\begin{frame}{E}\n% \\begin{verbatim}\n\\end{frame}\n";
        let found = frames_needing_fragile(deck);
        let frames: Vec<&str> = found.iter().map(|(frame, _)| &deck[frame.clone()]).collect();
        assert_eq!(frames, ["\\begin{frame}"; 3]);
        let lines: Vec<usize> = found.iter().map(|(frame, _)| deck[..frame.start].matches('\n').count()).collect();
        assert_eq!(lines, [2, 10, 12]);
        let code: Vec<Vec<&str>> = found.iter().map(|(_, code)| code.iter().map(|range| &deck[range.clone()]).collect()).collect();
        assert_eq!(code, [vec!["\\begin{lstlisting}"], vec!["\\verb"], vec!["\\begin{minted}"]]);
    }

    #[test]
    fn fragile_goes_in_front_of_the_options() {
        let fixed = |text: &str| {
            let begin = text.find(BEGIN_FRAME).unwrap();
            let (range, new) = fragile_edit(text, begin)?;
            let mut text = text.to_string();
            text.replace_range(range, &new);
            Some(text)
        };
        assert_eq!(fixed("x\n\\begin{frame}{T}\n").as_deref(), Some("x\n\\begin{frame}[fragile]{T}\n"));
        assert_eq!(fixed("\\begin{frame}[t]{T}").as_deref(), Some("\\begin{frame}[fragile,t]{T}"));
        assert_eq!(fixed("\\begin{frame}[]{T}").as_deref(), Some("\\begin{frame}[fragile]{T}"));
        assert_eq!(fixed("\\begin{frame}<2-> [<+->] {T}").as_deref(), Some("\\begin{frame}<2-> [<+->] [fragile]{T}"));
        assert_eq!(fixed("\\begin{frame}[t, fragile]{T}"), None);
        assert_eq!(fragile_edit("\\begin{frame}", 1), None);
    }

    #[test]
    fn decks_are_beamer_or_typst_presentation_pages() {
        assert!(is_deck(Path::new("talk.tex"), DECK));
        assert!(!is_deck(Path::new("paper.tex"), &DECK.replace("beamer", "article")));
        assert!(is_deck(Path::new("talk.typ"), "#set page(paper: \"presentation-16-9\")\n= Hi\n"));
        assert!(is_deck(Path::new("talk.typ"), "#set page(\n  paper:\"presentation-4-3\",\n)\n"));
        assert!(!is_deck(Path::new("paper.typ"), "#set page(paper: \"a4\")\n"));
        assert!(!is_deck(Path::new("paper.typ"), "// #set page(paper: \"presentation-16-9\")\n"));
        assert!(is_deck(Path::new("talk.typ"), "#import \"@preview/touying:0.6.1\": *\n#import themes.university: *\n#show: university-theme.with(aspect-ratio: \"16-9\")\n"));
        assert!(is_deck(Path::new("talk.typ"), "#import \"@preview/polylux:0.4.0\": *\n"));
        assert!(!is_deck(Path::new("paper.typ"), "/* #import \"@preview/touying:0.6.1\": *\n*/\n#set page(paper: \"a4\")\n"));
        assert!(!is_deck(Path::new("paper.typ"), "#import \"@preview/cetz:0.3.0\"\n#let x = \"presentation-16-9\"\n"));
        assert!(!is_deck(Path::new("paper.typ"), "#import \"@preview/touying-extra:0.1.0\"\n"));
    }

    #[test]
    fn beamer_is_told_from_other_classes() {
        assert!(is_beamer(DECK));
        assert!(is_beamer("\\documentclass[t]{ beamer }\n\\begin{document}\n"));
        assert!(!is_beamer("\\documentclass{article}\n\\begin{document}\n\\documentclass{beamer}\n"));
        assert!(!is_beamer("% \\documentclass{beamer}\n\\documentclass{article}\n"));
        // Options over several lines, with braces and comments inside.
        assert!(is_beamer("\\documentclass[\n  aspectratio=169, % wide\n  xcolor={dvipsnames}\n]\n{beamer}\n\\begin{document}\n"));
        assert!(is_beamer("\\documentclass[t]%\n{beamer}\n"));
        // Classes that only start with the name are something else.
        assert!(!is_beamer("\\documentclass{beamerswitch}\n"));
        assert!(!is_beamer("\\documentclass{article}\n\\usepackage{beamerarticle}\n"));
        assert!(!is_beamer("\\documentclass[\n"));
    }

    #[test]
    fn the_frame_around_a_line_is_found() {
        assert_eq!(frame_at(DECK, 3), Some(FrameLines { first: 3, last: 3 }));
        assert_eq!(frame_at(DECK, 6), Some(FrameLines { first: 5, last: 7 }));
        assert_eq!(frame_at(DECK, 9), Some(FrameLines { first: 9, last: 10 }));
        assert_eq!(frame_at(DECK, 4), None);
        assert_eq!(frame_at(DECK, 8), None);
        assert_eq!(frame_at(DECK, 1), None);
        assert_eq!(frame_at(&DECK.replace("beamer", "article"), 6), None);
    }

    #[test]
    fn the_copy_keeps_every_line_in_place() {
        let copy = frame_document(DECK, FrameLines { first: 5, last: 7 }).unwrap();
        assert_eq!(copy.lines().count(), DECK.lines().count());
        let lines: Vec<&str> = copy.lines().collect();
        assert_eq!(lines[2], "\\begin{document}");
        assert_eq!(lines[3], "\\includeonlyframes{editor-frame}\\begin{frame}\\titlepage\\end{frame}");
        assert_eq!(lines[5], "\\begin{frame}[label=editor-frame]{One}");
        let fragile = frame_document(DECK, FrameLines { first: 9, last: 10 }).unwrap();
        assert!(fragile.contains("\\begin{frame}[label=editor-frame,fragile]{Code}"));
    }

    #[test]
    fn an_overfull_frame_becomes_one_warning_on_its_first_line() {
        let directory = tempfile::tempdir().unwrap();
        let main = directory.path().join("main.tex");
        std::fs::write(&main, DECK).unwrap();
        let part = directory.path().join("part.tex");
        std::fs::write(&part, "\\begin{frame}{In a part}\n  long\n\\end{frame}\n").unwrap();
        let overfull = |file: &Path, line: usize, amount: &str| Diagnostic {
            file: Some(file.to_path_buf()),
            line: Some(line),
            severity: Severity::Warning,
            message: format!("Overfull \\vbox ({amount}pt too high)"),
            ..Default::default()
        };
        let mut diagnostics = vec![
            overfull(&main, 8, "12.5"),
            overfull(&main, 8, "30.1"),
            overfull(&part, 3, "4"),
            Diagnostic { message: "Overfull \\hbox (3pt too wide)".into(), line: Some(7), ..overfull(&main, 7, "1") },
        ];
        mark_overflows(&mut diagnostics, &main);
        let found: Vec<(Option<usize>, &str)> = diagnostics.iter().map(|diagnostic| (diagnostic.line, diagnostic.message.as_str())).collect();
        assert_eq!(
            found,
            [
                (Some(6), "The slide runs 31 pt past the bottom"),
                (Some(1), "The slide runs 4 pt past the bottom"),
                (Some(7), "Overfull \\hbox (3pt too wide)"),
            ]
        );
        // Outside Beamer, an overfull box stays what it is.
        std::fs::write(&main, DECK.replace("beamer", "article")).unwrap();
        let mut diagnostics = vec![overfull(&main, 8, "12.5")];
        mark_overflows(&mut diagnostics, &main);
        assert!(diagnostics[0].message.starts_with("Overfull"));
    }

    #[test]
    fn labels_and_overlays_are_respected() {
        let label = |line: &str| label_frame(line).unwrap();
        assert_eq!(label("\\begin{frame}[t, label=intro]{A}"), ("\\begin{frame}[t, label=intro]{A}".into(), "intro".into()));
        assert_eq!(label("\\begin{frame}<1-2>[<+->]{A}").0, "\\begin{frame}<1-2>[<+->][label=editor-frame]{A}");
        assert_eq!(label("\\begin{frame}<1-2>[<+->][t]{A}").0, "\\begin{frame}<1-2>[<+->][label=editor-frame,t]{A}");
        assert_eq!(label("  \\begin{frame} {A}").0, "  \\begin{frame} [label=editor-frame]{A}");
        assert!(label_frame("\\begin{frame}[t,").is_none());
    }
}
