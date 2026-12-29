//! Opens a session in T3 Code, for the app and for the helper of the plugin, and a pull request in the person's own browser when they click on it. The
//! links come from the network, so nothing but these two forms is ever opened.

use std::sync::mpsc::{channel, Receiver, RecvTimeoutError};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

const APP: &str = "t3code://threads/";

/// T3 Code runs its own server as a plain Node program with this variable. Whoever inherited it would start T3 Code like that too: it would
/// end at once and open nothing.
const AS_NODE: &str = "ELECTRON_RUN_AS_NODE";

/// Who took the link. A program that took it can still fail later.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Opened {
    App,
    /// T3 Code's program is not known to this computer. Its website could show the thread, but nothing goes to the internet from here.
    Nobody,
}

/// Opens what `Session::t3_link` gives, and returns at once. The second half of a double-click does nothing.
pub fn open_link(link: &str) {
    static LAST: Mutex<Option<(String, Instant)>> = Mutex::new(None);
    let mut last = LAST.lock().unwrap_or_else(PoisonError::into_inner);
    if !is_again(last.as_ref(), link) {
        *last = Some((link.to_owned(), Instant::now()));
        let _ = start(link);
    }
}

fn is_again(last: Option<&(String, Instant)>, link: &str) -> bool {
    last.is_some_and(|(before, at)| before == link && at.elapsed() < Duration::from_secs(1))
}

/// The same, but waits for the answer of the system.
pub fn open_link_and_wait(link: &str) -> Opened {
    let Some(answer) = start(link) else { return Opened::Nobody };
    match answer.recv_timeout(PATIENCE) {
        Ok(opened) => opened,
        Err(RecvTimeoutError::Timeout) => Opened::App, // Still at it.
        Err(RecvTimeoutError::Disconnected) => Opened::Nobody,
    }
}

const PATIENCE: Duration = Duration::from_secs(5);

/// Shows a pull request in the browser, only after a click of the person on its address. We ourselves connect to nobody.
pub fn open_pull(link: &str) -> Opened {
    if !is_pull(link) {
        return Opened::Nobody;
    }
    match in_background(link.to_owned(), system::browse).map(|answer| answer.recv_timeout(PATIENCE)) {
        Some(Ok(opened)) => opened,
        Some(Err(RecvTimeoutError::Timeout)) => Opened::App,
        _ => Opened::Nobody,
    }
}

/// A plain address without a user name, an option or anything else that could mean more than it shows.
fn is_pull(link: &str) -> bool {
    crate::pull_link(link) == Some(link) && link.bytes().all(|b| b.is_ascii_alphanumeric() || b"-._~/:%+".contains(&b)) && !link.contains("..")
}

/// None if it is not such a link.
fn start(link: &str) -> Option<Receiver<Opened>> {
    let ids = ids(link)?;
    in_background(format!("{APP}{ids}"), system::open)
}

fn in_background(link: String, open: fn(&str) -> bool) -> Option<Receiver<Opened>> {
    let (tell, answer) = channel();
    // Starting a program can take seconds, and loads parts of Windows that need a normal stack.
    let work = move || {
        let _ = tell.send(if open(&link) { Opened::App } else { Opened::Nobody });
    };
    std::thread::Builder::new().stack_size(1024 * 1024).spawn(work).ok()?;
    Some(answer)
}

/// "environment/thread", both percent-encoded. No dots, or it could lead to another page.
fn ids(link: &str) -> Option<&str> {
    let ids = link.strip_prefix(APP)?;
    let (environment, thread) = ids.split_once('/')?;
    let fine = |id: &str| (1..=2400).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_~%".contains(&b));
    (fine(environment) && fine(thread)).then_some(ids)
}

/// A function of Windows, only loaded now: otherwise every hook would load its library when it starts.
#[cfg(windows)]
pub use system::function;

#[cfg(windows)]
mod system {
    use super::AS_NODE;
    use std::mem::{size_of, transmute, zeroed};
    use std::ptr::{null, null_mut};

