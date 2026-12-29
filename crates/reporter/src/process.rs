//! What the operating systems do differently: names, processes, signals and the start of the watcher.

use std::io;
use std::path::{Path, PathBuf};

/// A process and when it started. Only to compare: what the time counts depends on the system, but it has to stay the same
/// for each, because it is in the files of the sessions that are open during an update. (0, 0) means unknown.
pub type ProcessId = (i32, i64);

/// This program. The answer is for the start of the process: an update may replace the file later on.
pub fn program() -> io::Result<PathBuf> {
    let path = std::env::current_exe()?;
    #[cfg(target_os = "linux")]
    if let Some(name) = path.to_str().and_then(|p| p.strip_suffix(" (deleted)")) {
        return Ok(name.into()); // An update has replaced it already.
    }
    #[cfg(target_os = "macos")]
    let path = std::fs::canonicalize(&path).unwrap_or(path);
    Ok(path)
}

/// Where the program is installed.
pub fn program_in(state_dir: &Path) -> PathBuf {
    state_dir.join("bin").join(if cfg!(windows) { "claude-reporter.exe" } else { "claude-reporter" })
}

/// Whether the installation that this process belongs to has been removed since it started, folder and all: an update only replaces the file.
/// Whoever is late then must not write anything any more, or the folder that the person has removed comes back.
pub fn is_removed(state_dir: &Path) -> bool {
    program().is_ok_and(|program| was_in(&program, state_dir))
}

fn was_in(program: &Path, state_dir: &Path) -> bool {
    program_in(state_dir) == *program && program.parent().is_some_and(|bin| !bin.exists())
}

/// Whether a name can be the one of Claude Code. Its process can carry only its version as name.
fn is_claude(name: &str) -> bool {
    let name = name.to_lowercase();
    name.contains("claude") || name == "node" || name == "bun" || is_version(&name)
}

fn is_version(name: &str) -> bool {
    (2..=4).contains(&name.split('.').count()) && name.split('.').all(|part| part.parse::<i32>().is_ok_and(|n| n >= 0))
}

#[cfg(unix)]
pub use unix::*;
#[cfg(windows)]
pub use windows::*;

#[cfg(unix)]
mod unix {
    use super::*;
    use std::os::unix::process::CommandExt;
    use std::process::{Command, Stdio};

    /// Without the domain.
    pub fn machine_name() -> String {
        let mut name = [0u8; 256];
        // SAFETY: the buffer is larger than the size given, so a zero always ends it.
        unsafe { libc::gethostname(name.as_mut_ptr().cast(), name.len() - 1) };
        let text = String::from_utf8_lossy(name.split(|b| *b == 0).next().unwrap_or_default()).into_owned();
        text.split('.').next().unwrap_or_default().to_owned()
    }

    /// The ports on which programs with these names listen for this computer alone, and which process that is.
    #[cfg(target_os = "linux")]
    pub fn listeners(names: &[&str]) -> Vec<(u16, i32)> {
        // "0: 0100007F:BF40 00000000:0000 0A ... inode"; 0A means listening.
        let table = std::fs::read_to_string("/proc/net/tcp").unwrap_or_default();
        let listens = table.lines().filter_map(|line| {
            let words: Vec<&str> = line.split_ascii_whitespace().collect();
            let port = words.get(1)?.strip_prefix("0100007F:").filter(|_| words.get(3) == Some(&"0A"))?;
            Some((format!("socket:[{}]", words.get(9)?), u16::from_str_radix(port, 16).ok()?))
        });
        let listens: Vec<(String, u16)> = listens.collect();
        let mut ports = Vec::new();
        for process in std::fs::read_dir("/proc").into_iter().flatten().flatten() {
            let name = std::fs::read_to_string(process.path().join("comm")).unwrap_or_default();
            if !names.is_empty() && !names.contains(&name.trim()) {
                continue;
            }
            let Some(id) = process.file_name().to_str().and_then(|id| id.parse().ok()) else { continue };
            for file in std::fs::read_dir(process.path().join("fd")).into_iter().flatten().flatten() {
                let link = std::fs::read_link(file.path()).unwrap_or_default();
                ports.extend(listens.iter().filter(|(socket, _)| link.as_os_str() == socket.as_str()).map(|(_, port)| (*port, id)));
            }
        }
        ports
    }

