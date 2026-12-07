use std::{
    ffi::OsString,
    path::{Path, PathBuf},
    sync::RwLock,
};

#[cfg(not(windows))]
// `/Library/TeX/texbin` last: any TeX there, such as BasicTeX, serves only
// when no complete MacTeX is found (`tex_bin`), as the user chose.
const EXTRA_DIRECTORIES: &[&str] = &["/opt/homebrew/bin", "/usr/local/bin", "/Library/TeX/texbin"];

/// Folders of tools that the app installed itself. They come last, so that a
/// TeX distribution or a Typst the user installed wins.
static ADDED_DIRECTORIES: RwLock<Vec<PathBuf>> = RwLock::new(Vec::new());

/// Programs found before, on Windows, where a search looks into dozens of
/// folders once for every ending. A program that is gone is searched again,
/// and a missing one is never kept, so that a new install shows at once.
static FOUND: RwLock<Vec<(String, PathBuf)>> = RwLock::new(Vec::new());

/// Where the compilers the app starts keep what they download, with the
/// variables that tell them.
static CACHE_DIRECTORIES: RwLock<Vec<(&'static str, PathBuf)>> = RwLock::new(Vec::new());

/// Directories to search. Apps started from Finder miss the shell's `PATH`, so
/// the usual install locations are added.
fn search_path() -> Vec<PathBuf> {
    if pretend_fresh() {
        let mut directories: Vec<PathBuf> = ["/usr/bin", "/bin", "/usr/sbin", "/sbin"].into_iter().map(PathBuf::from).collect();
        directories.extend(ADDED_DIRECTORIES.read().map(|added| added.clone()).unwrap_or_default());
        return directories;
    }
    let mut directories = preferred_directories();
    directories.extend(std::env::var_os("PATH").map(|path| std::env::split_paths(&path).collect::<Vec<_>>()).unwrap_or_default());
    directories.extend(extra_directories());
    directories.extend(ADDED_DIRECTORIES.read().map(|added| added.clone()).unwrap_or_default());
    directories
}

/// Searched before the `PATH`: the one TeX the editor uses, so that its
/// programs win over any other LaTeX.
fn preferred_directories() -> Vec<PathBuf> {
    tex_bin().into_iter().collect()
}

/// The TeX found before, as `Some(answer)`, until something changes.
static TEX_BIN: RwLock<Option<Option<PathBuf>>> = RwLock::new(None);

/// The programs folder of the one TeX the editor uses: MacTeX on the Mac,
/// TeX Live on Windows. Any other LaTeX, such as BasicTeX, TinyTeX, MacPorts
/// or MiKTeX, stays where it is, unused: it lacks packages, or reads logs and
/// installs packages differently. Elsewhere, such as on Linux, there is no
/// such rule and TeX comes from the `PATH`.
pub fn tex_bin() -> Option<PathBuf> {
    if pretend_fresh() || !cfg!(any(target_os = "macos", windows)) {
        return None;
    }
    if let Some(known) = TEX_BIN.read().ok().and_then(|known| known.clone()) {
        return known;
    }
    let found = find_tex_bin();
    if let Ok(mut known) = TEX_BIN.write() {
        *known = Some(found.clone());
    }
    found
}

#[cfg(target_os = "macos")]
fn find_tex_bin() -> Option<PathBuf> {
    mactex_bin_in(Path::new(MACTEX_TEXBIN), Path::new(MACTEX_ROOT))
}

#[cfg(windows)]
fn find_tex_bin() -> Option<PathBuf> {
    texlive_bin_in(std::env::var_os("LOCALAPPDATA").filter(|local| !local.is_empty()).map(PathBuf::from).as_deref(), Path::new("C:\\texlive"))
}

#[cfg(not(any(target_os = "macos", windows)))]
fn find_tex_bin() -> Option<PathBuf> {
    None
}

/// The link MacTeX keeps to the year in use.
pub const MACTEX_TEXBIN: &str = "/Library/TeX/texbin";
/// Where MacTeX puts each year.
pub const MACTEX_ROOT: &str = "/usr/local/texlive";

/// Whether `bin`, such as `/usr/local/texlive/2026/bin/universal-darwin`, is
/// the programs folder of a complete MacTeX: its year folder is named only by
/// the year (BasicTeX's is `2026basic`), and it has tlmgr and biber, which
/// BasicTeX lacks, and pdflatex.
pub fn complete_mactex(bin: &Path) -> bool {
    let Some(year) = bin.parent().and_then(Path::parent).and_then(Path::file_name).and_then(|name| name.to_str()) else {
        return false;
    };
    year.len() == 4 && year.bytes().all(|byte| byte.is_ascii_digit()) && ["tlmgr", "biber", "pdflatex"].iter().all(|program| bin.join(program).is_file())
}

/// The MacTeX that `texbin` links to, or else the newest complete year in
/// `root`, for a Mac where the link points to another TeX.
pub fn mactex_bin_in(texbin: &Path, root: &Path) -> Option<PathBuf> {
    if let Ok(linked) = std::fs::canonicalize(texbin)
        && complete_mactex(&linked)
    {
        return Some(linked);
    }
    let mut years: Vec<PathBuf> = std::fs::read_dir(root).into_iter().flatten().flatten().map(|entry| entry.path()).collect();
    years.sort();
    years.into_iter().rev().flat_map(|year| std::fs::read_dir(year.join("bin")).into_iter().flatten().flatten().map(|entry| entry.path()).collect::<Vec<_>>()).find(|bin| complete_mactex(bin))
}

/// Whether `bin` is the programs folder of a TeX Live on Windows: `tlmgr.bat`
/// next to `pdflatex.exe` tells it from MiKTeX and TinyTeX's leftovers.
pub fn complete_texlive_windows(bin: &Path) -> bool {
    bin.join("tlmgr.bat").is_file() && bin.join("pdflatex.exe").is_file()
}

/// The TeX Live of the app, in `local\Programs\TeXLive`, or else the newest
/// year of one installed for everyone in `system`.
pub fn texlive_bin_in(local: Option<&Path>, system: &Path) -> Option<PathBuf> {
    let own = local.map(|local| local.join("Programs").join("TeXLive").join("bin").join("windows"));
    let mut years: Vec<PathBuf> = std::fs::read_dir(system).into_iter().flatten().flatten().map(|entry| entry.path().join("bin").join("windows")).collect();
    years.sort();
    own.into_iter().chain(years.into_iter().rev()).find(|bin| complete_texlive_windows(bin))
}

/// Programs of a TeX distribution, which only ever come from `tex_bin`.
const TEX_PROGRAMS: &[&str] = &[
    "latex", "pdflatex", "lualatex", "xelatex", "platex", "uplatex", "latexmk", "biber", "bibtex", "bibtex8", "bibtexu", "makeindex", "makeglossaries", "xindy", "texindy", "upmendex",
    "kpsewhich", "tlmgr", "synctex", "dvipdfmx", "dvips", "tex", "pdftex", "luatex", "xetex", "etex", "mktexlsr",
];

fn tex_program(name: &str) -> bool {
    let stem = Path::new(name).file_stem().and_then(|stem| stem.to_str()).unwrap_or(name);
    TEX_PROGRAMS.contains(&stem)
}

/// The usual install places, for apps started without the shell's `PATH`.
#[cfg(not(windows))]
fn extra_directories() -> Vec<PathBuf> {
    let mut directories: Vec<PathBuf> = EXTRA_DIRECTORIES.iter().map(PathBuf::from).collect();
    if let Some(home) = std::env::var_os("HOME") {
        directories.push(Path::new(&home).join(".cargo/bin"));
    }
    directories
}

/// The usual install places on Windows, which installers do not always add
/// to the `PATH` an app started from the Start menu sees: MiKTeX for
/// everyone or for one user, and Git.
#[cfg(windows)]
fn extra_directories() -> Vec<PathBuf> {
    let variable = |name: &str| std::env::var_os(name).map(PathBuf::from);
    let mut directories = Vec::new();
    for base in [variable("ProgramFiles"), variable("LOCALAPPDATA").map(|local| local.join("Programs"))].into_iter().flatten() {
        directories.push(base.join("MiKTeX\\miktex\\bin\\x64"));
        directories.push(base.join("Git\\cmd"));
        directories.push(base.join("Pandoc"));
    }
    if let Some(local) = variable("LOCALAPPDATA") {
        // Where winget links what it installs for one user, and Pandoc's own installer.
        directories.push(local.join("Microsoft\\WinGet\\Links"));
        directories.push(local.join("Pandoc"));
    }
    if let Some(profile) = variable("USERPROFILE") {
        directories.push(profile.join(".cargo\\bin"));
    }
    // What installers added to the PATH since the app started, such as winget,
    // which puts a program's own folder there when it cannot make a link.
    directories.extend(registry_path());
    directories
}

/// The `PATH` of this user and of the system as the registry has it now, not
/// as it was when the app started.
#[cfg(windows)]
fn registry_path() -> Vec<PathBuf> {
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_EXPAND_SZ, RRF_RT_REG_SZ, RegGetValueW};
    let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let value = wide("Path");
    let mut directories = Vec::new();
    for (key, subkey) in [(HKEY_CURRENT_USER, "Environment"), (HKEY_LOCAL_MACHINE, "SYSTEM\\CurrentControlSet\\Control\\Session Manager\\Environment")] {
        let subkey = wide(subkey);
        let mut buffer = vec![0u16; 16_384];
        let mut bytes = (buffer.len() * 2) as u32;
        // SAFETY: both names end in a zero, and `bytes` is the size of `buffer`.
        // A REG_EXPAND_SZ value comes back with its %VARIABLES% expanded.
        let status = unsafe {
            RegGetValueW(key, subkey.as_ptr(), value.as_ptr(), RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ, std::ptr::null_mut(), buffer.as_mut_ptr().cast(), &mut bytes)
        };
        if status != 0 {
            continue;
        }
        // An expanded value can be shorter than the size Windows reports.
        let filled = &buffer[..(bytes as usize / 2).min(buffer.len())];
        let text = String::from_utf16_lossy(&filled[..filled.iter().position(|&unit| unit == 0).unwrap_or(filled.len())]);
        directories.extend(text.split(';').map(str::trim).filter(|part| !part.is_empty()).map(PathBuf::from));
    }
    directories
}

