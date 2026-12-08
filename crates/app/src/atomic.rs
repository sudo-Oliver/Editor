//! Replaces files in one step, so that a crash or a full disk during a write
//! leaves the old file whole and never a cut-off one.

use std::{
    collections::HashMap,
    fs::{self, File},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{LazyLock, Mutex, PoisonError},
    time::{Duration, Instant, SystemTime},
};

use tempfile::NamedTempFile;

/// Hidden from the file tree and from exports, also if a crash leaves one behind.
pub const TEMP_PREFIX: &str = ".export-";
/// The random part tempfile adds to the prefix.
const TEMP_RANDOM_LENGTH: usize = 6;
/// A temp file this old belongs to no write that is still running.
const STALE_TEMP_AGE: Duration = Duration::from_secs(60 * 60);
/// How long a write of ours still explains a change the file watcher reports.
const OWN_WRITE_WINDOW: Duration = Duration::from_secs(2);

/// Files this process wrote lately, so that the watcher can tell our saves from
/// changes by other programs.
static RECENT: LazyLock<Mutex<HashMap<PathBuf, Instant>>> = LazyLock::new(Mutex::default);

/// Whether `path` is a file this process wrote a moment ago.
pub fn written_by_us(path: &Path) -> bool {
    let mut recent = RECENT.lock().unwrap_or_else(PoisonError::into_inner);
    recent.retain(|_, written| written.elapsed() < OWN_WRITE_WINDOW);
    if recent.is_empty() {
        return false;
    }
    recent.contains_key(path) || fs::canonicalize(path).is_ok_and(|path| recent.contains_key(&path))
}

pub fn write(path: &Path, contents: &[u8]) -> io::Result<()> {
    // A link stays a link, and the file behind it changes.
    let target = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    RECENT.lock().unwrap_or_else(PoisonError::into_inner).insert(target.clone(), Instant::now());
    // Renaming would replace a read-only file without asking.
    if fs::metadata(&target).is_ok_and(|metadata| metadata.permissions().readonly()) {
        return Err(io::Error::new(io::ErrorKind::PermissionDenied, "the file is read-only"));
    }
    let folder = target.parent().filter(|folder| !folder.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let mut temp = match tempfile::Builder::new().prefix(TEMP_PREFIX).tempfile_in(folder) {
        Ok(temp) => temp,
        // Some folders allow changing a file but not adding one.
        Err(error) if error.kind() == io::ErrorKind::PermissionDenied => return fs::write(&target, contents),
        Err(error) => return Err(error),
    };
    temp.write_all(contents)?;
    finish(temp, &target)
}

/// Puts a finished temp file in place, in one step. Temp files are private, so
/// the result takes the rights of the file it replaces or normal ones.
pub fn finish(temp: NamedTempFile, target: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let permissions = fs::metadata(target).map_or_else(|_| fs::Permissions::from_mode(0o644), |metadata| metadata.permissions());
        fs::set_permissions(temp.path(), permissions)?;
    }
    // Other programs write by path, so the file is opened again for the sync.
    // Windows flushes only through a handle that may write.
    #[cfg(windows)]
    fs::OpenOptions::new().write(true).open(temp.path())?.sync_all()?;
    #[cfg(not(windows))]
    File::open(temp.path())?.sync_all()?;
    // On Windows a virus scanner, OneDrive or the search index may hold the
    // file for a moment, and the rename fails until they let go.
    #[cfg(windows)]
    let temp = {
        let mut temp = temp;
        for _ in 0..10 {
            match temp.persist(target) {
                Ok(_) => return sync_folder(target),
                Err(error) if error.error.kind() == io::ErrorKind::PermissionDenied => {
                    temp = error.file;
                    std::thread::sleep(Duration::from_millis(50));
                }
                Err(error) => return Err(error.error),
            }
        }
        temp
    };
    temp.persist(target).map_err(|error| error.error)?;
    sync_folder(target)
}

fn sync_folder(target: &Path) -> io::Result<()> {
    if let Some(folder) = target.parent()
        && let Ok(folder) = File::open(folder)
    {
        folder.sync_all().ok();
    }
    Ok(())
}