    /// Only Windows and Linux are asked.
    #[cfg(not(target_os = "linux"))]
    pub fn listeners(_names: &[&str]) -> Vec<(u16, i32)> {
        Vec::new()
    }

    /// The words with which a process was started.
    #[cfg(target_os = "linux")]
    pub fn words_of(id: i32) -> Vec<String> {
        let all = std::fs::read(format!("/proc/{id}/cmdline")).unwrap_or_default();
        all.split(|b| *b == 0).filter(|w| !w.is_empty()).map(|w| String::from_utf8_lossy(w).into_owned()).collect()
    }

    #[cfg(not(target_os = "linux"))]
    pub fn words_of(_id: i32) -> Vec<String> {
        Vec::new()
    }

    /// Closing the terminal also signals this process.
    pub fn ignore_goodbyes(also_terminate: bool) {
        // SAFETY: SIG_IGN is always allowed for these.
        unsafe {
            libc::signal(libc::SIGHUP, libc::SIG_IGN);
            libc::signal(libc::SIGINT, libc::SIG_IGN);
            if also_terminate {
                libc::signal(libc::SIGTERM, libc::SIG_IGN);
            }
        }
    }

    /// Closing the terminal must not take the watcher along. The old C# reporter starts it without this after an update.
    pub fn leave_terminal() {
        // SAFETY: fails without harm if it was done already.
        unsafe { libc::setsid() };
    }

    /// Starts the watcher on its own: without our pipes, in its own session, and with normal signals.
    /// It serves all sessions, so it must not carry the mark by which T3 Code finds what belongs to one of them.
    pub fn start_watcher(program: &Path, options: &[&str], folder: &Path) -> io::Result<()> {
        let mut command = Command::new(program);
        command.arg("watch").args(options).env_remove("T3CODE_CLAUDE_CLI").current_dir(folder).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        // SAFETY: only calls that are allowed between fork and exec.
        unsafe {
            command.pre_exec(|| {
                // Closing the terminal must not take that process along.
                libc::setsid();
                for signal in [libc::SIGHUP, libc::SIGINT, libc::SIGTERM] {
                    libc::signal(signal, libc::SIG_DFL);
                }
                // Claude Code waits until nobody holds its pipes, whichever number they have.
                for file in 3..256 {
                    libc::fcntl(file, libc::F_SETFD, libc::FD_CLOEXEC);
                }
                Ok(())
            });
        }
        command.spawn().map(drop)
    }

    /// Hooks are started without a shell, so our parent is Claude Code. Anything else is not worth trusting.
    pub fn claude_process() -> ProcessId {
        // SAFETY: cannot fail.
        let parent = unsafe { libc::getppid() };
        match about(parent) {
            Some((start, names)) if names.iter().any(|n| is_claude(n)) => (parent, start),
            _ => (0, 0),
        }
    }
}

#[cfg(target_os = "linux")]
pub use linux::*;
#[cfg(target_os = "linux")]
mod linux {
    use super::*;

    /// A home folder can be shared with containers, whose processes we cannot see.
    pub fn namespace() -> String {
        let link = std::fs::read_link("/proc/self/ns/pid").unwrap_or_default();
        link.to_string_lossy().chars().filter(char::is_ascii_digit).collect()
    }

    /// The name in "stat", which is cut after 15 bytes, and what comes after it.
    fn stat(id: i32) -> Option<(String, Vec<String>)> {
        let stat = std::fs::read(format!("/proc/{id}/stat")).ok()?;
        let stat = String::from_utf8_lossy(&stat);
        // The name can contain anything.
        let (from, to) = (stat.find('(')?, stat.rfind(')')?);
        Some((stat.get(from + 1..to)?.to_owned(), stat.get(to + 2..)?.split_whitespace().map(str::to_owned).collect()))
    }

