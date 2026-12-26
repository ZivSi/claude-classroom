//! Opens a session in T3 Code. The ids in the link come from the network, so nothing but this one form of link is ever opened.

const APP: &str = "t3code://threads/";
/// Shows the same thread, for computers without the T3 Code program.
const WEB: &str = "https://app.t3.codes/threads/";

/// Opens what `Session::t3_link` gives, and returns at once. False if it is not such a link.
pub fn open_link(link: &str) -> bool {
    let Some(ids) = ids(link) else { return false };
    let (link, web) = (format!("{APP}{ids}"), format!("{WEB}{ids}"));
    // Starting a program can take seconds, and loads parts of Windows that need a normal stack.
    std::thread::Builder::new().stack_size(1024 * 1024).spawn(move || system::open(&link, &web)).is_ok()
}

/// "environment/thread", both percent-encoded. No dots, or it could lead to another page.
fn ids(link: &str) -> Option<&str> {
    let ids = link.strip_prefix(APP)?;
    let (environment, thread) = ids.split_once('/')?;
    let fine = |id: &str| (1..=2400).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_~%".contains(&b));
    (fine(environment) && fine(thread)).then_some(ids)
}

#[cfg(windows)]
mod system {
    use std::mem::{size_of, zeroed};
    use std::ptr::{null, null_mut};

    use crate::ui::win32::wide;
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE};
    use windows_sys::Win32::System::Registry::{RegCloseKey, RegOpenKeyExW, HKEY_CLASSES_ROOT, KEY_READ};
    use windows_sys::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW};
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    pub fn open(link: &str, web: &str) {
        // SAFETY: belongs to the last lines, on the same thread.
        let ready = unsafe { CoInitializeEx(null(), (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32) } >= 0;
        if !(is_installed() && execute(link)) {
            execute(web);
        }
        if ready {
            // SAFETY: as above.
            unsafe { CoUninitialize() };
        }
    }

    /// Otherwise Windows would offer to search its store for a program.
    fn is_installed() -> bool {
        let name = wide(r"t3code\shell\open\command");
        let mut key = null_mut();
        // SAFETY: the name ends with a zero, and an opened key is closed once.
        unsafe {
            let found = RegOpenKeyExW(HKEY_CLASSES_ROOT, name.as_ptr(), 0, KEY_READ, &mut key) == ERROR_SUCCESS;
            if found {
                RegCloseKey(key);
            }
            found
        }
    }

    fn execute(link: &str) -> bool {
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
            ShellExecuteExW(&mut info) != 0
        }
    }
}

#[cfg(not(windows))]
mod system {
    use std::process::{Command, Stdio};

    pub fn open(link: &str, web: &str) {
        let known = Command::new("xdg-mime").args(["query", "default", "x-scheme-handler/t3code"]).stdin(Stdio::null()).stderr(Stdio::null()).output();
        if !(known.is_ok_and(|known| !known.stdout.trim_ascii().is_empty()) && execute(link)) {
            execute(web);
        }
    }

    fn execute(link: &str) -> bool {
        // Older xdg-open versions take "t3code:" for a file, because of the digit.
        [&["gio", "open"][..], &["xdg-open"]].iter().any(|program| {
            Command::new(program[0]).args(&program[1..]).arg(link).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::ids;

    #[test]
    fn only_links_to_threads_are_opened() {
        assert_eq!(ids("t3code://threads/a-1/b_2%2E"), Some("a-1/b_2%2E"));
        for bad in ["t3code://threads/a", "t3code://threads/a/", "t3code://threads//b", "t3code://threads/a/b/c", "t3code://threads/a/..", "t3code://threads/a/b?c", "t3code://threads/a/b\" c", "t3code://settings/a/b", "file:///etc/passwd", "calc.exe", ""] {
            assert_eq!(ids(bad), None, "{bad}");
        }
    }
}
