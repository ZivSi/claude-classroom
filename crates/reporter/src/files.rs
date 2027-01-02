//! Writing, locking and installing files, so that a crash or another process cannot leave them damaged.

use crate::process;
use std::borrow::Cow;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// Most texts are fine, and to find that out is much quicker than to repair them.
pub fn text_of(bytes: &[u8]) -> Cow<'_, str> {
    std::str::from_utf8(bytes).map_or_else(|_| String::from_utf8_lossy(bytes), Cow::Borrowed)
}

fn with_ending(path: &Path, ending: &str) -> PathBuf {
    let mut longer = path.as_os_str().to_owned();
    longer.push(ending);
    longer.into()
}

/// Whether the next change of a file will surely have another date than this one.
pub fn is_settled(changed: SystemTime) -> bool {
    changed.elapsed().is_ok_and(|age| age > Duration::from_secs(2))
}

/// Replaces a file in one step, so a crash cannot leave it half written, and neither can a power cut. Follows symbolic links.
pub fn write_file(path: &Path, text: &str, secret: bool) -> io::Result<()> {
    write(path, text, secret, true, &|| true)
}

/// Only if this is still true once all is on the disk, right before it takes the place of the old file. Ok(false): it was not.
pub fn write_file_if(path: &Path, text: &str, is_still: &dyn Fn() -> bool) -> io::Result<bool> {
    match write(path, text, true, true, is_still) {
        Err(e) if e.kind() == io::ErrorKind::Interrupted => Ok(false),
        result => result.map(|()| true),
    }
}

/// Does not wait for the disk. For hooks, and for what is written again soon: after a power cut, the file can be empty.
pub fn write_file_quickly(path: &Path, text: &str, secret: bool) -> io::Result<()> {
    write(path, text, secret, false, &|| true)
}

fn write(path: &Path, text: &str, secret: bool, lasts: bool, is_still: &dyn Fn() -> bool) -> io::Result<()> {
    // What is written quickly is ours alone, so nobody has put a link there.
    let is_link = lasts && std::fs::symlink_metadata(path).is_ok_and(|m| m.is_symlink());
    let target = if is_link { std::fs::canonicalize(path).unwrap_or_else(|_| path.into()) } else { path.into() };
    // Hooks run at the same time, so each needs its own temporary file.
    let temp = with_ending(&target, &format!(".{}.classroom-tmp", std::process::id()));
    let result = fill(&temp, &target, text, secret, lasts).and_then(|()| if is_still() { replace(&temp, &target) } else { Err(io::ErrorKind::Interrupted.into()) });
    if result.is_err() {
        let _ = std::fs::remove_file(&temp); // The first problem matters more.
    }
    result
}

fn fill(temp: &Path, target: &Path, text: &str, secret: bool, lasts: bool) -> io::Result<()> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    let mut file;
    #[cfg(unix)]
    {
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        options.mode(0o600);
        file = options.open(temp)?;
        if let (false, Ok(before)) = (secret, std::fs::metadata(target)) {
            file.set_permissions(std::fs::Permissions::from_mode(before.permissions().mode() & 0o777))?;
        }
    }
    #[cfg(windows)]
    {
        let _ = (target, secret); // The folder says who may read it.
        file = options.open(temp)?;
    }
    file.write_all(text.as_bytes())?;
    if lasts { file.sync_all() } else { Ok(()) }
}

fn replace(temp: &Path, target: &Path) -> io::Result<()> {
    let mut tries = 0;
    loop {
        match std::fs::rename(temp, target) {
            // On Windows, someone else can have it open for a moment.
            Err(_) if cfg!(windows) && tries < 10 => {
                tries += 1;
                std::thread::sleep(Duration::from_millis(20));
            }
            result => return result,
        }
    }
}

/// For what would be written anew if it could not be read: a virus scanner can have it open for a moment.
pub fn read_patiently(path: &Path) -> io::Result<Vec<u8>> {
    let mut tries = 0;
    loop {
        match std::fs::read(path) {
            Err(e) if e.kind() != io::ErrorKind::NotFound && tries < 5 => {
                tries += 1;
                std::thread::sleep(Duration::from_millis(200));
            }
            result => return result,
        }
    }
}

/// Like `lock_file`, in a folder that is nearly always there already.
pub fn lock_in_folder(path: &Path) -> io::Result<Option<std::fs::File>> {
    match (lock_file(path), path.parent()) {
        (Err(e), Some(folder)) if e.kind() == io::ErrorKind::NotFound => std::fs::create_dir_all(folder).and_then(|()| lock_file(path)),
        (result, _) => result,
    }
}