    /// Start time since boot, or None if the process is gone. The clock can be corrected, but not this,
    /// and dead processes that nobody collected still have a number.
    pub fn started(id: i32) -> Option<i64> {
        start_in(&stat(id)?.1)
    }

    fn start_in(fields: &[String]) -> Option<i64> {
        if matches!(fields.first()?.as_str(), "Z" | "X") {
            return None;
        }
        fields.get(19)?.parse().ok()
    }

    /// When it started, and its names.
    pub fn about(id: i32) -> Option<(i64, Vec<String>)> {
        let (name, fields) = stat(id)?;
        let start = start_in(&fields)?;
        let mut names = Vec::new();
        if name.len() >= 15 {
            let line = std::fs::read(format!("/proc/{id}/cmdline")).unwrap_or_default();
            for word in line.split(|b| *b == 0).take(2) {
                let word = String::from_utf8_lossy(word);
                names.extend(word.rsplit('/').next().filter(|n| n.starts_with(&name)).map(str::to_owned));
            }
        }
        names.push(name);
        Some((start, names))
    }

    pub fn is_alive((id, start): ProcessId) -> bool {
        started(id) == Some(start)
    }

    /// Who started it, if that one still runs.
    pub fn parent_of(id: i32) -> Option<ProcessId> {
        let parent = stat(id)?.1.get(1)?.parse().ok()?;
        Some((parent, started(parent)?))
    }

    /// The program that runs there.
    pub fn image_of(id: i32) -> Option<PathBuf> {
        std::fs::read_link(format!("/proc/{id}/exe")).ok()
    }

    /// For how many milliseconds the computer has been on.
    pub fn uptime() -> Option<i64> {
        let text = std::fs::read_to_string("/proc/uptime").ok()?;
        Some((text.split(' ').next()?.parse::<f64>().ok()? * 1000.0) as i64)
    }

    /// In milliseconds since 1970.
    pub fn own_start() -> Option<i64> {
        fn clock(which: libc::clockid_t) -> Option<i64> {
            let mut time = libc::timespec { tv_sec: 0, tv_nsec: 0 };
            // SAFETY: the pointer is valid.
            (unsafe { libc::clock_gettime(which, &mut time) } == 0).then_some(time.tv_sec * 1000 + time.tv_nsec / 1_000_000)
        }
        // SAFETY: cannot fail in a harmful way.
        let ticks_per_second = unsafe { libc::sysconf(libc::_SC_CLK_TCK) };
        let since_boot = started(i32::try_from(std::process::id()).ok()?)?.checked_mul(1000)?.checked_div(ticks_per_second)?;
        Some(clock(libc::CLOCK_REALTIME)? - clock(libc::CLOCK_BOOTTIME)? + since_boot)
    }
}

#[cfg(target_os = "macos")]
pub use macos::*;
#[cfg(target_os = "macos")]
mod macos {
    use super::*;

    /// Start times count from the year 1, in steps of 100 nanoseconds, as in the files of the old C# reporter.
    const TICKS_BEFORE_1970: i64 = 621_355_968_000_000_000;
    const DEAD: u32 = 5; // SZOMB

    pub fn namespace() -> String {
        String::new()
    }

    /// Err(true) means that the process exists, but we may not look at it.
    fn info(id: i32) -> Result<libc::proc_bsdinfo, bool> {
        // SAFETY: a plain structure of numbers, and the size given is its own.
        unsafe {
            let mut info: libc::proc_bsdinfo = std::mem::zeroed();
            let size = std::mem::size_of::<libc::proc_bsdinfo>() as i32;
            if libc::proc_pidinfo(id, libc::PROC_PIDTBSDINFO, 0, (&raw mut info).cast(), size) == size {
                return if info.pbi_status == DEAD { Err(false) } else { Ok(info) };
            }
        }
        Err(io::Error::last_os_error().raw_os_error() == Some(libc::EPERM))
    }

