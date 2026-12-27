//! Functions of Windows that are only loaded when one of them is called. The reporter starts with every hook of Claude Code: if these stood
//! in its list of libraries, Windows would load all of them each time, and nearly no start needs them.

use std::ffi::{c_char, c_void, CStr};
use std::ptr::null_mut;

#[link(name = "kernel32")]
extern "system" {
    fn LoadLibraryExW(name: *const u16, file: *mut c_void, flags: u32) -> *mut c_void;
    fn GetProcAddress(library: *mut c_void, name: *const c_char) -> *mut c_void;
}

/// Where a function is, or null. Libraries only come from the folder of Windows, and are never let go.
pub fn find(library: &str, name: &CStr) -> usize {
    const SEARCH_SYSTEM32: u32 = 0x800;
    let library: Vec<u16> = library.encode_utf16().chain([0]).collect();
    // SAFETY: both names end with a zero.
    unsafe {
        let library = LoadLibraryExW(library.as_ptr(), null_mut(), SEARCH_SYSTEM32);
        if library.is_null() { 0 } else { GetProcAddress(library, name.as_ptr()) as usize }
    }
}

/// Declares them as `extern "system"` would. One that this Windows does not have does nothing, and returns zero.
#[macro_export]
macro_rules! late {
    ($library:literal: $(fn $name:ident($($arg:ident: $kind:ty),* $(,)?) $(-> $result:ty)?;)*) => { $(
        #[allow(non_snake_case, clippy::too_many_arguments)]
        unsafe fn $name($($arg: $kind),*) $(-> $result)? {
            static PLACE: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
            const NAME: &std::ffi::CStr = match std::ffi::CStr::from_bytes_with_nul(concat!(stringify!($name), "\0").as_bytes()) { Ok(name) => name, Err(_) => panic!() };
            let place = *PLACE.get_or_init(|| $crate::late::find($library, NAME));
            if place == 0 {
                return std::mem::zeroed();
            }
            std::mem::transmute::<usize, unsafe extern "system" fn($($kind),*) $(-> $result)?>(place)($($arg),*)
        }
    )* };
}
