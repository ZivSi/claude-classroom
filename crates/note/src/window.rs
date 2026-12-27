//! The window itself. It has a thread of its own, which is only there while somebody waits.

use crate::paint::{Picture, Place, MOST, WIDTH};
use crate::{Inner, State};
use classroom_core::time;
use classroom_gfx::{late, Point, Surface};
use std::cell::RefCell;
use std::collections::BTreeSet;
use std::ffi::c_void;
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use std::sync::{Arc, MutexGuard};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HDC, PAINTSTRUCT};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{TME_LEAVE, TRACKMOUSEEVENT};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

late! { "user32.dll":
    fn SetThreadDpiAwarenessContext(context: isize) -> isize;
    fn RegisterClassW(class: *const WNDCLASSW) -> u16;
    fn CreateWindowExW(more: u32, class: *const u16, title: *const u16, style: u32, x: i32, y: i32, width: i32, height: i32, parent: HWND, menu: *mut c_void, program: *mut c_void, given: *const c_void) -> HWND;
    fn DestroyWindow(window: HWND) -> i32;
    fn DefWindowProcW(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT;
    fn SetWindowTextW(window: HWND, text: *const u16) -> i32;
    fn SetWindowPos(window: HWND, after: HWND, x: i32, y: i32, width: i32, height: i32, flags: u32) -> i32;
    fn ShowWindow(window: HWND, how: i32) -> i32;
    fn GetMessageW(message: *mut MSG, window: HWND, from: u32, to: u32) -> i32;
    fn DispatchMessageW(message: *const MSG) -> LRESULT;
    fn PostMessageW(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> i32;
    fn PostQuitMessage(code: i32);
    fn BeginPaint(window: HWND, paint: *mut PAINTSTRUCT) -> HDC;
    fn EndPaint(window: HWND, paint: *const PAINTSTRUCT) -> i32;
    fn InvalidateRect(window: HWND, area: *const RECT, erase: i32) -> i32;
    fn SetTimer(window: HWND, id: usize, milliseconds: u32, call: usize) -> usize;
    fn LoadCursorW(program: *mut c_void, name: *const u16) -> *mut c_void;
    fn SetCursor(cursor: *mut c_void) -> *mut c_void;
    fn GetDpiForWindow(window: HWND) -> u32;
    fn SystemParametersInfoW(what: u32, more: u32, result: *mut c_void, flags: u32) -> i32;
    fn TrackMouseEvent(event: *mut TRACKMOUSEEVENT) -> i32;
    fn MessageBeep(kind: u32) -> i32;
}
late! { "gdi32.dll":
    fn SetDIBitsToDevice(dc: HDC, x: i32, y: i32, width: u32, height: u32, from_x: i32, from_y: i32, first: u32, lines: u32, pixels: *const c_void, info: *const BITMAPINFO, colors: u32) -> i32;
}
late! { "dwmapi.dll":
    fn DwmSetWindowAttribute(window: HWND, what: u32, value: *const c_void, size: u32) -> i32;
}
late! { "shell32.dll":
    fn SHQueryUserNotificationState(state: *mut i32) -> i32;
}

const WAKE: u32 = WM_APP + 1;
const TIMER: usize = 1;
const MOUSE_LEFT: u32 = 0x02A3; // WM_MOUSELEAVE
/// A click right after the window has changed was meant for something else.
const HOLD: Duration = Duration::from_millis(350);
/// From the edges of the screen.
const EDGE: f64 = 14.0;

struct Host {
    inner: Arc<Inner>,
    window: HWND,
    picture: Picture,
    /// For whom it has made its sound.
    told: BTreeSet<String>,
    is_shown: bool,
    size: (i32, i32),
    place: (i32, i32),
    hovered: Option<Place>,
    pressed: Option<Place>,
    changed: Instant,
}

thread_local!(static HOST: RefCell<Option<Host>> = const { RefCell::new(None) });

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

/// Something in the list has changed.
pub fn update(inner: &Arc<Inner>, mut state: MutexGuard<'_, State>) {
    if state.runs {
        // If the window is not there yet, it looks by itself when it is.
        if state.window != 0 {
            // SAFETY: posting to a window that is gone only fails.
            unsafe { PostMessageW(state.window as HWND, WAKE, 0, 0) };
        }
        return;
    }
    if state.all.iter().all(|e| state.is_closed(&e.note)) {
        return;
    }
    let shared = inner.clone();
    // Other programs can hang something into every window, and that needs a normal stack.
    state.runs = std::thread::Builder::new().stack_size(1024 * 1024).spawn(move || run(shared)).is_ok();
}

fn run(inner: Arc<Inner>) {
    let class = wide("ClaudeClassroomNote");
    // SAFETY: a usual window with its message loop on one thread. All strings end with a zero and outlive the calls.
    unsafe {
        SetThreadDpiAwarenessContext(-4); // Sharp on every screen. The program itself can be unaware.
        let mut kind: WNDCLASSW = zeroed();
        kind.style = CS_DROPSHADOW;
        kind.lpfnWndProc = Some(on_message);
        kind.lpszClassName = class.as_ptr();
        RegisterClassW(&kind); // It is there already if this is not the first time.
        let style = WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        let window = CreateWindowExW(style, class.as_ptr(), wide("Claude Classroom").as_ptr(), WS_POPUP, 0, 0, 10, 10, null_mut(), null_mut(), null_mut(), null());
        if window.is_null() {
            inner.lock().runs = false; // The next change tries again.
            return;
        }
        let round = 2u32; // Windows 11 only. Others keep the corners.
        DwmSetWindowAttribute(window, 33, (&raw const round).cast(), 4);
        inner.lock().window = window as isize;
        let picture = Picture { theme: Default::default(), notes: Vec::new(), more: 0 };
        let host = Host { inner, window, picture, told: BTreeSet::new(), is_shown: false, size: (0, 0), place: (0, 0), hovered: None, pressed: None, changed: Instant::now() };
        HOST.with_borrow_mut(|h| *h = Some(host));
        refresh();
        let mut message: MSG = zeroed();
        while GetMessageW(&mut message, null_mut(), 0, 0) > 0 {
            DispatchMessageW(&message);
        }
        HOST.with_borrow_mut(|h| *h = None);
    }
}

fn refresh() {
    let is_done = HOST.with(|h| h.try_borrow_mut().ok().and_then(|mut h| h.as_mut().map(Host::refresh)));
    if is_done == Some(true) {
        let window = HOST.with_borrow(|h| h.as_ref().map(|h| h.window));
        // SAFETY: our own window, on its own thread, and nobody holds the host now.
        unsafe {
            DestroyWindow(window.unwrap_or(null_mut()));
            PostQuitMessage(0);
        }
    }
}

/// Somebody gives a talk or plays: the window waits until that is over.
fn is_private() -> bool {
    const GAME: i32 = 3;
    const TALK: i32 = 4;
    let mut state = 0;
    // SAFETY: writes one number.
    unsafe { SHQueryUserNotificationState(&mut state) };
    state == GAME || state == TALK
}

impl Host {
    /// True if there is nothing left to show, now or soon.
    fn refresh(&mut self) -> bool {
        let mut state = self.inner.lock();
        let (mut notes, more_soon) = state.due(Instant::now());
        if notes.is_empty() && !more_soon {
            (state.runs, state.window) = (false, 0);
            return true;
        }
        let theme = state.theme;
        drop(state);
        // SAFETY: plain calls with our own window.
        unsafe { SetTimer(self.window, TIMER, if more_soon { 300 } else { 5000 }, 0) };
        let more = notes.len().saturating_sub(MOST);
        let keys: BTreeSet<String> = notes.iter().map(|n| n.key.clone()).collect();
        notes.truncate(MOST);
        if notes.is_empty() || is_private() {
            // SAFETY: as above.
            unsafe { ShowWindow(self.window, SW_HIDE) };
            self.is_shown = false;
            return false;
        }
        let same = self.picture.more == more && self.picture.notes.iter().map(|n| &n.key).eq(notes.iter().map(|n| &n.key));
        if !same {
            (self.changed, self.pressed, self.hovered) = (Instant::now(), None, None);
        }
        self.picture = Picture { theme, notes, more };
        self.move_there();
        let words: Vec<String> = self.picture.notes.iter().map(|n| n.title()).collect();
        // SAFETY: as above, and the text ends with a zero.
        unsafe {
            SetWindowTextW(self.window, wide(&words.join(", ")).as_ptr()); // For programs that read the screen aloud.
            InvalidateRect(self.window, null(), 0);
            if !keys.is_subset(&self.told) {
                MessageBeep(0x40);
            }
        }
        self.told = keys;
        false
    }

    fn scale(&self) -> f64 {
        // SAFETY: a plain call. 0 if this Windows does not know it.
        let dpi = unsafe { GetDpiForWindow(self.window) };
        if dpi == 0 { 1.0 } else { f64::from(dpi) / 96.0 }
    }

    /// To the bottom right, above the taskbar.
    fn move_there(&mut self) {
        let scale = self.scale();
        let mut work = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        // SAFETY: writes one rectangle.
        unsafe { SystemParametersInfoW(SPI_GETWORKAREA, 0, (&raw mut work).cast(), 0) };
        let size = ((WIDTH * scale).round() as i32, (self.picture.height() * scale).round() as i32);
        let edge = (EDGE * scale) as i32;
        let place = (work.right - size.0 - edge, (work.bottom - size.1 - edge).max(work.top));
        if self.is_shown && (self.size, self.place) == (size, place) {
            return;
        }
        (self.is_shown, self.size, self.place) = (true, size, place);
        // SAFETY: our own window. It never takes the keyboard from anybody.
        unsafe { SetWindowPos(self.window, HWND_TOPMOST, place.0, place.1, size.0, size.1, SWP_NOACTIVATE | SWP_SHOWWINDOW) };
    }

    fn paint(&self) {
        let (width, height) = self.size;
        let mut surface = Surface::new();
        surface.set_threads(1);
        self.picture.draw(surface.begin(width as u32, height as u32, self.scale()), self.hovered.as_ref(), time::now());
        let mut pixels = vec![0u32; width as usize * height as usize];
        surface.finish(&mut pixels, false);
        // SAFETY: the header describes the pixels, which outlive the call. Zeros are valid in all other fields.
        unsafe {
            let mut paint: PAINTSTRUCT = zeroed();
            let dc = BeginPaint(self.window, &mut paint);
            let mut info: BITMAPINFO = zeroed();
            info.bmiHeader = BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: width, biHeight: -height, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB, ..zeroed()
            };
            SetDIBitsToDevice(dc, 0, 0, width as u32, height as u32, 0, 0, 0, height as u32, pixels.as_ptr().cast(), &info, DIB_RGB_COLORS);
            EndPaint(self.window, &paint);
        }
    }

    fn hover(&mut self, place: Option<Place>) {
        if self.hovered != place {
            self.hovered = place;
            // SAFETY: our own window.
            unsafe { InvalidateRect(self.window, null(), 0) };
        }
    }

    fn place_at(&self, l: LPARAM) -> Option<Place> {
        let at = POINT { x: i32::from(l as i16), y: i32::from((l >> 16) as i16) };
        let scale = self.scale();
        self.picture.at(Point::new(f64::from(at.x) / scale, f64::from(at.y) / scale))
    }

    /// What was clicked, once the button is let go on the same thing.
    fn released(&mut self, l: LPARAM) -> Option<(Arc<Inner>, Place)> {
        let place = self.place_at(l)?;
        (self.pressed.take()? == place).then(|| (self.inner.clone(), place))
    }
}

fn with<R: Default>(run: impl FnOnce(&mut Host) -> R) -> R {
    HOST.with(|h| h.try_borrow_mut().ok().and_then(|mut h| h.as_mut().map(run))).unwrap_or_default()
}

unsafe extern "system" fn on_message(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match message {
        WAKE | WM_TIMER => refresh(),
        // Other places and sizes, but not in the middle of the call that caused this.
        WM_DPICHANGED | WM_DISPLAYCHANGE | WM_SETTINGCHANGE => {
            PostMessageW(window, WAKE, 0, 0);
        }
        WM_PAINT => {
            let is_painted = HOST.with(|h| h.try_borrow().is_ok_and(|h| h.as_ref().is_some_and(|h| {
                h.paint();
                true
            })));
            if !is_painted {
                return DefWindowProcW(window, message, w, l);
            }
        }
        WM_ERASEBKGND => return 1,
        WM_MOUSEACTIVATE => return MA_NOACTIVATE as LRESULT,
        WM_SETCURSOR => {
            SetCursor(LoadCursorW(null_mut(), IDC_HAND));
            return 1;
        }
        WM_MOUSEMOVE => with(|h| {
            let mut event = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: window, dwHoverTime: 0 };
            TrackMouseEvent(&mut event);
            h.hover(h.place_at(l));
        }),
        MOUSE_LEFT => with(|h| {
            h.pressed = None;
            h.hover(None);
        }),
        WM_LBUTTONDOWN => with(|h| h.pressed = if h.changed.elapsed() > HOLD { h.place_at(l) } else { None }),
        WM_LBUTTONUP => {
            if let Some((inner, place)) = with(|h| h.released(l)) {
                match place {
                    Place::Close(key) => inner.close(&key),
                    Place::Note(key) => {
                        inner.close(&key);
                        (inner.open)(Some(&key));
                    }
                    Place::More => (inner.open)(None),
                }
                refresh();
            }
        }
        _ => return DefWindowProcW(window, message, w, l),
    }
    0
}
