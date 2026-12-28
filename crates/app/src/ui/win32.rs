//! The window on Windows: one plain window with one bitmap, which is all that a picture made by the processor needs.

use super::window::{push, App, Area, Cursor, Event, Key, MouseButton, MIN_HEIGHT, MIN_WIDTH};
use classroom_gfx::Point;
use std::cell::{Cell, RefCell};
use std::ffi::{c_void, OsStr};
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Instant;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::*;
use windows_sys::Win32::UI::Controls::WM_MOUSELEAVE;
use windows_sys::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForSystem, GetDpiForWindow};
use windows_sys::Win32::UI::Input::Ime::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const WAKE: u32 = WM_APP + 100;
const STYLE: u32 = WS_OVERLAPPEDWINDOW;
/// While the person drags the frame or a menu is open, Windows runs its own loop, and only a timer lets us go on.
const MODAL_TIMER: usize = 1;

/// Text as Windows wants it, with a zero at the end.
pub fn wide(text: impl AsRef<OsStr>) -> Vec<u16> {
    text.as_ref().encode_wide().chain([0]).collect()
}

/// Lets another thread start a tick. Many calls before that count as one.
#[derive(Clone)]
pub struct Waker {
    window: isize,
    called: Arc<AtomicBool>,
}

impl Waker {
    pub fn wake(&self) {
        if !self.called.swap(true, Ordering::AcqRel) {
            // SAFETY: Posting to a window that is gone only fails.
            unsafe { PostMessageW(self.window as HWND, WAKE, 0, 0) };
        }
    }
}

/// The picture of the window, which stays there between two paintings.
struct Bitmap {
    context: HDC,
    bitmap: HBITMAP,
    before: HGDIOBJ,
    pixels: *mut u32,
    width: i32,
    height: i32,
}

impl Bitmap {
    fn new(width: i32, height: i32) -> Option<Bitmap> {
        // SAFETY: Plain calls. What was made is freed when a later step fails, and in drop.
        unsafe {
            let context = CreateCompatibleDC(null_mut());
            if context.is_null() {
                return None;
            }
            let mut info: BITMAPINFO = std::mem::zeroed();
            info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
            info.bmiHeader.biWidth = width;
            info.bmiHeader.biHeight = -height; // From top to bottom
            info.bmiHeader.biPlanes = 1;
            info.bmiHeader.biBitCount = 32;
            info.bmiHeader.biCompression = BI_RGB;
            let mut pixels: *mut c_void = null_mut();
            let bitmap = CreateDIBSection(context, &info, DIB_RGB_COLORS, &mut pixels, null_mut(), 0);
            if bitmap.is_null() || pixels.is_null() {
                DeleteDC(context);
                return None;
            }
            let before = SelectObject(context, bitmap);
            Some(Bitmap { context, bitmap, before, pixels: pixels.cast(), width, height })
        }
    }
}

impl Drop for Bitmap {
    fn drop(&mut self) {
        // SAFETY: All three were made in new and are not used any more.
        unsafe {
            SelectObject(self.context, self.before);
            DeleteObject(self.bitmap);
            DeleteDC(self.context);
        }
    }
}

pub struct Window {
    handle: HWND,
    bitmap: Option<Bitmap>,
    scale: f64,
    called: Arc<AtomicBool>,
}

struct Host {
    app: Box<dyn App>,
    window: Window,
}

thread_local! {
    static HOST: RefCell<Option<Host>> = const { RefCell::new(None) };
    static EVENTS: RefCell<Vec<Event>> = const { RefCell::new(Vec::new()) };
    static CURSOR: Cell<Cursor> = const { Cell::new(Cursor::Default) };
    /// The first half of a character that takes two messages.
    static HALF: Cell<u16> = const { Cell::new(0) };
    /// Mouse buttons that are down: 1 left, 2 right.
    static BUTTONS: Cell<u8> = const { Cell::new(0) };
    static INSIDE: Cell<bool> = const { Cell::new(false) };
}

impl Window {
    /// The size of the content in pixels.
    pub fn size(&self) -> (u32, u32) {
        let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        // SAFETY: The window belongs to this thread.
        unsafe { GetClientRect(self.handle, &mut r) };
        (r.right.max(0) as u32, r.bottom.max(0) as u32)
    }

    pub fn scale(&self) -> f64 {
        self.scale
    }

    pub fn handle(&self) -> isize {
        self.handle as isize
    }

