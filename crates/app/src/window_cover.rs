//! Whether other windows hide ours completely, or it is on another virtual desktop. Windows does not tell, so this asks at a
//! grid of points whose window is there. Elsewhere, and in case of doubt, a window counts as visible.

use windows_sys::Win32::Foundation::{HWND, POINT, RECT};
use windows_sys::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetAncestor, GetWindowRect, WindowFromPoint, GA_ROOT};

const POINTS: i32 = 8;

pub fn is_covered(window: isize) -> bool {
    let window = window as HWND;
    // SAFETY: Plain calls that only read. A window that is gone makes them fail.
    unsafe {
        let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        if GetWindowRect(window, &mut r) == 0 || r.right <= r.left || r.bottom <= r.top {
            return false;
        }
        let mut cloaked = 0i32;
        if DwmGetWindowAttribute(window, DWMWA_CLOAKED as u32, (&raw mut cloaked).cast(), 4) == 0 && cloaked != 0 {
            return true;
        }
        for x in 0..POINTS {
            for y in 0..POINTS {
                // In the middle of each field, so that the invisible border of the window does not count.
                let point = POINT { x: r.left + (r.right - r.left) * (2 * x + 1) / (2 * POINTS), y: r.top + (r.bottom - r.top) * (2 * y + 1) / (2 * POINTS) };
                if GetAncestor(WindowFromPoint(point), GA_ROOT) == window {
                    return false;
                }
            }
        }
        true
    }
}
