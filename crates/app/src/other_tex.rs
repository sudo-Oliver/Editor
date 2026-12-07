//! Other LaTeX on this computer, which the editor does not use.
//!
//! People arrive with whatever LaTeX they once installed: BasicTeX, TinyTeX,
//! TeX Live from MacPorts or Homebrew, a MacTeX that stopped halfway, on
//! Windows MiKTeX or TinyTeX. The editor compiles only with MacTeX on the Mac
//! and TeX Live on Windows (`build::tex_bin`), so none of these ever counts as
//! ready. The setup lists them and says what happens to each:
//!
//! - BasicTeX goes before MacTeX installs, in the same password dialog: the
//!   MacTeX package does not install beside it.
//! - A half-installed MacTeX or TeX Live is installed again.
//! - Everything else stays as it is, for the programs that use it, and the
//!   editor leaves it alone. On Windows TeX Live then does not change the
//!   `PATH`, so another editor keeps its MiKTeX.
//!
//! Looking costs a few folder checks, no processes.

use std::path::{Path, PathBuf};

/// What happens to another LaTeX.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fate {
    /// Removed before the complete LaTeX installs, after the user agreed.
    Replaced,
    /// Unfinished, so the complete LaTeX is installed again over it.
    Repaired,
    /// Stays for the programs that use it; the editor does not.
    Kept,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OtherTex {
    /// As people know it, such as "BasicTeX 2026" or "MiKTeX".
    pub name: String,
    pub path: PathBuf,
    pub fate: Fate,
}

impl OtherTex {
    fn new(name: impl Into<String>, path: PathBuf, fate: Fate) -> Self {
        Self { name: name.into(), path, fate }
    }

    /// One line for the setup: what it is and what happens to it.
    pub fn said(&self) -> String {
        let name = &self.name;
        match self.fate {
            Fate::Replaced => format!("{name} is on this Mac. It lacks many packages, and MacTeX cannot be installed beside it, so the setup removes it first, in the same password dialog."),
            Fate::Repaired if cfg!(windows) => format!("{name} did not finish installing. The setup installs it again."),
            Fate::Repaired => format!("{name} is incomplete. The setup installs MacTeX again over it."),
            Fate::Kept if cfg!(windows) => format!("{name} stays as it is for your other programs. Editor uses TeX Live."),
            Fate::Kept => format!("{name} stays as it is for your other programs. Editor uses MacTeX."),
        }
    }
}

/// Where the Mac keeps what is looked at, so that tests can point elsewhere.
pub struct MacPlaces {
    pub texlive_root: PathBuf,
    pub distributions: PathBuf,
    pub receipts: PathBuf,
    pub homebrew_prefixes: Vec<PathBuf>,
    pub home: Option<PathBuf>,
    pub macports: PathBuf,
}

impl MacPlaces {
    pub fn real() -> Self {
        Self {
            texlive_root: PathBuf::from(build::MACTEX_ROOT),
            distributions: PathBuf::from("/Library/TeX/Distributions"),
            receipts: PathBuf::from("/var/db/receipts"),
            homebrew_prefixes: vec![PathBuf::from("/opt/homebrew"), PathBuf::from("/usr/local")],
            home: std::env::var_os("HOME").map(PathBuf::from),
            macports: PathBuf::from("/opt/local"),
        }
    }
}

/// `2026basic` as 2026.
fn basic_year(name: &str) -> Option<&str> {
    let year = name.strip_suffix("basic")?;
    (year.len() == 4 && year.bytes().all(|byte| byte.is_ascii_digit())).then_some(year)
}

fn is_year(name: &str) -> bool {
    name.len() == 4 && name.bytes().all(|byte| byte.is_ascii_digit())
}

fn names(folder: &Path) -> Vec<(String, PathBuf)> {
    let mut names: Vec<(String, PathBuf)> = std::fs::read_dir(folder).into_iter().flatten().flatten().map(|entry| (entry.file_name().to_string_lossy().into_owned(), entry.path())).collect();
    names.sort();
    names
}

