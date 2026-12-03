//! Speaker notes for the presenter view, read from the source as plain text:
//! Beamer's `\note{…}` of a frame, and `#note[…]` in a Typst deck.

use crate::frame::{FrameLines, code};

const BEGIN_FRAME: &str = "\\begin{frame}";
const END_DOCUMENT: &str = "\\end{document}";

/// The notes of a Beamer frame: those inside it and those that follow it up to
/// the next frame, which Beamer gives to the same slide.
pub fn latex_notes(text: &str, frame: FrameLines) -> String {
    let lines: Vec<&str> = text.lines().collect();
    if frame.first >= lines.len() {
        return String::new();
    }
    let mut end = (frame.last + 1).min(lines.len());
    while end < lines.len() {
        let line = code(lines[end]);
        if line.contains(BEGIN_FRAME) || line.contains(END_DOCUMENT) {
            break;
        }
        end += 1;
    }
    let source: String = lines[frame.first..end].iter().map(|line| code(line)).collect::<Vec<_>>().join("\n");
    let notes: Vec<String> = arguments(&source, "\\note", '{', '}').iter().map(|note| latex_plain(note)).filter(|note| !note.is_empty()).collect();
    notes.join("\n\n")
}

/// The braced arguments of every `command` in `text`, past an overlay `<…>`
/// and options `[…]`.
fn arguments(text: &str, command: &str, open: char, close: char) -> Vec<String> {
    let mut found = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find(command) {
        rest = &rest[at + command.len()..];
        // `\notes` or `#notebook` is another command.
        if rest.chars().next().is_some_and(|next| next.is_alphanumeric() || matches!(next, '-' | '_' | '.')) {
            continue;
        }
        let mut after = rest.trim_start();
        for (start, end) in [('<', '>'), ('[', ']')] {
            if start != open && after.starts_with(start) {
                match after.find(end) {
                    Some(stop) => after = after[stop + 1..].trim_start(),
                    None => return found,
                }
            }
        }
        if !after.starts_with(open) {
            continue;
        }
        let mut depth = 0;
        let mut escaped = false;
        for (index, character) in after.char_indices() {
            match character {
                _ if escaped => escaped = false,
                '\\' => escaped = true,
                c if c == open => depth += 1,
                c if c == close => {
                    depth -= 1;
                    if depth == 0 {
                        found.push(after[1..index].to_string());
                        rest = &after[index + 1..];
                        break;
                    }
                }
                _ => {}
            }
        }
        if depth != 0 {
            break;
        }
    }
    found
}

/// LaTeX as the text it shows: commands go, their arguments stay, `\item`
/// starts a line with a dash and `\\` breaks the line.
fn latex_plain(source: &str) -> String {
    let mut text = String::new();
    let mut chars = source.chars().peekable();
    while let Some(character) = chars.next() {
        match character {
            '\\' => match chars.peek().copied() {
                Some('\\') => {
                    chars.next();
                    text.push('\n');
                }
                Some(c) if c.is_ascii_alphabetic() => {
                    let mut name = String::new();
                    while let Some(c) = chars.peek().copied().filter(char::is_ascii_alphabetic) {
                        name.push(c);
                        chars.next();
                    }
                    match name.as_str() {
                        "item" => {
                            text.truncate(text.trim_end_matches([' ', '\t']).len());
                            if !text.is_empty() && !text.ends_with('\n') {
                                text.push('\n');
                            }
                            text.push_str("- ");
                        }
                        // The name of an environment is no text.
                        "begin" | "end" => {
                            if chars.peek() == Some(&'{') {
                                for c in chars.by_ref() {
                                    if c == '}' {
                                        break;
                                    }
                                }
                            }
                            text.push('\n');
                        }
                        "par" | "newline" => text.push('\n'),
                        _ => {}
                    }
                }
                Some(c) => {
                    chars.next();
                    text.push(if c == ',' || c == ' ' { ' ' } else { c });
                }
                None => {}
            },
            '{' | '}' => {}
            '~' => text.push(' '),
            _ => text.push(character),
        }
    }
    tidy(&text)
}

