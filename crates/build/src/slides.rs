//! Editing a deck slide by slide: a new slide after the current one, a copy of
//! it, moving it up or down, and the aspect ratio of the whole deck. Each
//! result is one replacement in the file, so a single undo takes it back.

use std::ops::Range;
use std::path::Path;

use crate::frame::{code, typst_code};

/// The language a deck is written in, which decides what a slide looks like.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dialect {
    /// `\begin{frame}..\end{frame}`.
    Beamer,
    /// Touying: a `==` heading starts a slide.
    Touying,
    /// A `#slide(..)[..]` call, as in Polylux or the editor's own template.
    TypstSlide,
    /// Plain Typst on a presentation paper: `#pagebreak()` between slides.
    TypstPages,
    /// Slidev: slides between `---` lines.
    Slidev,
}

/// The dialect of the deck whose main file is `path`.
pub fn dialect(path: &Path, text: &str) -> Option<Dialect> {
    match path.extension().and_then(|extension| extension.to_str())? {
        "tex" | "ltx" => Some(Dialect::Beamer),
        "md" | "markdown" => Some(Dialect::Slidev),
        "typ" => Some(if typst_uses(path, text, &is_touying) {
            Dialect::Touying
        } else if typst_uses(path, text, &has_slide_function) {
            Dialect::TypstSlide
        } else {
            Dialect::TypstPages
        }),
        _ => None,
    }
}

fn is_touying(lines: &[String]) -> bool {
    lines.iter().any(|line| line.trim_start().starts_with("#import") && line.contains("\"@preview/touying"))
}

/// Whether slides are calls of a `slide` function: Polylux, or one the
/// project defines, as the editor's templates do.
fn has_slide_function(lines: &[String]) -> bool {
    lines.iter().any(|line| {
        let line = line.trim_start();
        line.starts_with("#slide(") || line.starts_with("#slide[") || line.starts_with("#let slide(") || (line.starts_with("#import") && line.contains("\"@preview/polylux"))
    })
}

/// Whether Typst code says so, itself or a project file it imports one level deep.
fn typst_uses(path: &Path, text: &str, test: &dyn Fn(&[String]) -> bool) -> bool {
    let lines = typst_code(text);
    if test(&lines) {
        return true;
    }
    let Some(folder) = path.parent() else {
        return false;
    };
    lines.iter().filter_map(|line| crate::frame::typst_local_file(line)).take(16).any(|file| {
        let file = folder.join(file.trim_start_matches('/'));
        file != path && std::fs::read_to_string(&file).is_ok_and(|text| test(&typst_code(&text)))
    })
}

/// One replacement in the text, and where the cursor goes, counted from the
/// start of `range` in the new text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SlideEdit {
    pub range: Range<usize>,
    pub text: String,
    pub cursor: usize,
}

/// A slide's lines, `end` exclusive. A slide that is `fixed` stays first:
/// Slidev's first slide holds the settings of the whole deck.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Unit {
    lines: Range<usize>,
    fixed: bool,
}

/// The byte offset of each line start, and one past the end.
fn line_starts(text: &str) -> Vec<usize> {
    let mut starts = vec![0];
    starts.extend(text.match_indices('\n').map(|(at, _)| at + 1));
    if *starts.last().unwrap_or(&0) != text.len() {
        starts.push(text.len());
    }
    starts
}

/// The slides of a deck as line ranges (`end` exclusive), each with the
/// line its content starts on: after a Slidev slide's rule and frontmatter.
pub fn slide_lines(dialect: Dialect, text: &str) -> Vec<(Range<usize>, usize)> {
    units(dialect, text)
        .into_iter()
        .map(|unit| {
            let content = match dialect {
                Dialect::Slidev => crate::slidev::content_line(text, unit.lines.start).clamp(unit.lines.start, unit.lines.end.saturating_sub(1).max(unit.lines.start)),
                _ => unit.lines.start,
            };
            (unit.lines, content)
        })
        .collect()
}

