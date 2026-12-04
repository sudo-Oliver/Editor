//! Adds a bibliography file to a document the way it already declares its
//! bibliographies, and nothing more: no style, no package, no other line
//! changes. A document without any bibliography gets nothing; the user
//! decides how it should cite.

use crate::project::Language;

/// Where a command's argument is, outside comments.
fn find_command<'a>(text: &'a str, command: &str) -> Vec<(usize, &'a str)> {
    let mut found = Vec::new();
    let mut offset = 0;
    for line in text.split_inclusive('\n') {
        let code = line.split('%').next().unwrap_or("");
        let mut from = 0;
        while let Some(at) = code[from..].find(command) {
            let start = from + at;
            let rest = &code[start + command.len()..];
            // `\bibliography` but not `\bibliographystyle`.
            if rest.starts_with(|ch: char| ch.is_ascii_alphabetic()) {
                from = start + command.len();
                continue;
            }
            let rest = rest.trim_start_matches([' ', '*']);
            let rest = if rest.starts_with('[') { rest.find(']').map_or(rest, |close| &rest[close + 1..]) } else { rest };
            if let Some(inner) = rest.strip_prefix('{').and_then(|inner| inner.find('}').map(|close| &inner[..close])) {
                let argument_start = offset + (inner.as_ptr() as usize - line.as_ptr() as usize);
                found.push((argument_start, inner));
            }
            from = start + command.len();
        }
        offset += line.len();
    }
    found
}

/// `text` with `path` (relative to the document's folder) declared, or why not.
/// `Ok(None)` when it is declared already.
pub fn declare(text: &str, language: Language, path: &str) -> Result<Option<String>, String> {
    match language {
        Language::Typst => declare_typst(text, path),
        Language::Latex => declare_latex(text, path),
        Language::Markdown => Err("Add the file to `bibliography:` in the front matter.".to_string()),
    }
}

fn declare_latex(text: &str, path: &str) -> Result<Option<String>, String> {
    let stem = path.strip_suffix(".bib").unwrap_or(path);
    let resources = find_command(text, "\\addbibresource");
    if resources.iter().any(|(_, argument)| argument.trim() == path) {
        return Ok(None);
    }
    if let Some((at, argument)) = resources.last() {
        // A line of its own after the last one, indented like it.
        let line_end = text[at + argument.len()..].find('\n').map_or(text.len(), |end| at + argument.len() + end);
        let line_start = text[..*at].rfind('\n').map_or(0, |start| start + 1);
        let indent: String = text[line_start..].chars().take_while(|ch| *ch == ' ' || *ch == '\t').collect();
        let newline = if text[..line_end].ends_with('\r') { "\r\n" } else { "\n" };
        let line_end = if newline == "\r\n" { line_end - 1 } else { line_end };
        return Ok(Some(format!("{}{newline}{indent}\\addbibresource{{{path}}}{}", &text[..line_end], &text[line_end..])));
    }
    let bibliographies = find_command(text, "\\bibliography");
    if let Some((at, argument)) = bibliographies.first() {
        let names: Vec<&str> = argument.split(',').map(str::trim).collect();
        if names.iter().any(|name| *name == stem || *name == path) {
            return Ok(None);
        }
        let end = at + argument.len();
        return Ok(Some(format!("{},{stem}{}", &text[..end], &text[end..])));
    }
    if text.contains("{biblatex}")
        && let Some(at) = text.find("\\begin{document}")
    {
        return Ok(Some(format!("{}\\addbibresource{{{path}}}\n{}", &text[..at], &text[at..])));
    }
    Err(format!("The document has no bibliography yet. Add \\addbibresource{{{path}}} with biblatex, or \\bibliography{{{stem}}} with a \\bibliographystyle, where it should be."))
}

fn declare_typst(text: &str, path: &str) -> Result<Option<String>, String> {
    let Some(start) = text.find("#bibliography(") else {
        return Err(format!("The document has no bibliography yet. Add #bibliography(\"{path}\") where it should be."));
    };
    let open = start + "#bibliography(".len();
    let rest = &text[open..];
    let quoted = format!("\"{path}\"");
    let argument_end = rest.find([',', ')']).unwrap_or(rest.len());
    let first = rest[..argument_end].trim_start();
    if first.starts_with('(') {
        // An array: `(("a.bib", "b.bib"), …)`.
        let close = rest.find(')').ok_or("The bibliography call is not closed.")?;
        let array = &rest[..close];
        if array.contains(&quoted) {
            return Ok(None);
        }
        let insert = open + close;
        let separator = if array.trim_end().ends_with(',') { " " } else { ", " };
        return Ok(Some(format!("{}{separator}{quoted}{}", &text[..insert], &text[insert..])));
    }
    let single = first.trim_end();
    if single == quoted {
        return Ok(None);
    }
    let single_start = open + (rest.len() - rest.trim_start().len());
    let single_end = single_start + single.len();
    Ok(Some(format!("{}({single}, {quoted}){}", &text[..single_start], &text[single_end..])))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn biblatex_gets_a_line_after_the_last_resource() {
        let text = "\\usepackage[style=apa]{biblatex}\n  \\addbibresource{refs.bib}\n% \\addbibresource{old.bib}\n\\begin{document}\n";
        let out = declare(text, Language::Latex, "references.bib").unwrap().unwrap();
        assert_eq!(out, "\\usepackage[style=apa]{biblatex}\n  \\addbibresource{refs.bib}\n  \\addbibresource{references.bib}\n% \\addbibresource{old.bib}\n\\begin{document}\n");
        assert_eq!(declare(&out, Language::Latex, "references.bib").unwrap(), None);
    }

    #[test]
    fn biblatex_without_a_resource_gets_one_before_the_document() {
        let text = "\\usepackage{biblatex}\n\\begin{document}\nx\n\\end{document}\n";
        assert_eq!(declare(text, Language::Latex, "references.bib").unwrap().unwrap(), "\\usepackage{biblatex}\n\\addbibresource{references.bib}\n\\begin{document}\nx\n\\end{document}\n");
    }

    #[test]
    fn bibtex_lists_grow_and_the_style_stays() {
        let text = "\\bibliographystyle{plainnat}\n\\bibliography{refs, extra}\n";
        assert_eq!(declare(text, Language::Latex, "references.bib").unwrap().unwrap(), "\\bibliographystyle{plainnat}\n\\bibliography{refs, extra,references}\n");
        assert_eq!(declare("\\bibliography{references}", Language::Latex, "references.bib").unwrap(), None);
    }

    #[test]
    fn a_document_without_a_bibliography_is_left_alone() {
        assert!(declare("\\begin{document}\\end{document}", Language::Latex, "references.bib").is_err());
        assert!(declare("= Title", Language::Typst, "references.bib").is_err());
    }

    #[test]
    fn typst_single_paths_become_arrays() {
        assert_eq!(declare("#bibliography(\"refs.bib\", style: \"apa\")", Language::Typst, "references.bib").unwrap().unwrap(), "#bibliography((\"refs.bib\", \"references.bib\"), style: \"apa\")");
        assert_eq!(declare("#bibliography((\"a.bib\", \"b.yml\"))", Language::Typst, "references.bib").unwrap().unwrap(), "#bibliography((\"a.bib\", \"b.yml\", \"references.bib\"))");
        assert_eq!(declare("#bibliography(\"references.bib\")", Language::Typst, "references.bib").unwrap(), None);
    }
}
