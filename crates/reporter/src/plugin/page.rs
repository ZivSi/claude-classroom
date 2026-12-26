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

/// Only our own files, WebAssembly among them, and no code or styles inside of the HTML. T3 Code may show the page in a frame: its desktop
/// app has the address t3code://app (t3code-dev:// while it is developed), its web version is on some port of this computer.
pub const POLICY: &str = "default-src 'none'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self'; img-src 'self' data: blob:; font-src 'self'; \
    connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'self' t3code: t3code-dev: http://127.0.0.1:* http://localhost:*";

pub fn find(path: &str) -> Option<&'static File> {
    FILES.iter().find(|f| f.path == path)
}
