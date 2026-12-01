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
    path::{Path, PathBuf},
};

use crate::{Diagnostic, Severity};

/// What the frame build's files are named after, behind the main file's name.
pub(crate) const JOB_SUFFIX: &str = "-frame";
/// How the warning about a slide that Beamer cut off starts.
pub const SLIDE_OVERFLOW: &str = "The slide runs";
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
fn code(line: &str) -> &str {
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

/// Whether the text is a Beamer presentation.
pub fn is_beamer(text: &str) -> bool {
    let lines: Vec<&str> = text.lines().collect();
    let end = begin_document(&lines).unwrap_or(lines.len());
    lines[..end].iter().map(|line| code(line)).any(|line| {
        line.find("\\documentclass").is_some_and(|at| {
            let rest = &line[at..];
            rest.find('{').is_some_and(|open| rest[open + 1..].trim_start().starts_with("beamer"))
        })
    })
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

/// The first line of a frame with a label, and that label.
fn label_frame(line: &str) -> Option<(String, String)> {
    let start = code(line).find(BEGIN_FRAME)? + BEGIN_FRAME.len();
    let mut at = start;
    let skip_spaces = |at: usize| at + line[at..].len() - line[at..].trim_start().len();
    // `<overlay>` and then `[<default overlay>]` come before the options.
    at = skip_spaces(at);
    if line[at..].starts_with('<') {
        at += line[at..].find('>')? + 1;
        at = skip_spaces(at);
    }
    if line[at..].starts_with("[<") {
        at += line[at..].find(']')? + 1;
        at = skip_spaces(at);
    }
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
    fn beamer_is_told_from_other_classes() {
        assert!(is_beamer(DECK));
        assert!(is_beamer("\\documentclass[t]{ beamer }\n\\begin{document}\n"));
        assert!(!is_beamer("\\documentclass{article}\n\\begin{document}\n\\documentclass{beamer}\n"));
        assert!(!is_beamer("% \\documentclass{beamer}\n\\documentclass{article}\n"));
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