fn units(dialect: Dialect, text: &str) -> Vec<Unit> {
    let lines: Vec<&str> = text.split('\n').collect();
    match dialect {
        Dialect::Beamer => beamer_units(&lines),
        Dialect::Touying => touying_units(text),
        Dialect::TypstSlide => typst_slide_units(text),
        Dialect::TypstPages => typst_page_units(text),
        Dialect::Slidev => slidev_units(text, &lines),
    }
}

fn beamer_units(lines: &[&str]) -> Vec<Unit> {
    let mut units = Vec::new();
    let mut open = None;
    for (index, line) in lines.iter().enumerate() {
        let mut rest = code(line);
        loop {
            let begin = rest.find("\\begin{frame}");
            let end = rest.find("\\end{frame}");
            match (begin, end) {
                (Some(begin), end) if end.is_none_or(|end| begin < end) => {
                    open.get_or_insert(index);
                    rest = &rest[begin + 1..];
                }
                (_, Some(end)) => {
                    if let Some(first) = open.take() {
                        units.push(Unit { lines: first..index + 1, fixed: false });
                    }
                    rest = &rest[end + 1..];
                }
                _ => break,
            }
        }
    }
    units
}

/// Whether a Typst line is a heading of `level` or less, outside raw text.
fn heading_level(line: &str) -> Option<usize> {
    let marks = line.bytes().take_while(|&byte| byte == b'=').count();
    (marks > 0 && line[marks..].starts_with(' ')).then_some(marks)
}

fn touying_units(text: &str) -> Vec<Unit> {
    let lines = typst_code(text);
    let mut units = Vec::new();
    let mut open: Option<usize> = None;
    let mut raw = false;
    let close = |open: &mut Option<usize>, end: usize, units: &mut Vec<Unit>| {
        if let Some(first) = open.take() {
            let mut end = end;
            while end > first + 1 && lines[end - 1].trim().is_empty() {
                end -= 1;
            }
            units.push(Unit { lines: first..end, fixed: false });
        }
    };
    for (index, line) in lines.iter().enumerate() {
        if line.trim_start().starts_with("```") {
            raw = !raw;
            continue;
        }
        if raw {
            continue;
        }
        match heading_level(line) {
            Some(1) => close(&mut open, index, &mut units),
            Some(2) => {
                close(&mut open, index, &mut units);
                open = Some(index);
            }
            _ => {}
        }
    }
    close(&mut open, lines.len(), &mut units);
    units
}

fn typst_slide_units(text: &str) -> Vec<Unit> {
    let lines = typst_code(text);
    let mut units = Vec::new();
    let mut index = 0;
    while index < lines.len() {
        let line = lines[index].trim_start();
        let call = line.strip_prefix("#slide").or_else(|| line.strip_prefix("#polylux-slide"));
        if !call.is_some_and(|rest| rest.starts_with('(') || rest.starts_with('[')) {
            index += 1;
            continue;
        }
        let first = index;
        let mut depth = 0i32;
        let mut opened = false;
        let mut in_string = false;
        'scan: while index < lines.len() {
            let mut chars = lines[index].chars();
            while let Some(ch) = chars.next() {
                match ch {
                    '\\' => {
                        chars.next();
                    }
                    '"' => in_string = !in_string,
                    '(' | '[' | '{' if !in_string => {
                        depth += 1;
                        opened = true;
                    }
                    ')' | ']' | '}' if !in_string => depth -= 1,
                    _ => {}
                }
            }
            // A call ends where its brackets close, unless more of it follows.
            if opened && depth <= 0 {
                let next = lines.get(index + 1).map(|line| line.trim_start());
                if !next.is_some_and(|next| next.starts_with('[')) {
                    break 'scan;
                }
            }
            index += 1;
        }
        units.push(Unit { lines: first..(index + 1).min(lines.len()), fixed: false });
        index += 1;
    }
    units
}

fn is_pagebreak(line: &str) -> bool {
    line.trim().starts_with("#pagebreak(")
}

