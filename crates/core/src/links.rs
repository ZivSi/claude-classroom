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

#[cfg(windows)]
use front::show;
#[cfg(not(windows))]
use system::browse as show;

/// Shows a pull request in the browser, only after a click of the person on its address. We ourselves connect to nobody.
pub fn open_pull(link: &str) -> Opened {
    if !is_pull(link) {
        return Opened::Nobody;
    }
    match in_background(link.to_owned(), show).map(|answer| answer.recv_timeout(PATIENCE)) {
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

/// A window of the browser.
#[cfg(any(windows, test))]
#[derive(Debug, PartialEq)]
struct Window {
    handle: isize,
    title: String,
}

/// Which one shows the link: it is new or has another title since the click. Both lists begin with the frontmost. A title that names the pull request is
/// sure. A page that loads slowly or wants a login does not, and one that was open already changes nothing: these only count after a while.
#[cfg(any(windows, test))]
fn chosen<'a>(before: &[Window], now: &'a [Window], link: &str, waited: Duration) -> Option<&'a Window> {
    let mut parts = link.rsplit('/');
    let number = parts.next()?;
    let project = parts.skip(1).find(|part| *part != "-")?;
    let names_it = |w: &Window| w.title.contains(project) && w.title.split(|c: char| !c.is_ascii_digit()).any(|n| n == number);
    let mut fresh = now.iter().filter(|w| !before.contains(w));
    let sure = fresh.clone().find(|w| names_it(w));
    sure.or_else(|| fresh.next().filter(|_| waited >= Duration::from_millis(600)))
        .or_else(|| now.iter().find(|w| names_it(w)).or(now.first()).filter(|_| waited >= Duration::from_millis(1500)))
}

/// The helper has no window, so Windows does not let the browser that it calls come to the front: that would only blink in the taskbar.
#[cfg(windows)]
mod front {
    use super::system::{browse, function, wide};
    use super::{chosen, Window};
    use core::ffi::c_void;
    use std::mem::{size_of, transmute, zeroed};
    use std::sync::OnceLock;
    use std::thread::sleep;
    use std::time::{Duration, Instant};

    use windows_sys::Win32::Foundation::{FARPROC, HANDLE, HWND, LPARAM};
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::INPUT;
    use windows_sys::Win32::UI::Shell::{ASSOCF_IS_PROTOCOL, ASSOCSTR_EXECUTABLE};
    use windows_sys::Win32::UI::WindowsAndMessaging::{GWL_EXSTYLE, GW_OWNER, SW_RESTORE, WNDENUMPROC, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST};

    /// As Windows has them, but not in the list of what each hook loads. One that is missing does nothing and returns zero.
    macro_rules! late {
        ($($library:literal: fn $name:ident($($arg:ident: $kind:ty),*) -> $result:ty;)*) => { $(
            #[allow(non_snake_case)]
            unsafe fn $name($($arg: $kind),*) -> $result {
                static PLACE: OnceLock<FARPROC> = OnceLock::new();
                type Function = unsafe extern "system" fn($($kind),*) -> $result;
                let name = std::ffi::CStr::from_bytes_with_nul(concat!(stringify!($name), "\0").as_bytes()).unwrap_or_default();
                let found = transmute::<FARPROC, Option<Function>>(*PLACE.get_or_init(|| function($library, name)));
                found.map_or(zeroed(), |call| call($($arg),*))
            }
        )* };
    }
    late! {
        "user32.dll": fn AllowSetForegroundWindow(process: u32) -> i32;
        "user32.dll": fn EnumWindows(each: WNDENUMPROC, list: LPARAM) -> i32;
        "user32.dll": fn GetForegroundWindow() -> HWND;
        "user32.dll": fn GetWindow(window: HWND, which: u32) -> HWND;
        "user32.dll": fn GetWindowLongW(window: HWND, what: i32) -> i32;
        "user32.dll": fn GetWindowTextW(window: HWND, text: *mut u16, size: i32) -> i32;
        "user32.dll": fn GetWindowThreadProcessId(window: HWND, process: *mut u32) -> u32;
        "user32.dll": fn IsIconic(window: HWND) -> i32;
        "user32.dll": fn IsWindowVisible(window: HWND) -> i32;
        "user32.dll": fn SendInput(count: u32, inputs: *const INPUT, size: i32) -> u32;
        "user32.dll": fn SetForegroundWindow(window: HWND) -> i32;
        "user32.dll": fn ShowWindowAsync(window: HWND, how: i32) -> i32;
        "dwmapi.dll": fn DwmGetWindowAttribute(window: HWND, what: u32, value: *mut c_void, size: u32) -> i32;
        "kernel32.dll": fn OpenProcess(access: u32, inherit: i32, process: u32) -> HANDLE;
        "kernel32.dll": fn CloseHandle(handle: HANDLE) -> i32;
        "kernel32.dll": fn QueryFullProcessImageNameW(process: HANDLE, form: u32, name: *mut u16, size: *mut u32) -> i32;
        "shlwapi.dll": fn AssocQueryStringW(flags: u32, what: i32, of: *const u16, verb: *const u16, out: *mut u16, size: *mut u32) -> i32;
    }

