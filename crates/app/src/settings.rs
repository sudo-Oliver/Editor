use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Settings of the user, unlike `.editor.toml`, which belongs to one project.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(default)]
pub struct Settings {
    pub vim_mode: bool,
    pub smooth_cursor: bool,
    /// The PDF follows the editor cursor.
    pub auto_scroll_pdf: bool,
    /// The popup with commands and project names while typing.
    pub auto_suggestions: bool,
    /// Underlines missing and unused LaTeX packages before a compiler complains.
    pub package_hints: bool,
    /// The Neovim colorscheme, or none for the built-in theme.
    pub theme: Option<String>,
    /// The path and the heading of the cursor above the editor.
    pub show_breadcrumbs: bool,
    pub show_tabs: bool,
    /// The name others see in a live session. Empty means the user name of
    /// the computer.
    pub collab_name: String,
    /// Fetches now and then, and fast-forwards when nothing is in the way.
    pub git_background_sync: bool,
    /// Projects whose repository may run git by itself, since its config can
    /// start programs. Opening the git panel for a project adds it.
    pub trusted_git_roots: Vec<PathBuf>,
    /// Saves and compiles while typing, in projects whose `.editor.toml` does
    /// not choose.
    pub compile_while_typing: bool,
    /// The setup of the first start ran or was skipped.
    pub first_run_done: bool,
    /// The editor tour ran or was skipped, so it does not start by itself again.
    pub tour_done: bool,
    /// The tour steps this user has seen, by id, so that after an update only
    /// the new ones are offered. Empty in settings from before it existed.
    pub tour_seen: Vec<String>,
    /// "Don't ask again" on the offer to move the app to Applications.
    pub move_declined: bool,
    /// The hub shows projects as cards rather than rows.
    pub hub_cards: bool,
    /// Compilers come from Homebrew when it is installed, rather than into the
    /// app's own folder.
    pub use_homebrew: bool,
    /// Paper texture, ink-like text and a calm, monochrome editor. It sets the
    /// colors over `theme`, which stays for when it is off.
    pub paper_mode: bool,
    /// Lines under the text, like ruled paper. Only in paper mode.
    pub ruled_lines: bool,
    /// Dark paper with pale ink instead of parchment. Only in paper mode.
    pub paper_dark: bool,
    /// None means the default of the mode: iA Writer Quattro on paper, else Menlo.
    pub editor_font: Option<String>,
    /// None means the default of the mode: iA Writer Quattro on paper, else the system font.
    pub ui_font: Option<String>,
    /// In points. None means the default of the mode.
    pub editor_font_size: Option<u32>,
    /// The outline of a deck lists its slides by title, without pictures.
    pub slide_list: bool,
    /// Where a talk shows the slides: none for a plugged-in screen when there
    /// is one, `this` for the editor's screen alone.
    pub slides_screen: Option<String>,
    /// AI tools on this computer may read the project and build it, over a
    /// local port that only this user can find (`tools/editor-mcp`).
    pub agent_bridge: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            vim_mode: false,
            smooth_cursor: true,
            auto_scroll_pdf: false,
            auto_suggestions: true,
            package_hints: true,
            theme: None,
            show_breadcrumbs: true,
            show_tabs: true,
            collab_name: String::new(),
            git_background_sync: true,
            trusted_git_roots: Vec::new(),
            compile_while_typing: false,
            first_run_done: false,
            tour_done: false,
            tour_seen: Vec::new(),
            move_declined: false,
            hub_cards: true,
            use_homebrew: true,
            paper_mode: false,
            ruled_lines: false,
            slide_list: false,
            paper_dark: false,
            editor_font: None,
            ui_font: None,
            editor_font_size: None,
            slides_screen: None,
            agent_bridge: false,
        }
    }
}

impl Settings {
    /// A missing or broken file means the defaults, so that the app always starts.
    #[cfg(test)]
    pub fn load(path: &Path) -> Self {
        Self::load_reporting(path).0
    }

    /// Like `load`, but a file that exists and cannot be read is first copied
    /// aside, since the next save replaces it with the defaults. The message
    /// tells the user where the copy is.
    pub fn load_reporting(path: &Path) -> (Self, Option<String>) {
        let error = match std::fs::read_to_string(path) {
            Ok(text) => match toml::from_str(&text) {
                Ok(settings) => return (settings, None),
                Err(error) => error.message().to_string(),
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return (Self::default(), None),
            Err(error) => error.to_string(),
        };
        let message = match keep_broken(path) {
            Ok(copy) => format!(
                "settings.toml could not be read ({}), so the defaults are in use. The old file is kept as {}.",
                error.trim(),
                copy.file_name().unwrap_or_default().to_string_lossy()
            ),
            Err(copy_error) => format!("settings.toml could not be read ({}), and keeping a copy failed: {copy_error}", error.trim()),
        };
        (Self::default(), Some(message))
    }

    /// The colors and the type these settings ask for.
    pub fn look(&self) -> crate::theme::Look {
        crate::theme::Look::new(self.paper_mode, self.ruled_lines, self.editor_font.as_deref(), self.ui_font.as_deref(), self.editor_font_size.map(|size| size as f32))
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let text = toml::to_string(self).map_err(std::io::Error::other)?;
        crate::atomic::write(path, text.as_bytes())
    }
}

/// Copies a broken settings file to `settings.toml.broken-<unix seconds>`
/// beside it, never over an earlier copy.
fn keep_broken(path: &Path) -> std::io::Result<PathBuf> {
    let seconds = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|time| time.as_secs()).unwrap_or(0);
    let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let mut copy = path.with_file_name(format!("{name}.broken-{seconds}"));
    let mut extra = 1;
    while copy.exists() {
        copy = path.with_file_name(format!("{name}.broken-{seconds}-{extra}"));
        extra += 1;
    }
    std::fs::copy(path, &copy)?;
    Ok(copy)
}

