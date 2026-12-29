//! Starts the helper when the person signs in, so that the page opens in T3 Code before any session has run. Without rights of an
//! administrator, and without a window.

use crate::process;
use std::io;
use std::path::Path;

/// What is started: it starts the helper on its own and ends at once.
pub const COMMAND: [&str; 2] = ["plugin", "start"];

pub fn set(state_dir: &Path) -> io::Result<()> {
    system::set(state_dir, &process::program_in(state_dir))
}

/// Fine if there is none.
pub fn remove(state_dir: &Path) -> io::Result<()> {
    system::remove(state_dir)
}

pub fn is_set() -> bool {
    system::is_set()
}

/// It is set, but the person switched it off in the Task Manager, or a cleaning program did.
pub fn is_blocked() -> bool {
    #[cfg(windows)]
    return system::is_set() && system::is_blocked();
    #[cfg(not(windows))]
    false
}

#[cfg(unix)]
fn remove_file(path: &Path) -> io::Result<()> {
    match std::fs::remove_file(path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// A list of programs in the registry. Windows would open a terminal window for ours, so a copy of it says that it needs none.
#[cfg(windows)]
mod system {
    use std::io;
    use std::os::windows::ffi::OsStrExt;
    use std::path::{Path, PathBuf};
    use std::ptr::null_mut;
    use classroom_core::links::function;
    use core::ffi::c_void;
    use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_PROC_NOT_FOUND, ERROR_SUCCESS, FARPROC};
    use windows_sys::Win32::System::Registry::{HKEY, HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_BINARY, RRF_RT_REG_SZ};

    /// These three as Windows has them, but not in the list of what each hook loads.
    macro_rules! late {
        ($(fn $name:ident($($arg:ident: $kind:ty),*);)*) => { $(
            #[allow(non_snake_case)]
            unsafe fn $name($($arg: $kind),*) -> u32 {
                type Function = unsafe extern "system" fn($($kind),*) -> u32;
                let name = std::ffi::CStr::from_bytes_with_nul(concat!(stringify!($name), "\0").as_bytes()).unwrap_or_default();
                let found = std::mem::transmute::<FARPROC, Option<Function>>(function("advapi32.dll", name));
                found.map_or(ERROR_PROC_NOT_FOUND, |call| call($($arg),*))
            }
        )* };
    }
    late! {
        fn RegSetKeyValueW(key: HKEY, place: *const u16, name: *const u16, kind: u32, data: *const c_void, size: u32);
        fn RegDeleteKeyValueW(key: HKEY, place: *const u16, name: *const u16);
        fn RegGetValueW(key: HKEY, place: *const u16, name: *const u16, flags: u32, kind: *mut u32, data: *mut c_void, size: *mut u32);
    }

    const PLACE: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    const NAME: &str = "ClaudeClassroomPlugin";

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain([0]).collect()
    }

    fn starter(state_dir: &Path) -> PathBuf {
        state_dir.join("bin").join("claude-classroom-start.exe")
    }

    pub fn set(state_dir: &Path, program: &Path) -> io::Result<()> {
        let starter = starter(state_dir);
        let mut bytes = std::fs::read(program)?;
        super::without_console(&mut bytes).ok_or_else(|| io::Error::other("this program has an unexpected form"))?;
        if std::fs::read(&starter).ok().as_ref() != Some(&bytes) {
            std::fs::write(&starter, bytes)?;
        }
        let mut line: Vec<u16> = vec![u16::from(b'"')];
        line.extend(starter.as_os_str().encode_wide());
        line.extend(wide(&format!("\" {}", super::COMMAND.join(" "))));
        let size = u32::try_from(line.len() * 2).map_err(io::Error::other)?;
        // SAFETY: all texts end with a zero, and the size is the one of the line in bytes.
        let result = unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, wide(PLACE).as_ptr(), wide(NAME).as_ptr(), REG_SZ, line.as_ptr().cast(), size) };
        if result == ERROR_SUCCESS { Ok(()) } else { Err(io::Error::from_raw_os_error(result as i32)) }
    }

    pub fn remove(state_dir: &Path) -> io::Result<()> {
        let _ = std::fs::remove_file(starter(state_dir)); // Alone, it does nothing.
        // SAFETY: both texts end with a zero.
        let result = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, wide(PLACE).as_ptr(), wide(NAME).as_ptr()) };
        if matches!(result, ERROR_SUCCESS | ERROR_FILE_NOT_FOUND) { Ok(()) } else { Err(io::Error::from_raw_os_error(result as i32)) }
    }

    pub fn is_set() -> bool {
        // SAFETY: both texts end with a zero, and nothing is asked for but whether it exists.
        unsafe { RegGetValueW(HKEY_CURRENT_USER, wide(PLACE).as_ptr(), wide(NAME).as_ptr(), RRF_RT_REG_SZ, null_mut(), null_mut(), null_mut()) == ERROR_SUCCESS }
    }

    /// Windows keeps the choice in another place: a few bytes, and an odd first one means off.
    pub fn is_blocked() -> bool {
        let (mut bytes, mut size) = ([0u8; 64], 64);
        let place = wide(r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run");
        // SAFETY: both texts end with a zero, and the size is the one of the buffer.
        let result = unsafe { RegGetValueW(HKEY_CURRENT_USER, place.as_ptr(), wide(NAME).as_ptr(), RRF_RT_REG_BINARY, null_mut(), bytes.as_mut_ptr().cast(), &mut size) };
        result == ERROR_SUCCESS && size > 0 && bytes[0] & 1 == 1
    }
}

