//! The projects the user knows and the templates new ones start from. Both live in
//! the config folder of the user, next to the settings.

use std::{
    fs, io,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};

use crate::picker::fuzzy_score;

/// Neither copied into a template nor out of one.
const SKIPPED: [&str; 6] = [".build", ".git", "node_modules", ".editor", ".DS_Store", TEMPLATE_FILE];
const TEMPLATE_FILE: &str = "template.toml";
/// Files larger than this are data, not part of a template, and stay behind.
const MAX_TEMPLATE_FILE: u64 = 50 * 1024 * 1024;
/// Every new project gets a copy, so a template stays small.
const MAX_TEMPLATE: u64 = 200 * 1024 * 1024;
/// Deep enough for chapters in folders, short of walking a whole disk.
const LANGUAGE_DEPTH: usize = 3;

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum TemplateLanguage {
    Latex,
    Typst,
    #[default]
    Other,
}

impl TemplateLanguage {
    pub fn label(self) -> &'static str {
        match self {
            Self::Latex => "LaTeX",
            Self::Typst => "Typst",
            Self::Other => "Other",
        }
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub struct ProjectEntry {
    pub path: PathBuf,
    pub title: String,
    /// Seconds since the Unix epoch.
    pub last_opened: u64,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(default)]
pub struct Registry {
    /// Where the last new project went, for the next one.
    pub default_location: Option<PathBuf>,
    /// The most recently opened first.
    pub projects: Vec<ProjectEntry>,
}

impl Registry {
    /// A missing or broken file means no projects, so that the hub always opens.
    pub fn load(path: &Path) -> Self {
        fs::read_to_string(path).ok().and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let text = serde_json::to_string_pretty(self).map_err(io::Error::other)?;
        crate::atomic::write(path, text.as_bytes())
    }

    /// Puts a project first, and adds it with its folder name when it is new.
    pub fn touch(&mut self, path: &Path, now: u64) {
        let entry = match self.projects.iter().position(|entry| entry.path == path) {
            Some(index) => {
                let mut entry = self.projects.remove(index);
                entry.last_opened = now;
                entry
            }
            None => ProjectEntry { path: path.to_path_buf(), title: folder_name(path), last_opened: now },
        };
        self.projects.insert(0, entry);
    }

    pub fn rename(&mut self, path: &Path, title: &str) {
        let title = title.trim();
        if let Some(entry) = self.projects.iter_mut().find(|entry| entry.path == path)
            && !title.is_empty()
        {
            entry.title = title.to_string();
        }
    }

    pub fn remove(&mut self, path: &Path) {
        self.projects.retain(|entry| entry.path != path);
    }

    pub fn location(&self) -> PathBuf {
        self.default_location.clone().unwrap_or_else(|| home().join("Documents").join("EditorProjects"))
    }

    /// The indices of the projects that match, best first. An empty query keeps
    /// the order of last use.
    pub fn filter(&self, query: &str) -> Vec<usize> {
        if query.trim().is_empty() {
            return (0..self.projects.len()).collect();
        }
        let mut scored: Vec<(i64, usize)> = self
            .projects
            .iter()
            .enumerate()
            .filter_map(|(index, entry)| {
                let title = fuzzy_score(query, &entry.title);
                let path = fuzzy_score(query, &entry.path.to_string_lossy());
                // The title is what people remember, so it counts more.
                title.map(|score| score + 1000).max(path).map(|score| (score, index))
            })
            .collect();
        scored.sort_by(|left, right| right.0.cmp(&left.0).then(left.1.cmp(&right.1)));
        scored.into_iter().map(|(_, index)| index).collect()
    }
}

pub fn registry_path() -> Option<PathBuf> {
    Some(crate::settings::config_dir()?.join("projects.json"))
}

pub fn library_path() -> Option<PathBuf> {
    Some(crate::settings::config_dir()?.join("templates"))
}

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_secs())
}

fn home() -> PathBuf {
    crate::platform::home().unwrap_or_else(|| PathBuf::from("/"))
}

fn folder_name(path: &Path) -> String {
    path.file_name().map_or_else(|| path.display().to_string(), |name| name.to_string_lossy().into_owned())
}

/// The path with the home folder as `~`.
/// The project that a file opened from Finder or the terminal belongs to: the
/// open project if it holds the file, else the nearest folder above it with
/// `.editor.toml` or `.git` below the home folder, else the file's own folder.
pub fn project_root_for(file: &Path, current: Option<&Path>, home: &Path) -> PathBuf {
    let folder = file.parent().unwrap_or(file);
    if let Some(current) = current.filter(|current| file.starts_with(current)) {
        return current.to_path_buf();
    }
    folder
        .ancestors()
        .take_while(|ancestor| ancestor.starts_with(home) && *ancestor != home)
        .find(|ancestor| ancestor.join(".editor.toml").exists() || ancestor.join(".git").exists())
        .unwrap_or(folder)
        .to_path_buf()
}