/// Lets only one process at a time hold a file. None if somebody else holds it.
pub fn lock_file(path: &Path) -> io::Result<Option<std::fs::File>> {
    let mut options = std::fs::OpenOptions::new();
    options.read(true).write(true).create(true).truncate(false);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const IN_USE: [i32; 2] = [32, 33];
        match options.share_mode(0).open(path) {
            Ok(file) => Ok(Some(file)),
            Err(e) if e.raw_os_error().is_some_and(|c| IN_USE.contains(&c)) => Ok(None),
            Err(e) => Err(e),
        }
    }
    #[cfg(unix)]
    {
        let file = options.open(path)?;
        match file.try_lock() {
            Err(std::fs::TryLockError::WouldBlock) => Ok(None),
            // Some network drives cannot lock. Better that than nothing at all.
            _ => Ok(Some(file)),
        }
    }
}

/// Absolute and without "..", but links stay.
pub fn full_path(path: &str) -> io::Result<String> {
    if path.is_empty() {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "The path is empty."));
    }
    #[cfg(windows)]
    {
        Ok(std::path::absolute(path)?.to_string_lossy().into_owned())
    }
    #[cfg(unix)]
    {
        let whole = if path.starts_with('/') { path.to_owned() } else { format!("{}/{path}", std::env::current_dir()?.to_string_lossy()) };
        let mut parts: Vec<&str> = Vec::new();
        for part in whole.split('/') {
            match part {
                "" | "." => {}
                ".." => drop(parts.pop()),
                part => parts.push(part),
            }
        }
        let end = if !parts.is_empty() && (whole.ends_with('/') || whole.ends_with("/.") || whole.ends_with("/..")) { "/" } else { "" };
        Ok(format!("/{}{end}", parts.join("/")))
    }
}

/// Whether two paths lead to the same place, as far as their names tell.
pub fn paths_equal(a: &str, b: &str) -> bool {
    let whole = |path: &str| {
        let path = full_path(path).ok()?;
        let path = path.trim_end_matches(std::path::is_separator);
        Some(if cfg!(windows) { path.to_lowercase() } else { path.to_owned() })
    };
    whole(a).is_some_and(|a| Some(a) == whole(b))
}

/// Copies only the bytes: marks of a download stay behind. The person already agreed to run and install this program,
/// and Windows would ask again in the middle of a Claude Code session.
fn copy_program(from: &Path, to: &Path) -> io::Result<()> {
    let bytes = std::fs::read(from)?;
    let _ = std::fs::remove_file(to);
    std::fs::write(to, bytes)?;
    #[cfg(unix)]
    std::fs::set_permissions(to, std::os::unix::fs::PermissionsExt::from_mode(0o755))?;
    Ok(())
}

/// Hooks hold a full path, so the program must not stay in a Downloads folder.
pub fn copy_to_stable_place(state_dir: &Path) -> io::Result<PathBuf> {
    let current = process::program()?;
    let target = process::program_in(state_dir);
    let folder = target.parent().unwrap_or(state_dir);
    if paths_equal(&current.to_string_lossy(), &target.to_string_lossy()) {
        return Ok(target);
    }
    std::fs::create_dir_all(folder)?;
    // A hook may be running the old copy: replacing its directory entry works, writing into the file does not.
    let fresh = with_ending(&target, ".new");
    let result = copy_program(&current, &fresh).and_then(|()| put_in_place(&fresh, &target, folder));
    if result.is_err() {
        let _ = std::fs::remove_file(&fresh); // Half a program only takes the space of a disk that is full.
    }
    result.map(|()| target)
}

fn put_in_place(fresh: &Path, target: &Path, folder: &Path) -> io::Result<()> {
    #[cfg(windows)]
    if target.exists() {
        // Windows allows renaming a running program, but not deleting it. Clean up the ones from earlier updates.
        for old in std::fs::read_dir(folder)?.flatten().filter(|f| f.path().extension().is_some_and(|e| e == "old")) {
            let _ = std::fs::remove_file(old.path()); // It can still be running.
        }
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos();
        let old = with_ending(target, &format!(".{now}.old"));
        std::fs::rename(target, &old)?;
        // A virus scanner can hold the new one for a moment, and the hooks need one of the two.
        return replace(fresh, target).inspect_err(|_| drop(std::fs::rename(&old, target)));
    }
    let _ = folder;
    replace(fresh, target)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::testing::TempDir;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn a_file_is_replaced_through_a_link_and_keeps_its_rights() {
        let temp = TempDir::new();
        let (path, link) = (temp.path("a.json"), PathBuf::from(temp.path("link.json")));
        std::fs::write(&path, "old").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o640)).unwrap();
        std::os::unix::fs::symlink(&path, &link).unwrap();
        write_file(&link, "{}", false).unwrap();
        assert!(std::fs::symlink_metadata(&link).unwrap().is_symlink());
        assert_eq!("{}", std::fs::read_to_string(&path).unwrap());
        assert_eq!(0o640, std::fs::metadata(&path).unwrap().permissions().mode() & 0o777);
    }

    #[test]
    fn paths_become_whole() {
        for (path, expected) in [("/a/../b/./c//d", "/b/c/d"), ("/a/", "/a/"), ("/..", "/"), ("/", "/")] {
            assert_eq!(expected, full_path(path).unwrap());
        }
        assert!(full_path("x").unwrap().ends_with("/x") && full_path("").is_err());
    }
}
