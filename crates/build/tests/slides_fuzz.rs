//! Feeds the slide functions thousands of broken, cut and mixed decks: none
//! may panic, and every edit must fit the text it was made for, since the
//! editor applies it to the buffer as it is.

use std::path::Path;

use build::{Aspect, Dialect, SlideEdit};

/// Pieces decks are made of, broken ones included.
const PIECES: &[&str] = &[
    "\\documentclass{beamer}\n",
    "\\documentclass[aspectratio=169,\n  t]{beamer}\n",
    "\\begin{document}\n",
    "\\end{document}\n",
    "\\begin{frame}{Title}\n",
    "\\begin{frame}[fragile]\n",
    "\\end{frame}\n",
    "\\begin{frame}",
    "\\end{frame}",
    "\\begin{lstlisting}\nx = {1}\n\\end{lstlisting}\n",
    "\\begin{verbatim}\n\\end{frame}\n\\end{verbatim}\n",
    "\\note{say this}\n",
    "% \\begin{frame}\n",
    "\\frame{short}\n",
    "#import \"@preview/touying:0.6.1\": *\n",
    "#show: metropolis-theme.with(aspect-ratio: \"16-9\")\n",
    "#set page(paper: \"presentation-16-9\")\n",
    "#pagebreak()\n",
    "#slide[\n",
    "#slide(title: [A])[\n",
    "]\n",
    "== Section\n",
    "= Part\n",
    "#speaker-note[note]\n",
    "---\n",
    "---\ntheme: seriph\naspectRatio: 16/9\n---\n",
    "---\nlayout: center\n",
    "aspectRatio:",
    "<!-- note -->\n",
    "```js\n---\n```\n",
    "~~~\n",
    "# Heading\n",
    "Text with ümläuts and 日本語 and emoji-free symbols ∑∫.\n",
    "\r\n",
    "\n",
    "\n\n\n",
    "    indented\n",
    "\t\\begin{frame}\n",
    "{",
    "}",
    "[",
    "\\",
    "ä",
];

/// More rounds for a long run: `SLIDES_FUZZ_ROUNDS=100000 cargo test ...`.
fn rounds(usual: usize) -> usize {
    std::env::var("SLIDES_FUZZ_ROUNDS").ok().and_then(|rounds| rounds.parse().ok()).unwrap_or(usual)
}

const DIALECTS: [Dialect; 5] = [Dialect::Beamer, Dialect::Slidev, Dialect::Touying, Dialect::TypstSlide, Dialect::TypstPages];

/// xorshift: the same cases on every run, no crate needed.
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
}

fn deck(random: &mut Random) -> String {
    let mut text = String::new();
    for _ in 0..random.below(40) {
        text.push_str(PIECES[random.below(PIECES.len())]);
    }
    // Cut somewhere, as a file in the middle of typing is.
    if random.below(3) == 0 && !text.is_empty() {
        let mut at = random.below(text.len());
        while !text.is_char_boundary(at) {
            at -= 1;
        }
        text.truncate(at);
    }
    text
}

fn check(text: &str, edit: &SlideEdit, what: &str) {
    let range = &edit.range;
    assert!(range.start <= range.end && range.end <= text.len(), "{what}: range {range:?} outside {} bytes\n{text:?}", text.len());
    assert!(text.is_char_boundary(range.start) && text.is_char_boundary(range.end), "{what}: range {range:?} splits a character\n{text:?}");
    let mut after = text.to_string();
    after.replace_range(range.clone(), &edit.text);
    // The cursor counts from the start of the range, in the new text.
    let cursor = range.start + edit.cursor;
    assert!(cursor <= after.len() && after.is_char_boundary(cursor), "{what}: cursor {} outside the result\n{text:?}", edit.cursor);
}