pub fn tilde(path: &Path) -> String {
    // Windows knows no `~`: there the whole path, as Explorer shows it.
    if cfg!(windows) {
        return path.display().to_string();
    }
    match path.strip_prefix(home()) {
        Ok(rest) if rest.as_os_str().is_empty() => "~".to_string(),
        Ok(rest) => format!("~/{}", rest.display()),
        Err(_) => path.display().to_string(),
    }
}

/// How long ago, in the largest unit that fits.
pub fn ago(now: u64, then: u64) -> String {
    let seconds = now.saturating_sub(then);
    let (count, unit) = match seconds {
        0..60 => return "Just now".to_string(),
        60..3600 => (seconds / 60, "minute"),
        3600..86_400 => (seconds / 3600, "hour"),
        86_400..2_592_000 => (seconds / 86_400, "day"),
        2_592_000..31_536_000 => (seconds / 2_592_000, "month"),
        _ => (seconds / 31_536_000, "year"),
    };
    format!("{count} {unit}{} ago", if count == 1 { "" } else { "s" })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TemplateSource {
    /// Ships with the editor and cannot be removed.
    Builtin(&'static [(&'static str, &'static str)]),
    Folder(PathBuf),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Template {
    pub name: String,
    pub language: TemplateLanguage,
    pub description: String,
    pub source: TemplateSource,
}

#[derive(Deserialize, Serialize)]
struct TemplateFile {
    name: String,
    #[serde(default)]
    language: TemplateLanguage,
    #[serde(default)]
    description: String,
}

const EMPTY_LATEX: &str = "\\documentclass{article}

\\title{Title}
\\author{Author}

\\begin{document}
\\maketitle

\\section{Introduction}

\\end{document}
";

const EMPTY_TYPST: &str = "#set page(paper: \"a4\")
#set heading(numbering: \"1.\")

#align(center, text(17pt)[*Title*])

= Introduction
";

/// Beamer 16:9 with nothing beyond what BasicTeX holds: the figure is drawn
/// with TikZ, which comes with Beamer's own pgf.
const SLIDES_LATEX: &str = r"\documentclass[aspectratio=169]{beamer}
\usepackage{tikz}
\usetheme{default}
\setbeamertemplate{navigation symbols}{}
\setbeamertemplate{footline}[frame number]

\title{Title of the Talk}
\author{Your Name}
\date{\today}

\begin{document}

\begin{frame}
  \titlepage
\end{frame}

\begin{frame}{Outline}
  \tableofcontents
\end{frame}

\section{Introduction}

\begin{frame}{First Slide}
  \begin{itemize}[<+->]
    \item Each point appears on its own step.
    \item Present with the play button above the PDF.
  \end{itemize}
  \note{Speaker notes go here. Only the presenter view shows them.}
\end{frame}

\begin{frame}{Two Columns}
  \begin{columns}[T]
    \begin{column}{0.48\textwidth}
      \begin{block}{Text}
        Words on the left, a figure on the right.
      \end{block}
      \alert{Overfull slides are marked in the editor.}
    \end{column}
    \begin{column}{0.48\textwidth}
      \centering
      \begin{tikzpicture}
        \foreach \x/\h in {0/1.2, 1/2.4, 2/1.8, 3/3.0}
          \fill[blue!60] (\x * 0.8, 0) rectangle ++(0.6, \h);
        \draw (0, 0) -- (3.2, 0);
      \end{tikzpicture}
    \end{column}
  \end{columns}
\end{frame}

\end{document}
";

/// A course: slides and the script from one source. Text outside the frames
/// is the script only, File > Script (PDF) builds it as an article.
const LECTURE_LATEX: &str = r"\documentclass[ignorenonframetext,aspectratio=169]{beamer}
\setbeamertemplate{navigation symbols}{}
\setbeamertemplate{footline}[frame number]

\title{Title of the Course}
\author{Your Name}
\date{\today}

\begin{document}

\begin{frame}
  \titlepage
\end{frame}

\input{lectures/01}
\input{lectures/02}

\end{document}
";

const LECTURE_LATEX_01: &str = r"\section{First Lecture}

Text outside a frame is the script: the slides leave it out, File > Script
(PDF) prints it with each slide in place.

\begin{frame}{First Slide}
  \begin{itemize}[<+->]
    \item Each point appears on its own step.
    \item The script shows the frame once, with every step.
  \end{itemize}
  \note{Speaker notes: only the presenter view shows them.}
\end{frame}

\mode<article>{Only the script shows this, even inside a paragraph.}
";

const LECTURE_LATEX_02: &str = r"\section{Second Lecture}

One file per lecture keeps a semester easy to move around.

\begin{frame}{Second Slide}
  Words on the slide.
\end{frame}
";

/// The Typst course: `lecture.typ` reads `--input mode=script`, so one
/// source gives slides and, through File > Script (PDF), an A4 script.
const LECTURE_TYPST: &str = r#"#import "lecture.typ": *
#show: lecture

#slide[
  #align(center + horizon)[
    #text(size: 40pt, weight: "bold")[Title of the Course] \
    Your Name \
    #datetime.today().display()
  ]
]

#include "lectures/01.typ"
#include "lectures/02.typ"
"#;

const LECTURE_TYPST_STYLE: &str = r#"// Slides by default, the script with `--input mode=script`.
#let script = sys.inputs.at("mode", default: "slides") == "script"

// The page and type of the whole course: `#show: lecture` in main.typ.
#let lecture(body) = {
  set page(paper: "presentation-16-9", margin: (x: 2cm, y: 1.5cm), numbering: "1", number-align: right)
  set page(paper: "a4", margin: 2.5cm) if script
  set text(size: if script { 11pt } else { 22pt })
  body
}