/// Turns `\\?\C:\x` into `C:\x`, and `\\?\UNC\server\x` into `\\server\x`.
/// `canonicalize` gives the long form on Windows, which TeX, Typst and Pandoc
/// refuse and which never equals a path as typed. Elsewhere it does nothing.
pub fn plain_path(path: PathBuf) -> PathBuf {
    let Some(text) = path.to_str() else {
        return path;
    };
    if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        return PathBuf::from(format!(r"\\{rest}"));
    }
    match text.strip_prefix(r"\\?\") {
        // Only a drive path; others need the long form.
        Some(rest) if rest.as_bytes().get(1) == Some(&b':') => PathBuf::from(rest),
        _ => path,
    }
}

/// Debug builds only: `EDITOR_PRETEND_FRESH=1` hides the tools of this Mac,
/// to try the setup as on a new one.
pub fn pretend_fresh() -> bool {
    cfg!(debug_assertions) && std::env::var_os("EDITOR_PRETEND_FRESH").is_some()
}

/// Searches `directory` too, after everything else.
pub fn add_directory(directory: PathBuf) {
    forget_found();
    if let Ok(mut added) = ADDED_DIRECTORIES.write()
        && !added.contains(&directory) {
            added.push(directory);
        }
}

/// Stops searching `directory`, for example after its tool was removed.
pub fn remove_directory(directory: &Path) {
    forget_found();
    if let Ok(mut added) = ADDED_DIRECTORIES.write() {
        added.retain(|known| known != directory);
    }
}