/// Lines without the source's indentation and runs of spaces; an empty line
/// stays a paragraph break.
fn tidy(text: &str) -> String {
    let mut lines: Vec<String> = Vec::new();
    for line in text.lines() {
        let line = line.split_whitespace().collect::<Vec<_>>().join(" ");
        if line.is_empty() && lines.last().is_none_or(|last: &String| last.is_empty()) {
            continue;
        }
        lines.push(line);
    }
    while lines.last().is_some_and(String::is_empty) {
        lines.pop();
    }
    lines.join("\n")
}

/// What starts a page in a Typst deck, at the start of a line.
const TYPST_SLIDES: [&str; 5] = ["#slide", "#polylux-slide", "#focus-slide", "#title-slide", "#pagebreak"];
/// What holds a note in a Typst deck: the template's own and those of Polylux and Touying.
const TYPST_NOTES: [&str; 3] = ["#note", "#speaker-note", "#pdfpc.speaker-note"];

/// The notes of each page of a Typst deck, which shows one slide per page:
/// the notes of the n-th slide in the source belong to page n.
pub fn typst_notes(text: &str) -> Vec<String> {
    let mut slides: Vec<String> = vec![String::new()];
    let mut started = false;
    for line in text.lines() {
        let source = line.split("//").next().unwrap_or_default();
        let starts = TYPST_SLIDES.iter().any(|marker| {
            source.strip_prefix(marker).is_some_and(|rest| rest.starts_with(['[', '(', ' ']) || rest.is_empty())
        });
        if starts {
            // What comes before the first slide is the preamble, not a page.
            if started {
                slides.push(String::new());
            }
            started = true;
        }
        let slide = slides.last_mut().expect("one slide at least");
        slide.push_str(source);
        slide.push('\n');
    }
    slides
        .iter()
        .map(|slide| {
            let notes: Vec<String> = TYPST_NOTES
                .iter()
                .flat_map(|command| {
                    let mut found = arguments(slide, command, '[', ']');
                    found.extend(arguments(slide, command, '(', ')').into_iter().map(|argument| argument.trim().trim_matches('"').to_string()));
                    found
                })
                .map(|note| typst_plain(&note))
                .filter(|note| !note.is_empty())
                .collect();
            notes.join("\n\n")
        })
        .collect()
}

/// Typst markup as plain text: emphasis marks go, a list item keeps its dash.
fn typst_plain(source: &str) -> String {
    let text: String = source.chars().filter(|character| !matches!(character, '*' | '_')).collect();
    let text = text.replace(" \\\n", "\n").replace("\\\n", "\n");
    tidy(&text.lines().map(|line| line.trim_start().strip_prefix("+ ").map_or(line.to_string(), |rest| format!("- {rest}"))).collect::<Vec<_>>().join("\n"))
}

