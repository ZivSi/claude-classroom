//! Brings the page of the plugin into the program. CLASSROOM_PAGE is the folder that scripts/page.sh has made, as a full path. Without it the
//! program has only a line of text for a page, so that nobody needs the WebAssembly step to build or test.

use std::path::Path;

fn main() {
    println!("cargo::rerun-if-env-changed=CLASSROOM_PAGE");
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rustc-check-cfg=cfg(has_page)");
    let Some(page) = std::env::var_os("CLASSROOM_PAGE").filter(|p| !p.is_empty()) else { return };
    let out = std::env::var_os("OUT_DIR").expect("cargo sets it");
    for name in ["index.html.gz", "room.css.gz", "room.js.gz", "room.wasm.gz", "font.woff2.gz"] {
        let file = Path::new(&page).join(name);
        println!("cargo::rerun-if-changed={}", file.display());
        if let Err(e) = std::fs::copy(&file, Path::new(&out).join(name)) {
            panic!("{} is missing ({e}). Run scripts/page.sh first.", file.display());
        }
    }
    println!("cargo::rustc-cfg=has_page");
}