    /// In front of all others. Windows only allows it right after the person has clicked something of ours.
    pub fn to_front(&self) {
        // SAFETY: plain calls with our own window.
        unsafe {
            if IsIconic(self.handle) != 0 {
                ShowWindow(self.handle, SW_RESTORE);
            }
            SetForegroundWindow(self.handle);
        }
    }

    pub fn is_covered(&self) -> bool {
        crate::window_cover::is_covered(self.handle())
    }

    pub fn waker(&self) -> Waker {
        Waker { window: self.handle as isize, called: self.called.clone() }
    }

    pub fn set_cursor(&mut self, cursor: Cursor) {
        if CURSOR.replace(cursor) != cursor && INSIDE.get() {
            // SAFETY: Plain call.
            unsafe { SetCursor(load_cursor(cursor)) };
        }
    }

    /// Gives the picture to a painter, with whether it still holds the last one, and shows the parts that it changed.
    pub fn paint(&mut self, painter: impl FnOnce(&mut [u32], bool) -> Vec<Area>) {
        let (width, height) = self.size();
        if width == 0 || height == 0 {
            return;
        }
        let (width, height) = (width as i32, height as i32);
        let kept = self.bitmap.as_ref().is_some_and(|b| b.width == width && b.height == height);
        if !kept {
            self.bitmap = None; // First, so that there are never two.
            self.bitmap = Bitmap::new(width, height);
        }
        let Some(bitmap) = &self.bitmap else { return };
        // SAFETY: The bitmap has this many pixels, and nobody else uses them: GDI has finished after GdiFlush.
        let pixels = unsafe {
            GdiFlush();
            std::slice::from_raw_parts_mut(bitmap.pixels, width as usize * height as usize)
        };
        let areas = painter(pixels, kept);
        if areas.is_empty() {
            return;
        }
        // SAFETY: Plain calls with our own window and bitmap.
        unsafe {
            let target = GetDC(self.handle);
            for a in areas {
                BitBlt(target, a.x, a.y, a.width, a.height, bitmap.context, a.x, a.y, SRCCOPY);
            }
            ReleaseDC(self.handle, target);
        }
    }

    /// Frees the picture, for as long as nobody sees the window.
    pub fn forget_picture(&mut self) {
        self.bitmap = None;
        // SAFETY: Plain call. It gives memory back that is not in use now.
        unsafe { SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX) };
    }

    pub fn set_clipboard(&mut self, text: &str) -> bool {
        crate::clipboard::set_text(self.handle(), text)
    }

    /// The text that another program or we have copied.
    pub fn paste(&mut self) -> Option<String> {
        crate::clipboard::text(self.handle(), 40_000)
    }

    /// Where the person writes, in units, so that an input method opens its list there.
    pub fn set_caret(&mut self, at: Point) {
        let place = POINT { x: (at.x * self.scale) as i32, y: (at.y * self.scale) as i32 };
        // SAFETY: Plain calls. Without an input method there is no context.
        unsafe {
            let context = ImmGetContext(self.handle);
            if !context.is_null() {
                let mut form: COMPOSITIONFORM = std::mem::zeroed();
                (form.dwStyle, form.ptCurrentPos) = (CFS_POINT, place);
                ImmSetCompositionWindow(context, &form);
                ImmReleaseContext(self.handle, context);
            }
        }
    }
}

/// Shows a folder in the Explorer. That can take a while, so another thread does it.
pub fn open_folder(folder: &Path) {
    let path = wide(folder);
    let _ = std::thread::Builder::new().stack_size(1024 * 1024).spawn(move || {
        // SAFETY: All texts end with a zero and live until the call returns.
        unsafe { ShellExecuteW(null_mut(), wide("explore").as_ptr(), path.as_ptr(), null(), null(), SW_SHOWNORMAL) };
    });
}

/// Brings the window of a copy that already runs to the front.
fn show_other(class: &[u16]) {
    // SAFETY: The class name ends with a zero.
    unsafe {
        // It may still be starting.
        for _ in 0..20 {
            let other = FindWindowW(class.as_ptr(), null());
            if !other.is_null() {
                if IsIconic(other) != 0 {
                    ShowWindowAsync(other, SW_RESTORE);
                }
                SetForegroundWindow(other);
                return;
            }
            Sleep(100);
        }
    }
}

