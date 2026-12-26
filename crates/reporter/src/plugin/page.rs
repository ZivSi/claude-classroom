//! The files of the page. They are part of the program, so no path from outside ever leads to a file on the disk.

pub struct File {
    /// As in the address: "/" is the page itself.
    pub path: &'static str,
    /// Of this kind: text/html; charset=utf-8, text/javascript; charset=utf-8, text/css; charset=utf-8, application/wasm, image/png.
    pub kind: &'static str,
    pub content: &'static [u8],
}

/// To add a file, add a line, for example:
/// `File { path: "/room.wasm", kind: "application/wasm", content: include_bytes!("../../../../plugin/page/room.wasm") }`
pub const FILES: &[File] = &[File { path: "/", kind: "text/html; charset=utf-8", content: include_bytes!("placeholder.html") }];

/// Only our own files, WebAssembly among them, and no code or styles inside of the HTML. T3 Code shows the page in its browser panel, where it
/// stands alone, so nobody has a reason to put it into a frame.
pub const POLICY: &str = "default-src 'none'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self'; img-src 'self' data: blob:; font-src 'self'; \
    connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";

pub fn find(path: &str) -> Option<&'static File> {
    FILES.iter().find(|f| f.path == path)
}
