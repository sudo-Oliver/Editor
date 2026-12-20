//! Which LaTeX a document needs, read from its preamble.
//!
//! A template that loads `fontspec`, `unicode-math` or Lua code stops at once
//! under pdfLaTeX, so such a document builds with LuaLaTeX without the author
//! having to know. A magic comment `% !TEX program = …` decides first.

use std::path::Path;

/// What the preamble asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Needs {
    /// `% !TEX program = pdflatex` or the like.
    Pdf,
    /// A package that runs only under LuaTeX, or a magic comment for it.
    Lua,
    /// A package that runs under LuaTeX or XeTeX, such as `fontspec`.
    Unicode,
}

/// Packages and classes that need LuaTeX itself.
const LUA_ONLY: &[&str] = &[
    "luacode",
    "luatexbase",
    "luaotfload",
    "luatexja",
    "luatexja-fontspec",
    "luatexja-preset",
    "luatexko",
    "lua-ul",
    "lua-visual-debug",
    "luamplib",
    "luapackageloader",
    "luatextra",
    "lualatex-math",
    "luaxml",
    "pyluatex",
    "ltjarticle",
    "ltjbook",
    "ltjreport",
    "ltjsarticle",
    "ltjsbook",
    "ltjsreport",
];

/// Packages that need LuaTeX or XeTeX.
const UNICODE_ONLY: &[&str] = &["fontspec", "unicode-math", "polyglossia", "mathspec", "xltxtra", "realscripts", "xunicode", "emoji"];

/// Commands that exist only in LuaTeX or XeTeX, or end a pdfLaTeX run on purpose.
const LUA_COMMANDS: &[&str] = &["\\directlua", "\\luaexec", "\\luadirect", "\\RequireLuaTeX", "\\RequireLuaModule"];
const UNICODE_COMMANDS: &[&str] = &["\\setmainfont", "\\setsansfont", "\\setmonofont", "\\newfontfamily", "\\setmathfont", "\\RequireXeTeX"];

/// How deep classes and packages of the project itself are followed.
const DEPTH: usize = 3;
/// More of a file than this is no preamble.
const READ_LIMIT: usize = 512 * 1024;

/// What the main file at `path` and the classes and packages beside it ask for.
pub(crate) fn needs(path: &Path) -> Option<Needs> {
    let text = read(path)?;
    if let Some(program) = magic_program(&text) {
        return Some(program);
    }
    let directory = path.parent().unwrap_or(Path::new("."));
    let mut seen = Vec::new();
    scan(&preamble(&text), directory, DEPTH, &mut seen)
}