// One slide: a page of its own, in the script a framed box in the text.
#let slide(title: none, body) = if script {
  block(width: 100%, inset: 1em, stroke: 0.5pt + gray, radius: 4pt, breakable: false, {
    if title != none { text(weight: "bold", title); v(0.3em) }
    body
  })
} else {
  pagebreak(weak: true)
  if title != none {
    text(size: 30pt, weight: "bold", title)
    v(0.6em)
  }
  body
}

// Text for the script only.
#let prose(body) = if script { body }

// Speaker notes: the presenter view shows them, the script prints them small.
#let note(body) = if script { text(size: 9pt, fill: gray.darken(30%), body) }
"#;

const LECTURE_TYPST_01: &str = r#"#import "../lecture.typ": *

#prose[
  = First Lecture
  Text in `#prose` is the script: the slides leave it out, File > Script
  (PDF) prints it with each slide in place.
]

#slide(title: [First Slide])[
  - Write a slide with `#slide(title: [...])[...]`.
  - Present with the play button above the PDF.
  #note[Speaker notes go here.]
]
"#;

const LECTURE_TYPST_02: &str = r#"#import "../lecture.typ": *

#prose[
  = Second Lecture
  One file per lecture keeps a semester easy to move around.
]

#slide(title: [Second Slide])[
  Words on the slide.
]
"#;

/// Plain Typst, with no package from the internet, so that it works offline
/// the first time.
const SLIDES_TYPST: &str = r#"#set page(paper: "presentation-16-9", margin: (x: 2cm, y: 1.5cm), numbering: "1", number-align: right)
#set text(size: 22pt)

// One slide: a title and its content on a page of its own.
#let slide(title: none, body) = {
  pagebreak(weak: true)
  if title != none {
    text(size: 30pt, weight: "bold", title)
    v(0.6em)
  }
  body
}

// Speaker notes: the presenter view shows them, the slides never do.
#let note(body) = none

#slide[
  #align(center + horizon)[
    #text(size: 40pt, weight: "bold")[Title of the Talk] \
    Your Name \
    #datetime.today().display()
  ]
]

#slide(title: [First Slide])[
  - Write a slide with `#slide(title: [...])[...]`.
  - Present with the play button above the PDF.
  #note[Speaker notes go here.]
]

#slide(title: [Two Columns])[
  #grid(columns: (1fr, 1fr), gutter: 1cm,
    [Words on the left, a figure on the right.],
    align(center, rect(width: 80%, height: 4cm, fill: blue.lighten(60%))),
  )
]
"#;

/// A Slidev deck: the headmatter sets theme and title, each `---` starts a
/// slide (with its own frontmatter right after it), and a comment at the end
/// of a slide holds its notes.
const SLIDES_SLIDEV: &str = "---
theme: default
colorSchema: auto
title: Title of the Talk
---

# Title of the Talk

Your Name

<!--
Speaker notes: a comment at the end of a slide. Only the presenter view shows it.
-->

---

# Second Slide

A line of three dashes starts a new slide.

<v-clicks>

- Each point comes with a click
- Words, **bold**, *italic* and `code` work as everywhere in Markdown

</v-clicks>

---
layout: center
---

# Thank You
";

/// Slidev comes from npm into the deck's folder: the editor offers to install it.
const SLIDEV_PACKAGE: &str = r#"{
  "name": "slides",
  "private": true,
  "type": "module",
  "scripts": {
    "dev": "slidev",
    "export": "slidev export"
  },
  "dependencies": {
    "@slidev/cli": "^53.2.1",
    "@slidev/theme-default": "latest"
  },
  "devDependencies": {
    "playwright-chromium": "^1.49.0"
  }
}
"#;

const WELCOME_LATEX: &str = "\\documentclass{article}
\\usepackage{amsmath}

\\title{Welcome}
\\author{You}

\\begin{document}
\\maketitle

\\section{How this works}

You write on the left, and the PDF on the right shows the result.
Change this sentence, and the PDF follows after a moment.

\\section{Text from Claude}

Ask Claude for LaTeX, copy what it writes and paste it here.

\\section{A formula}

Formulas go between dollar signs, like $a^2 + b^2 = c^2$, or on a line of their own:
\\begin{equation}
  e^{i\\pi} + 1 = 0
\\end{equation}

\\section{When something goes wrong}

A card above the PDF says what broke and on which line, in plain words.
The last good PDF stays visible below it.

\\end{document}
";

const WELCOME_TYPST: &str = "#set page(paper: \"a4\")
#set heading(numbering: \"1.\")

#align(center, text(17pt)[*Welcome*])

= How this works