/// Finds a program by its name. On Windows, `pdflatex` is `pdflatex.exe`, and
/// some programs are batch files, such as `tlmgr.bat`.
pub fn find_tool(name: &str) -> Option<PathBuf> {
    if cfg!(windows) {
        let known = FOUND.read().ok().and_then(|found| found.iter().find(|(known, _)| known == name).map(|(_, path)| path.clone()));
        if let Some(path) = known.filter(|path| path.is_file()) {
            return Some(path);
        }
        let path = search_tool(name)?;
        if let Ok(mut found) = FOUND.write() {
            found.retain(|(known, _)| known != name);
            found.push((name.to_string(), path.clone()));
        }
        return Some(path);
    }
    search_tool(name)
}

/// A new folder to search may hold a program that comes before a found one,
/// and a TeX may have come or gone.
pub fn forget_found() {
    if let Ok(mut found) = FOUND.write() {
        found.clear();
    }
    if let Ok(mut known) = TEX_BIN.write() {
        *known = None;
    }
}

fn search_tool(name: &str) -> Option<PathBuf> {
    let names = program_names(name);
    // A complete TeX wins over any other on the `PATH`. Without one, another
    // TeX the user keeps on purpose (BasicTeX, MiKTeX) still compiles.
    if cfg!(any(target_os = "macos", windows)) && tex_program(name)
        && let Some(bin) = tex_bin()
    {
        return names.iter().map(|name| bin.join(name)).find(|path| path.is_file());
    }
    search_path()
        .into_iter()
        // On Windows each folder costs one look for every ending, and many
        // usual places do not exist: one look settles those.
        .filter(|directory| !cfg!(windows) || directory.is_dir())
        .find_map(|directory| names.iter().map(|name| directory.join(name)).find(|path| path.is_file()))
}

