//! Shows Windows notifications through a notification-area icon. Windows 11 turns these "balloons" into normal notifications, and
//! unlike the newer API they need no installer or app registration. Does nothing on other systems.

#[cfg(not(windows))]
pub struct Notifier;

#[cfg(not(windows))]
impl Notifier {
    pub fn new(_window: isize) -> Self {
        Self
    }

    pub fn show(&self, _title: &str, _text: &str) {}
}

#[cfg(windows)]
pub use windows::Notifier;

#[cfg(windows)]
mod windows {
    use std::mem::{size_of, zeroed};
    use std::ptr::null_mut;

    use crate::ui::win32::wide;
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::Shell::{
        ExtractIconW, Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_RESPECT_QUIET_TIME, NIM_ADD, NIM_DELETE, NIM_MODIFY, NIN_BALLOONUSERCLICK, NOTIFYICONDATAW,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyIcon, DestroyWindow, GetWindowLongPtrW, IsIconic, RegisterClassW, SetForegroundWindow, SetWindowLongPtrW, ShowWindow, GWLP_USERDATA,
        HICON, HWND_MESSAGE, SW_RESTORE, WM_APP, WM_LBUTTONUP, WNDCLASSW,
    };

    const CLICK: u32 = WM_APP + 1;

    /// Make it on the thread that runs the window's messages.
    pub struct Notifier {
        /// Invisible. It gets the clicks, so that the real window needs to know nothing about them.
        ear: HWND,
        icon: HICON,
        window: isize,
    }

    impl Notifier {
        pub fn new(window: isize) -> Self {
            let mut notifier = Self { ear: null_mut(), icon: null_mut(), window: 0 };
            if window == 0 {
                return notifier;
            }
            let class = wide("ClaudeClassroomNotifier");
            let program = wide(std::env::current_exe().unwrap_or_default());
            // SAFETY: all strings end with a zero and live until the calls return.
            unsafe {
                let instance = GetModuleHandleW(std::ptr::null());
                // The second time it fails because it is there already, which is fine.
                RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(on_message), hInstance: instance, lpszClassName: class.as_ptr(), ..zeroed() });
                notifier.ear = CreateWindowExW(0, class.as_ptr(), class.as_ptr(), 0, 0, 0, 0, 0, HWND_MESSAGE, null_mut(), instance, std::ptr::null());
                SetWindowLongPtrW(notifier.ear, GWLP_USERDATA, window as _);
                notifier.icon = ExtractIconW(null_mut(), program.as_ptr(), 0);
            }
            if notifier.icon as usize <= 1 {
                notifier.icon = null_mut(); // One means "not a program".
            }
            notifier.window = window;
            notifier.add();
            notifier
        }

        fn add(&self) -> bool {
            let mut data = self.new_data();
            data.uFlags = NIF_ICON | NIF_TIP | NIF_MESSAGE;
            data.uCallbackMessage = CLICK;
            data.hIcon = self.icon;
            copy("Claude Classroom", &mut data.szTip);
            // SAFETY: `data` is complete and has its size in it.
            unsafe { Shell_NotifyIconW(NIM_ADD, &data) != 0 }
        }

        pub fn show(&self, title: &str, text: &str) {
            if self.window == 0 {
                return;
            }
            let mut data = self.new_data();
            data.uFlags = NIF_INFO;
            data.dwInfoFlags = NIIF_RESPECT_QUIET_TIME;
            copy(title, &mut data.szInfoTitle);
            // Windows removes the notification if the text is empty.
            copy(if text.is_empty() { " " } else { text }, &mut data.szInfo);
            // SAFETY: as above.
            let shown = || unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) != 0 };
            // The icon is not there if the app started before the taskbar, as it can at sign-in, or if the Explorer has started again.
            if !shown() && self.add() {
                shown();
            }
        }

        /// If there is no invisible window, the icon belongs to the real one, which ignores the clicks.
        fn new_data(&self) -> NOTIFYICONDATAW {
            // SAFETY: zeros are valid in all of its fields.
            let mut data: NOTIFYICONDATAW = unsafe { zeroed() };
            data.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
            data.hWnd = if self.ear.is_null() { self.window as HWND } else { self.ear };
            data.uID = 1;
            data
        }
    }

    impl Drop for Notifier {
        fn drop(&mut self) {
            // SAFETY: both were made by us, on this thread.
            unsafe {
                if self.window != 0 {
                    Shell_NotifyIconW(NIM_DELETE, &self.new_data());
                }
                if !self.icon.is_null() {
                    DestroyIcon(self.icon);
                }
                if !self.ear.is_null() {
                    DestroyWindow(self.ear);
                }
            }
        }
    }

    unsafe extern "system" fn on_message(ear: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        if message != CLICK {
            return DefWindowProcW(ear, message, w, l);
        }
        if l as u32 == WM_LBUTTONUP || l as u32 == NIN_BALLOONUSERCLICK {
            let window = GetWindowLongPtrW(ear, GWLP_USERDATA) as HWND;
            if IsIconic(window) != 0 {
                ShowWindow(window, SW_RESTORE);
            }
            SetForegroundWindow(window);
        }
        0
    }

    /// Leaves room for the terminating zero, and cuts no character in half.
    fn copy(text: &str, target: &mut [u16]) {
        target.fill(0);
        let room = target.len().saturating_sub(1);
        let mut at = 0;
        for c in text.chars() {
            if at + c.len_utf16() > room {
                break;
            }
            at += c.encode_utf16(&mut target[at..]).len();
        }
    }
}