You write on the left, and the PDF on the right shows the result.
Change this sentence, and the PDF follows after a moment.

= Text from Claude

Ask Claude for Typst, copy what it writes and paste it here.

= A formula

Formulas go between dollar signs, like $a^2 + b^2 = c^2$, or on a line of their own:
$ e^(i pi) + 1 = 0 $

= When something goes wrong

A card above the PDF says what broke and on which line, in plain words.
The last good PDF stays visible below it.
";

/// The example the setup opens, which explains the editor in its own text.
pub fn welcome_template(language: TemplateLanguage) -> Template {
    let files: &'static [(&'static str, &'static str)] = match language {
        TemplateLanguage::Typst => &[("main.typ", WELCOME_TYPST)],
        _ => &[("main.tex", WELCOME_LATEX)],
    };
    Template {
        name: "Welcome".to_string(),
        language: if language == TemplateLanguage::Typst { TemplateLanguage::Typst } else { TemplateLanguage::Latex },
        description: "A short document that explains the editor.".to_string(),
        source: TemplateSource::Builtin(files),
    }
}

/// The PDF a build left last in the project's `.build` folder, and when.
pub fn newest_pdf(project: &Path) -> Option<(PathBuf, std::time::SystemTime)> {
    fs::read_dir(project.join(".build"))
        .ok()?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "pdf"))
        .filter_map(|path| Some((fs::metadata(&path).ok()?.modified().ok()?, path)))
        .max()
        .map(|(modified, path)| (path, modified))
}

fn builtins() -> Vec<Template> {
    let template = |name: &str, language, description: &str, files| Template {
        name: name.to_string(),
        language,
        description: description.to_string(),
        source: TemplateSource::Builtin(files),
    };
    vec![
        template("Empty LaTeX", TemplateLanguage::Latex, "A main.tex with an article to start from.", &[("main.tex", EMPTY_LATEX)]),
        template("Empty Typst", TemplateLanguage::Typst, "A main.typ with a title and a heading.", &[("main.typ", EMPTY_TYPST)]),
        template("LaTeX slides", TemplateLanguage::Latex, "A Beamer deck in 16:9 with steps, columns and notes.", &[("main.tex", SLIDES_LATEX)]),
        template("Typst slides", TemplateLanguage::Typst, "A deck in 16:9 in plain Typst, no packages needed.", &[("main.typ", SLIDES_TYPST)]),
        template(
            "Lecture (LaTeX)",
            TemplateLanguage::Latex,
            "Beamer slides and the script from one source, one file per lecture. File > Script (PDF) builds the script.",
            &[("main.tex", LECTURE_LATEX), ("lectures/01.tex", LECTURE_LATEX_01), ("lectures/02.tex", LECTURE_LATEX_02)],
        ),
        template(
            "Lecture (Typst)",
            TemplateLanguage::Typst,
            "Slides and an A4 script from one source in plain Typst, one file per lecture.",
            &[("main.typ", LECTURE_TYPST), ("lecture.typ", LECTURE_TYPST_STYLE), ("lectures/01.typ", LECTURE_TYPST_01), ("lectures/02.typ", LECTURE_TYPST_02)],
        ),
        template(
            "Markdown slides",
            TemplateLanguage::Other,
            "A Slidev deck written in Markdown. Needs Node.js; the editor offers to install Slidev on the first build.",
            &[("slides.md", SLIDES_SLIDEV), ("package.json", SLIDEV_PACKAGE), (".gitignore", "node_modules/\n")],
        ),
        template("Empty project", TemplateLanguage::Other, "No files at all.", &[]),
    ]
}

/// The built-in templates, then those of the user by name.
pub fn load_templates(library: Option<&Path>) -> Vec<Template> {
    let mut own: Vec<Template> = library
        .and_then(|library| fs::read_dir(library).ok())
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .map(|dir| {
            let file = fs::read_to_string(dir.join(TEMPLATE_FILE)).ok().and_then(|text| toml::from_str::<TemplateFile>(&text).ok());
            match file {
                Some(file) => Template { name: file.name, language: file.language, description: file.description, source: TemplateSource::Folder(dir) },
                // A folder dropped into the library by hand still counts.
                None => Template {
                    name: folder_name(&dir),
                    language: detect_language(&dir),
                    description: String::new(),
                    source: TemplateSource::Folder(dir),
                },
            }
        })
        .collect();
    own.sort_by_key(|template| template.name.to_lowercase());
    let mut templates = builtins();
    templates.extend(own);
    templates
}

/// Copies a project into the library and returns the new template folder.
pub fn save_template(from: &Path, library: &Path, name: &str, description: &str) -> io::Result<PathBuf> {
    let name = name.trim();
    if name.is_empty() {
        return Err(io::Error::other("The template needs a name."));
    }
    let base = slug(name);
    let mut dir = library.join(&base);
    let mut number = 2;
    while dir.exists() {
        dir = library.join(format!("{base}-{number}"));
        number += 1;
    }
    let plan = plan_copy(from, &dir)?;
    let bytes: u64 = plan.iter().filter_map(|step| step.bytes).sum();
    if bytes > MAX_TEMPLATE {
        let (size, limit) = (crate::storage::human(bytes), crate::storage::human(MAX_TEMPLATE));
        return Err(io::Error::other(format!("The project holds {size} without its build output, more than the {limit} a template may hold.")));
    }
    let file = TemplateFile { name: name.to_string(), language: detect_language(from), description: description.trim().to_string() };
    // Half a template would show up in the library as if it were whole.
    if let Err(error) = copy_planned(&plan, &dir).and_then(|()| write_template_file(&dir, &file)) {
        fs::remove_dir_all(&dir).ok();
        return Err(error);
    }
    Ok(dir)
}