#[cfg(not(windows))]
fn program_names(name: &str) -> Vec<String> {
    vec![name.to_string()]
}

#[cfg(windows)]
fn program_names(name: &str) -> Vec<String> {
    if Path::new(name).extension().is_some() {
        return vec![name.to_string()];
    }
    // Only what a program can start directly. `PATHEXT` also lists script
    // types, such as .vbs and .js, which cost a look in every folder and
    // which no tool here comes as.
    [".exe", ".bat", ".cmd", ".com"].iter().map(|extension| format!("{name}{extension}")).collect()
}

/// `PATH` for child processes, so that for example Pandoc finds Typst.
pub fn child_path() -> OsString {
    std::env::join_paths(search_path()).unwrap_or_default()
}

/// Makes the compilers the app starts keep their packages in `tectonic` and
/// `typst`, where the app can show and clear them, instead of in caches of
/// their own. What they downloaded before stays where it is.
pub fn set_cache_directories(tectonic: PathBuf, typst: PathBuf) {
    if let Ok(mut caches) = CACHE_DIRECTORIES.write() {
        *caches = vec![("TECTONIC_CACHE_DIR", tectonic), ("TYPST_PACKAGE_CACHE_PATH", typst)];
    }
}

/// The environment for child processes: `PATH`, and the cache folders once set.
pub fn child_env() -> Vec<(&'static str, OsString)> {
    let caches = CACHE_DIRECTORIES.read().map(|caches| caches.clone()).unwrap_or_default();
    let mut variables = vec![("PATH", child_path())];
    variables.extend(caches.into_iter().map(|(name, directory)| (name, directory.into_os_string())));
    variables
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

    #[cfg(unix)]
    #[test]
    fn only_a_complete_mactex_counts() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path().join("texlive");
        let texbin = directory.path().join("texbin");
        let basic = root.join("2026basic/bin/universal-darwin");
        programs(&basic, &["pdflatex", "tlmgr"]);
        std::os::unix::fs::symlink(&basic, &texbin).unwrap();
        // BasicTeX alone: no LaTeX for the editor.
        assert_eq!(mactex_bin_in(&texbin, &root), None);
        // A year without biber is not complete either.
        let full = root.join("2026/bin/universal-darwin");
        programs(&full, &["pdflatex", "tlmgr"]);
        assert_eq!(mactex_bin_in(&texbin, &root), None);
        // MacTeX beside BasicTeX is found, also while the link points to BasicTeX.
        programs(&full, &["biber"]);
        assert_eq!(mactex_bin_in(&texbin, &root), Some(full.clone()));
        // The newest complete year wins.
        let older = root.join("2025/bin/universal-darwin");
        programs(&older, &["pdflatex", "tlmgr", "biber"]);
        assert_eq!(mactex_bin_in(&texbin, &root), Some(full.clone()));
        // The year the link points to wins over a newer one.
        std::fs::remove_file(&texbin).unwrap();
        std::os::unix::fs::symlink(&older, &texbin).unwrap();
        assert_eq!(mactex_bin_in(&texbin, &root).map(|bin| std::fs::canonicalize(bin).unwrap()), Some(std::fs::canonicalize(&older).unwrap()));
    }

    #[test]
    fn only_texlive_counts_on_windows() {
        let directory = tempfile::tempdir().unwrap();
        let local = directory.path().join("local");
        let system = directory.path().join("texlive");
        // A half-installed TeX Live of the app and a MiKTeX do not count.
        programs(&local.join("Programs/TeXLive/bin/windows"), &["pdflatex.exe"]);
        programs(&local.join("Programs/MiKTeX/miktex/bin/x64"), &["pdflatex.exe", "miktex.exe"]);
        assert_eq!(texlive_bin_in(Some(&local), &system), None);
        let year = system.join("2025/bin/windows");
        programs(&year, &["pdflatex.exe", "tlmgr.bat"]);
        assert_eq!(texlive_bin_in(Some(&local), &system), Some(year));
        let own = local.join("Programs/TeXLive/bin/windows");
        programs(&own, &["tlmgr.bat"]);
        assert_eq!(texlive_bin_in(Some(&local), &system), Some(own));
    }

    #[test]
    fn tex_programs_are_known_with_or_without_ending() {
        assert!(tex_program("pdflatex"));
        assert!(tex_program("latexmk.exe"));
        assert!(tex_program("tlmgr.bat"));
        assert!(!tex_program("typst"));
        assert!(!tex_program("tectonic"));
    }

    #[test]
    fn added_directories_come_last_and_can_go() {
        let directory = tempfile::tempdir().unwrap();
        let name = "editor-test-tool-that-exists-nowhere-else";
        // A program on Windows has an extension, which find_tool adds.
        let file = format!("{name}{}", std::env::consts::EXE_SUFFIX);
        std::fs::write(directory.path().join(&file), "").unwrap();
        assert_eq!(find_tool(name), None);

        add_directory(directory.path().to_path_buf());
        add_directory(directory.path().to_path_buf());
        assert_eq!(find_tool(name), Some(directory.path().join(&file)));
        let path = search_path();
        assert_eq!(path.last(), Some(&directory.path().to_path_buf()));
        assert_eq!(path.iter().filter(|entry| *entry == directory.path()).count(), 1);

        remove_directory(directory.path());
        assert_eq!(find_tool(name), None);
    }

    #[test]
    fn children_get_the_cache_folders() {
        assert!(child_env().iter().any(|(name, _)| *name == "PATH"));
        set_cache_directories(PathBuf::from("/caches/tectonic"), PathBuf::from("/caches/typst"));
        let variables = child_env();
        assert!(variables.contains(&("TECTONIC_CACHE_DIR", OsString::from("/caches/tectonic"))));
        assert!(variables.contains(&("TYPST_PACKAGE_CACHE_PATH", OsString::from("/caches/typst"))));
    }
}

#[cfg(test)]
mod plain_tests {
    use super::*;

    #[test]
    fn long_windows_paths_become_plain() {
        assert_eq!(plain_path(PathBuf::from(r"\\?\C:\Users\Ada\Thesis")), PathBuf::from(r"C:\Users\Ada\Thesis"));
        assert_eq!(plain_path(PathBuf::from(r"\\?\UNC\server\share\x")), PathBuf::from(r"\\server\share\x"));
        assert_eq!(plain_path(PathBuf::from("/Users/ada/Thesis")), PathBuf::from("/Users/ada/Thesis"));
    }
}
