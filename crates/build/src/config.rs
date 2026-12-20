use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::engine::Needs;
use crate::tools::find_tool;

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Engine {
    Typst,
    Tectonic,
    PdfLatex,
    LuaLatex,
    Pandoc,
    /// Markdown slides through Slidev's own export.
    Slidev,
}

impl Engine {
    pub fn label(self) -> &'static str {
        match self {
            Engine::Typst => "Typst",
            Engine::Tectonic => "Tectonic",
            Engine::PdfLatex => "pdfLaTeX",
            Engine::LuaLatex => "LuaLaTeX",
            Engine::Pandoc => "Pandoc",
            Engine::Slidev => "Slidev",
        }
    }

    /// Picks the engine from the file type. LaTeX prefers an installed TeX
    /// distribution and falls back to Tectonic; a document that needs LuaTeX
    /// or XeTeX, such as one with `fontspec`, gets LuaLaTeX.
    pub fn for_path(path: &Path) -> Option<Self> {
        match path.extension()?.to_str()? {
            "typ" => Some(Engine::Typst),
            "md" | "markdown" => Some(Engine::Pandoc),
            "tex" | "latex" => {
                let lualatex = || find_tool("lualatex").is_some();
                let pdflatex = || find_tool("latexmk").is_some() || find_tool("pdflatex").is_some();
                Some(match crate::engine::needs(path) {
                    // Tectonic is XeTeX, which runs fontspec but no Lua.
                    Some(Needs::Lua) => Engine::LuaLatex,
                    Some(Needs::Unicode) if lualatex() => Engine::LuaLatex,
                    Some(Needs::Unicode) => Engine::Tectonic,
                    _ if pdflatex() => Engine::PdfLatex,
                    _ => Engine::Tectonic,
                })
            }
            _ => None,
        }
    }

    pub fn has_synctex(self) -> bool {
        matches!(self, Engine::Tectonic | Engine::PdfLatex | Engine::LuaLatex)
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Trigger {
    #[default]
    Save,
    Type,
}

/// What a file is, when the user says so instead of the automatic guess.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    /// A slide deck: slide view, slide outline, presenting.
    Slides,
    /// A document such as a paper, a thesis or a book.
    Text,
}

impl Mode {
    fn name(self) -> &'static str {
        match self {
            Mode::Slides => "slides",
            Mode::Text => "text",
        }
    }
}

/// Project settings from `.editor.toml`.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub main: Option<PathBuf>,
    pub engine: Option<Engine>,
    pub trigger: Trigger,
    pub debounce_ms: u64,
    /// How add-ons make keys for new bibliography entries, such as
    /// `{author}{year}{word}`. Keys already in use never change.
    pub citation_key: Option<String>,
    /// Folders outside the project where LaTeX also looks for files, such as a
    /// theme that several decks share. Relative to the project, so that they
    /// stay right in a clone that sits beside the same folders.
    pub tex_folders: Vec<PathBuf>,
    /// Files that are slides or text whatever they look like, by their path
    /// relative to the project, as the table `[modes]`.
    pub modes: BTreeMap<PathBuf, Mode>,
    /// Whether `.editor.toml` names the trigger, which then wins over the
    /// user's choice for all projects.
    #[serde(skip)]
    pub trigger_set: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            main: None,
            engine: None,
            trigger: Trigger::Save,
            debounce_ms: 300,
            citation_key: None,
            tex_folders: Vec::new(),
            modes: BTreeMap::new(),
            trigger_set: false,
        }
    }
}

impl Config {
    /// The mode the user chose for `path`, which lies in the project at `root`.
    pub fn mode(&self, root: &Path, path: &Path) -> Option<Mode> {
        let relative = path.strip_prefix(root).ok()?;
        self.modes.get(relative).copied().or_else(|| {
            let key = relative.to_string_lossy().replace('\\', "/");
            self.modes.get(Path::new(&key)).copied()
        })
    }