/// Opens the window and stays until it is closed. With `single`, a second start only shows the first window.
pub fn run(title: &str, single: bool, create: impl FnOnce(&mut Window) -> Box<dyn App>) {
    let class = wide(if single { "ClaudeClassroomWindow" } else { "ClaudeClassroomDemo" });
    // SAFETY: Usual start of a window. All pointers live until their call returns.
    let handle = unsafe {
        if single {
            // Kept until the program ends.
            let mutex = CreateMutexW(null(), 0, wide("Local\\ClaudeClassroom").as_ptr());
            if !mutex.is_null() && GetLastError() == ERROR_ALREADY_EXISTS {
                show_other(&class);
                return;
            }
        }
        let instance = GetModuleHandleW(null());
        let icon = std::ptr::without_provenance::<u16>(1);
        let mut c: WNDCLASSEXW = std::mem::zeroed();
        c.cbSize = size_of::<WNDCLASSEXW>() as u32;
        c.lpfnWndProc = Some(procedure);
        c.hInstance = instance;
        c.hIcon = LoadImageW(instance, icon, IMAGE_ICON, GetSystemMetrics(SM_CXICON), GetSystemMetrics(SM_CYICON), LR_SHARED);
        c.hIconSm = LoadImageW(instance, icon, IMAGE_ICON, GetSystemMetrics(SM_CXSMICON), GetSystemMetrics(SM_CYSMICON), LR_SHARED);
        c.lpszClassName = class.as_ptr();
        if RegisterClassExW(&c) == 0 {
            return;
        }
        // On the screen where the mouse is, in its middle.
        let mut mouse = POINT { x: 0, y: 0 };
        GetCursorPos(&mut mouse);
        let work = work_area(MonitorFromPoint(mouse, MONITOR_DEFAULTTOPRIMARY));
        let handle = CreateWindowExW(0, class.as_ptr(), wide(title).as_ptr(), STYLE, work.left, work.top, 100, 100, null_mut(), null_mut(), instance, null());
        if handle.is_null() {
            return;
        }
        let (width, height) = outer_size(1280.0, 800.0, GetDpiForWindow(handle));
        // Never larger than the screen.
        let (width, height) = (width.min(work.right - work.left), height.min(work.bottom - work.top));
        SetWindowPos(handle, null_mut(), work.left + (work.right - work.left - width) / 2, work.top + (work.bottom - work.top - height) / 2, width, height, SWP_NOZORDER | SWP_NOACTIVATE);
        handle
    };
    let mut window = Window { handle, bitmap: None, scale: scale_of(handle), called: Arc::default() };
    let app = create(&mut window);
    HOST.with_borrow_mut(|h| *h = Some(Host { app, window }));
    add(Event::Resized);
    service(); // So that the first thing to see is the finished picture.
    // SAFETY: Plain calls.
    unsafe { ShowWindow(handle, SW_SHOWDEFAULT) };
    // SAFETY: A usual message loop on the thread of the window.
    unsafe {
        // Usual waits are only exact to 15 ms, which would make 16 pictures per second out of 20.
        let timer = CreateWaitableTimerExW(null(), null(), CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, TIMER_ALL_ACCESS);
        let mut message: MSG = std::mem::zeroed();
        loop {
            while PeekMessageW(&mut message, null_mut(), 0, 0, PM_REMOVE) != 0 {
                if message.message == WM_QUIT {
                    if !timer.is_null() {
                        CloseHandle(timer);
                    }
                    let host = HOST.with_borrow_mut(Option::take);
                    drop(host);
                    return;
                }
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
            let next = service();
            let mut milliseconds = INFINITE;
            let mut handles = 0;
            if let Some(next) = next {
                let left = next.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    milliseconds = 0;
                } else {
                    let due = -((left.as_nanos() / 100).clamp(1, i64::MAX as u128) as i64);
                    if !timer.is_null() && SetWaitableTimer(timer, &due, 0, None, null(), 0) != 0 {
                        handles = 1;
                    } else {
                        milliseconds = left.as_millis().clamp(1, 60_000) as u32;
                    }
                }
            }
            MsgWaitForMultipleObjectsEx(handles, &timer, milliseconds, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
        }
    }
}

/// A screen without the taskbar.
fn work_area(screen: HMONITOR) -> RECT {
    // SAFETY: Plain call with a structure that knows its size.
    unsafe {
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(screen, &mut info) == 0 {
            info.rcWork = RECT { left: 0, top: 0, right: 1280, bottom: 800 };
        }
        info.rcWork
    }
}

fn scale_of(window: HWND) -> f64 {
    // SAFETY: Plain call.
    let dots = unsafe { GetDpiForWindow(window) };
    if dots == 0 { 1.0 } else { dots as f64 / 96.0 }
}

/// The size with frame and title for a size of the content.
fn outer_size(width: f64, height: f64, dots: u32) -> (i32, i32) {
    // SAFETY: Plain calls.
    unsafe {
        let dots = if dots == 0 { GetDpiForSystem().max(96) } else { dots };
        let scale = dots as f64 / 96.0;
        let mut r = RECT { left: 0, top: 0, right: (width * scale).round() as i32, bottom: (height * scale).round() as i32 };
        AdjustWindowRectExForDpi(&mut r, STYLE, 0, 0, dots);
        (r.right - r.left, r.bottom - r.top)
    }
}

fn add(event: Event) {
    EVENTS.with_borrow_mut(|e| push(e, event));
}

/// Hands all events to the app and lets it draw. Does nothing when it is called from inside the app.
fn service() -> Option<Instant> {
    HOST.with(|host| {
        let Ok(mut host) = host.try_borrow_mut() else { return None };
        let Host { app, window } = host.as_mut()?;
        // The app may cause new ones.
        for _ in 0..10 {
            let events = EVENTS.with_borrow_mut(std::mem::take);
            if events.is_empty() {
                break;
            }
            for event in events {
                if event == Event::Resized {
                    window.scale = scale_of(window.handle);
                }
                app.event(window, event);
            }
        }
        app.tick(window)
    })
}

fn load_cursor(cursor: Cursor) -> HCURSOR {
    let name = match cursor {
        Cursor::Default => IDC_ARROW,
        Cursor::Hand => IDC_HAND,
        Cursor::Text => IDC_IBEAM,
        Cursor::SizeAll => IDC_SIZEALL,
        Cursor::SizeWestEast => IDC_SIZEWE,
    };
    // SAFETY: Cursors of the system need no freeing.
    unsafe { LoadCursorW(null_mut(), name) }
}

fn key_of(code: u16, shift: bool) -> Option<Key> {
    Some(match code {
        VK_ESCAPE => Key::Escape,
        VK_TAB => Key::Tab,
        VK_RETURN => Key::Enter,
        VK_SPACE => Key::Space,
        VK_UP => Key::Up,
        VK_DOWN => Key::Down,
        VK_PRIOR => Key::PageUp,
        VK_NEXT => Key::PageDown,
        VK_HOME => Key::Home,
        VK_END => Key::End,
        VK_A => Key::A,
        VK_LEFT => Key::Left,
        VK_RIGHT => Key::Right,
        VK_BACK => Key::Backspace,
        VK_DELETE => Key::Delete,
        VK_INSERT if shift => Key::V,
        VK_C | VK_INSERT => Key::C,
        VK_V => Key::V,
        VK_X => Key::X,
        VK_Z => Key::Z,
        _ => return None,
    })
}

unsafe extern "system" fn procedure(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: Windows calls this with valid arguments for each message, on the thread of the window.
    unsafe {
        let place = |scale: f64| ((l & 0xFFFF) as i16 as f64 / scale, (l >> 16 & 0xFFFF) as i16 as f64 / scale);
        let is_down = |key: u16| GetKeyState(key as i32) < 0;
        match message {
            WM_ERASEBKGND => return 1,
            WM_PAINT => {
                let mut p: PAINTSTRUCT = std::mem::zeroed();
                let target = BeginPaint(window, &mut p);
                HOST.with(|host| {
                    if let Ok(host) = host.try_borrow() {
                        if let Some(b) = host.as_ref().and_then(|h| h.window.bitmap.as_ref()) {
                            let r = p.rcPaint;
                            BitBlt(target, r.left, r.top, r.right - r.left, r.bottom - r.top, b.context, r.left, r.top, SRCCOPY);
                        }
                    }
                });
                EndPaint(window, &p);
                return 0;
            }
            WM_SIZE => {
                if w as u32 == SIZE_MINIMIZED {
                    add(Event::Minimized(true));
                } else {
                    add(Event::Minimized(false));
                    add(Event::Resized);
                }
                service(); // Windows waits for nothing while the person drags the frame.
                return 0;
            }
            WM_DPICHANGED => {
                let r = &*(l as *const RECT);
                add(Event::Resized);
                SetWindowPos(window, null_mut(), r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
                return 0;
            }
            WM_GETMINMAXINFO => {
                let (width, height) = outer_size(MIN_WIDTH, MIN_HEIGHT, GetDpiForWindow(window));
                // Large letters on a small screen: it must still fit there.
                let work = work_area(MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST));
                let info = &mut *(l as *mut MINMAXINFO);
                info.ptMinTrackSize = POINT { x: width.min(work.right - work.left), y: height.min(work.bottom - work.top) };
                return 0;
            }
            WM_SETCURSOR if l & 0xFFFF == HTCLIENT as isize => {
                SetCursor(load_cursor(CURSOR.get()));
                return 1;
            }
            WM_MOUSEMOVE => {
                if !INSIDE.replace(true) {
                    let mut track = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: window, dwHoverTime: 0 };
                    TrackMouseEvent(&mut track);
                }
                let (x, y) = place(scale_of(window));
                add(Event::Moved { x, y });
                return 0;
            }
            WM_MOUSELEAVE => {
                INSIDE.set(false);
                add(Event::Left);
                return 0;
            }
            WM_LBUTTONDOWN | WM_RBUTTONDOWN => {
                let (x, y) = place(scale_of(window));
                let (button, bit) = if message == WM_LBUTTONDOWN { (MouseButton::Left, 1) } else { (MouseButton::Right, 2) };
                BUTTONS.set(BUTTONS.get() | bit);
                SetCapture(window);
                add(Event::Pressed { x, y, button, ctrl: w & 8 != 0, shift: w & 4 != 0 });
                return 0;
            }
            WM_LBUTTONUP | WM_RBUTTONUP => {
                let (x, y) = place(scale_of(window));
                let (button, bit) = if message == WM_LBUTTONUP { (MouseButton::Left, 1) } else { (MouseButton::Right, 2) };
                BUTTONS.set(BUTTONS.get() & !bit);
                add(Event::Released { x, y, button });
                if BUTTONS.get() == 0 {
                    ReleaseCapture();
                }
                return 0;
            }
            WM_CAPTURECHANGED => {
                if BUTTONS.replace(0) != 0 {
                    add(Event::CaptureLost);
                }
                return 0;
            }
            WM_MOUSEWHEEL => {
                let mut p = POINT { x: (l & 0xFFFF) as i16 as i32, y: (l >> 16 & 0xFFFF) as i16 as i32 };
                ScreenToClient(window, &mut p);
                let scale = scale_of(window);
                add(Event::Wheel { x: p.x as f64 / scale, y: p.y as f64 / scale, by: (w >> 16 & 0xFFFF) as i16 as f64 / 120.0 });
                return 0;
            }
            WM_KEYDOWN => {
                let shift = is_down(VK_SHIFT);
                if let Some(key) = key_of(w as u16, shift) {
                    // AltGr counts as Ctrl and Alt, and only writes: with it, C is a letter in Polish.
                    let ctrl = (is_down(VK_CONTROL) && !is_down(VK_MENU)) || (w as u16 == VK_INSERT && shift);
                    add(Event::Key { key, ctrl, shift });
                    return 0;
                }
            }
            // Also dead keys and input methods end here.
            WM_CHAR => {
                let unit = w as u16;
                let units = [HALF.replace(0), unit];
                if (0xD800..0xDC00).contains(&unit) {
                    HALF.set(unit);
                } else if let Some(Ok(c)) = char::decode_utf16(units.into_iter().skip_while(|u| *u == 0)).next() {
                    if !c.is_control() {
                        add(Event::Typed(c));
                    }
                }
                return 0;
            }
            WM_SETFOCUS => add(Event::Activated),
            WM_KILLFOCUS => add(Event::Deactivated),
            WM_ENTERSIZEMOVE | WM_ENTERMENULOOP => {
                SetTimer(window, MODAL_TIMER, 33, None);
            }
            WM_EXITSIZEMOVE | WM_EXITMENULOOP => {
                KillTimer(window, MODAL_TIMER);
            }
            WM_TIMER if w == MODAL_TIMER => {
                service();
                return 0;
            }
            WAKE => {
                HOST.with(|host| {
                    if let Ok(host) = host.try_borrow() {
                        if let Some(h) = host.as_ref() {
                            h.window.called.store(false, Ordering::Release);
                        }
                    }
                });
                add(Event::Woken);
                return 0;
            }
            WM_POWERBROADCAST => {
                if w as u32 == PBT_APMRESUMEAUTOMATIC {
                    add(Event::Resumed);
                }
                return 1;
            }
            WM_TIMECHANGE | WM_DISPLAYCHANGE => add(Event::Resumed),
            WM_QUERYENDSESSION => return 1,
            WM_ENDSESSION => {
                // After this message, Windows may end the program at any moment.
                if w != 0 {
                    add(Event::Closing);
                    service();
                }
                return 0;
            }
            WM_CLOSE => {
                add(Event::Closing);
                service();
                DestroyWindow(window);
                return 0;
            }
            WM_DESTROY => {
                // It can go without WM_CLOSE. A second Closing does nothing.
                add(Event::Closing);
                service();
                PostQuitMessage(0);
                return 0;
            }
            _ => {}
        }
        DefWindowProcW(window, message, w, l)
    }
}
