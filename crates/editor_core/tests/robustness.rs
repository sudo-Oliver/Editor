//! Every parser and editing path takes any text: cut anywhere, with
//! characters of any script and stray control characters put anywhere.

use editor_core::*;
use editor_core::vim::{Input, Key, Vim};

const PIECES: &[&str] = &["ä", "😀", "👩‍👩‍👧", "山田", "Ελλάδα", "مرحبا", "한국어", "e\u{301}", "\u{200b}", "\r\n", "\n", "\r", "\t", " ", "\\", "{", "}", "$", "$$", "%", "\\begin{itemize}\n\\item ", "\\end{itemize}", "\\cite{", "#", "= ", "*", "-", "`", "[", "]", "(", ")", "\u{a0}", "\u{2028}", "\0", "x", "word"];

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 { self.0 ^= self.0 << 13; self.0 ^= self.0 >> 7; self.0 ^= self.0 << 17; self.0 }
    fn below(&mut self, n: usize) -> usize { if n == 0 { 0 } else { (self.next() % n as u64) as usize } }
    fn piece(&mut self) -> String { let n = 1 + self.below(4); (0..n).map(|_| PIECES[self.below(PIECES.len())]).collect() }
}

fn at(state: &EditorState, mut o: usize) -> usize { let t = state.buffer().to_string(); while !t.is_char_boundary(o) { o -= 1; } o }

fn check_state(state: &EditorState, step: usize, op: &str) {
    let text = state.buffer().to_string();
    for s in state.selections().iter() {
        assert!(s.head <= text.len() && s.anchor <= text.len() && text.is_char_boundary(s.head) && text.is_char_boundary(s.anchor), "step {step} {op}: selection {s:?} in {text:?}");
    }
}

fn run(seed: u64, language: Language) {
    let mut rng = Rng(seed);
    let mut state = EditorState::new("\\section{Ünë}\nTëxt 😀 mit $x$.\n\\begin{itemize}\n\\item a\n\\end{itemize}\n", language);
    let mut vim = Vim::default();
    let mut vim_on = false;
    for step in 0..3000 {
        let len = state.buffer().len();
        let op = rng.below(30);
        let name = format!("{op}");
        match op {
            0 => state.type_text(&rng.piece()),
            1 => state.paste(&rng.piece()),
            2 => state.insert(&rng.piece()),
            3 => state.newline(),
            4 => state.backspace(),
            5 => state.delete_forward(),
            6 => { let m = [Motion::Left, Motion::Right, Motion::WordLeft, Motion::WordRight, Motion::LineStart, Motion::LineEnd, Motion::DocumentStart, Motion::DocumentEnd][rng.below(8)]; state.move_selections(m, rng.below(2) == 0) }
            7 => { let m = [Motion::Left, Motion::Right, Motion::WordLeft, Motion::WordRight, Motion::LineStart, Motion::LineEnd][rng.below(6)]; state.delete_motion(m) }
            8 => { state.undo(); }
            9 => { state.redo(); }
            10 => state.indent(),
            11 => state.outdent(),
            12 => state.select_all(),
            13 => state.select_word_at(at(&state, rng.below(len + 1))),
            14 => state.select_line_at(at(&state, rng.below(len + 1))),
            15 => state.toggle_cursor(at(&state, rng.below(len + 1))),
            16 => state.select_next_occurrence(),
            17 => state.wrap_selections("\\textbf{", "}"),
            18 => state.insert_snippet("\\frac{$1}{$2}$0", rng.below(2) == 0),
            19 => { state.next_snippet_slot(); }
            20 => { let a = at(&state, rng.below(len + 1)); let b = at(&state, rng.below(len + 1)); state.set_selections(vec![Selection::new(a, b)]) }
            21 => { if let Some(job) = state.start_parse() { if rng.below(2) == 0 { state.type_text("y"); } let r = job.run(); state.finish_parse(r); } }
            22 => { let _ = state.in_math(at(&state, rng.below(len + 1))); let _ = state.selected_text(); }
            23 => { let a = at(&state, rng.below(len + 1)); let b = at(&state, rng.below(len + 1)); let (a, b) = (a.min(b), a.max(b)); state.apply_remote(&[TextChange::new(a, b - a, rng.piece())]) }
            24 => { let n = state.buffer().line_count(); let a = rng.below(n + 1); state.indent_lines(a..(a + rng.below(3)).min(n), rng.below(2) == 0) }
            25 => state.seal_undo_group(),
            26 => { let c = state.undo_checkpoint(); state.type_text(&rng.piece()); state.merge_undo_since(c) }
            27 => { vim_on = !vim_on; if !vim_on { vim = Vim::default(); } }
            28 => state.reload(&format!("{}{}", rng.piece(), rng.piece())),
            _ => {
                if vim_on {
                    let keys = ["i", "a", "o", "O", "x", "dd", "dw", "cw", "yy", "p", "P", "u", "v", "V", "w", "b", "e", "0", "$", "gg", "G", "J", ">>", "<<", "ciw", "di{", "f}", "t$", "r", "~", ".", "3j", "2k", "%", "*", "n", "/ä", ":s/a/ä/g", "ö", "😀"];
                    let k = keys[rng.below(keys.len())];
                    let input = Input { clipboard: Some(rng.piece()), half_page: 10 };
                    let mut chars: Vec<Key> = k.chars().map(Key::Char).collect();
                    if k.starts_with('/') || k.starts_with(':') { chars.push(Key::Enter); }
                    if rng.below(5) == 0 { chars.push([Key::Esc, Key::Backspace, Key::Delete, Key::Tab, Key::Ctrl('r'), Key::Ctrl('d'), Key::Ctrl('u'), Key::Ctrl('v')][rng.below(8)]); }
                    for key in chars { vim.key(key, &mut state, &input); }
                    let _ = vim.cursor(&state);
                }
            }
        }
        check_state(&state, step, &name);
    }
}

#[test]
fn random_editing_in_any_script_keeps_cursors_valid() {
    let mut fails = 0;
    for seed in 1..=25u64 {
        for language in [Language::Latex, Language::Typst, Language::Markdown, Language::Plain] {
            let r = std::panic::catch_unwind(|| run(seed * 7919 + language as u64, language));
            if r.is_err() { fails += 1; eprintln!("FAIL seed {seed} {language:?}"); }
        }
    }
    assert_eq!(fails, 0);
}

#[test]
fn text_tools_take_any_text() {
    let seed = "\\section{Ü}\n<<<<<<< HEAD\nä\n=======\nö\n>>>>>>> x\n\\usepackage{amsmath}\\newcommand{\\a}[1]{#1} $x$ 😀\n";
    let inputs = variants(seed);
    let mut fails = 0;
    fails += check("tools", &inputs, |s| {
        editor_core::latex_usage::latex_usage(s);
        editor_core::conflicts::conflicts(s);
        editor_core::line_diff::line_diff(seed, s);
        editor_core::line_diff::line_diff(s, seed);
        for l in [Language::Latex, Language::Typst, Language::Markdown] { outline_of(l, s); }
        editor_core::word_count::count_words(std::path::Path::new("/x/main.tex"), s, std::path::Path::new("/x"), &mut |_| None);
        editor_core::vim::find_literal(s, "ä", true);
        editor_core::vim::find_literal(s, "", false);
    });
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