/// Turns a Windows terminal program into one without a terminal: a number in its head says which it is. None if it is something else.
#[cfg(any(windows, test))]
fn without_console(program: &mut [u8]) -> Option<()> {
    const WINDOW: [u8; 2] = [2, 0];
    const TERMINAL: [u8; 2] = [3, 0];
    let start = u32::from_le_bytes(*program.get(0x3c..)?.first_chunk()?) as usize;
    let kind = start.checked_add(24 + 68)?;
    if program.get(start..start.checked_add(4)?)? != b"PE\0\0" {
        return None;
    }
    let kind = program.get_mut(kind..)?.first_chunk_mut::<2>()?;
    if *kind != TERMINAL && *kind != WINDOW {
        return None;
    }
    *kind = WINDOW;
    Some(())
}

/// A file that macOS reads when the person signs in.
#[cfg(target_os = "macos")]
mod system {
    use crate::files::write_file;
    use crate::local_files;
    use std::io;
    use std::path::{Path, PathBuf};

    const NAME: &str = "claude-classroom.plugin";

    fn file() -> PathBuf {
        local_files::home().join("Library/LaunchAgents").join(format!("{NAME}.plist"))
    }

    pub fn set(_: &Path, program: &Path) -> io::Result<()> {
        let file = file();
        std::fs::create_dir_all(file.parent().unwrap_or(&file))?;
        write_file(&file, &super::plist(NAME, &program.to_string_lossy()), false)
    }

    pub fn remove(_: &Path) -> io::Result<()> {
        super::remove_file(&file())
    }

    pub fn is_set() -> bool {
        file().exists()
    }
}

#[cfg(any(target_os = "macos", test))]
fn plist(name: &str, program: &str) -> String {
    let safe = |text: &str| text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    let words: String = std::iter::once(program).chain(COMMAND).map(|word| format!("<string>{}</string>", safe(word))).collect();
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
        <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
        <plist version=\"1.0\"><dict>\n<key>Label</key><string>{name}</string>\n<key>ProgramArguments</key><array>{words}</array>\n\
        <key>RunAtLoad</key><true/>\n<key>AbandonProcessGroup</key><true/>\n</dict></plist>\n"
    )
}

/// A file that the desktops of Linux read when the person signs in.
#[cfg(all(unix, not(target_os = "macos")))]
mod system {
    use crate::files::write_file;
    use crate::local_files;
    use std::io;
    use std::path::{Path, PathBuf};

    fn file() -> PathBuf {
        let folder = local_files::variable("XDG_CONFIG_HOME").map(PathBuf::from).filter(|p| p.is_absolute());
        folder.unwrap_or_else(|| local_files::home().join(".config")).join("autostart/claude-classroom-plugin.desktop")
    }

    pub fn set(_: &Path, program: &Path) -> io::Result<()> {
        let file = file();
        std::fs::create_dir_all(file.parent().unwrap_or(&file))?;
        write_file(&file, &super::desktop_entry(&program.to_string_lossy()), false)
    }

    pub fn remove(_: &Path) -> io::Result<()> {
        super::remove_file(&file())
    }

    pub fn is_set() -> bool {
        file().exists()
    }
}

#[cfg(any(all(unix, not(target_os = "macos")), test))]
fn desktop_entry(program: &str) -> String {
    // Within quotes, these need a backslash, which itself needs one in such a file.
    let mut path = String::new();
    for c in program.chars() {
        match c {
            '\\' => path += "\\\\\\\\",
            '"' | '`' | '$' => path.extend(['\\', '\\', c]),
            '%' => path += "%%",
            c => path.push(c),
        }
    }
    format!("[Desktop Entry]\nType=Application\nName=Claude Classroom plugin\nExec=\"{path}\" {}\nNoDisplay=true\nTerminal=false\n", COMMAND.join(" "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_terminal_program_becomes_one_without() {
        let mut program = vec![0; 300];
        program[0x3c] = 0x80;
        program[0x80..0x84].copy_from_slice(b"PE\0\0");
        assert_eq!(None, without_console(&mut program));
        program[0x80 + 92] = 3;
        without_console(&mut program).unwrap();
        assert_eq!(2, program[0x80 + 92]);
        without_console(&mut program).unwrap();
        for wrong in [&mut b"MZ"[..].to_vec(), &mut vec![0xff; 100], &mut program[..200].to_vec()] {
            assert_eq!(None, without_console(wrong));
        }
    }

    #[test]
    fn strange_paths_are_safe() {
        assert!(desktop_entry("/a b/$x\"%").contains("Exec=\"/a b/\\\\$x\\\\\"%%\" plugin start\n"));
        assert!(plist("n", "/a&<b>").contains("<string>/a&amp;&lt;b&gt;</string><string>plugin</string><string>start</string>"));
    }
}