pub fn rename_template(dir: &Path, name: &str) -> io::Result<()> {
    let name = name.trim();
    if name.is_empty() {
        return Err(io::Error::other("The template needs a name."));
    }
    let mut file = fs::read_to_string(dir.join(TEMPLATE_FILE))
        .ok()
        .and_then(|text| toml::from_str::<TemplateFile>(&text).ok())
        .unwrap_or_else(|| TemplateFile { name: String::new(), language: detect_language(dir), description: String::new() });
    file.name = name.to_string();
    write_template_file(dir, &file)
}

fn write_template_file(dir: &Path, file: &TemplateFile) -> io::Result<()> {
    let text = toml::to_string(file).map_err(io::Error::other)?;
    crate::atomic::write(&dir.join(TEMPLATE_FILE), text.as_bytes())
}

/// A folder name from a template name, without characters file systems dislike.
fn slug(name: &str) -> String {
    let slug: String = name
        .chars()
        .map(|ch| if ch.is_alphanumeric() || ch == '-' || ch == '_' { ch } else { '-' })
        .collect();
    let slug = slug.trim_matches('-').to_string();
    if slug.is_empty() { "template".to_string() } else { slug }
}

/// Copies a folder, leaving out build output, git history, installed
/// packages, template metadata and files too large for a template.
pub fn copy_tree(from: &Path, to: &Path) -> io::Result<()> {
    copy_planned(&plan_copy(from, to)?, to)
}

/// One step of a copy: a folder to make, or a file with its size.
struct CopyStep {
    source: PathBuf,
    target: PathBuf,
    bytes: Option<u64>,
}

/// What a copy of `from` to `to` takes along, parents before what is in them.
fn plan_copy(from: &Path, to: &Path) -> io::Result<Vec<CopyStep>> {
    fn walk(from: &Path, to: &Path, root: &Path, plan: &mut Vec<CopyStep>) -> io::Result<()> {
        for entry in fs::read_dir(from)? {
            let entry = entry?;
            let name = entry.file_name();
            if SKIPPED.iter().any(|skipped| name == *skipped) {
                continue;
            }
            let source = entry.path();
            let target = to.join(&name);
            // A template inside its own project must not copy itself forever.
            if root.starts_with(&source) {
                continue;
            }
            if entry.file_type()?.is_dir() {
                plan.push(CopyStep { source: source.clone(), target: target.clone(), bytes: None });
                walk(&source, &target, root, plan)?;
            } else {
                let bytes = match fs::metadata(&source) {
                    Ok(metadata) => metadata.len(),
                    // A link to nowhere has nothing to copy.
                    Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                    Err(error) => return Err(error),
                };
                if bytes <= MAX_TEMPLATE_FILE {
                    plan.push(CopyStep { source, target, bytes: Some(bytes) });
                }
            }
        }
        Ok(())
    }
    let mut plan = Vec::new();
    walk(from, to, to, &mut plan)?;
    Ok(plan)
}

fn copy_planned(plan: &[CopyStep], to: &Path) -> io::Result<()> {
    fs::create_dir_all(to)?;
    for step in plan {
        if step.bytes.is_some() {
            fs::copy(&step.source, &step.target)?;
        } else {
            fs::create_dir_all(&step.target)?;
        }
    }
    Ok(())
}

/// Typst wins with a `main.typ`, LaTeX with a `main.tex`, otherwise any source counts.
pub fn detect_language(dir: &Path) -> TemplateLanguage {
    if dir.join("main.typ").is_file() {
        return TemplateLanguage::Typst;
    }
    if dir.join("main.tex").is_file() {
        return TemplateLanguage::Latex;
    }
    let (mut tex, mut typ) = (false, false);
    scan_sources(dir, LANGUAGE_DEPTH, &mut tex, &mut typ);
    match (tex, typ) {
        (true, _) => TemplateLanguage::Latex,
        (false, true) => TemplateLanguage::Typst,
        (false, false) => TemplateLanguage::Other,
    }
}

fn scan_sources(dir: &Path, depth: usize, tex: &mut bool, typ: &mut bool) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if SKIPPED.iter().any(|skipped| entry.file_name() == *skipped) {
            continue;
        }
        if path.is_dir() {
            if depth > 0 {
                scan_sources(&path, depth - 1, tex, typ);
            }
            continue;
        }
        match path.extension().and_then(|extension| extension.to_str()) {
            Some("tex") => *tex = true,
            Some("typ") => *typ = true,
            _ => {}
        }
        if *tex {
            return;
        }
    }
}