    pub fn started(id: i32) -> Option<i64> {
        let info = info(id).ok()?;
        Some(TICKS_BEFORE_1970 + (info.pbi_start_tvsec as i64) * 10_000_000 + (info.pbi_start_tvusec as i64) * 10)
    }

    fn names(id: i32) -> Vec<String> {
        fn text(chars: &[libc::c_char]) -> String {
            chars.iter().take_while(|c| **c != 0).map(|c| *c as u8 as char).collect()
        }
        let mut names = Vec::new();
        let mut path = [0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
        // SAFETY: the size given is the one of the buffer.
        let length = unsafe { libc::proc_pidpath(id, path.as_mut_ptr().cast(), path.len() as u32) };
        if let Some(path) = usize::try_from(length).ok().and_then(|l| path.get(..l)) {
            names.extend(String::from_utf8_lossy(path).rsplit('/').next().map(str::to_owned));
        }
        if let Ok(info) = info(id) {
            names.extend([text(&info.pbi_name), text(&info.pbi_comm)]);
        }
        names
    }

    pub fn about(id: i32) -> Option<(i64, Vec<String>)> {
        started(id).map(|start| (start, names(id)))
    }

    pub fn is_alive((id, start): ProcessId) -> bool {
        match started(id) {
            // Numbers are used again, so the start time has to match too.
            Some(now) => now.abs_diff(start) < 20_000_000,
            None => id != 0 && info(id).is_err_and(|exists| exists),
        }
    }

    /// Only for a T3 Code before 0.1, and those are only supported on Windows and Linux.
    pub fn image_of(_id: i32) -> Option<PathBuf> {
        None
    }

    /// Who started it, if that one still runs.
    pub fn parent_of(id: i32) -> Option<ProcessId> {
        let parent = i32::try_from(info(id).ok()?.pbi_ppid).ok()?;
        Some((parent, started(parent)?))
    }

    pub fn uptime() -> Option<i64> {
        None
    }

    /// In milliseconds since 1970.
    pub fn own_start() -> Option<i64> {
        Some((started(i32::try_from(std::process::id()).ok()?)? - TICKS_BEFORE_1970) / 10_000)
    }
}

#[cfg(windows)]
mod windows {
    use super::*;
    use std::ffi::OsString;
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use std::ptr::{null, null_mut};
    use windows_sys::Wdk::System::Threading::{NtQueryInformationProcess, ProcessBasicInformation, ProcessCommandLineInformation};
    use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ACCESS_DENIED, FARPROC, FILETIME, HANDLE, UNICODE_STRING, WAIT_OBJECT_0};
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32};
    use windows_sys::Win32::System::Console::{FreeConsole, GetStdHandle, SetConsoleCtrlHandler, SetStdHandle, CTRL_BREAK_EVENT, CTRL_C_EVENT, STD_ERROR_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE};
    use windows_sys::Win32::System::SystemInformation::{ComputerNameNetBIOS, GetComputerNameExW};
    use windows_sys::Win32::System::Threading::{
        CreateProcessW, GetCurrentProcess, GetProcessTimes, OpenProcess, QueryFullProcessImageNameW, WaitForSingleObject, CREATE_BREAKAWAY_FROM_JOB,
        CREATE_NEW_PROCESS_GROUP, DETACHED_PROCESS, PROCESS_BASIC_INFORMATION, PROCESS_INFORMATION, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, STARTUPINFOW,
    };

    /// Windows counts from 1601, in steps of 100 nanoseconds. Start times count from the year 1, as in the files of the old C# reporter.
    const TICKS_BEFORE_1601: i64 = 504_911_232_000_000_000;
    const FROM_1601_TO_1970: i64 = 116_444_736_000_000_000;

    struct Process(HANDLE);
    impl Drop for Process {
        fn drop(&mut self) {
            // SAFETY: opened by us, and closed once.
            unsafe { CloseHandle(self.0) };
        }
    }

    pub fn machine_name() -> String {
        let mut name = [0u16; 256];
        let mut size = name.len() as u32;
        // SAFETY: the size given is the one of the buffer.
        let ok = unsafe { GetComputerNameExW(ComputerNameNetBIOS, name.as_mut_ptr(), &mut size) } != 0;
        String::from_utf16_lossy(name.get(..size as usize).filter(|_| ok).unwrap_or_default())
    }

    /// Calls `tell` when Windows is about to end this process, because of a wrong access to memory or a full stack. Rust knows nothing of those.
    pub fn on_crash(tell: fn(String)) {
        use std::sync::OnceLock;
        use windows_sys::Win32::System::Diagnostics::Debug::{SetUnhandledExceptionFilter, EXCEPTION_POINTERS};
        static TELL: OnceLock<fn(String)> = OnceLock::new();
        unsafe extern "system" fn handle(about: *const EXCEPTION_POINTERS) -> i32 {
            // SAFETY: Windows gives a valid record, for as long as this runs.
            let record = unsafe { about.as_ref().and_then(|a| a.ExceptionRecord.as_ref()) };
            let (code, at) = record.map_or((0, 0), |r| (r.ExceptionCode as u32, r.ExceptionAddress as usize));
            // The program is at another place in memory each time, so the distance to a known function says more.
            let away = (at as i64).wrapping_sub(handle as *const () as usize as i64);
            // This stack can be full, so another one does the work.
            if let Some(tell) = TELL.get() {
                let text = move || tell(format!("Crash: Windows has ended the program, code {code:#010x}, {away} bytes from on_crash::handle"));
                let _ = std::thread::Builder::new().spawn(text).map(|thread| thread.join());
            }
            0 // It goes on to end.
        }
        let _ = TELL.set(tell);
        // SAFETY: the function stays for as long as the process.
        unsafe { SetUnhandledExceptionFilter(Some(handle)) };
    }

    /// For how many milliseconds the computer has been on.
    pub fn uptime() -> Option<i64> {
        // SAFETY: takes nothing and cannot fail.
        i64::try_from(unsafe { windows_sys::Win32::System::SystemInformation::GetTickCount64() }).ok()
    }

    pub fn namespace() -> String {
        String::new()
    }

    /// Closing the terminal also tells this process.
    pub fn ignore_goodbyes(_also_terminate: bool) {
        unsafe extern "system" fn handle(event: u32) -> i32 {
            if event != CTRL_C_EVENT && event != CTRL_BREAK_EVENT {
                // Windows ends this process as soon as we return, but the goodbye still has to get out.
                std::thread::sleep(std::time::Duration::from_secs(5));
            }
            1
        }
        // SAFETY: the handler stays valid as long as the program runs.
        unsafe { SetConsoleCtrlHandler(Some(handle), 1) };
    }

    /// The old C# reporter starts the watcher after an update with a hidden terminal window, which costs more memory than the watcher.
    pub fn leave_terminal() {
        // SAFETY: always allowed.
        unsafe { FreeConsole() };
    }

    /// Starts the watcher on its own. The options are plain words. The normal way would give it the pipes that Claude Code waits for.
    pub fn start_watcher(program: &Path, options: &[&str], folder: &Path) -> io::Result<()> {
        let mut line = OsString::from("\"");
        line.push(program);
        line.push("\" watch");
        for option in options {
            line.push(" ");
            line.push(option);
        }
        let (program, folder) = (wide(program.into()), wide(folder.into()));
        /// Even without inheriting, Windows can hand these three on. Afterwards we still need them, to talk to the person.
        struct Hidden([(u32, HANDLE); 3]);
        impl Drop for Hidden {
            fn drop(&mut self) {
                for (which, handle) in self.0 {
                    // SAFETY: they are what they were before.
                    unsafe { SetStdHandle(which, handle) };
                }
            }
        }
        // SAFETY: all texts end with a zero and live until the end, and the structures are plain numbers.
        unsafe {
            let _hidden = Hidden([STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE].map(|which| (which, GetStdHandle(which))));
            for which in [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
                SetStdHandle(which, null_mut());
            }
            // Claude Code can end everything in its job together with itself. Not every job lets go.
            for job in [CREATE_BREAKAWAY_FROM_JOB, 0] {
                let mut line = wide(line.clone());
                let start = STARTUPINFOW { cb: std::mem::size_of::<STARTUPINFOW>() as u32, ..std::mem::zeroed() };
                let mut made: PROCESS_INFORMATION = std::mem::zeroed();
                let flags = DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP | job;
                if CreateProcessW(program.as_ptr(), line.as_mut_ptr(), null(), null(), 0, flags, null(), folder.as_ptr(), &start, &mut made) != 0 {
                    CloseHandle(made.hThread);
                    CloseHandle(made.hProcess);
                    return Ok(());
                }
            }
        }
        Err(io::Error::last_os_error())
    }

    fn wide(text: OsString) -> Vec<u16> {
        text.encode_wide().chain([0]).collect()
    }

    /// The ports on which programs with these names listen for this computer alone, and which process that is. The library is loaded only now: hooks
    /// have to start quickly.
    pub fn listeners(names: &[&str]) -> Vec<(u16, i32)> {
        type GetExtendedTcpTable = unsafe extern "system" fn(*mut core::ffi::c_void, *mut u32, i32, u32, i32, u32) -> u32;
        const LISTENERS: i32 = 3; // TCP_TABLE_OWNER_PID_LISTENER
        const IPV4: u32 = 2;
        let mut table = vec![0u32; 1 << 12];
        // SAFETY: the names end with a zero, the type is the one that Windows documents, and the size given is the one of the buffer.
        unsafe {
            let library = LoadLibraryExW(wide("iphlpapi.dll".into()).as_ptr(), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
            let found = if library.is_null() { None } else { GetProcAddress(library, c"GetExtendedTcpTable".as_ptr().cast()) };
            let Some(get) = std::mem::transmute::<FARPROC, Option<GetExtendedTcpTable>>(found) else { return Vec::new() };
            let mut done = false;
            for _ in 0..5 {
                let mut size = u32::try_from(table.len() * 4).unwrap_or(u32::MAX);
                done = get(table.as_mut_ptr().cast(), &mut size, 0, IPV4, LISTENERS, 0) == 0;
                if done || size > 16 << 20 {
                    break;
                }
                table.resize(size as usize / 4 + 1024, 0); // It says how much it needs.
            }
            if !done {
                return Vec::new();
            }
        }
        let count = table.first().map_or(0, |n| *n as usize);
        // State, own address, own port, other address, other port, process. Addresses and ports are written as in the network.
        let rows = table.get(1..).unwrap_or_default().as_chunks::<6>().0.iter().take(count);
        let here = rows.filter(|row| row[1].to_ne_bytes() == [127, 0, 0, 1]);
        let is_it = |id: u32| names.is_empty() || i32::try_from(id).ok().and_then(|id| open(id).ok()).is_some_and(|p| names.contains(&&*name(&p)));
        here.filter(|row| is_it(row[5])).filter_map(|row| Some((u16::from_be((row[2] & 0xffff) as u16), i32::try_from(row[5]).ok()?))).collect()
    }

    /// The words with which a process was started. Only roughly: spaces between quotes also part them.
    pub fn words_of(id: i32) -> Vec<String> {
        let Ok(process) = open(id) else { return Vec::new() };
        let mut buffer = vec![0u64; 1 << 13];
        // SAFETY: Windows writes a UNICODE_STRING and then its text into our buffer, whose size is the one given.
        let text = unsafe {
            let size = (buffer.len() * 8) as u32;
            if NtQueryInformationProcess(process.0, ProcessCommandLineInformation, buffer.as_mut_ptr().cast(), size, null_mut()) != 0 {
                return Vec::new();
            }
            let text = &*buffer.as_ptr().cast::<UNICODE_STRING>();
            if text.Buffer.is_null() { String::new() } else { String::from_utf16_lossy(std::slice::from_raw_parts(text.Buffer, usize::from(text.Length) / 2)) }
        };
        text.split_whitespace().map(|word| word.trim_matches('"').to_owned()).collect()
    }

    /// Err(true) means that the process exists, but we may not look at it.
    fn open(id: i32) -> Result<Process, bool> {
        // SAFETY: no pointers.
        let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE, 0, id as u32) };
        if handle.is_null() {
            // SAFETY: always allowed.
            return Err(unsafe { GetLastError() } == ERROR_ACCESS_DENIED);
        }
        let process = Process(handle);
        // SAFETY: the handle is open. A process that has ended stays as long as somebody holds it.
        if unsafe { WaitForSingleObject(process.0, 0) } == WAIT_OBJECT_0 { Err(false) } else { Ok(process) }
    }

    fn started(process: HANDLE) -> Option<i64> {
        let zero = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
        let (mut start, mut end, mut kernel, mut user) = (zero, zero, zero, zero);
        // SAFETY: all pointers are valid.
        let ok = unsafe { GetProcessTimes(process, &mut start, &mut end, &mut kernel, &mut user) } != 0;
        ok.then_some((i64::from(start.dwHighDateTime) << 32) | i64::from(start.dwLowDateTime))
    }

    fn image(process: &Process) -> PathBuf {
        let mut path = [0u16; 1024];
        let mut size = path.len() as u32;
        // SAFETY: the size given is the one of the buffer.
        let ok = unsafe { QueryFullProcessImageNameW(process.0, 0, path.as_mut_ptr(), &mut size) } != 0;
        PathBuf::from(OsString::from_wide(path.get(..size as usize).filter(|_| ok).unwrap_or_default()))
    }

    /// The program that runs there.
    pub fn image_of(id: i32) -> Option<PathBuf> {
        Some(image(&open(id).ok()?)).filter(|path| path.is_absolute())
    }

    fn name(process: &Process) -> String {
        let path = image(process);
        let name = path.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
        name.strip_suffix(".exe").map(str::to_owned).unwrap_or(name)
    }

    fn parent(process: HANDLE) -> Option<i32> {
        // SAFETY: a plain structure of numbers, and the size given is its own.
        unsafe {
            let mut info: PROCESS_BASIC_INFORMATION = std::mem::zeroed();
            let size = std::mem::size_of::<PROCESS_BASIC_INFORMATION>() as u32;
            let status = NtQueryInformationProcess(process, ProcessBasicInformation, (&raw mut info).cast(), size, null_mut());
            if status == 0 { i32::try_from(info.InheritedFromUniqueProcessId).ok() } else { None }
        }
    }

    /// Hooks are started without a shell, so our parent is Claude Code. Anything else is not worth trusting.
    pub fn claude_process() -> ProcessId {
        fn describe(id: i32, process: &Process) -> ProcessId {
            started(process.0).map_or((0, 0), |s| (id, s + TICKS_BEFORE_1601))
        }
        fn find() -> Option<ProcessId> {
            // SAFETY: not a real handle, so it needs no closing.
            let id = parent(unsafe { GetCurrentProcess() })?;
            let process = open(id).ok()?;
            let shell = name(&process);
            if is_claude(&shell) {
                return Some(describe(id, &process));
            }
            // In case Windows needs a shell in between after all.
            if !["cmd", "powershell", "pwsh", "bash", "sh"].contains(&shell.as_str()) {
                return None;
            }
            let id = parent(process.0)?;
            let above = open(id).ok()?;
            is_claude(&name(&above)).then(|| describe(id, &above))
        }
        find().unwrap_or((0, 0))
    }

    #[cfg(test)]
    pub fn started_for_test(id: i32) -> i64 {
        started(open(id).ok().unwrap().0).unwrap() + TICKS_BEFORE_1601
    }

    pub fn is_alive((id, start): ProcessId) -> bool {
        match open(id) {
            // Numbers are used again, so the start time has to match too.
            Ok(process) => started(process.0).is_none_or(|now| (now + TICKS_BEFORE_1601).abs_diff(start) < 20_000_000),
            Err(exists) => exists,
        }
    }

    /// Who started it, if that one still runs.
    pub fn parent_of(id: i32) -> Option<ProcessId> {
        let parent = parent(open(id).ok()?.0)?;
        Some((parent, started(open(parent).ok()?.0)? + TICKS_BEFORE_1601))
    }

    /// In milliseconds since 1970.
    pub fn own_start() -> Option<i64> {
        // SAFETY: not a real handle, so it needs no closing.
        started(unsafe { GetCurrentProcess() }).map(|s| (s - FROM_1601_TO_1970) / 10_000)
    }
}

