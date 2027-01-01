//! Reads Markdown files of this computer, for the app and for the helper of the plugin. The paths come from reports, so only plain local .md files are touched.

use std::fs::File;
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};

use crate::ReadDoc;

/// In UTF-16 units.
const MAX_LENGTH: usize = 100_000;

/// The file, or None if it cannot be shown here.
pub fn find(path: &str) -> Option<PathBuf> {
    // Looking at a network path would already sign in to that computer.
    if !ReadDoc::is_doc(path) || !is_plain_local(path) {
        return None;
    }
    let file = Path::new(path);
    file.is_file().then(|| file.to_path_buf())
}

/// A full path on a drive. Two slashes at the start, of any kind, lead to another computer or to a device.
pub fn is_plain_local(path: &str) -> bool {
    let b = path.as_bytes();
    if cfg!(windows) {
        matches!(b, [drive, b':', b'\\' | b'/', ..] if drive.is_ascii_alphabetic() && !is_of_another_computer(*drive))
    } else {
        b.first() == Some(&b'/') && !matches!(b.get(1), Some(b'/' | b'\\'))
    }
}

/// Such a drive has a letter too. This only looks at the list of drives.
#[cfg(windows)]
fn is_of_another_computer(drive: u8) -> bool {
    const REMOTE: u32 = 4;
    // SAFETY: the text ends with a zero.
    unsafe { windows_sys::Win32::Storage::FileSystem::GetDriveTypeW([drive.into(), u16::from(b':'), u16::from(b'\\'), 0].as_ptr()) == REMOTE }
}

#[cfg(not(windows))]
fn is_of_another_computer(_: u8) -> bool {
    false
}

pub fn read(path: &str) -> String {
    let Some(file) = find(path) else { return "This file is not there any more.".into() };
    let mut bytes = Vec::new();
    // A unit takes at most 3 bytes, and the file can start with a mark of 3 bytes.
    match File::open(file).and_then(|f| f.take(MAX_LENGTH as u64 * 3 + 3).read_to_end(&mut bytes)) {
        Ok(_) => cut(decode(&bytes)),
        Err(e) if e.kind() == ErrorKind::PermissionDenied => format!("This file cannot be read: Access to the path '{path}' is denied."),
        Err(e) => format!("This file cannot be read: {e}"),
    }
}

fn cut(mut text: String) -> String {
    let mut length = 0;
    for (at, c) in text.char_indices() {
        if length + c.len_utf16() > MAX_LENGTH {
            text.truncate(at);
            length = MAX_LENGTH;
            break;
        }
        length += c.len_utf16();
    }
    if length == MAX_LENGTH {
        text.push_str("\n…");
    }
    text
}

/// UTF-8, or UTF-16 with a mark at its start (some editors on Windows). What is not text becomes a replacement character.
pub fn decode(bytes: &[u8]) -> String {
    let wide = |rest: &[u8], unit: fn([u8; 2]) -> u16| {
        let units = rest.as_chunks::<2>().0.iter().map(|pair| unit(*pair));
        char::decode_utf16(units).map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER)).collect()
    };
    match bytes {
        [0xEF, 0xBB, 0xBF, rest @ ..] => String::from_utf8_lossy(rest).into_owned(),
        [0xFF, 0xFE, rest @ ..] => wide(rest, u16::from_le_bytes),
        [0xFE, 0xFF, rest @ ..] => wide(rest, u16::from_be_bytes),
        _ => String::from_utf8_lossy(bytes).into_owned(),
    }
}