    use windows_sys::Win32::Foundation::{ERROR_SUCCESS, FARPROC};
    use windows_sys::Win32::System::Com::{COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE};
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32};
    use windows_sys::Win32::System::Registry::{HKEY, HKEY_CLASSES_ROOT, KEY_READ};
    use windows_sys::Win32::UI::Shell::{SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW};
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    type CoInitializeEx = unsafe extern "system" fn(*const core::ffi::c_void, u32) -> i32;
    type CoUninitialize = unsafe extern "system" fn();
    type RegOpenKeyExW = unsafe extern "system" fn(HKEY, *const u16, u32, u32, *mut HKEY) -> u32;
    type RegCloseKey = unsafe extern "system" fn(HKEY) -> u32;
    type ShellExecuteExW = unsafe extern "system" fn(*mut SHELLEXECUTEINFOW) -> i32;

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain([0]).collect()
    }

    /// A function of Windows, only loaded now: otherwise every hook would load all of these libraries when it starts.
    pub fn function(library: &str, name: &core::ffi::CStr) -> FARPROC {
        // SAFETY: both names end with a zero. The library is never unloaded, so its functions stay valid.
        unsafe {
            let library = LoadLibraryExW(wide(library).as_ptr(), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
            if library.is_null() { None } else { GetProcAddress(library, name.as_ptr().cast()) }
        }
    }

    pub fn open(link: &str) -> bool {
        is_installed() && browse(link)
    }

    /// With whatever program the person has for such links.
    pub fn browse(link: &str) -> bool {
        std::env::remove_var(AS_NODE); // What we start inherits our variables. On Windows, this is safe at any time.
        // SAFETY: these are the types that Windows documents for these names.
        let (start, stop) = unsafe {
            (transmute::<FARPROC, Option<CoInitializeEx>>(function("ole32.dll", c"CoInitializeEx")), transmute::<FARPROC, Option<CoUninitialize>>(function("ole32.dll", c"CoUninitialize")))
        };
        // SAFETY: belongs to the last lines, on the same thread.
        let ready = start.is_some_and(|start| unsafe { start(null(), (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32) } >= 0);
        let opened = execute(link);
        if let (true, Some(stop)) = (ready, stop) {
            // SAFETY: as above.
            unsafe { stop() };
        }
        opened
    }

    /// Otherwise Windows would offer to search its store for a program.
    fn is_installed() -> bool {
        let name = wide(r"t3code\shell\open\command");
        let mut key = null_mut();
        // SAFETY: these are the types that Windows documents for these names. The name ends with a zero, and an opened key is closed once.
        unsafe {
            let open = transmute::<FARPROC, Option<RegOpenKeyExW>>(function("advapi32.dll", c"RegOpenKeyExW"));
            let found = open.is_some_and(|open| open(HKEY_CLASSES_ROOT, name.as_ptr(), 0, KEY_READ, &mut key) == ERROR_SUCCESS);
            if let (true, Some(close)) = (found, transmute::<FARPROC, Option<RegCloseKey>>(function("advapi32.dll", c"RegCloseKey"))) {
                close(key);
            }
            found
        }
    }

    fn execute(link: &str) -> bool {
        // SAFETY: this is the type that Windows documents for this name.
        let Some(shell_execute) = (unsafe { transmute::<FARPROC, Option<ShellExecuteExW>>(function("shell32.dll", c"ShellExecuteExW")) }) else { return false };
        let (verb, link) = (wide("open"), wide(link));
        // SAFETY: zeros are valid in all fields, and both strings end with a zero and outlive the call.
        unsafe {
            let mut info: SHELLEXECUTEINFOW = zeroed();
            info.cbSize = size_of::<SHELLEXECUTEINFOW>() as u32;
            // This thread ends right afterwards, so it must be done by then.
            info.fMask = SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI;
            info.lpVerb = verb.as_ptr();
            info.lpFile = link.as_ptr();
            info.nShow = SW_SHOWNORMAL;
            shell_execute(&mut info) != 0
        }
    }
}

#[cfg(target_os = "macos")]
mod system {
    use super::AS_NODE;
    use std::process::{Command, Stdio};

    pub use open as browse;

    /// It fails if no program is there for such a link.
    pub fn open(link: &str) -> bool {
        Command::new("/usr/bin/open").arg(link).env_remove(AS_NODE).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
mod system {
    use super::AS_NODE;
    use std::process::{Command, Stdio};

    pub fn open(link: &str) -> bool {
        let known = Command::new("xdg-mime").args(["query", "default", "x-scheme-handler/t3code"]).stdin(Stdio::null()).stderr(Stdio::null()).output();
        known.is_ok_and(|known| !known.stdout.trim_ascii().is_empty()) && browse(link)
    }

    pub fn browse(link: &str) -> bool {
        // Older xdg-open versions take "t3code:" for a file, because of the digit.
        [&["gio", "open"][..], &["xdg-open"]].iter().any(|program| {
            Command::new(program[0]).args(&program[1..]).arg(link).env_remove(AS_NODE).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_double_click_opens_a_chat_once() {
        let now = Some(("t3code://threads/a/b".to_owned(), Instant::now()));
        assert!(is_again(now.as_ref(), "t3code://threads/a/b"));
        assert!(!is_again(now.as_ref(), "t3code://threads/a/c") && !is_again(None, "t3code://threads/a/b"));
        let before = now.and_then(|(link, at)| Some((link, at.checked_sub(Duration::from_secs(2))?)));
        assert!(!is_again(before.as_ref(), "t3code://threads/a/b"));
    }

    #[test]
    fn only_addresses_of_pull_requests_are_shown() {
        for good in ["https://github.com/me/blog/pull/12", "http://git.lan:3000/a/b/pulls/3", "https://gitlab.lan/a/b/-/merge_requests/3"] {
            assert!(is_pull(good), "{good}");
        }
        for bad in ["https://github.com/me/blog", "https://a@b.lan/x/pull/1", "https://b.lan/x/pull/1?a=b", "https://b.lan/x/pull/1/files", "https://b.lan/../pull/1", "https://b.lan/&calc/pull/1",
            "file:///x/pull/1", "calc.exe", " https://b.lan/x/pull/1", "-https://b.lan/x/pull/1", ""] {
            assert!(!is_pull(bad), "{bad}");
            assert_eq!(Opened::Nobody, open_pull(bad));
        }
    }

    #[test]
    fn only_links_to_threads_are_opened() {
        assert_eq!(ids("t3code://threads/a-1/b_2%2E"), Some("a-1/b_2%2E"));
        for bad in ["t3code://threads/a", "t3code://threads/a/", "t3code://threads//b", "t3code://threads/a/b/c", "t3code://threads/a/..", "t3code://threads/a/b?c", "t3code://threads/a/b\" c", "t3code://settings/a/b", "file:///etc/passwd", "calc.exe", ""] {
            assert_eq!(ids(bad), None, "{bad}");
        }
        assert_eq!(open_link_and_wait("calc.exe"), Opened::Nobody);
    }
}
