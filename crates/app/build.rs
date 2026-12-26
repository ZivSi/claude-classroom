//! Puts the icon, the version and the manifest into the Windows program.

use std::{env, fs, path::Path, process::Command};

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../../installer/app.ico");
    println!("cargo:rerun-if-changed=app.manifest");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let version = env::var("CARGO_PKG_VERSION").unwrap_or_default();
    let numbers = format!("{},0", version.replace('.', ","));
    let here = env::var("CARGO_MANIFEST_DIR").unwrap_or_default().replace('\\', "/");
    let out = env::var("OUT_DIR").unwrap_or_default();
    let rc = format!(
        r#"1 ICON "{here}/../../installer/app.ico"
1 24 "{here}/app.manifest"
1 VERSIONINFO
FILEVERSION {numbers}
PRODUCTVERSION {numbers}
FILEOS 0x40004
FILETYPE 1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904b0"
    BEGIN
      VALUE "FileDescription", "Claude Classroom"
      VALUE "ProductName", "Claude Classroom"
      VALUE "InternalName", "ClaudeClassroom"
      VALUE "OriginalFilename", "ClaudeClassroom.exe"
      VALUE "FileVersion", "{version}"
      VALUE "ProductVersion", "{version}"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
"#
    );
    let source = Path::new(&out).join("app.rc");
    fs::write(&source, rc).expect("app.rc cannot be written");
    let gnu = env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("gnu");
    let target = Path::new(&out).join(if gnu { "app-res.o" } else { "app.res" });
    let status = if gnu {
        // Compilers that build for another system put its name in front.
        let prefixed = "x86_64-w64-mingw32-windres";
        let tool = if Command::new(prefixed).arg("--version").output().is_ok() { prefixed } else { "windres" };
        Command::new(tool).arg("-O").arg("coff").arg("-i").arg(&source).arg("-o").arg(&target).status()
    } else {
        Command::new("rc.exe").arg("/nologo").arg("/fo").arg(&target).arg(&source).status()
    };
    match status {
        Ok(s) if s.success() => println!("cargo:rustc-link-arg-bins={}", target.display()),
        _ => println!("cargo:warning=No resource compiler, so the program has no icon and no manifest."),
    }
}