/// The notes of each page of a Markdown deck, from `::: notes` blocks. A
/// title in the front matter gets a page of its own, and slides start at
/// each `---` line and at each heading of the highest level in the deck.
pub fn markdown_notes(text: &str) -> Vec<String> {
    let mut lines = text.lines().peekable();
    let mut titled = false;
    if lines.peek().map(|line| line.trim_end()) == Some("---") {
        lines.next();
        for line in lines.by_ref() {
            if matches!(line.trim_end(), "---" | "...") {
                break;
            }
            titled |= line.strip_prefix("title:").is_some_and(|title| !title.trim().is_empty());
        }
    }
    let body: Vec<&str> = lines.collect();
    let level = |line: &str| {
        let hashes = line.chars().take_while(|ch| *ch == '#').count();
        (hashes > 0 && line[hashes..].starts_with(' ')).then_some(hashes)
    };
    // Code blocks are skipped for breaks and headings alike.
    let mut fenced = false;
    let mut outside = Vec::with_capacity(body.len());
    for line in &body {
        let fence = line.trim_start().starts_with("```") || line.trim_start().starts_with("~~~");
        outside.push(!fenced && !fence);
        if fence {
            fenced = !fenced;
        }
    }
    let top = body.iter().zip(&outside).filter(|(_, outside)| **outside).filter_map(|(line, _)| level(line)).min();
    let mut pages = if titled { vec![String::new()] } else { Vec::new() };
    let (mut notes, mut content, mut in_notes) = (Vec::<&str>::new(), false, false);
    let finish = |notes: &mut Vec<&str>, content: &mut bool, pages: &mut Vec<String>| {
        if *content {
            pages.push(tidy(&notes.join("\n")));
        }
        notes.clear();
        *content = false;
    };
    for (line, outside) in body.iter().zip(&outside) {
        let trimmed = line.trim();
        if *outside && in_notes {
            if trimmed.starts_with(":::") {
                in_notes = false;
            } else {
                notes.push(trimmed);
            }
            continue;
        }
        if *outside && is_rule(trimmed) {
            finish(&mut notes, &mut content, &mut pages);
            continue;
        }
        if *outside && level(line).is_some() && level(line) == top {
            finish(&mut notes, &mut content, &mut pages);
        }
        if *outside && trimmed.starts_with(":::") && trimmed.trim_start_matches(':').trim().trim_matches(['{', '}']).trim_start_matches('.') == "notes" {
            in_notes = true;
            continue;
        }
        content |= !trimmed.is_empty();
    }
    finish(&mut notes, &mut content, &mut pages);
    pages
}

/// `---`, `***` or `___`, with spaces between or not.
fn is_rule(line: &str) -> bool {
    let marks: String = line.chars().filter(|ch| !ch.is_whitespace()).collect();
    marks.len() >= 3 && ["-", "*", "_"].iter().any(|mark| marks.chars().all(|ch| ch.to_string() == *mark))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markdown_notes_follow_the_slides() {
        let deck = "---\ntitle: Talk\nslides: true\n---\n\n# One\n\nHello\n\n::: notes\nSay hello.\n\nSmile.\n:::\n\n---\n\n# Two\n\n```\n# not a slide\n---\n```\n\n---\n\nNo heading\n\n::: {.notes}\nLast one.\n:::\n";
        assert_eq!(markdown_notes(deck), vec!["", "Say hello.\n\nSmile.", "", "Last one."]);
        // Without a title there is no title page, and second-level headings start slides when they are the highest.
        assert_eq!(markdown_notes("## A\n::: notes\nx\n:::\n## B\ny\n"), vec!["x", ""]);
        // A rule right before a heading makes no empty slide.
        assert_eq!(markdown_notes("# A\na\n\n---\n\n# B\nb\n").len(), 2);
    }

    #[test]
    fn beamer_notes_inside_and_after_a_frame() {
        let text = "\\begin{document}
\\begin{frame}{One}
  Text % \\note{not this}
  \\note{Say \\textbf{hello} first.}
\\end{frame}
\\note[item]{Then the \\emph{story}}
\\begin{frame}{Two}
  \\note<2>{Only on two}
\\end{frame}
\\end{document}";
        let one = FrameLines { first: 1, last: 4 };
        assert_eq!(latex_notes(text, one), "Say hello first.\n\nThen the story");
        let two = FrameLines { first: 6, last: 8 };
        assert_eq!(latex_notes(text, two), "Only on two");
    }

    #[test]
    fn beamer_note_lists_and_line_breaks() {
        let text = "\\begin{frame}\n\\note{\\begin{itemize}\n\\item First\n\\item Second\\\\ line\n\\end{itemize}}\n\\end{frame}";
        let notes = latex_notes(text, FrameLines { first: 0, last: 5 });
        assert_eq!(notes, "- First\n- Second\nline");
    }

    #[test]
    fn typst_notes_follow_the_slides() {
        let text = "#set page(paper: \"presentation-16-9\")\n#let note(body) = none\n\n#slide[\n  Title\n]\n\n#slide(title: [Two])[\n  - point\n  #note[Say *this* now.]\n]\n#slide[\n  #speaker-note[Last]\n]\n";
        assert_eq!(typst_notes(text), vec!["", "Say this now.", "Last"]);
    }
}