/// The slides between `#pagebreak()` lines, without blank lines around them,
/// so that the page breaks stay where they are when slides move. The first
/// slide starts after the settings at the top.
fn typst_page_units(text: &str) -> Vec<Unit> {
    let lines = typst_code(text);
    let setting = |line: &str| {
        let line = line.trim();
        line.is_empty() || ["#set", "#show", "#import", "#let", "#include"].iter().any(|start| line.starts_with(start))
    };
    let Some(mut start) = lines.iter().position(|line| !setting(line)) else {
        return Vec::new();
    };
    let mut units = Vec::new();
    let mut push = |first: usize, end: usize| {
        let first = (first..end).find(|&line| !lines[line].trim().is_empty());
        if let Some(first) = first {
            let last = (first..end).rev().find(|&line| !lines[line].trim().is_empty()).unwrap_or(first);
            units.push(Unit { lines: first..last + 1, fixed: false });
        }
    };
    for (index, line) in lines.iter().enumerate().skip(start) {
        if is_pagebreak(line) {
            push(start, index);
            start = index + 1;
        }
    }
    push(start, lines.len());
    units
}

fn slidev_units(text: &str, lines: &[&str]) -> Vec<Unit> {
    let slides = crate::slidev::split_lines(text);
    let count = slides.len();
    slides
        .into_iter()
        .enumerate()
        .map(|(index, (first, end))| {
            // The last slide runs to the end, also without a final line break.
            let end = if index + 1 == count { end.max(lines.len()) } else { end };
            // A slide owns the `---` above it, so slides swap whole.
            let starts_with_rule = lines.get(first).is_some_and(|line| line.trim_end().starts_with("---"));
            let first = if index == 0 || starts_with_rule { first } else { first.saturating_sub(1) };
            // Blank lines at the end stay between slides, not with one.
            let end = (first + 1..=end.min(lines.len())).rev().find(|&line| !lines[line - 1].trim().is_empty()).unwrap_or(first + 1);
            Unit { lines: first..end, fixed: index == 0 }
        })
        .collect()
}

/// The slide that holds `line`, by its place among the slides.
fn unit_at(units: &[Unit], line: usize) -> Option<usize> {
    units.iter().position(|unit| unit.lines.contains(&line))
}

fn indent_of(line: &str) -> &str {
    &line[..line.len() - line.trim_start().len()]
}

/// A new, empty slide after the one at `line`, or at `line` when it is on no
/// slide. The cursor lands where the title goes.
pub fn new_slide(dialect: Dialect, text: &str, line: usize) -> SlideEdit {
    let units = units(dialect, text);
    let starts = line_starts(text);
    let lines: Vec<&str> = text.split('\n').collect();
    let current = unit_at(&units, line);
    let at_line = current.map_or(line.min(starts.len() - 1), |index| units[index].lines.end);
    let at = starts[at_line.min(starts.len() - 1)];
    let indent = current.map_or("", |index| indent_of(lines[units[index].lines.start]));
    let (before, after) = match dialect {
        Dialect::Beamer => (format!("\n{indent}\\begin{{frame}}{{"), format!("}}\n{indent}  \n{indent}\\end{{frame}}\n")),
        Dialect::Touying => ("\n== ".to_string(), "\n".to_string()),
        Dialect::TypstSlide if uses_title_argument(text) => {
            (format!("\n{indent}#slide(title: ["), format!("])[\n{indent}  \n{indent}]\n"))
        }
        Dialect::TypstSlide => (format!("\n{indent}#slide[\n{indent}  = "), format!("\n{indent}  \n{indent}]\n")),
        Dialect::TypstPages => ("\n#pagebreak()\n= ".to_string(), "\n".to_string()),
        Dialect::Slidev => ("\n---\n\n# ".to_string(), "\n".to_string()),
    };
    // At the very end of a file without a last line break, one comes first.
    let lead = if at == text.len() && !text.is_empty() && !text.ends_with('\n') { "\n" } else { "" };
    let insert = format!("{lead}{before}{after}");
    SlideEdit { range: at..at, cursor: lead.len() + before.len(), text: insert }
}

