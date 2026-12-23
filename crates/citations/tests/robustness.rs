//! Every parser and editing path takes any text: cut anywhere, with
//! characters of any script and stray control characters put anywhere.

use citations::*;
use citations::project::{Backend, Language};

const BIB: &str = "@string{jn = \"J. Nö\"}\n% source: ABC 1f\n@article{müller2020,\n  author = {M{\\\"u}ller, Jürgen and {Ünal}, A. and von der Berg, Ç},\n  title = {<i>Über</i> {B}äume $x^2$},\n  year = 2020, journal = jn # { Bd.},\n  doi = {10.1/ä},\n}\n@book{k, editor = \"Ab, C\", title = \"T\" }\n@comment{x}\n";
const HAYA: &str = "müller2020:\n  type: article\n  title: Über\n  author: [\"Müller, J\", \"Ünal, A\"]\n  date: 2020-01\n  parent:\n    type: periodical\n    title: Nö\n";
const TEX: &str = "\\documentclass{article}\n\\usepackage[backend=biber]{biblatex}\n\\addbibresource{refs.bib}\n\\begin{document}\n\\cite[S.~3]{müller2020,k} \\parencite*{a}\\autocite[][]{b} \\ref{fig:ä} \\label{sec:ö}\n% \\cite{commented}\n\\verb|\\cite{x}| \\nocite{*}\n\\bibliography{a,b}\n\\end{document}\n";
const TYP: &str = "#set page(paper: \"a4\")\n= Kapitel <kap>\n@müller2020[S. 3] und #cite(<k>, supplement: [ä]) @kap\n#bibliography(\"refs.bib\")\n// @kommentar\n`@code`\n";
const MD: &str = "---\nbibliography: refs.bib\n---\n# Tïtel\n[@müller2020, S. 3; -@k] und @ä2020\n```\n@code\n```\n";
const AUX: &str = "\\relax\n\\citation{müller2020}\n\\bibcite{k}{1}\n\\newlabel{sec:ö}{{1}{1}}\n\\abx@aux@cite{0}{x}\n";
const BBL: &str = "\\begin{thebibliography}{1}\n\\bibitem[Mü20]{müller2020}\nJ.~Müller.\n\\entry{k}{book}{}\n\\field{labelalpha}{Ü20}\n\\endentry\n";

#[test]
fn citation_parsers_take_any_text() {
    let mut fails = 0;
    fails += check("bib", &variants(BIB), |s| {
        let bib = bib::parse(s);
        for e in &bib.entries {
            let parts = keygen::Parts::of(e, s);
            keygen::make("[auth][year][shorttitle]", &parts, |_| false);
            for b in [Backend::Bibtex, Backend::Biber, Backend::Typst] { dialect::write(e, s, "neu", b); }
            for f in &e.fields { let _ = s.get(f.value_range.clone()); }
        }
        managed::source_marks(s); let _: Vec<_> = managed::source_ids(s).collect(); managed::hash(s);
        addition::is_managed(s); addition::append(s, "@misc{x}");
        let mut known = addition::Known::default(); known.add_text(s);
        for b in [Backend::Bibtex, Backend::Biber, Backend::Typst] { let _ = addition::add(&known, b, s, None, "[auth][year]"); let _ = addition::add(&known, b, s, Some("x"), "[auth][year]"); }
        text::split_names(s); text::authors(s); text::full_authors(s); text::clean(s); text::fold(s); text::has_tex_accent(s);
        for n in text::split_names(s) { text::last_name(n); text::full_name(n); }
        for o in 0..=s.len() + 1 { text::line_col(s, o); }
        keygen::Parts::from_fields(s, s, s);
        fuzzy::score(s, BIB); fuzzy::score("mü", s);
    });
    fails += check("haya", &variants(HAYA), |s| { hayagriva::parse(s); });
    fails += check("tex", &variants(TEX), |s| {
        tex::scan(s);
        for l in [Language::Latex, Language::Typst, Language::Markdown] { let _ = declare::declare(s, l, "neu.bib"); }
    });
    fails += check("typst", &variants(TYP), |s| { typst::scan(s); let _ = declare::declare(s, Language::Typst, "neu.bib"); });
    fails += check("md", &variants(MD), |s| { markdown::scan(s); let _ = declare::declare(s, Language::Markdown, "neu.bib"); });
    fails += check("aux", &variants(AUX), |s| { aux::parse(s); });
    fails += check("bbl", &variants(BBL), |s| { index::bbl_letters(s); });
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