    /// Reads `.editor.toml`. A missing file gives the defaults.
    pub fn load(root: &Path) -> Result<Self, String> {
        match std::fs::read_to_string(root.join(".editor.toml")) {
            Ok(text) => {
                let mut config: Self = toml::from_str(&text).map_err(|error| format!(".editor.toml: {error}"))?;
                config.trigger_set = toml::from_str::<toml::Table>(&text).is_ok_and(|table| table.contains_key("trigger"));
                Ok(config)
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(format!(".editor.toml: {error}")),
        }
    }
}

/// Sets `main` in the text of `.editor.toml` and keeps every other line, comments too.
pub fn with_main(text: &str, main: &str) -> String {
    with_key(text, "main", Some(toml::Value::String(main.to_string())))
}

/// Sets or, with `None`, removes a top-level key and keeps every other line.
fn with_key(text: &str, key: &str, value: Option<toml::Value>) -> String {
    let line = value.map(|value| format!("{key} = {value}"));
    let mut done = false;
    let mut lines: Vec<String> = text
        .lines()
        .filter_map(|current| {
            let name = current.split('=').next().unwrap_or("").trim();
            if !done && name == key && current.contains('=') {
                done = true;
                line.clone()
            } else {
                Some(current.to_string())
            }
        })
        .collect();
    if !done && let Some(line) = line {
        // Before any table, where a top-level key belongs.
        lines.insert(0, line);
    }
    if lines.is_empty() { String::new() } else { lines.join("\n") + "\n" }
}

/// Sets, or with `None` removes, the mode of one file in the table `[modes]`
/// and keeps every other line. A table left empty goes away.
pub fn with_mode(text: &str, file: &str, mode: Option<Mode>) -> String {
    let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
    let header = lines.iter().position(|line| line.trim() == "[modes]");
    let entry = mode.map(|mode| format!("{} = \"{}\"", toml::Value::String(file.to_string()), mode.name()));
    match header {
        Some(header) => {
            let end = lines[header + 1..]
                .iter()
                .position(|line| line.trim_start().starts_with('['))
                .map_or(lines.len(), |offset| header + 1 + offset);
            let existing = (header + 1..end).find(|&index| {
                let key = lines[index].split('=').next().unwrap_or("").trim();
                lines[index].contains('=') && toml::from_str::<toml::Table>(&format!("{key} = 0")).is_ok_and(|table| table.contains_key(file))
            });
            match (existing, entry) {
                (Some(index), Some(entry)) => lines[index] = entry,
                (Some(index), None) => {
                    lines.remove(index);
                    let end = end - 1;
                    let empty = lines[header + 1..end].iter().all(|line| line.trim().is_empty());
                    if empty {
                        lines.drain(header..end);
                        while header > 0 && header == lines.len() && lines[header - 1].trim().is_empty() {
                            lines.pop();
                        }
                    }
                }
                (None, Some(entry)) => {
                    let mut at = end;
                    while at > header + 1 && lines[at - 1].trim().is_empty() {
                        at -= 1;
                    }
                    lines.insert(at, entry);
                }
                (None, None) => {}
            }
        }
        None => {
            if let Some(entry) = entry {
                if lines.last().is_some_and(|line| !line.trim().is_empty()) {
                    lines.push(String::new());
                }
                lines.push("[modes]".to_string());
                lines.push(entry);
            }
        }
    }
    if lines.iter().all(|line| line.trim().is_empty()) { String::new() } else { lines.join("\n") + "\n" }
}

/// Stores what `file`, relative to the project, is; `None` goes back to the guess.
pub fn write_mode(root: &Path, file: &Path, mode: Option<Mode>) -> Result<(), String> {
    let file = file.to_string_lossy().replace('\\', "/");
    update_file(root, |text| with_mode(text, &file, mode))
}

fn update_file(root: &Path, change: impl FnOnce(&str) -> String) -> Result<(), String> {
    let path = root.join(".editor.toml");
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(format!(".editor.toml: {error}")),
    };
    let text = change(&text);
    // Nothing left to say: the project goes back to the defaults without a file.
    if text.trim().is_empty() {
        return match std::fs::remove_file(&path) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(format!(".editor.toml: {error}")),
            _ => Ok(()),
        };
    }
    std::fs::write(&path, text).map_err(|error| format!(".editor.toml: {error}"))
}