/// Keeps build output out of git, without touching other lines.
pub fn ensure_gitignore(dir: &Path) -> io::Result<()> {
    let path = dir.join(".gitignore");
    // As bytes: a file in another encoding keeps every line it has, and one
    // that cannot be read is never replaced by a one-line one.
    let mut bytes = match fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => Vec::new(),
        Err(error) => return Err(error),
    };
    if String::from_utf8_lossy(&bytes).lines().any(|line| matches!(line.trim(), ".build" | ".build/" | "/.build" | "/.build/")) {
        return Ok(());
    }
    if !bytes.is_empty() && !bytes.ends_with(b"\n") {
        bytes.push(b'\n');
    }
    bytes.extend_from_slice(b".build/\n");
    crate::atomic::write(&path, &bytes)
}

/// The folder a new project goes to, or why it cannot.
pub fn new_project_dir(location: &Path, name: &str) -> Result<PathBuf, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("The project needs a name.".to_string());
    }
    if name.contains(['/', '\\']) || name == "." || name == ".." {
        return Err("A project name cannot contain a slash.".to_string());
    }
    let dir = location.join(name);
    let occupied = fs::read_dir(&dir).is_ok_and(|mut entries| entries.next().is_some());
    if occupied || dir.is_file() {
        return Err(format!("{} already exists.", tilde(&dir)));
    }
    Ok(dir)
}