/// Whether the deck's slides take their title as `title:`, as the editor's
/// own template does, rather than as a heading in the body.
fn uses_title_argument(text: &str) -> bool {
    let calls = typst_code(text);
    let mut slides = calls.iter().map(|line| line.trim_start()).filter(|line| line.starts_with("#slide(") || line.starts_with("#slide["));
    match slides.next() {
        Some(first) => first.contains("title:"),
        None => !calls.iter().any(|line| line.contains("\"@preview/polylux")),
    }
}

/// A copy of the slide at `line` right after it, with the cursor at the same
/// place in the copy.
pub fn duplicate_slide(dialect: Dialect, text: &str, line: usize, cursor: usize) -> Option<SlideEdit> {
    let units = units(dialect, text);
    let index = unit_at(&units, line)?;
    let unit = &units[index];
    let starts = line_starts(text);
    let start = starts[unit.lines.start];
    let end = starts[unit.lines.end.min(starts.len() - 1)];
    let mut body = text[start..end].to_string();
    let mut offset = cursor.saturating_sub(start).min(body.len());
    if !body.ends_with('\n') {
        body.push('\n');
    }
    let (copy, lead) = match dialect {
        // The first slide of Slidev holds the deck's settings: the copy gets
        // its content under a rule of its own.
        Dialect::Slidev if unit.fixed => {
            let content = crate::slidev::content_line(text, unit.lines.start).max(unit.lines.start);
            let skip = starts[content.min(starts.len() - 1)] - start;
            offset = offset.saturating_sub(skip);
            (format!("\n---\n{}", &body[skip..]), "\n---\n".len())
        }
        Dialect::TypstPages => (format!("\n#pagebreak()\n{body}"), "\n#pagebreak()\n".len()),
        _ => (format!("\n{body}"), 1),
    };
    let lead_break = if end == text.len() && !text.ends_with('\n') { "\n" } else { "" };
    let cursor = lead_break.len() + lead + offset;
    let text = format!("{lead_break}{copy}");
    Some(SlideEdit { range: end..end, cursor: on_char(&text, cursor), text })
}

/// Swaps the slide at `line` with the one before (`up`) or after it, with
/// what stands between them kept in place.
pub fn move_slide(dialect: Dialect, text: &str, line: usize, cursor: usize, up: bool) -> Result<SlideEdit, &'static str> {
    let units = units(dialect, text);
    let index = unit_at(&units, line).ok_or("The cursor is on no slide.")?;
    let other = if up { index.checked_sub(1) } else { Some(index + 1).filter(|next| *next < units.len()) };
    let other = other.ok_or(if up { "This is the first slide." } else { "This is the last slide." })?;
    if units[index].fixed || units[other].fixed {
        return Err("The first slide holds the settings of the deck and stays first.");
    }
    let (first, second) = if up { (other, index) } else { (index, other) };
    let starts = line_starts(text);
    let at = |line: usize| starts[line.min(starts.len() - 1)];
    let (a, b) = (&units[first].lines, &units[second].lines);
    // Two frames on one line, such as `\end{frame}\begin{frame}`, share it:
    // no swap of whole lines can keep both intact.
    if a.end > b.start {
        return Err("These slides share a line. Put each on lines of its own to move it.");
    }
    let a_text = &text[at(a.start)..at(a.end)];
    let gap = &text[at(a.end)..at(b.start)];
    let b_text = &text[at(b.start)..at(b.end)];
    // The last slide may lack a line break; each keeps its own once moved.
    let line_of = |piece: &str| if piece.ends_with('\n') { piece.to_string() } else { format!("{piece}\n") };
    let missing = !b_text.ends_with('\n');
    let (a_text, b_text) = (line_of(a_text), line_of(b_text));
    let mut joined = format!("{b_text}{gap}{a_text}");
    if missing {
        joined.pop();
    }
    let moved_start = at(units[index].lines.start);
    let offset = cursor.saturating_sub(moved_start);
    let cursor = if up { offset } else { b_text.len() + gap.len() + offset };
    Ok(SlideEdit { range: at(a.start)..at(b.end), cursor: on_char(&joined, cursor), text: joined })
}

