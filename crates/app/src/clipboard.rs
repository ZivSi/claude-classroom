//! Text on the clipboard of Windows.

use windows_sys::Win32::Foundation::{GlobalFree, HWND};
use windows_sys::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, SetClipboardData};
use windows_sys::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE};
use windows_sys::Win32::System::Threading::Sleep;

const CF_UNICODETEXT: u32 = 13;

/// Another program may hold on to it for a moment.
fn open(window: isize) -> bool {
    // SAFETY: Plain calls.
    unsafe {
        for _ in 0..10 {
            if OpenClipboard(window as HWND) != 0 {
                return true;
            }
            Sleep(10);
        }
    }
    false
}

/// None when there is no text. `max`: how much of it is of any use, in UTF-16 units.
pub fn text(window: isize, max: usize) -> Option<String> {
    // SAFETY: The memory belongs to the clipboard, which stays open until we have read it, and never more than its size.
    unsafe {
        if !open(window) {
            return None;
        }
        let mut text = None;
        let memory = GetClipboardData(CF_UNICODETEXT);
        if !memory.is_null() {
            let source = GlobalLock(memory).cast::<u16>();
            if !source.is_null() {
                let units = std::slice::from_raw_parts(source, (GlobalSize(memory) / 2).min(max));
                let end = units.iter().position(|u| *u == 0).unwrap_or(units.len());
                text = Some(String::from_utf16_lossy(&units[..end]));
                GlobalUnlock(memory);
            }
        }
        CloseClipboard();
        text
    }
}

/// False when another program holds on to the clipboard.
pub fn set_text(window: isize, text: &str) -> bool {
    // Windows programs expect both characters at the end of a line.
    let text = text.replace("\r\n", "\n").replace('\n', "\r\n");
    let text: Vec<u16> = text.encode_utf16().filter(|c| *c != 0).chain([0]).collect();
    // SAFETY: The memory is as large as the text. After SetClipboardData it belongs to Windows, before that we free it.
    unsafe {
        if !open(window) {
            return false;
        }
        let mut done = false;
        let memory = GlobalAlloc(GMEM_MOVEABLE, text.len() * 2);
        if !memory.is_null() {
            let target = GlobalLock(memory).cast::<u16>();
            if !target.is_null() {
                std::ptr::copy_nonoverlapping(text.as_ptr(), target, text.len());
                GlobalUnlock(memory);
                EmptyClipboard();
                done = !SetClipboardData(CF_UNICODETEXT, memory).is_null();
            }
            if !done {
                GlobalFree(memory);
            }
        }
        CloseClipboard();
        done
    }
}