pub fn create_project(template: &Template, dir: &Path) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    match &template.source {
        TemplateSource::Builtin(files) => {
            for (name, text) in *files {
                let file = dir.join(name);
                if let Some(folder) = file.parent() {
                    fs::create_dir_all(folder)?;
                }
                fs::write(file, text)?;
            }
        }
        TemplateSource::Folder(from) => copy_tree(from, dir)?,
    }
    ensure_gitignore(dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lecture_templates_are_decks_with_a_script() {
        for name in ["Lecture (LaTeX)", "Lecture (Typst)"] {
            let template = builtins().into_iter().find(|template| template.name == name).unwrap();
            let dir = tempfile::tempdir().unwrap();
            create_project(&template, dir.path()).unwrap();
            let main = ["main.tex", "main.typ"].iter().map(|file| dir.path().join(file)).find(|file| file.is_file()).unwrap();
            let text = fs::read_to_string(&main).unwrap();
            assert!(build::is_deck(&main, &text), "{name}");
            assert!(dir.path().join("lectures/02").with_extension(main.extension().unwrap()).is_file());
            if main.extension().unwrap() == "typ" {
                assert!(build::typst_reads_input(&main, &text, "mode"));
            }
        }
    }

    /// Needs Typst: cargo test -p app lecture_typst -- --ignored
    #[test]
    #[ignore]
    fn the_lecture_typst_template_builds_slides_and_an_a4_script() {
        let template = builtins().into_iter().find(|template| template.name == "Lecture (Typst)").unwrap();
        let dir = tempfile::tempdir().unwrap();
        create_project(&template, dir.path()).unwrap();
        let typst = |extra: &[&str], out: &str| {
            let status = std::process::Command::new("typst").current_dir(dir.path()).args(["compile", "--root", "."]).args(extra).args(["main.typ", out]).status().unwrap();
            assert!(status.success());
        };
        typst(&[], "slides.pdf");
        typst(&["--input", "mode=script"], "script.pdf");
        let info = |pdf: &str| {
            let output = std::process::Command::new("pdfinfo").arg(dir.path().join(pdf)).output().unwrap();
            String::from_utf8_lossy(&output.stdout).into_owned()
        };
        let text = |pdf: &str| {
            let output = std::process::Command::new("pdftotext").arg(dir.path().join(pdf)).arg("-").output().unwrap();
            String::from_utf8_lossy(&output.stdout).into_owned()
        };
        assert!(info("script.pdf").contains("(A4)"), "{}", info("script.pdf"));
        assert!(!info("slides.pdf").contains("(A4)"));
        assert!(text("script.pdf").contains("First Lecture") && !text("slides.pdf").contains("First Lecture"));
        assert!(text("script.pdf").contains("Speaker notes") && !text("slides.pdf").contains("Speaker notes"));
    }

    #[test]
    fn an_opened_file_finds_its_project() {
        let home = tempfile::tempdir().unwrap();
        let project = home.path().join("thesis");
        fs::create_dir_all(project.join(".git")).unwrap();
        fs::create_dir_all(project.join("chapters")).unwrap();
        let chapter = project.join("chapters/intro.tex");
        assert_eq!(project_root_for(&chapter, None, home.path()), project);
        // The open project wins when it holds the file.
        let open = project.join("chapters");
        assert_eq!(project_root_for(&chapter, Some(&open), home.path()), open);
        // A loose file is its own folder's project; the home folder never is a project.
        fs::create_dir_all(home.path().join(".git")).unwrap();
        let loose = home.path().join("notes/todo.md");
        assert_eq!(project_root_for(&loose, None, home.path()), home.path().join("notes"));
    }

    fn entry(path: &str, title: &str, last_opened: u64) -> ProjectEntry {
        ProjectEntry { path: PathBuf::from(path), title: title.to_string(), last_opened }
    }

    #[test]
    fn a_missing_or_broken_registry_is_empty() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("projects.json");
        assert_eq!(Registry::load(&path), Registry::default());
        fs::write(&path, "{ not json").unwrap();
        assert_eq!(Registry::load(&path), Registry::default());
    }

    #[test]
    fn the_registry_survives_a_restart() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("nested").join("projects.json");
        let registry = Registry { default_location: Some("/tmp/projects".into()), projects: vec![entry("/a", "A", 3)] };
        registry.save(&path).unwrap();
        assert_eq!(Registry::load(&path), registry);
    }

    #[test]
    fn touching_moves_a_project_first_without_doubling_it() {
        let mut registry = Registry::default();
        registry.touch(Path::new("/work/thesis"), 1);
        registry.touch(Path::new("/work/paper"), 2);
        registry.touch(Path::new("/work/thesis"), 3);
        assert_eq!(registry.projects, [entry("/work/thesis", "thesis", 3), entry("/work/paper", "paper", 2)]);
    }

    #[test]
    fn renaming_and_removing_change_only_the_list() {
        let mut registry = Registry { default_location: None, projects: vec![entry("/a", "a", 1), entry("/b", "b", 1)] };
        registry.rename(Path::new("/a"), "  Dissertation ");
        registry.rename(Path::new("/b"), "   ");
        registry.remove(Path::new("/b"));
        assert_eq!(registry.projects, [entry("/a", "Dissertation", 1)]);
    }

    #[test]
    fn the_filter_prefers_titles_and_keeps_order_without_a_query() {
        let registry = Registry {
            default_location: None,
            projects: vec![entry("/kit/dissertation", "Thesis", 3), entry("/notes/math", "Math notes", 2), entry("/x/y", "Other", 1)],
        };
        assert_eq!(registry.filter(""), [0, 1, 2]);
        assert_eq!(registry.filter("math"), [1]);
        assert_eq!(registry.filter("kit"), [0]);
        assert!(registry.filter("zzz").is_empty());
    }

    #[test]
    fn copies_leave_out_build_output_git_and_template_metadata() {
        let directory = tempfile::tempdir().unwrap();
        let from = directory.path().join("from");
        for dir in ["chapters", ".build", ".git"] {
            fs::create_dir_all(from.join(dir)).unwrap();
        }
        fs::write(from.join("main.tex"), "x").unwrap();
        fs::write(from.join("chapters").join("one.tex"), "y").unwrap();
        fs::write(from.join(".build").join("main.pdf"), "z").unwrap();
        fs::write(from.join(TEMPLATE_FILE), "name = \"t\"").unwrap();
        let to = directory.path().join("to");
        copy_tree(&from, &to).unwrap();
        assert!(to.join("main.tex").is_file());
        assert!(to.join("chapters").join("one.tex").is_file());
        assert!(!to.join(".build").exists());
        assert!(!to.join(".git").exists());
        assert!(!to.join(TEMPLATE_FILE).exists());
    }

    #[test]
    fn templates_leave_out_packages_and_large_files_and_refuse_large_projects() {
        let directory = tempfile::tempdir().unwrap();
        let project = directory.path().join("project");
        for dir in ["node_modules/x", ".editor", "data"] {
            fs::create_dir_all(project.join(dir)).unwrap();
        }
        fs::write(project.join("main.typ"), "= Hi").unwrap();
        fs::write(project.join("node_modules/x/index.js"), "x").unwrap();
        fs::write(project.join(".editor/state"), "x").unwrap();
        fs::write(project.join(".DS_Store"), "x").unwrap();
        // Sparse, so the test writes nothing.
        fs::File::create(project.join("data/video.mov")).unwrap().set_len(MAX_TEMPLATE_FILE + 1).unwrap();
        let library = directory.path().join("library");
        let saved = save_template(&project, &library, "Small", "").unwrap();
        assert!(saved.join("main.typ").is_file());
        assert!(saved.join("data").is_dir());
        for left_out in ["node_modules", ".editor", ".DS_Store", "data/video.mov"] {
            assert!(!saved.join(left_out).exists(), "{left_out}");
        }

        for part in 0..5 {
            fs::File::create(project.join(format!("data/part-{part}"))).unwrap().set_len(MAX_TEMPLATE_FILE).unwrap();
        }
        let error = save_template(&project, &library, "Large", "").unwrap_err();
        assert!(error.to_string().contains("200.0 MB a template may hold"), "{error}");
        assert!(!library.join("Large").exists());
    }

    #[test]
    #[cfg(unix)]
    fn a_failed_template_copy_leaves_no_half_template() {
        let directory = tempfile::tempdir().unwrap();
        let project = directory.path().join("project");
        fs::create_dir_all(&project).unwrap();
        fs::write(project.join("main.tex"), "x").unwrap();
        std::os::unix::fs::symlink(directory.path().join("missing"), project.join("nowhere")).unwrap();
        let library = directory.path().join("library");
        assert!(save_template(&project, &library, "Linked", "").unwrap().join("main.tex").is_file());

        // A file nobody may read fails once the copy has begun.
        use std::os::unix::fs::PermissionsExt;
        fs::write(project.join("secret.tex"), "x").unwrap();
        fs::set_permissions(project.join("secret.tex"), fs::Permissions::from_mode(0o000)).unwrap();
        assert!(save_template(&project, &library, "Broken", "").is_err());
        assert!(!library.join("Broken").exists());
    }

    #[test]
    fn the_language_comes_from_the_main_file_or_any_source() {
        let directory = tempfile::tempdir().unwrap();
        let dir = |name: &str, files: &[&str]| {
            let dir = directory.path().join(name);
            for file in files {
                let path = dir.join(file);
                fs::create_dir_all(path.parent().unwrap()).unwrap();
                fs::write(path, "").unwrap();
            }
            fs::create_dir_all(&dir).unwrap();
            dir
        };
        assert_eq!(detect_language(&dir("latex", &["chapters/intro.tex"])), TemplateLanguage::Latex);
        assert_eq!(detect_language(&dir("typst", &["paper.typ"])), TemplateLanguage::Typst);
        assert_eq!(detect_language(&dir("mixed", &["main.typ", "figure.tex"])), TemplateLanguage::Typst);
        assert_eq!(detect_language(&dir("empty", &[])), TemplateLanguage::Other);
    }

    #[test]
    fn the_gitignore_gets_the_build_folder_once() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join(".gitignore");
        ensure_gitignore(directory.path()).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), ".build/\n");
        ensure_gitignore(directory.path()).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), ".build/\n");
        fs::write(&path, "*.aux").unwrap();
        ensure_gitignore(directory.path()).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "*.aux\n.build/\n");
        // A file that is not UTF-8 keeps its lines.
        fs::write(&path, b"caf\xe9/\n").unwrap();
        ensure_gitignore(directory.path()).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"caf\xe9/\n.build/\n");
    }

    #[test]
    fn a_new_project_needs_a_free_folder_and_a_plain_name() {
        let directory = tempfile::tempdir().unwrap();
        let location = directory.path();
        assert!(new_project_dir(location, " ").is_err());
        assert!(new_project_dir(location, "a/b").is_err());
        assert_eq!(new_project_dir(location, "Thesis").unwrap(), location.join("Thesis"));
        fs::create_dir_all(location.join("Taken")).unwrap();
        fs::write(location.join("Taken").join("main.tex"), "").unwrap();
        assert!(new_project_dir(location, "Taken").is_err());
        // An empty folder is fine, as a file dialog may have made it.
        fs::create_dir_all(location.join("Empty")).unwrap();
        assert!(new_project_dir(location, "Empty").is_ok());
    }

    #[test]
    fn templates_round_trip_through_the_library() {
        let directory = tempfile::tempdir().unwrap();
        let project = directory.path().join("project");
        fs::create_dir_all(&project).unwrap();
        fs::write(project.join("main.typ"), "= Hi").unwrap();
        let library = directory.path().join("library");
        let saved = save_template(&project, &library, "My Paper", "Two columns").unwrap();
        let again = save_template(&project, &library, "My Paper", "").unwrap();
        assert_ne!(saved, again);
        rename_template(&again, "Slides").unwrap();
        let own: Vec<Template> = load_templates(Some(&library)).into_iter().filter(|template| matches!(template.source, TemplateSource::Folder(_))).collect();
        assert_eq!(own.iter().map(|template| template.name.as_str()).collect::<Vec<_>>(), ["My Paper", "Slides"]);
        assert!(own.iter().all(|template| template.language == TemplateLanguage::Typst));
        assert_eq!(own[0].description, "Two columns");

        let target = directory.path().join("new");
        create_project(&own[0], &target).unwrap();
        assert_eq!(fs::read_to_string(target.join("main.typ")).unwrap(), "= Hi");
        assert!(!target.join(TEMPLATE_FILE).exists());
        assert!(target.join(".gitignore").is_file());
    }

    #[test]
    fn slide_templates_open_as_decks() {
        for template in builtins().into_iter().filter(|template| template.name.ends_with("slides")) {
            let TemplateSource::Builtin(files) = template.source else { unreachable!() };
            let (name, text) = files[0];
            assert!(build::is_deck(Path::new(name), text), "{}", template.name);
        }
    }

    #[test]
    fn paper_templates_never_open_as_decks() {
        for template in builtins().into_iter().filter(|template| !template.name.ends_with("slides") && !template.name.contains("ecture")) {
            let TemplateSource::Builtin(files) = template.source else { unreachable!() };
            for (name, text) in files {
                assert!(!build::is_deck(Path::new(name), text), "{} {name}", template.name);
            }
        }
    }

    #[test]
    fn ages_read_like_a_person_would_say_them() {
        assert_eq!(ago(100, 90), "Just now");
        assert_eq!(ago(3600 * 5, 0), "5 hours ago");
        assert_eq!(ago(86_400, 0), "1 day ago");
        assert_eq!(ago(86_400 * 400, 0), "1 year ago");
    }
}