/// `at` within `text` and on a character boundary, so that the editor never
/// gets a cursor inside a character.
fn on_char(text: &str, at: usize) -> usize {
    let mut at = at.min(text.len());
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    at
}

/// The aspect ratios a deck can take, as the user picks them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Aspect {
    Wide,
    Wide1610,
    Classic,
}

/// The deck at `text` with the aspect ratio changed in one place: Beamer's
/// class option, Typst's paper or Touying's `aspect-ratio`, or Slidev's
/// headmatter. The cursor stays where it was.
pub fn set_aspect(dialect: Dialect, text: &str, aspect: Aspect) -> Result<SlideEdit, &'static str> {
    match dialect {
        Dialect::Beamer => beamer_aspect(text, aspect),
        Dialect::Touying | Dialect::TypstSlide | Dialect::TypstPages => typst_aspect(text, aspect),
        Dialect::Slidev => slidev_aspect(text, aspect),
    }
}

fn beamer_aspect(text: &str, aspect: Aspect) -> Result<SlideEdit, &'static str> {
    let value = match aspect {
        Aspect::Wide => "169",
        Aspect::Wide1610 => "1610",
        Aspect::Classic => "43",
    };
    let class = text.find("\\documentclass").ok_or("This file has no \\documentclass.")?;
    let after = class + "\\documentclass".len();
    let rest = &text[after..];
    let open = rest.len() - rest.trim_start().len();
    if !rest[open..].starts_with('[') {
        return Ok(SlideEdit { range: after..after, text: format!("[aspectratio={value}]"), cursor: 0 });
    }
    let options_start = after + open + 1;
    let close = text[options_start..].find(']').ok_or("The class options do not close.")? + options_start;
    let options = &text[options_start..close];
    // Only an option outside a comment counts.
    let mut position = 0;
    for line in options.split_inclusive('\n') {
        let live = code(line);
        if let Some(found) = live.find("aspectratio") {
            let start = options_start + position + found;
            let value_start = text[start..close].find('=').map(|at| start + at + 1);
            if let Some(value_start) = value_start {
                let skip = text[value_start..close].len() - text[value_start..close].trim_start().len();
                let value_start = value_start + skip;
                let value_end = text[value_start..close].find(|ch: char| !ch.is_ascii_digit()).map_or(close, |at| value_start + at);
                return Ok(SlideEdit { range: value_start..value_end, text: value.to_string(), cursor: 0 });
            }
        }
        position += line.len();
    }
    let first_live = options.trim_start();
    let separator = if first_live.is_empty() || first_live.starts_with(',') { "" } else { "," };
    Ok(SlideEdit { range: options_start..options_start, text: format!("aspectratio={value}{separator}"), cursor: 0 })
}

fn typst_aspect(text: &str, aspect: Aspect) -> Result<SlideEdit, &'static str> {
    let (paper, ratio) = match aspect {
        Aspect::Wide => ("presentation-16-9", "16-9"),
        Aspect::Classic => ("presentation-4-3", "4-3"),
        Aspect::Wide1610 => return Err("Typst has slides in 16:9 and 4:3 only."),
    };
    let starts = line_starts(text);
    for (index, line) in typst_code(text).iter().enumerate() {
        let at = starts[index];
        for (key, value) in [("paper", paper), ("aspect-ratio", ratio)] {
            let Some(found) = line.find(key) else {
                continue;
            };
            let rest = &line[found + key.len()..];
            let Some(after_colon) = rest.trim_start().strip_prefix(':') else {
                continue;
            };
            let quoted = after_colon.trim_start();
            if !quoted.starts_with('"') {
                continue;
            }
            let quote = found + key.len() + (rest.len() - after_colon.len()) + (after_colon.len() - quoted.len());
            let Some(end) = line[quote + 1..].find('"') else {
                continue;
            };
            let current = &line[quote + 1..quote + 1 + end];
            if key == "paper" && !current.starts_with("presentation-") {
                continue;
            }
            return Ok(SlideEdit { range: at + quote + 1..at + quote + 1 + end, text: value.to_string(), cursor: 0 });
        }
    }
    Err("This file sets no presentation paper or aspect-ratio.")
}

