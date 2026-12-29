//! The files of the page. They are part of the program, so no path from outside ever leads to a file on the disk.

use std::hash::{DefaultHasher, Hash, Hasher};

pub struct File {
    /// As in the address: "/" is the page itself.
    pub path: &'static str,
    /// Of this kind: text/html; charset=utf-8, text/javascript; charset=utf-8, text/css; charset=utf-8, application/wasm, font/woff2, image/png.
    pub kind: &'static str,
    pub content: &'static [u8],
    /// Every browser understands it, so there is no second copy for others.
    pub is_gzip: bool,
}

/// What scripts/page.sh made. build.rs brings it here; to add a file, add it there too.
#[cfg(has_page)]
pub const FILES: &[File] = &[
    File { path: "/", kind: "text/html; charset=utf-8", content: include_bytes!(concat!(env!("OUT_DIR"), "/index.html.gz")), is_gzip: true },
    File { path: "/room.css", kind: "text/css; charset=utf-8", content: include_bytes!(concat!(env!("OUT_DIR"), "/room.css.gz")), is_gzip: true },
    File { path: "/room.js", kind: "text/javascript; charset=utf-8", content: include_bytes!(concat!(env!("OUT_DIR"), "/room.js.gz")), is_gzip: true },
    File { path: "/room.wasm", kind: "application/wasm", content: include_bytes!(concat!(env!("OUT_DIR"), "/room.wasm.gz")), is_gzip: true },
    File { path: "/font.woff2", kind: "font/woff2", content: include_bytes!(concat!(env!("OUT_DIR"), "/font.woff2.gz")), is_gzip: true },
];
#[cfg(not(has_page))]
pub const FILES: &[File] = &[File { path: "/", kind: "text/html; charset=utf-8", content: include_bytes!("placeholder.html"), is_gzip: false }];

/// Only our own files, WebAssembly among them, and no code or styles inside of the HTML. T3 Code shows the page in its browser panel, where it
/// stands alone, so nobody has a reason to put it into a frame.
pub const POLICY: &str = "default-src 'none'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self'; img-src 'self' data: blob:; font-src 'self'; \
    connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";

pub fn find(path: &str) -> Option<&'static File> {
    FILES.iter().find(|f| f.path == path)
}

/// Another one after an update that changed the page. Then an open page loads itself again.
pub fn version() -> u64 {
    let mut hasher = DefaultHasher::new();
    FILES.iter().for_each(|file| file.content.hash(&mut hasher));
    hasher.finish()
}