    const LOOK_EVERY: Duration = Duration::from_millis(100);
    const LIMIT: Duration = Duration::from_millis(2300);
    /// Each one that Windows refuses blinks in the taskbar.
    const TRIES: usize = 3;

    /// Opens a link with the person's browser, and then brings that to the front. Does not wait for the second part.
    pub fn show(link: &str) -> bool {
        let click = Click::new(link);
        let opened = browse(link);
        if let (true, Some(click)) = (opened, click) {
            let _ = std::thread::Builder::new().stack_size(1024 * 1024).spawn(move || click.bring());
        }
        opened
    }

    /// How it was before the browser got the link.
    struct Click {
        link: String,
        browser: String,
        /// The process in front.
        front: u32,
        windows: Vec<Window>,
    }

    impl Click {
        /// None if the browser is in front already, or not known.
        fn new(link: &str) -> Option<Click> {
            let browser = program_for(link)?;
            let front = process_in_front();
            if is(front, &browser) {
                return None;
            }
            let windows = windows_of(&browser);
            // With the right to it, a browser that runs already comes by itself, with the right window. Only the browser gets it.
            take_right();
            if let Some(window) = windows.first() {
                // SAFETY: takes only a number.
                unsafe { AllowSetForegroundWindow(process_of(window.handle as HWND)) };
            }
            Some(Click { link: link.to_owned(), browser, front, windows })
        }

        fn bring(self) {
            let (start, mut tries) = (Instant::now(), 0);
            while tries < TRIES && start.elapsed() < LIMIT {
                sleep(LOOK_EVERY);
                let front = process_in_front();
                if front != 0 && front != self.front {
                    return; // The browser is there, or the person has gone somewhere else.
                }
                if let Some(window) = chosen(&self.windows, &windows_of(&self.browser), &self.link, start.elapsed()) {
                    raise(window.handle as HWND);
                    tries += 1;
                    sleep(LOOK_EVERY);
                }
            }
        }
    }

    /// Only who had the last input may change what is in front. This one is a mouse that moves by nothing: no key, no button, and nobody notices it.
    /// PowerToys does the same.
    fn take_right() {
        // SAFETY: zeros are valid in all fields, and mean just that. The size is the one of the type.
        unsafe {
            let nothing: INPUT = zeroed();
            SendInput(1, &nothing, size_of::<INPUT>() as i32);
        }
    }

    fn raise(window: HWND) {
        // SAFETY: Windows checks the handle, also of a window that is gone.
        unsafe {
            if IsIconic(window) != 0 {
                ShowWindowAsync(window, SW_RESTORE); // Never waits for a browser that hangs.
                for _ in 0..6 {
                    sleep(Duration::from_millis(50));
                    if IsIconic(window) == 0 {
                        break;
                    }
                }
            }
            take_right();
            SetForegroundWindow(window);
        }
    }

    fn process_in_front() -> u32 {
        // SAFETY: takes nothing.
        process_of(unsafe { GetForegroundWindow() })
    }

    /// 0 if there is none.
    fn process_of(window: HWND) -> u32 {
        let mut process = 0;
        // SAFETY: Windows checks the handle, and the number outlives the call.
        unsafe { GetWindowThreadProcessId(window, &mut process) };
        process
    }