/// Other LaTeX on a Mac, given `mactex`, the MacTeX in use if any.
pub fn on_mac(places: &MacPlaces, mactex: Option<&Path>) -> Vec<OtherTex> {
    let mut found = Vec::new();
    for (name, path) in names(&places.texlive_root) {
        if let Some(year) = basic_year(&name) {
            found.push(OtherTex::new(format!("BasicTeX {year}"), path, Fate::Replaced));
        } else if is_year(&name) && mactex.is_none() && !names(&path.join("bin")).iter().any(|(_, bin)| build::complete_mactex(bin)) {
            found.push(OtherTex::new(format!("MacTeX {name}"), path, Fate::Repaired));
        }
    }
    // A BasicTeX that Homebrew installed and whose folder is already gone.
    if !found.iter().any(|other| other.fate == Fate::Replaced)
        && let Some(cask) = places.homebrew_prefixes.iter().map(|prefix| prefix.join("Caskroom/basictex")).find(|cask| cask.is_dir())
    {
        found.push(OtherTex::new("BasicTeX", cask, Fate::Replaced));
    }
    if let Some(home) = &places.home {
        let tinytex = home.join("Library/TinyTeX");
        if tinytex.is_dir() {
            found.push(OtherTex::new("TinyTeX", tinytex, Fate::Kept));
        }
    }
    let macports = places.macports.join("bin/pdflatex");
    if macports.is_file() {
        found.push(OtherTex::new("TeX Live from MacPorts", places.macports.join("share/texmf-texlive"), Fate::Kept));
    }
    if let Some(formula) = places.homebrew_prefixes.iter().map(|prefix| prefix.join("opt/texlive")).find(|formula| formula.is_dir()) {
        found.push(OtherTex::new("TeX Live from Homebrew", formula, Fate::Kept));
    }
    found
}

/// What goes with BasicTeX: its folders, its entry in the TeX Distributions
/// pane, what Homebrew knows of it, and the installer's receipts.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Leftovers {
    pub folders: Vec<PathBuf>,
    pub receipts: Vec<String>,
}

pub fn basictex_leftovers(places: &MacPlaces) -> Leftovers {
    let mut folders: Vec<PathBuf> = names(&places.texlive_root).into_iter().filter(|(name, _)| basic_year(name).is_some()).map(|(_, path)| path).collect();
    for (name, path) in names(&places.distributions) {
        let lower = name.to_lowercase();
        let points_to_basic = std::fs::canonicalize(path.join("Contents/Root")).ok().and_then(|root| root.file_name().map(|name| name.to_string_lossy().into_owned())).is_some_and(|root| basic_year(&root).is_some());
        if lower.ends_with(".texdist") && (lower.contains("basic") || points_to_basic) {
            folders.push(path);
        }
    }
    folders.extend(places.homebrew_prefixes.iter().map(|prefix| prefix.join("Caskroom/basictex")).filter(|cask| cask.is_dir()));
    let receipts = names(&places.receipts)
        .into_iter()
        .filter_map(|(name, _)| name.strip_suffix(".plist").map(str::to_string))
        .filter(|id| id.starts_with("org.tug.mactex.basictex"))
        .collect();
    Leftovers { folders, receipts }
}

/// Shell text that removes `leftovers`, run as root just before the MacTeX
/// package installs. Each path is quoted, so none is read by the shell.
pub fn removal_script(leftovers: &Leftovers) -> String {
    let quote = |text: &str| format!("'{}'", text.replace('\'', "'\\''"));
    let mut script = String::new();
    if !leftovers.folders.is_empty() {
        script.push_str("/bin/rm -rf --");
        for folder in &leftovers.folders {
            script.push(' ');
            script.push_str(&quote(&folder.to_string_lossy()));
        }
        script.push_str(" && ");
    }
    for receipt in &leftovers.receipts {
        script.push_str(&format!("{{ /usr/sbin/pkgutil --forget {} >/dev/null 2>&1; true; }} && ", quote(receipt)));
    }
    script
}