/// Stores the extra TeX folders, each relative to the project.
pub fn write_tex_folders(root: &Path, folders: &[PathBuf]) -> Result<(), String> {
    let value = (!folders.is_empty()).then(|| {
        toml::Value::Array(folders.iter().map(|folder| toml::Value::String(folder.to_string_lossy().replace('\\', "/"))).collect())
    });
    update_file(root, |text| with_key(text, "tex_folders", value))
}

/// The extra TeX folders that exist, as full paths.
pub fn tex_folders(root: &Path, config: &Config) -> Vec<PathBuf> {
    config
        .tex_folders
        .iter()
        .filter_map(|folder| root.join(folder).canonicalize().ok())
        .map(crate::tools::plain_path)
        .filter(|folder| folder.is_dir())
        .collect()
}

/// `target` as seen from `base`, with `..` where it lies outside; both full paths.
/// A folder on another drive stays as it is.
pub fn relative_path(base: &Path, target: &Path) -> PathBuf {
    let (base, target): (Vec<_>, Vec<_>) = (base.components().collect(), target.components().collect());
    if base.first() != target.first() {
        return target.iter().collect();
    }
    let shared = base.iter().zip(&target).take_while(|(a, b)| a == b).count();
    let mut relative: PathBuf = std::iter::repeat_n(std::path::Component::ParentDir, base.len() - shared).collect();
    relative.extend(&target[shared..]);
    if relative.as_os_str().is_empty() { PathBuf::from(".") } else { relative }
}

/// Makes `main`, relative to the project, the file that every build compiles.
pub fn write_main(root: &Path, main: &Path) -> Result<(), String> {
    let main = main.to_string_lossy().replace('\\', "/");
    update_file(root, |text| with_main(text, &main))
}

/// Finds the file to compile: the configured one, else the document root that
/// belongs to the active file.
pub fn find_main(root: &Path, config: &Config, active: Option<&Path>) -> Option<PathBuf> {
    if let Some(main) = &config.main {
        return Some(root.join(main));
    }
    let extension = active?.extension()?.to_str()?;
    match extension {
        "tex" | "latex" => {
            let active = active?;
            if is_latex_root(active) {
                return Some(active.to_path_buf());
            }
            let main = root.join("main.tex");
            if is_latex_root(&main) {
                return Some(main);
            }
            let mut candidates: Vec<PathBuf> = std::fs::read_dir(root)
                .ok()?
                .flatten()
                .map(|entry| entry.path())
                .filter(|path| path.extension().is_some_and(|ext| ext == "tex"))
                .filter(|path| is_latex_root(path))
                .collect();
            candidates.sort();
            candidates.into_iter().next().or_else(|| Some(active.to_path_buf()))
        }
        "typ" => {
            let main = root.join("main.typ");
            Some(if main.is_file() { main } else { active?.to_path_buf() })
        }
        "md" | "markdown" => active.map(Path::to_path_buf),
        _ => None,
    }
}