#[test]
fn slide_functions_never_panic_on_broken_decks() {
    let mut random = Random(0x9e37_79b9_7f4a_7c15);
    let paths = [Path::new("deck.tex"), Path::new("slides.md"), Path::new("talk.typ")];
    for _ in 0..rounds(4000) {
        let text = deck(&mut random);
        let lines = text.split('\n').count();
        for path in paths {
            let _ = build::is_deck(path, &text);
            let _ = build::deck_mode(path, &text, None);
            let _ = build::slide_dialect(path, &text);
        }
        let _ = build::is_beamer(&text);
        let _ = build::frames_needing_fragile(&text);
        for begin in 0..text.len().min(200) {
            if text.is_char_boundary(begin)
                && let Some((range, _)) = build::fragile_edit(&text, begin)
            {
                assert!(range.end <= text.len() && text.is_char_boundary(range.start) && text.is_char_boundary(range.end));
            }
        }
        let _ = build::notes::typst_notes(&text);
        for line in [0, lines / 2, lines.saturating_sub(1), lines, lines + 5] {
            if let Some(frame) = build::frame_in(&text, line) {
                let _ = build::notes::latex_notes(&text, frame);
            }
            let _ = build::frame_at(&text, line);
        }
        for dialect in DIALECTS {
            let _ = build::slide_lines(dialect, &text);
            for aspect in [Aspect::Wide, Aspect::Wide1610, Aspect::Classic] {
                if let Ok(edit) = build::set_aspect(dialect, &text, aspect) {
                    check(&text, &edit, "aspect");
                }
            }
            for line in [0, random.below(lines + 1), lines.saturating_sub(1), lines, lines + 3] {
                let mut cursor = random.below(text.len() + 1);
                while !text.is_char_boundary(cursor) {
                    cursor -= 1;
                }
                check(&text, &build::new_slide(dialect, &text, line), "new");
                if let Some(edit) = build::duplicate_slide(dialect, &text, line, cursor) {
                    check(&text, &edit, "duplicate");
                }
                for up in [true, false] {
                    if let Ok(edit) = build::move_slide(dialect, &text, line, cursor, up) {
                        check(&text, &edit, "move");
                    }
                }
            }
        }
    }
}

#[test]
fn slidev_reading_never_panics_on_broken_decks() {
    let mut random = Random(0x2545_f491_4f6c_dd1d);
    let folder = tempfile::tempdir().unwrap();
    let main = folder.path().join("slides.md");
    for _ in 0..rounds(2000) {
        let text = deck(&mut random);
        let slides = build::slidev::slides(&main, &|_| Some(text.clone()));
        let count = random.below(50);
        let bookmarks: Vec<usize> = (0..random.below(10)).map(|_| random.below(count + 3)).collect();
        let _ = build::slidev::page_slides(&slides, &bookmarks, count);
        let _ = build::slidev::parse(&text, &main);
    }
}

/// Papers, theses and notes as people write them: none may count as a deck,
/// or a paper would get slide commands and a slide build.
#[test]
fn papers_and_theses_never_count_as_decks() {
    let dir = tempfile::tempdir().unwrap();
    let papers: &[(&str, &str)] = &[
        ("paper.tex", "\\documentclass[conference]{IEEEtran}\n\\begin{document}\n\\title{Frames}\\maketitle\n\\section{Intro}\n\\end{document}\n"),
        ("paper.tex", "\\documentclass[sigconf]{acmart}\n\\usepackage{tikz}\n\\begin{document}\n\\end{document}\n"),
        ("paper.tex", "\\documentclass{llncs}\n\\begin{document}\n\\begin{frame}\\end{frame}\n\\end{document}\n"),
        ("thesis.tex", "\\documentclass[12pt,a4paper]{scrbook}\n\\usepackage{beamerarticle}\n\\begin{document}\n\\chapter{One}\n\\end{document}\n"),
        ("thesis.tex", "\\documentclass{memoir}\n% \\documentclass{beamer}\n\\begin{document}\n\\end{document}\n"),
        ("article.tex", "\\documentclass{article}\n\\usepackage{beamerarticle}\n\\begin{document}\n\\begin{frame}{A}\n\\end{frame}\n\\end{document}\n"),
        ("notes.tex", "\\documentclass{article}\n\\newcommand{\\beamer}{x}\n\\begin{document}\nbeamer\n\\end{document}\n"),
        ("chapter.tex", "\\chapter{Results}\n\\begin{figure}\\end{figure}\n"),
        ("paper.typ", "#import \"@preview/charged-ieee:0.1.3\": ieee\n#show: ieee.with(title: [A])\n= Intro\n#pagebreak()\n"),
        ("thesis.typ", "#set page(paper: \"a4\")\n#set heading(numbering: \"1.\")\n= Chapter\n== Section\n#pagebreak()\n= Next\n"),
        ("paper.md", "---\ntitle: A study\nauthor: Me\nbibliography: refs.bib\ntheme: default\n---\n\n# Intro\n\nText.\n\n---\n\n# Method\n"),
        ("post.md", "---\nlayout: post\ntitle: Notes\n---\nBody\n---\nMore\n"),
        ("README.md", "---\ntheme: default\n---\n# Project\n"),
        ("thesis.md", "# Thesis\n\n---\n\n## Chapter\n"),
    ];
    for (name, text) in papers {
        let path = dir.path().join(name);
        assert!(!build::is_deck(&path, text), "{name} counts as a deck:\n{text}");
        assert!(!build::deck_mode(&path, text, None), "{name} opens in slide mode:\n{text}");
    }
}