/// Other LaTeX on Windows, given `own`, the folder of the app's TeX Live.
pub fn on_windows(own: Option<&Path>, program_files: Option<&Path>, local: Option<&Path>, roaming: Option<&Path>) -> Vec<OtherTex> {
    let mut found = Vec::new();
    if let Some(own) = own
        && own.is_dir()
        && !build::complete_texlive_windows(&own.join("bin").join("windows"))
    {
        found.push(OtherTex::new("TeX Live", own.to_path_buf(), Fate::Repaired));
    }
    let miktex = [program_files.map(|base| base.join("MiKTeX")), local.map(|base| base.join("Programs").join("MiKTeX"))].into_iter().flatten().find(|folder| folder.is_dir());
    if let Some(miktex) = miktex {
        found.push(OtherTex::new("MiKTeX", miktex, Fate::Kept));
    }
    if let Some(tinytex) = roaming.map(|base| base.join("TinyTeX")).filter(|folder| folder.is_dir()) {
        found.push(OtherTex::new("TinyTeX", tinytex, Fate::Kept));
    }
    found
}

/// Other LaTeX on this computer. Blocks briefly.
pub fn look() -> Vec<OtherTex> {
    if build::pretend_fresh() {
        return Vec::new();
    }
    if cfg!(windows) {
        let variable = |name: &str| std::env::var_os(name).filter(|value| !value.is_empty()).map(PathBuf::from);
        return on_windows(crate::toolchain::texlive_directory().as_deref(), variable("ProgramFiles").as_deref(), variable("LOCALAPPDATA").as_deref(), variable("APPDATA").as_deref());
    }
    if cfg!(target_os = "macos") {
        return on_mac(&MacPlaces::real(), build::tex_bin().as_deref());
    }
    Vec::new()
}