fn read(path: &Path) -> Option<String> {
    use std::io::Read;
    let mut bytes = Vec::new();
    std::fs::File::open(path).ok()?.take(READ_LIMIT as u64).read_to_end(&mut bytes).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// `% !TEX program = lualatex`, `% !TeX TS-program = xelatex` and the like,
/// in the comment lines at the top of the file.
fn magic_program(text: &str) -> Option<Needs> {
    for line in text.lines().map(str::trim).take_while(|line| line.is_empty() || line.starts_with('%')) {
        let Some(rest) = line.trim_start_matches('%').trim().strip_prefix('!') else {
            continue;
        };
        let rest = rest.trim_start();
        let Some(rest) = rest.get(..3).filter(|tex| tex.eq_ignore_ascii_case("tex")).map(|_| &rest[3..]) else {
            continue;
        };
        let Some((key, value)) = rest.split_once('=') else {
            continue;
        };
        let key = key.trim().to_ascii_lowercase();
        if key != "program" && key != "ts-program" {
            continue;
        }
        return match value.trim().to_ascii_lowercase().as_str() {
            "lualatex" | "luatex" | "lualatex-dev" | "lualatexmk" => Some(Needs::Lua),
            "xelatex" | "xetex" | "xelatexmk" => Some(Needs::Unicode),
            "pdflatex" | "pdftex" | "latex" | "pdflatexmk" => Some(Needs::Pdf),
            _ => None,
        };
    }
    None
}

/// The text before `\begin{document}`, without comments.
fn preamble(text: &str) -> String {
    let mut out = String::new();
    for line in text.lines() {
        let line = strip_comment(line);
        if let Some(end) = line.find("\\begin{document}") {
            out.push_str(&line[..end]);
            break;
        }
        out.push_str(line);
        out.push('\n');
    }
    out
}

fn strip_comment(line: &str) -> &str {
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

/// The strongest need of `text` and of the project's own classes and packages it loads.
fn scan(text: &str, directory: &Path, depth: usize, seen: &mut Vec<String>) -> Option<Needs> {
    let mut found = None;
    let mut note = |need: Needs| {
        if need == Needs::Lua || found.is_none() {
            found = Some(need);
        }
    };
    if LUA_COMMANDS.iter().any(|command| has_command(text, command)) {
        return Some(Needs::Lua);
    }
    if UNICODE_COMMANDS.iter().any(|command| has_command(text, command)) {
        note(Needs::Unicode);
    }
    for (kind, names) in loads(text) {
        for name in names {
            if LUA_ONLY.contains(&name.as_str()) {
                return Some(Needs::Lua);
            }
            if UNICODE_ONLY.contains(&name.as_str()) {
                note(Needs::Unicode);
                continue;
            }
            if depth == 0 || seen.contains(&name) {
                continue;
            }
            seen.push(name.clone());
            let file = directory.join(format!("{name}.{kind}"));
            let Some(inner) = read(&file) else {
                continue;
            };
            let inner: String = inner.lines().map(|line| format!("{}\n", strip_comment(line))).collect();
            match scan(&inner, directory, depth - 1, seen) {
                Some(Needs::Lua) => return Some(Needs::Lua),
                Some(need) => note(need),
                None => {}
            }
        }
    }
    found
}

/// Whether `text` holds `command` as a whole command name.
fn has_command(text: &str, command: &str) -> bool {
    text.match_indices(command).any(|(start, _)| {
        !text[start + command.len()..].chars().next().is_some_and(|next| next.is_ascii_alphabetic() || next == '@')
    })
}

/// The classes (`cls`) and packages (`sty`) that `text` loads, by name.
fn loads(text: &str) -> Vec<(&'static str, Vec<String>)> {
    let commands = [
        ("\\documentclass", "cls"),
        ("\\LoadClass", "cls"),
        ("\\LoadClassWithOptions", "cls"),
        ("\\usepackage", "sty"),
        ("\\RequirePackage", "sty"),
        ("\\RequirePackageWithOptions", "sty"),
    ];
    let mut out = Vec::new();
    for (command, kind) in commands {
        for (start, _) in text.match_indices(command) {
            let rest = &text[start + command.len()..];
            if rest.chars().next().is_some_and(|next| next.is_ascii_alphabetic()) {
                continue;
            }
            if let Some(names) = argument(rest) {
                let names = names.split(',').map(|name| name.trim().to_string()).filter(|name| !name.is_empty() && !name.contains('\\')).collect();
                out.push((kind, names));
            }
        }
    }
    out
}

/// The braced argument after an optional `[…]`.
fn argument(rest: &str) -> Option<&str> {
    let mut rest = rest.trim_start();
    if rest.starts_with('[') {
        let mut depth = 0usize;
        let end = rest.char_indices().find(|&(_, c)| {
            match c {
                '[' | '{' => depth += 1,
                ']' | '}' => depth = depth.saturating_sub(1),
                _ => {}
            }
            depth == 0
        })?;
        rest = rest[end.0 + 1..].trim_start();
    }
    let rest = rest.strip_prefix('{')?;
    Some(&rest[..rest.find('}')?])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn needs_of(files: &[(&str, &str)]) -> Option<Needs> {
        let directory = tempfile::tempdir().unwrap();
        for (name, text) in files {
            std::fs::write(directory.path().join(name), text).unwrap();
        }
        needs(&directory.path().join(files[0].0))
    }

    #[test]
    fn a_plain_document_asks_for_nothing() {
        assert_eq!(needs_of(&[("main.tex", "\\documentclass{article}\n\\usepackage[utf8]{inputenc}\n\\begin{document}\n\\end{document}\n")]), None);
    }

    #[test]
    fn fontspec_asks_for_a_unicode_tex() {
        let text = "\\documentclass{article}\n\\usepackage[T1]{fontenc}\n\\usepackage{amsmath, fontspec}\n\\begin{document}\n";
        assert_eq!(needs_of(&[("main.tex", text)]), Some(Needs::Unicode));
    }

    #[test]
    fn lua_code_asks_for_luatex() {
        assert_eq!(needs_of(&[("main.tex", "\\documentclass{article}\n\\usepackage{luacode}\n")]), Some(Needs::Lua));
        assert_eq!(needs_of(&[("main.tex", "\\documentclass{article}\n\\directlua{tex.print('a')}\n")]), Some(Needs::Lua));
    }

    #[test]
    fn a_class_of_the_project_counts() {
        let class = "\\NeedsTeXFormat{LaTeX2e}\n\\LoadClass{scrartcl}\n\\RequirePackage{unifonts}\n";
        let package = "\\RequirePackage{fontspec}\n\\setmainfont{TeX Gyre Heros}\n";
        let found = needs_of(&[("main.tex", "\\documentclass[a4paper]{unitemplate}\n\\begin{document}\n"), ("unitemplate.cls", class), ("unifonts.sty", package)]);
        assert_eq!(found, Some(Needs::Unicode));
    }

    #[test]
    fn comments_and_the_body_do_not_count() {
        let text = "\\documentclass{article}\n% \\usepackage{fontspec}\n\\begin{document}\n\\verb|\\usepackage{fontspec}|\n";
        assert_eq!(needs_of(&[("main.tex", text)]), None);
    }

    #[test]
    fn the_magic_comment_decides() {
        assert_eq!(needs_of(&[("main.tex", "% !TEX program = lualatex\n\\documentclass{article}\n")]), Some(Needs::Lua));
        assert_eq!(needs_of(&[("main.tex", "%!TeX TS-program = pdflatex\n\\documentclass{article}\n\\usepackage{fontspec}\n")]), Some(Needs::Pdf));
        assert_eq!(needs_of(&[("main.tex", "% !TEX program = xelatex\n\\documentclass{article}\n")]), Some(Needs::Unicode));
    }

    #[test]
    fn classes_including_each_other_end() {
        let found = needs_of(&[("main.tex", "\\documentclass{a}\n"), ("a.cls", "\\LoadClass{b}\n"), ("b.cls", "\\LoadClass{a}\n")]);
        assert_eq!(found, None);
    }
}
