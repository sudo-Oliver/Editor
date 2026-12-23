//! Every parser and editing path takes any text: cut anywhere, with
//! characters of any script and stray control characters put anywhere.

use std::path::Path;
use build::*;

const SEEDS: &[&str] = &[
    "\\documentclass[aspectratio=169]{beamer}\n\\begin{document}\n\\begin{frame}{Tïtel}\n\\verb|x| \\note{Nö}\n\\begin{verbatim}\nä\n\\end{verbatim}\n\\end{frame}\n\\begin{frame}[fragile]\n\\end{frame}\n\\end{document}\n",
    "#import \"@preview/touying:0.5.2\": *\n#set page(paper: \"presentation-16-9\")\n= Teil\n== Folie ä\n#speaker-note[Nötiz]\n#pagebreak()\n#slide[ab]\n",
    "---\ntheme: seriph\naspectRatio: 16/9\n---\n# Eins ä\n<!-- Notiz -->\n---\nlayout: two-cols\n---\n# Zwei\n```\n---\n```\n",
];
const LOGS: &[&str] = &[
    "(./main.tex\n! Undefined control sequence.\nl.12 \\fö\n         o\n? \nLaTeX Warning: Citation `ä' on page 1 undefined on input line 3.\nOverfull \\hbox (1.0pt too wide) in paragraph at lines 3--4\n[]\\T1/cmr/m/n/10 ä\nPackage epstopdf Warning: Shell escape feature is not enabled.\n)",
    "error: unknown variable: ä\n  ┌─ main.typ:3:2\n  │\n3 │ #ä\n  │  ^\n\nwarning: x\n   ┌─ /abs/ü.typ:1:1\n",
    "error: main.tex:3: Undefined control sequence\nwarning: main.tex:5: ä\n",
    "[WARNING] Could not convert TeX math ä, rendering as TeX:\n  $x\n   ^\n",
];

#[test]
fn deck_and_log_parsers_take_any_text() {
    let mut fails = 0;
    let p = Path::new("main.tex");
    let t = Path::new("main.typ");
    let m = Path::new("slides.md");
    for seed in SEEDS {
        let inputs = variants(seed);
        fails += check("is_deck", &inputs, |s| { is_beamer(s); is_deck(p, s); is_deck(t, s); is_deck(m, s); });
        fails += check("frames", &inputs, |s| {
            let n = s.lines().count() + 2;
            for line in 0..n { frame_at(s, line); frame_in(s, line); }
            frames_needing_fragile(s);
            for b in 0..=s.len() { if s.is_char_boundary(b) { fragile_edit(s, b); } }
        });
        fails += check("notes", &inputs, |s| {
            build::notes::typst_notes(s);
            let n = s.lines().count();
            for first in 0..n { build::notes::latex_notes(s, FrameLines { first, last: n.saturating_sub(1).max(first) }); }
        });
        for dialect in [Dialect::Beamer, Dialect::Touying, Dialect::TypstSlide, Dialect::TypstPages, Dialect::Slidev] {
            fails += check("slides", &inputs, |s| {
                slide_dialect(p, s); slide_dialect(t, s); slide_dialect(m, s);
                slide_lines(dialect, s);
                let n = s.lines().count() + 1;
                for line in 0..n {
                    new_slide(dialect, s, line);
                    duplicate_slide(dialect, s, line, 0);
                    let _ = move_slide(dialect, s, line, 0, true);
                    let _ = move_slide(dialect, s, line, 0, false);
                }
                for a in [Aspect::Wide, Aspect::Wide1610, Aspect::Classic] { let _ = set_aspect(dialect, s, a); }
            });
        }
    }
    for log in LOGS {
        let inputs = variants(log);
        fails += check("logs", &inputs, |s| {
            let cwd = Path::new("/tmp/x");
            let mut all = parse_latex_log(s, cwd);
            all.extend(parse_typst(s, cwd));
            all.extend(parse_tectonic(s, cwd));
            all.extend(parse_pandoc(s, cwd));
            all.extend(build::slidev::parse(s, m));
            for d in &all { explain(d); }

        });
    }
    assert_eq!(fails, 0);
}


mod hostile {
    // Hostile variants of a text: the text, cut at every char boundary, and with
    // hostile characters put at every char boundary.
    pub fn variants(seed: &str) -> Vec<String> {
        const ODD: &[&str] = &["ä", "😀", "\u{200b}", "\r", "\r\n", "\t", "\u{a0}", "山", "\\", "{", "}", "$", "%", "\n", "\"", "#", "[", "]", "(", ")", "-", "=", "@", "\u{301}", "\u{2028}", "\0"];
        let mut out = vec![seed.to_string(), String::new()];
        let bounds: Vec<usize> = seed.char_indices().map(|(i, _)| i).chain([seed.len()]).collect();
        for &b in &bounds {
            out.push(seed[..b].to_string());
            out.push(seed[b..].to_string());
            for odd in ODD {
                out.push(format!("{}{}{}", &seed[..b], odd, &seed[b..]));
            }
        }
        for w in bounds.windows(2) {
            out.push(format!("{}{}", &seed[..w[0]], &seed[w[1]..]));
        }
        out.push(seed.replace('\n', "\r\n"));
        out.push(seed.replace('\n', "\r"));
        out
    }

    pub fn check(name: &str, inputs: &[String], f: impl Fn(&str) + std::panic::RefUnwindSafe) -> usize {
        let mut fails = 0;
        for input in inputs {
            if std::panic::catch_unwind(|| f(input)).is_err() {
                fails += 1;
                if fails <= 3 {
                    eprintln!("PANIC {name}: {input:?}");
                }
            }
        }
        fails
    }
}
use hostile::{check, variants};