/// Removes temp files a crash left in `folder`. Only names exactly as `write`
/// makes them go, and only when they are old enough to belong to no write.
pub fn sweep(folder: &Path) {
    let Ok(entries) = fs::read_dir(folder) else {
        return;
    };
    let now = SystemTime::now();
    for entry in entries.flatten() {
        let name = entry.file_name();
        let is_temp = name.to_str().and_then(|name| name.strip_prefix(TEMP_PREFIX)).is_some_and(|random| {
            random.len() == TEMP_RANDOM_LENGTH && random.bytes().all(|byte| byte.is_ascii_alphanumeric())
        });
        let stale = entry
            .metadata()
            .ok()
            .filter(|metadata| metadata.is_file())
            .and_then(|metadata| metadata.modified().ok())
            .and_then(|modified| now.duration_since(modified).ok())
            .is_some_and(|age| age >= STALE_TEMP_AGE);
        if is_temp && stale {
            fs::remove_file(entry.path()).ok();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_write_of_ours_is_known_for_a_moment() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("main.tex");
        let other = folder.path().join("other.tex");
        fs::write(&other, "x").unwrap();
        write(&path, b"text").unwrap();
        assert!(written_by_us(&path));
        assert!(!written_by_us(&other));
    }

    fn names(folder: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(folder).unwrap().map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned()).collect();
        names.sort();
        names
    }

    #[test]
    fn writes_new_and_existing_files_and_leaves_no_temp_file() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("a.tex");
        write(&path, b"one").unwrap();
        write(&path, b"two").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"two");
        assert_eq!(names(directory.path()), ["a.tex"]);
    }

    #[test]
    fn a_failed_write_keeps_the_old_file() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("a.tex");
        write(&path, b"old").unwrap();
        let mut rights = fs::metadata(&path).unwrap().permissions();
        rights.set_readonly(true);
        fs::set_permissions(&path, rights).unwrap();
        assert_eq!(write(&path, b"new").unwrap_err().kind(), io::ErrorKind::PermissionDenied);
        assert_eq!(fs::read(&path).unwrap(), b"old");
    }

    #[test]
    fn sweep_removes_only_old_temp_files() {
        let directory = tempfile::tempdir().unwrap();
        let old = SystemTime::now() - STALE_TEMP_AGE - Duration::from_secs(1);
        for name in [".export-a1B2c3", ".export-new123", ".export-toolong1", ".export-", "export-a1B2c3", "a.tex"] {
            let file = File::create(directory.path().join(name)).unwrap();
            if name != ".export-new123" {
                file.set_modified(old).unwrap();
            }
        }
        fs::create_dir(directory.path().join(".export-folder")).unwrap();
        sweep(directory.path());
        assert_eq!(names(directory.path()), [".export-", ".export-folder", ".export-new123", ".export-toolong1", "a.tex", "export-a1B2c3"]);
    }

    #[cfg(unix)]
    #[test]
    fn keeps_links_and_rights() {
        use std::os::unix::fs::PermissionsExt;
        let directory = tempfile::tempdir().unwrap();
        let real = directory.path().join("real.tex");
        let link = directory.path().join("link.tex");
        fs::write(&real, "old").unwrap();
        fs::set_permissions(&real, fs::Permissions::from_mode(0o640)).unwrap();
        std::os::unix::fs::symlink(&real, &link).unwrap();
        write(&link, b"new").unwrap();
        assert!(fs::symlink_metadata(&link).unwrap().file_type().is_symlink());
        assert_eq!(fs::read(&real).unwrap(), b"new");
        assert_eq!(fs::metadata(&real).unwrap().permissions().mode() & 0o777, 0o640);
    }

    /// Needs a nearly full disk, such as a small RAM disk:
    ///
    ///   EDITOR_FULL_DISK=/Volumes/Tiny cargo test -p app full_disk -- --ignored
    #[test]
    #[ignore]
    fn a_full_disk_keeps_the_old_file() {
        let Some(folder) = std::env::var_os("EDITOR_FULL_DISK").map(std::path::PathBuf::from) else {
            return;
        };
        let path = folder.join("thesis.tex");
        write(&path, b"the old text").unwrap();
        // Fill the rest of the disk.
        let filler = folder.join("filler");
        let mut file = File::create(&filler).unwrap();
        let block = vec![b'x'; 64 * 1024];
        while file.write_all(&block).is_ok() {}
        drop(file);
        let error = write(&path, &vec![b'y'; 4 * 1024 * 1024]).unwrap_err();
        assert_eq!(fs::read(&path).unwrap(), b"the old text", "{error}");
        assert_eq!(names(&folder).iter().filter(|name| name.starts_with(TEMP_PREFIX)).count(), 0, "no temp file stays behind");
        fs::remove_file(&filler).unwrap();
        fs::remove_file(&path).unwrap();
    }
}