/// Whether TeX Live may put itself on the `PATH` on Windows: only when no
/// other LaTeX is there, whose programs another editor runs from the `PATH`.
pub fn may_take_path(found: &[OtherTex]) -> bool {
    !found.iter().any(|other| other.fate == Fate::Kept)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn programs(bin: &Path, names: &[&str]) {
        std::fs::create_dir_all(bin).unwrap();
        for name in names {
            std::fs::write(bin.join(name), "").unwrap();
        }
    }

    fn places(root: &Path) -> MacPlaces {
        MacPlaces {
            texlive_root: root.join("texlive"),
            distributions: root.join("Distributions"),
            receipts: root.join("receipts"),
            homebrew_prefixes: vec![root.join("homebrew")],
            home: Some(root.join("home")),
            macports: root.join("macports"),
        }
    }

    #[test]
    fn basictex_is_replaced_and_the_rest_stays() {
        let directory = tempfile::tempdir().unwrap();
        let places = places(directory.path());
        programs(&places.texlive_root.join("2026basic/bin/universal-darwin"), &["pdflatex", "tlmgr"]);
        std::fs::create_dir_all(places.home.as_ref().unwrap().join("Library/TinyTeX")).unwrap();
        programs(&places.macports.join("bin"), &["pdflatex"]);
        std::fs::create_dir_all(places.homebrew_prefixes[0].join("opt/texlive")).unwrap();
        let found = on_mac(&places, None);
        let fates: Vec<(&str, Fate)> = found.iter().map(|other| (other.name.as_str(), other.fate)).collect();
        assert_eq!(fates, [("BasicTeX 2026", Fate::Replaced), ("TinyTeX", Fate::Kept), ("TeX Live from MacPorts", Fate::Kept), ("TeX Live from Homebrew", Fate::Kept)]);
        assert!(!may_take_path(&found));
    }

    #[test]
    fn a_half_mactex_is_repaired_and_a_whole_one_is_not_listed() {
        let directory = tempfile::tempdir().unwrap();
        let places = places(directory.path());
        let bin = places.texlive_root.join("2026/bin/universal-darwin");
        programs(&bin, &["pdflatex"]);
        assert_eq!(on_mac(&places, None), [OtherTex::new("MacTeX 2026", places.texlive_root.join("2026"), Fate::Repaired)]);
        programs(&bin, &["tlmgr", "biber"]);
        assert_eq!(on_mac(&places, Some(&bin)), []);
    }

    #[test]
    fn a_homebrew_basictex_without_folder_still_goes() {
        let directory = tempfile::tempdir().unwrap();
        let places = places(directory.path());
        let cask = places.homebrew_prefixes[0].join("Caskroom/basictex");
        std::fs::create_dir_all(&cask).unwrap();
        assert_eq!(on_mac(&places, None), [OtherTex::new("BasicTeX", cask, Fate::Replaced)]);
    }

    #[test]
    fn everything_of_basictex_goes_in_one_quoted_command() {
        let directory = tempfile::tempdir().unwrap();
        let places = places(directory.path());
        let basic = places.texlive_root.join("2026basic");
        std::fs::create_dir_all(&basic).unwrap();
        std::fs::create_dir_all(places.texlive_root.join("2026")).unwrap();
        let dist = places.distributions.join("TeXLive-2026basic.texdist");
        let mactex_dist = places.distributions.join("TeXLive-2026.texdist");
        std::fs::create_dir_all(&dist).unwrap();
        std::fs::create_dir_all(&mactex_dist).unwrap();
        let cask = places.homebrew_prefixes[0].join("Caskroom/basictex");
        std::fs::create_dir_all(&cask).unwrap();
        std::fs::create_dir_all(&places.receipts).unwrap();
        for receipt in ["org.tug.mactex.basictex2026.plist", "org.tug.mactex.basictex2026.bom", "org.tug.mactex.texlive2026.plist"] {
            std::fs::write(places.receipts.join(receipt), "").unwrap();
        }
        let leftovers = basictex_leftovers(&places);
        assert_eq!(leftovers, Leftovers { folders: vec![basic.clone(), dist.clone(), cask.clone()], receipts: vec!["org.tug.mactex.basictex2026".to_string()] });
        let script = removal_script(&leftovers);
        assert!(script.starts_with("/bin/rm -rf -- '"));
        assert!(script.contains(&format!("'{}'", basic.display())));
        assert!(!script.contains(&format!("'{}'", mactex_dist.display())));
        assert!(script.ends_with("&& "));
        assert_eq!(removal_script(&Leftovers::default()), "");
        let odd = Leftovers { folders: vec![PathBuf::from("/a'b")], receipts: Vec::new() };
        assert_eq!(removal_script(&odd), "/bin/rm -rf -- '/a'\\''b' && ");
    }

    #[test]
    fn windows_keeps_miktex_and_repairs_its_own_half_texlive() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let own = root.join("local/Programs/TeXLive");
        programs(&own.join("bin/windows"), &["pdflatex.exe"]);
        std::fs::create_dir_all(root.join("programs/MiKTeX")).unwrap();
        std::fs::create_dir_all(root.join("roaming/TinyTeX")).unwrap();
        let found = on_windows(Some(&own), Some(&root.join("programs")), Some(&root.join("local")), Some(&root.join("roaming")));
        let fates: Vec<(&str, Fate)> = found.iter().map(|other| (other.name.as_str(), other.fate)).collect();
        assert_eq!(fates, [("TeX Live", Fate::Repaired), ("MiKTeX", Fate::Kept), ("TinyTeX", Fate::Kept)]);
        assert!(!may_take_path(&found));
        programs(&own.join("bin/windows"), &["tlmgr.bat"]);
        assert_eq!(on_windows(Some(&own), None, None, None), []);
        assert!(may_take_path(&[]));
    }
}