fn slidev_aspect(text: &str, aspect: Aspect) -> Result<SlideEdit, &'static str> {
    let value = match aspect {
        Aspect::Wide => "16/9",
        Aspect::Wide1610 => "16/10",
        Aspect::Classic => "4/3",
    };
    let starts = line_starts(text);
    let lines: Vec<&str> = text.split('\n').collect();
    let headmatter = lines.first().is_some_and(|line| line.trim_end() == "---");
    if !headmatter {
        return Ok(SlideEdit { range: 0..0, text: format!("---\naspectRatio: {value}\n---\n\n"), cursor: 0 });
    }
    let close = (1..lines.len()).find(|&index| lines[index].trim_end() == "---").ok_or("The headmatter does not close.")?;
    for index in 1..close {
        if let Some(rest) = lines[index].strip_prefix("aspectRatio:") {
            let start = starts[index] + "aspectRatio:".len() + (rest.len() - rest.trim_start().len());
            let end = starts[index] + lines[index].trim_end().len();
            return Ok(SlideEdit { range: start..end.max(start), text: value.to_string(), cursor: 0 });
        }
    }
    let at = starts[close];
    Ok(SlideEdit { range: at..at, text: format!("aspectRatio: {value}\n"), cursor: 0 })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn apply(text: &str, edit: &SlideEdit) -> (String, usize) {
        let mut out = text.to_string();
        out.replace_range(edit.range.clone(), &edit.text);
        (out, edit.range.start + edit.cursor)
    }

    #[test]
    fn frames_sharing_a_line_refuse_to_move_instead_of_crashing() {
        let text = "\\begin{frame}{One}\na\n\\end{frame}\\begin{frame}{Two}\nb\n\\end{frame}\n";
        assert!(move_slide(Dialect::Beamer, text, 4, 0, true).is_err());
        assert!(move_slide(Dialect::Beamer, text, 0, 0, false).is_err());
    }

    const BEAMER: &str = "\\documentclass{beamer}\n\\begin{document}\n\\begin{frame}{One}\n  a\n\\end{frame}\n\n\\begin{frame}{Two}\n  b\n\\end{frame}\n\\end{document}\n";

    #[test]
    fn a_new_frame_follows_the_current_one_with_the_cursor_in_its_title() {
        let (text, cursor) = apply(BEAMER, &new_slide(Dialect::Beamer, BEAMER, 3));
        assert!(text.contains("\\end{frame}\n\n\\begin{frame}{}\n  \n\\end{frame}\n\n\\begin{frame}{Two}"), "{text}");
        assert_eq!(&text[cursor..cursor + 1], "}");
        assert_eq!(&text[cursor - 14..cursor], "\\begin{frame}{");
    }

    #[test]
    fn a_frame_is_copied_and_moved_whole() {
        let cursor = BEAMER.find("a\n").unwrap();
        let (text, at) = apply(BEAMER, &duplicate_slide(Dialect::Beamer, BEAMER, 3, cursor).unwrap());
        assert_eq!(text.matches("{One}").count(), 2);
        assert!(at > cursor && text[at..].starts_with("a\n"));
        let cursor = BEAMER.find("b\n").unwrap();
        let (text, at) = apply(BEAMER, &move_slide(Dialect::Beamer, BEAMER, 7, cursor, true).unwrap());
        assert!(text.find("{Two}").unwrap() < text.find("{One}").unwrap(), "{text}");
        assert!(text[at..].starts_with("b\n"));
        assert!(text.ends_with("\\end{frame}\n\\end{document}\n"), "{text}");
        assert_eq!(move_slide(Dialect::Beamer, BEAMER, 3, 0, true), Err("This is the first slide."));
        let (down, at) = apply(BEAMER, &move_slide(Dialect::Beamer, BEAMER, 3, BEAMER.find("a\n").unwrap(), false).unwrap());
        assert_eq!(down, text);
        assert!(down[at..].starts_with("a\n"));
    }

    #[test]
    fn touying_slides_are_level_two_headings() {
        let text = "#import \"@preview/touying:0.6.1\": *\n= Part\n== One\nA\n\n== Two\nB\n";
        let (moved, _) = apply(text, &move_slide(Dialect::Touying, text, 5, 0, true).unwrap());
        assert_eq!(moved, "#import \"@preview/touying:0.6.1\": *\n= Part\n== Two\nB\n\n== One\nA\n");
        let (added, cursor) = apply(text, &new_slide(Dialect::Touying, text, 3));
        assert!(added.contains("== One\nA\n\n== \n\n== Two"), "{added:?}");
        assert!(added[..cursor].ends_with("\n== "));
    }

    #[test]
    fn a_typst_slide_call_takes_the_style_of_the_deck() {
        let text = "#slide(title: [One])[\n  a\n]\n\n#slide(title: [Two])[\n  b\n]\n";
        let (added, cursor) = apply(text, &new_slide(Dialect::TypstSlide, text, 1));
        assert!(added.starts_with("#slide(title: [One])[\n  a\n]\n\n#slide(title: [])[\n  \n]\n\n#slide(title: [Two])"), "{added:?}");
        assert!(added[..cursor].ends_with("title: ["));
        let (moved, _) = apply(text, &move_slide(Dialect::TypstSlide, text, 4, 0, true).unwrap());
        assert_eq!(moved, "#slide(title: [Two])[\n  b\n]\n\n#slide(title: [One])[\n  a\n]\n");
        let polylux = "#import \"@preview/polylux:0.4.0\": *\n#slide[\n  = One\n]\n";
        let (added, cursor) = apply(polylux, &new_slide(Dialect::TypstSlide, polylux, 2));
        assert!(added.ends_with("]\n\n#slide[\n  = \n  \n]\n"), "{added:?}");
        assert!(added[..cursor].ends_with("  = "));
    }

    #[test]
    fn plain_typst_slides_keep_their_page_breaks() {
        let text = "#set page(paper: \"presentation-16-9\")\n\n= One\nA\n\n#pagebreak()\n= Two\nB\n";
        assert_eq!(dialect(Path::new("/nowhere/talk.typ"), text), Some(Dialect::TypstPages));
        let (moved, at) = apply(text, &move_slide(Dialect::TypstPages, text, 7, text.find("B").unwrap(), true).unwrap());
        assert_eq!(moved, "#set page(paper: \"presentation-16-9\")\n\n= Two\nB\n\n#pagebreak()\n= One\nA\n");
        assert!(moved[at..].starts_with("B\n"));
        let (added, cursor) = apply(text, &new_slide(Dialect::TypstPages, text, 3));
        assert!(added.contains("= One\nA\n\n#pagebreak()\n= \n\n#pagebreak()\n= Two"), "{added:?}");
        assert!(added[..cursor].ends_with("#pagebreak()\n= "));
        let (copy, _) = apply(text, &duplicate_slide(Dialect::TypstPages, text, 7, 0).unwrap());
        assert!(copy.ends_with("= Two\nB\n\n#pagebreak()\n= Two\nB\n"), "{copy:?}");
    }

    #[test]
    fn slide_lines_start_after_the_rule_and_frontmatter() {
        let text = "---\ntheme: default\n---\n\n# One\n\n---\nlayout: center\n---\n\n# Two\n";
        let lines = slide_lines(Dialect::Slidev, text);
        assert_eq!(lines.iter().map(|(_, content)| *content).collect::<Vec<_>>(), vec![3, 9]);
        let pages = "#set page(paper: \"presentation-16-9\")\n= A\n#pagebreak()\nB\n";
        assert_eq!(slide_lines(Dialect::TypstPages, pages), vec![(1..2, 1), (3..4, 3)]);
    }

    #[test]
    fn slidev_last_slide_moves_up_with_its_gap() {
        let text = "---\ntitle: T\n---\n\n# One\n\n---\n\n# Two\n\n---\n\n# Three";
        let (moved, _) = apply(text, &move_slide(Dialect::Slidev, text, 12, text.len(), true).unwrap());
        assert_eq!(moved, "---\ntitle: T\n---\n\n# One\n\n---\n\n# Three\n\n---\n\n# Two");
    }

    #[test]
    fn slidev_keeps_its_first_slide_first() {
        let text = "---\ntheme: default\n---\n\n# One\n\n---\n\n# Two\n\n---\nlayout: center\n---\n\n# Three\n";
        assert!(move_slide(Dialect::Slidev, text, 8, 0, true).is_err());
        let (moved, _) = apply(text, &move_slide(Dialect::Slidev, text, 14, 0, true).unwrap());
        assert_eq!(moved, "---\ntheme: default\n---\n\n# One\n\n---\nlayout: center\n---\n\n# Three\n\n---\n\n# Two\n");
        let (copy, _) = apply(text, &duplicate_slide(Dialect::Slidev, text, 4, 0).unwrap());
        assert!(copy.starts_with("---\ntheme: default\n---\n\n# One\n\n---\n\n# One\n\n---\n\n# Two"), "{copy:?}");
        let (added, cursor) = apply(text, &new_slide(Dialect::Slidev, text, 8));
        assert!(added.contains("# Two\n\n---\n\n# \n\n---\nlayout"), "{added:?}");
        assert!(added[..cursor].ends_with("\n# "));
    }

    #[test]
    fn the_aspect_ratio_changes_in_one_place() {
        let plain = "\\documentclass{beamer}\n";
        assert_eq!(apply(plain, &set_aspect(Dialect::Beamer, plain, Aspect::Wide).unwrap()).0, "\\documentclass[aspectratio=169]{beamer}\n");
        let options = "\\documentclass[\n  aspectratio=169, % wide\n]{beamer}\n";
        assert_eq!(apply(options, &set_aspect(Dialect::Beamer, options, Aspect::Classic).unwrap()).0, "\\documentclass[\n  aspectratio=43, % wide\n]{beamer}\n");
        let other = "\\documentclass[t]{beamer}\n";
        assert_eq!(apply(other, &set_aspect(Dialect::Beamer, other, Aspect::Wide1610).unwrap()).0, "\\documentclass[aspectratio=1610,t]{beamer}\n");
        let typst = "#set page(paper: \"presentation-16-9\")\n";
        assert_eq!(apply(typst, &set_aspect(Dialect::TypstSlide, typst, Aspect::Classic).unwrap()).0, "#set page(paper: \"presentation-4-3\")\n");
        let touying = "#show: university-theme.with(aspect-ratio: \"16-9\")\n";
        assert_eq!(apply(touying, &set_aspect(Dialect::Touying, touying, Aspect::Classic).unwrap()).0, "#show: university-theme.with(aspect-ratio: \"4-3\")\n");
        assert!(set_aspect(Dialect::Touying, touying, Aspect::Wide1610).is_err());
        let slidev = "---\ntheme: default\n---\n# One\n";
        assert_eq!(apply(slidev, &set_aspect(Dialect::Slidev, slidev, Aspect::Classic).unwrap()).0, "---\ntheme: default\naspectRatio: 4/3\n---\n# One\n");
        let set = "---\naspectRatio: 16/9\n---\n";
        assert_eq!(apply(set, &set_aspect(Dialect::Slidev, set, Aspect::Wide1610).unwrap()).0, "---\naspectRatio: 16/10\n---\n");
    }
}