/// Where the editor keeps what belongs to the user and not to a project.
pub fn config_dir() -> Option<PathBuf> {
    crate::storage::data_dir()
}

pub fn default_path() -> Option<PathBuf> {
    Some(config_dir()?.join("settings.toml"))
}

/// The user's vim mappings, written like a `.vimrc`.
pub fn vimrc_path() -> Option<PathBuf> {
    Some(config_dir()?.join("vimrc"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn older_files_load_without_paper_mode() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("settings.toml");
        std::fs::write(&path, "vim_mode = true\ntheme = 'nvchad'\n").unwrap();
        let settings = Settings::load(&path);
        assert!(settings.vim_mode && !settings.paper_mode && settings.editor_font.is_none());
    }

    #[test]
    fn vim_mode_is_off_without_a_file() {
        let directory = tempfile::tempdir().unwrap();
        let settings = Settings::load(&directory.path().join("settings.toml"));
        assert!(!settings.vim_mode);
    }

    #[test]
    fn vim_mode_is_off_with_a_broken_file() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("settings.toml");
        std::fs::write(&path, "vim_mode = maybe").unwrap();
        assert!(!Settings::load(&path).vim_mode);
    }

    #[test]
    fn a_broken_file_is_kept_before_the_defaults_replace_it() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("settings.toml");
        std::fs::write(&path, "vim_mode = maybe").unwrap();
        let (settings, message) = Settings::load_reporting(&path);
        assert_eq!(settings, Settings::default());
        assert!(message.unwrap().contains("settings.toml.broken-"));
        let copies = || std::fs::read_dir(directory.path()).unwrap().filter_map(|entry| entry.ok()).filter(|entry| entry.file_name().to_string_lossy().starts_with("settings.toml.broken-")).collect::<Vec<_>>();
        assert_eq!(copies().len(), 1);
        assert_eq!(std::fs::read_to_string(copies()[0].path()).unwrap(), "vim_mode = maybe");
        // A second start in the same second keeps the first copy and adds one.
        Settings::load_reporting(&path);
        assert_eq!(copies().len(), 2);
        for copy in copies() {
            assert_eq!(std::fs::read_to_string(copy.path()).unwrap(), "vim_mode = maybe");
        }
    }

    #[test]
    fn a_good_or_missing_file_reports_nothing() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("settings.toml");
        assert!(Settings::load_reporting(&path).1.is_none());
        std::fs::write(&path, "vim_mode = true").unwrap();
        assert!(Settings::load_reporting(&path).1.is_none());
        assert_eq!(std::fs::read_dir(directory.path()).unwrap().count(), 1);
    }

    #[test]
    fn settings_survive_a_restart() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("nested").join("settings.toml");
        let settings = Settings { vim_mode: true, smooth_cursor: false, auto_scroll_pdf: true, auto_suggestions: false, package_hints: false, theme: Some("vesper".to_string()), show_breadcrumbs: false, show_tabs: false, collab_name: "Ada".to_string(), git_background_sync: false, trusted_git_roots: vec![PathBuf::from("/a")], compile_while_typing: true, first_run_done: true, tour_done: true, tour_seen: vec!["files".to_string()], move_declined: true, hub_cards: false, use_homebrew: false, paper_mode: true, ruled_lines: true, paper_dark: true, editor_font: Some("Fira Code".to_string()), ui_font: None, editor_font_size: Some(14), slide_list: true, slides_screen: Some("this".to_string()), agent_bridge: true };
        settings.save(&path).unwrap();
        assert_eq!(Settings::load(&path), settings);
    }

    #[test]
    fn a_partial_file_keeps_the_other_defaults() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("settings.toml");
        std::fs::write(&path, "vim_mode = true").unwrap();
        assert_eq!(Settings::load(&path), Settings { vim_mode: true, smooth_cursor: true, auto_scroll_pdf: false, auto_suggestions: true, package_hints: true, theme: None, show_breadcrumbs: true, show_tabs: true, collab_name: String::new(), git_background_sync: true, trusted_git_roots: Vec::new(), compile_while_typing: false, first_run_done: false, tour_done: false, tour_seen: Vec::new(), move_declined: false, hub_cards: true, use_homebrew: true, paper_mode: false, ruled_lines: false, paper_dark: false, editor_font: None, ui_font: None, editor_font_size: None, slide_list: false, slides_screen: None, agent_bridge: false });
    }
}