    fn is(process: u32, program: &str) -> bool {
        const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
        let (mut name, mut size) = ([0; 1024], 1024);
        // SAFETY: the size is the one of the buffer, and an opened process is closed once.
        let known = unsafe {
            let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, process);
            !process.is_null() && {
                let known = QueryFullProcessImageNameW(process, 0, name.as_mut_ptr(), &mut size) != 0;
                CloseHandle(process);
                known
            }
        };
        known && text(&name).eq_ignore_ascii_case(program)
    }

    /// The program that Windows starts for such links.
    fn program_for(link: &str) -> Option<String> {
        let (scheme, verb) = (wide(link.split(':').next()?), wide("open"));
        let (mut name, mut size) = ([0; 1024], 1024);
        // SAFETY: both strings end with a zero, and the size is the one of the buffer.
        let answer = unsafe { AssocQueryStringW(ASSOCF_IS_PROTOCOL, ASSOCSTR_EXECUTABLE, scheme.as_ptr(), verb.as_ptr(), name.as_mut_ptr(), &mut size) };
        Some(text(&name)).filter(|name| answer == 0 && !name.is_empty())
    }

    fn text(wide: &[u16]) -> String {
        String::from_utf16_lossy(wide.split(|c| *c == 0).next().unwrap_or_default())
    }

    /// The normal windows of a program on this desktop, the frontmost first.
    fn windows_of(program: &str) -> Vec<Window> {
        unsafe extern "system" fn add(window: HWND, list: LPARAM) -> i32 {
            // SAFETY: this is the list below, which nobody else uses during the call.
            unsafe { (*(list as *mut Vec<HWND>)).push(window) };
            1
        }
        let mut all: Vec<HWND> = Vec::new();
        // SAFETY: the list outlives the call, and has the type that `add` expects.
        unsafe { EnumWindows(Some(add), &mut all as *mut Vec<HWND> as LPARAM) };
        let normal = all.into_iter().filter(|window| is_normal(*window) && is(process_of(*window), program));
        normal.map(|window| Window { handle: window as isize, title: title(window) }).filter(|w| !w.title.is_empty()).collect()
    }

    /// No menu, no hint, no small video that stays on top, and nothing that Windows hides, as on another virtual desktop.
    fn is_normal(window: HWND) -> bool {
        const DWMWA_CLOAKED: u32 = 14;
        let mut cloaked = 0u32;
        // SAFETY: Windows checks the handle, and the size is the one of the number.
        unsafe {
            IsWindowVisible(window) != 0
                && GetWindow(window, GW_OWNER).is_null()
                && GetWindowLongW(window, GWL_EXSTYLE) as u32 & (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST) == 0
                && (DwmGetWindowAttribute(window, DWMWA_CLOAKED, (&mut cloaked as *mut u32).cast(), size_of::<u32>() as u32) != 0 || cloaked == 0)
        }
    }

    /// As Windows keeps it: the browser is not asked.
    fn title(window: HWND) -> String {
        let mut title = [0; 512];
        // SAFETY: the size is the one of the buffer.
        unsafe { GetWindowTextW(window, title.as_mut_ptr(), title.len() as i32) };
        text(&title)
    }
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

    pub fn wide(text: &str) -> Vec<u16> {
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
    fn the_window_with_the_pull_request_comes_to_the_front() {
        const LINK: &str = "https://github.com/me/blog/pull/12";
        let list = |all: &[(isize, &str)]| all.iter().map(|(handle, title)| Window { handle: *handle, title: (*title).to_owned() }).collect::<Vec<_>>();
        let pick = |before: &[(isize, &str)], now: &[(isize, &str)], link: &str, ms| chosen(&list(before), &list(now), link, Duration::from_millis(ms)).map(|w| w.handle);
        let before = [(1, "Music"), (2, "News - Browser")];
        // Its title says it at once, also behind another window whose title changes, and in one that is new.
        assert_eq!(pick(&before, &[(1, "Song 12"), (2, "Fix by me · Pull Request #12 · me/blog - Browser")], LINK, 100), Some(2));
        assert_eq!(pick(&before, &[(1, "Music"), (2, "News - Browser"), (3, "github.com/me/blog/pull/12")], LINK, 100), Some(3));
        assert_eq!(pick(&[], &[(4, "Text (!3) · me / site")], "https://gitlab.lan/me/site/-/merge_requests/3", 100), Some(4));
        // Another pull request, or a page that wants a login: not at once.
        for title in ["Pull Request #123 · me/blog", "Sign in"] {
            assert_eq!(pick(&before, &[(1, "Music"), (2, title)], LINK, 100), None);
            assert_eq!(pick(&before, &[(1, "Music"), (2, title)], LINK, 700), Some(2));
        }
        // It was open already, or nothing tells: later, and then the frontmost.
        let open = [(1, "Music"), (2, "Pull Request #12 · me/blog")];
        assert_eq!((pick(&open, &open, LINK, 1000), pick(&open, &open, LINK, 1600)), (None, Some(2)));
        assert_eq!((pick(&before, &before, LINK, 1000), pick(&before, &before, LINK, 1600)), (None, Some(1)));
        assert_eq!(pick(&before, &[], LINK, 2000), None);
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
