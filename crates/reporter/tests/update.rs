//! The setup of a new version runs `claude-reporter update`.

use std::path::Path;
use std::process::Command;

#[test]
fn the_copy_that_hooks_use_gets_the_new_version() {
    let reporter = Path::new(env!("CARGO_BIN_EXE_claude-reporter"));
    let home = std::env::temp_dir().join(format!("classroom-update-{}", std::process::id()));
    let bin = home.join(".claude-classroom/bin");
    let copy = bin.join(reporter.file_name().unwrap());
    std::fs::create_dir_all(&home).unwrap();
    let update = || assert!(Command::new(reporter).arg("update").env("HOME", &home).env("USERPROFILE", &home).status().unwrap().success());
    update();
    assert!(!home.join(".claude-classroom").exists(), "a computer that was never connected stays as it is");
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::write(&copy, "an old version").unwrap();
    update();
    assert!(std::fs::read(&copy).unwrap() == std::fs::read(reporter).unwrap());
    let _ = std::fs::remove_dir_all(&home);
}
