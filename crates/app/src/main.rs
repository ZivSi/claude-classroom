//! Claude Classroom: shows running Claude Code sessions as robots in a classroom.
//! Options: "--demo" shows made-up sessions, with "--busy" none that wait.
#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
mod clipboard;
mod main_window;
mod services;
mod timeline_view;
mod ui;
#[cfg(windows)]
mod window_cover;

fn main() {
    // An error of ours ends the program here: Windows would send a report about it to Microsoft.
    std::panic::set_hook(Box::new(|panic| {
        eprintln!("{panic}");
        std::process::exit(101);
    }));
    let has = |option: &str| std::env::args_os().skip(1).any(|a| a == option);
    let demo = has("--demo");
    ui::window::run("Claude Classroom", !demo, |window| Box::new(main_window::MainWindow::new(window, demo, has("--busy"))));
}