/// The start of a process, as `claude_process` would tell it.
#[cfg(test)]
pub fn started_for_test(id: i32) -> i64 {
    #[cfg(unix)]
    return started(id).unwrap();
    #[cfg(windows)]
    return windows::started_for_test(id);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_program_whose_folder_is_gone_was_removed() {
        let temp = crate::testing::TempDir::new();
        let dir = PathBuf::from(temp.path("state"));
        let program = program_in(&dir);
        std::fs::create_dir_all(program.parent().unwrap()).unwrap();
        assert!(!was_in(&program, &dir), "an update has the file away for a moment");
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(was_in(&program, &dir));
        assert!(!was_in(Path::new("/elsewhere/claude-reporter"), &dir));
    }

    #[test]
    fn claude_code_is_recognized() {
        for name in ["claude", "Claude", "node", "bun", "2.1.34", "claude-code"] {
            assert!(is_claude(name), "{name}");
        }
        for name in ["bash", "explorer", "2", "2.x", "", "nodejs", "1.2.3.4.5", "2.-1"] {
            assert!(!is_claude(name), "{name}");
        }
    }

    /// So a tunnel is found again after its port has changed.
    #[test]
    #[cfg(any(windows, target_os = "linux"))]
    fn finds_the_ports_of_a_program() {
        let (near, open) = (std::net::TcpListener::bind("127.0.0.1:0").unwrap(), std::net::TcpListener::bind("0.0.0.0:0").unwrap());
        #[cfg(windows)]
        let me = std::env::current_exe().unwrap().file_stem().unwrap().to_string_lossy().to_lowercase();
        #[cfg(target_os = "linux")]
        let me = std::fs::read_to_string("/proc/self/comm").unwrap().trim().to_owned();
        let ports_of = |names: &[&str]| listeners(names).into_iter().map(|(port, _)| port).collect::<Vec<_>>();
        let ports = ports_of(&[&me]);
        let mine = i32::try_from(std::process::id()).unwrap();
        assert!(listeners(&[&me]).contains(&(near.local_addr().unwrap().port(), mine)));
        assert!(words_of(mine).first().is_some_and(|program| program.contains("claude_reporter") || program.contains("claude-reporter")), "{:?}", words_of(mine));
        assert!(words_of(0).is_empty());
        assert!(ports.contains(&near.local_addr().unwrap().port()), "{me}: {ports:?}");
        assert!(!ports.contains(&open.local_addr().unwrap().port()), "only what this computer alone can reach");
        assert!(ports_of(&[]).contains(&near.local_addr().unwrap().port()), "without a name, everybody counts");
        assert!(ports_of(&["no-such-program"]).is_empty());
    }

    #[test]
    fn this_process_started_just_now() {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64;
        let start = own_start().unwrap();
        assert!((-50..600_000).contains(&(now - start)), "{start} {now}");
        assert!(!machine_name().is_empty());
        assert!(!is_alive((0, 0)));
    }
}