fn is_latex_root(path: &Path) -> bool {
    std::fs::read_to_string(path).is_ok_and(|text| {
        text.lines()
            .any(|line| line.trim_start().starts_with("\\documentclass"))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn main_replaces_its_line_and_keeps_the_rest() {
        let text = "# build with lua\nengine = 'lualatex'\nmain = 'old.tex'\n";
        assert_eq!(with_main(text, "parts/new.tex"), "# build with lua\nengine = 'lualatex'\nmain = \"parts/new.tex\"\n");
        assert_eq!(with_main("", "a.tex"), "main = \"a.tex\"\n");
        let config: Config = toml::from_str(&with_main("trigger = 'type'\n", "a.tex")).unwrap();
        assert_eq!(config.main, Some(PathBuf::from("a.tex")));
    }

    #[test]
    fn tex_folders_are_written_relative_and_read_back() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("lecture-1");
        let theme = dir.path().join("lecture-theme");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::create_dir_all(&theme).unwrap();
        std::fs::write(root.join(".editor.toml"), "main = 'main.tex'\n[extra]\n").unwrap();
        let relative = relative_path(&root, &theme);
        assert_eq!(relative, Path::new("..").join("lecture-theme"));
        write_tex_folders(&root, &[relative, PathBuf::from("../gone")]).unwrap();
        let text = std::fs::read_to_string(root.join(".editor.toml")).unwrap();
        assert!(text.starts_with("tex_folders = [\"../lecture-theme\", \"../gone\"]\nmain"), "{text}");
        std::fs::write(root.join(".editor.toml"), text.replace("[extra]\n", "")).unwrap();
        let config = Config::load(&root).unwrap();
        assert_eq!(tex_folders(&root, &config), vec![crate::tools::plain_path(theme.canonicalize().unwrap())]);
        write_tex_folders(&root, &[]).unwrap();
        assert_eq!(std::fs::read_to_string(root.join(".editor.toml")).unwrap(), "main = 'main.tex'\n");
        std::fs::write(root.join(".editor.toml"), "tex_folders = ['../lecture-theme']\n").unwrap();
        write_tex_folders(&root, &[]).unwrap();
        assert!(!root.join(".editor.toml").exists());
        assert_eq!(relative_path(&root, &root), PathBuf::from("."));
        assert_eq!(relative_path(&root, &root.join("a/b")), PathBuf::from("a/b"));
    }

    #[test]
    fn modes_are_written_into_their_table_and_read_back() {
        let text = "# shared\nmain = 'talk.tex'\n";
        let one = with_mode(text, "talk.tex", Some(Mode::Slides));
        assert_eq!(one, "# shared\nmain = 'talk.tex'\n\n[modes]\n\"talk.tex\" = \"slides\"\n");
        let two = with_mode(&one, "notes/a b.typ", Some(Mode::Text));
        let config: Config = toml::from_str(&two).unwrap();
        assert_eq!(config.modes.get(Path::new("talk.tex")), Some(&Mode::Slides));
        assert_eq!(config.modes.get(Path::new("notes/a b.typ")), Some(&Mode::Text));
        assert_eq!(config.mode(Path::new("/p"), Path::new("/p/notes/a b.typ")), Some(Mode::Text));
        assert_eq!(config.mode(Path::new("/p"), Path::new("/p/other.tex")), None);
        let changed = with_mode(&two, "talk.tex", Some(Mode::Text));
        assert!(changed.contains("\"talk.tex\" = \"text\"") && !changed.contains("slides"), "{changed}");
        let back = with_mode(&with_mode(&changed, "talk.tex", None), "notes/a b.typ", None);
        assert_eq!(back, text);
        assert_eq!(with_mode("", "a.md", None), "");
        assert_eq!(with_mode(&with_mode("", "a.md", Some(Mode::Slides)), "a.md", None), "");
        // A table after `[modes]` keeps its lines.
        let mixed = "[modes]\n\"a.tex\" = \"text\"\n\n[other]\nx = 1\n";
        assert_eq!(with_mode(mixed, "b.tex", Some(Mode::Slides)), "[modes]\n\"a.tex\" = \"text\"\n\"b.tex\" = \"slides\"\n\n[other]\nx = 1\n");
    }

    #[test]
    fn reads_settings_and_rejects_unknown_keys() {
        let config: Config = toml::from_str("main = 'a.tex'\nengine = 'lualatex'\ntrigger = 'type'").unwrap();
        assert_eq!(config.engine, Some(Engine::LuaLatex));
        assert_eq!(config.trigger, Trigger::Type);
        assert_eq!(config.debounce_ms, 300);
        assert!(toml::from_str::<Config>("nope = 1").is_err());
    }

    #[test]
    fn included_file_compiles_through_its_root() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("sub")).unwrap();
        std::fs::write(dir.path().join("paper.tex"), "\\documentclass{article}").unwrap();
        std::fs::write(dir.path().join("sub/part.tex"), "text").unwrap();
        let main = find_main(dir.path(), &Config::default(), Some(&dir.path().join("sub/part.tex")));
        assert_eq!(main, Some(dir.path().join("paper.tex")));
    }
}
