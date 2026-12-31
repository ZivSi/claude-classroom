//! Adds and removes this program's hooks in Claude Code's settings.json, leaving all else alone.

use crate::action_name::file_name;
use crate::files::write_file;
use crate::hook_translator::{self, EVENTS};
use crate::json::{decode, is_name, Json};
use std::borrow::Cow;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// How long a permission question can be answered in the app.
pub const ASK_TIMEOUT: Duration = Duration::from_secs(3600);

fn settings_path(config_dir: &str) -> PathBuf {
    Path::new(config_dir).join("settings.json")
}

fn backup_path(config_dir: &str) -> PathBuf {
    Path::new(config_dir).join("settings.json.before-classroom")
}

/// Whether `install` can understand the file. Changes nothing.
pub fn check(config_dir: &str) -> io::Result<()> {
    understand(config_dir, &read(config_dir)?).map(drop)
}

/// Takes the file away if there was none before the installation, and nothing is in it now.
pub fn remove_if_empty(config_dir: &str) {
    let is_empty = read(config_dir).is_ok_and(|text| Json::parse(&text) == Ok(Json::Object(Vec::new())));
    if is_empty && !backup_path(config_dir).exists() {
        let _ = std::fs::remove_file(settings_path(config_dir)); // Empty settings do no harm.
    }
}

pub fn install(config_dir: &str, executable: &str, answers: bool) -> io::Result<()> {
    let text = read(config_dir)?;
    let mut settings = understand(config_dir, &text)?;
    let is_original = !remove_ours(&mut settings);
    for (name, blocking) in EVENTS {
        // "args" makes Claude Code start the program directly, so no shell can misread the path.
        add(&mut settings, name, handler(executable, "hook", config_dir, if blocking { 3 } else { 15 }, blocking));
    }
    // Only a word to Claude, so nobody waits for the app.
    // An older reporter does not know this option and does nothing. An unknown command would block the prompt.
    let mut tip = handler(executable, "hook", config_dir, 3, true);
    if let Json::Object(members) = &mut tip {
        for (_, args) in members.iter_mut().filter(|m| m.0 == "args") {
            if let Json::List(args) = args {
                args.push(Json::string(hook_translator::TIP_OPTION));
            }
        }
    }
    add(&mut settings, "UserPromptSubmit", tip.clone());
    add(&mut settings, "SubagentStart", tip);
    // Claude Code shows its own question at the same time, and the first answer counts.
    if answers {
        add(&mut settings, "PermissionRequest", handler(executable, "ask", config_dir, ASK_TIMEOUT.as_secs(), true));
    }
    save(config_dir, &settings, &text, is_original)
}

fn handler(executable: &str, command: &str, config_dir: &str, timeout: u64, blocking: bool) -> Json<'static> {
    let mut members = vec![
        ("type".into(), Json::string("command")),
        ("command".into(), Json::string(executable)),
        ("args".into(), Json::List([command, "--config-dir", config_dir].map(Json::string).into())),
        ("timeout".into(), Json::Number(timeout.to_string().into())),
    ];
    if !blocking {
        members.push(("async".into(), Json::Bool(true)));
    }
    Json::Object(members)
}

fn add<'a>(settings: &mut Json<'a>, event: &'static str, handler: Json<'a>) {
    let hooks = member(settings, "hooks", Json::Object(Vec::new()));
    let groups = member(hooks, event, Json::List(Vec::new()));
    if let Json::List(groups) = groups {
        groups.push(Json::Object(vec![("hooks".into(), Json::List(vec![handler]))]));
    }
}

/// The member with this name, which becomes `empty` if it is missing or null. `understand` made sure that it is of the right type.
fn member<'b, 'a>(of: &'b mut Json<'a>, name: &'static str, empty: Json<'a>) -> &'b mut Json<'a> {
    let Json::Object(members) = of else { return of };
    let at = members.iter().position(|m| is_name(&m.0, name)).unwrap_or_else(|| {
        members.push((name.into(), Json::Null));
        members.len() - 1
    });
    let value = &mut members[at].1;
    if *value == Json::Null {
        *value = empty;
    }
    value
}

/// Whether hooks of ours are there. When in doubt, they are.
pub fn is_installed(config_dir: &str) -> bool {
    let Ok(text) = read(config_dir) else { return true };
    match understand(config_dir, &text) {
        Ok(mut settings) => remove_ours(&mut settings),
        Err(_) => text.contains("claude-reporter"),
    }
}

/// Whether the person has switched off all hooks of this folder.
pub fn is_switched_off(config_dir: &str) -> bool {
    read(config_dir).is_ok_and(|text| Json::parse(&text).is_ok_and(|settings| settings.get("disableAllHooks") == Some(&Json::Bool(true))))
}

/// Returns false if there was nothing to remove.
pub fn uninstall(config_dir: &str) -> io::Result<bool> {
    let text = read(config_dir)?;
    let mut settings = understand(config_dir, &text)?;
    if !remove_ours(&mut settings) {
        return Ok(false);
    }
    save(config_dir, &settings, &text, false)?;
    Ok(true)
}

fn read(config_dir: &str) -> io::Result<String> {
    let path = settings_path(config_dir);
    match std::fs::read_to_string(&path) {
        Ok(text) => Ok(text.strip_prefix('\u{feff}').map(str::to_owned).unwrap_or(text)),
        // A link whose target is missing, for example on a drive that is not there right now, must not be replaced by a new file.
        Err(e) if e.kind() == io::ErrorKind::NotFound && std::fs::symlink_metadata(&path).is_err() => Ok(String::new()),
        Err(e) => Err(io::Error::new(e.kind(), format!("Cannot read {}: {e}", path.display()))),
    }
}

/// Refuses values of the wrong type: it is the person's file, so let them fix it.
fn understand<'a>(config_dir: &str, text: &'a str) -> io::Result<Json<'a>> {
    let path = settings_path(config_dir);
    let path = path.display();
    let refuse = |why: String| Err(io::Error::new(io::ErrorKind::InvalidData, why));
    if text.trim().is_empty() {
        return Ok(Json::Object(Vec::new()));
    }
    let settings = match Json::parse(text) {
        Ok(settings) => settings,
        Err(e) => return refuse(format!("{path} is not valid JSON, so nothing was changed. {e}")),
    };
    let Json::Object(members) = &settings else { return refuse(format!("{path} is not a JSON object.")) };
    let mut twice = repeats(members);
    match settings.get("hooks") {
        None | Some(Json::Null) => {}
        Some(Json::Object(by_event)) if by_event.iter().all(|e| matches!(e.1, Json::List(_))) => twice |= repeats(by_event),
        _ => return refuse(format!("The \"hooks\" part of {path} has an unexpected form. Nothing was changed.")),
    }
    if twice {
        return refuse(format!("{path} contains the same name twice, so nothing was changed."));
    }
    Ok(settings)
}

fn repeats(members: &[(Cow<str>, Json)]) -> bool {
    let mut names: Vec<_> = members.iter().map(|m| decode(&m.0).unwrap_or(Cow::Borrowed(&m.0))).collect();
    names.sort_unstable();
    names.windows(2).any(|pair| pair[0] == pair[1])
}

fn remove_ours(settings: &mut Json) -> bool {
    let Json::Object(members) = settings else { return false };
    let Some(at) = members.iter().position(|m| is_name(&m.0, "hooks")) else { return false };
    let Json::Object(hooks) = &mut members[at].1 else { return false };
    let mut removed = false;
    hooks.retain_mut(|(_, groups)| {
        let Json::List(groups) = groups else { return true };
        let mut here = false;
        groups.retain_mut(|group| {
            let Json::Object(parts) = group else { return true };
            let Some((_, Json::List(handlers))) = parts.iter_mut().find(|p| is_name(&p.0, "hooks")) else { return true };
            let before = handlers.len();
            handlers.retain(|h| !is_ours(h));
            let ours = handlers.len() < before;
            here |= ours;
            !(ours && handlers.is_empty())
        });
        removed |= here;
        !(here && groups.is_empty())
    });
    if removed && hooks.is_empty() {
        members.remove(at);
    }
    removed
}

/// By the name of the program. The old C# reporter had the same one, so its hooks go as well.
fn is_ours(handler: &Json) -> bool {
    handler.text("command").is_some_and(|c| matches!(file_name(&c), "claude-reporter" | "claude-reporter.exe"))
}

/// `is_original`: nothing of ours was in it so far.
fn save(config_dir: &str, settings: &Json, before: &str, is_original: bool) -> io::Result<()> {
    std::fs::create_dir_all(config_dir)?;
    let path = settings_path(config_dir);
    let line_end = if before.contains("\r\n") { "\r\n" } else { "\n" };
    let text = settings.pretty(line_end) + line_end;
    if text == before {
        return Ok(());
    }
    // Replacing the file would work on some systems, but who protects it means it.
    if std::fs::metadata(&path).is_ok_and(|m| m.permissions().readonly()) {
        return Err(io::Error::new(io::ErrorKind::PermissionDenied, format!("{} is write-protected, so nothing was changed.", path.display())));
    }
    // Keep the very first original: later installs must not overwrite it.
    let backup = backup_path(config_dir);
    if is_original && path.exists() && !backup.exists() {
        // In one step: half a copy from a full disk would count as the original from then on.
        write_file(&backup, &std::fs::read_to_string(&path)?, true)?;
    }
    // Claude Code writes this file too.
    if read(config_dir)? != before {
        return Err(io::Error::new(io::ErrorKind::ResourceBusy, format!("{} was just changed by another program. Nothing was changed here. Please try again.", path.display())));
    }
    write_file(&path, &text, false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TempDir;

    const EXE: &str = r"C:\Users\Jo Doe\.claude-classroom\bin\claude-reporter.exe";

    fn settings(dir: &str) -> String {
        std::fs::read_to_string(settings_path(dir)).unwrap()
    }

    #[test]
    fn install_twice_then_uninstall_restores_the_original() {
        let temp = TempDir::new();
        let dir = temp.path("");
        let original = r#"{"model":"x","hooks":{"Stop":[{"hooks":[{"type":"command","command":"say done"}]}]}}"#;
        std::fs::write(settings_path(&dir), original).unwrap();
        install(&dir, EXE, false).unwrap();
        install(&dir, EXE, false).unwrap();

        let text = settings(&dir);
        let now = Json::parse(&text).unwrap();
        let Some(Json::Object(hooks)) = now.get("hooks") else { panic!() };
        let mut names: Vec<&str> = hooks.iter().map(|h| &*h.0).collect();
        names.sort();
        let mut expected: Vec<&str> = EVENTS.iter().map(|e| e.0).collect();
        expected.sort();
        assert_eq!(expected, names);
        assert_eq!(2, now.get("hooks").unwrap().list("Stop").unwrap().len());
        assert_eq!(original, std::fs::read_to_string(temp.path("settings.json.before-classroom")).unwrap());

        assert!(uninstall(&dir).unwrap());
        assert_eq!(original, Json::parse(&settings(&dir)).unwrap().compact());
        assert!(!uninstall(&dir).unwrap());
    }

    #[test]
    fn other_content_stays_as_it_is() {
        let temp = TempDir::new();
        let dir = temp.path("");
        let original = "\u{feff}{\r\n  \"z\": 1.50,\r\n  \"a\": \"\\u003C<\u{1F600}\\/\",\r\n  \"hooks\": {\r\n    \"Mine\": [],\r\n    \"Stop\": [\r\n      7,\r\n      {\r\n        \"x\": {}\r\n      }\r\n    ]\r\n  }\r\n}\r\n";
        std::fs::write(settings_path(&dir), original).unwrap();
        install(&dir, EXE, true).unwrap();
        assert!(uninstall(&dir).unwrap());
        assert_eq!(original.trim_start_matches('\u{feff}'), settings(&dir));
    }

    #[test]
    fn install_never_touches_settings_it_does_not_understand() {
        for content in ["{ broken", r#"{"hooks":[]}"#, r#"{"hooks":{"Stop":{}}}"#, "[]", r#"{"a":1,"\u0061":2}"#, "{} // x"] {
            let temp = TempDir::new();
            let dir = temp.path("");
            std::fs::write(settings_path(&dir), content).unwrap();
            assert_eq!(io::ErrorKind::InvalidData, install(&dir, "claude-reporter", false).unwrap_err().kind());
            assert_eq!(content, settings(&dir));
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_link_that_leads_nowhere_stays() {
        let temp = TempDir::new();
        let dir = temp.path("");
        std::os::unix::fs::symlink(temp.path("elsewhere.json"), settings_path(&dir)).unwrap();
        assert!(install(&dir, EXE, false).is_err() && uninstall(&dir).is_err());
        assert!(std::fs::symlink_metadata(settings_path(&dir)).unwrap().is_symlink());
    }

    #[test]
    fn a_protected_file_stays_and_the_same_again_is_not_written() {
        let temp = TempDir::new();
        let dir = temp.path("");
        install(&dir, EXE, false).unwrap();
        let protect = |on: bool| {
            let mut rights = std::fs::metadata(settings_path(&dir)).unwrap().permissions();
            rights.set_readonly(on);
            std::fs::set_permissions(settings_path(&dir), rights).unwrap();
        };
        protect(true);
        install(&dir, EXE, false).unwrap();
        assert_eq!(io::ErrorKind::PermissionDenied, uninstall(&dir).unwrap_err().kind());
        protect(false);
        assert!(uninstall(&dir).unwrap());
        remove_if_empty(&dir);
        assert!(!settings_path(&dir).exists(), "there was none before");
        std::fs::write(settings_path(&dir), "{}").unwrap();
        install(&dir, EXE, false).unwrap();
        uninstall(&dir).unwrap();
        remove_if_empty(&dir);
        assert!(settings_path(&dir).exists());
    }

    #[test]
    fn a_change_by_someone_else_is_not_overwritten() {
        let temp = TempDir::new();
        let dir = temp.path("");
        std::fs::write(settings_path(&dir), "{}").unwrap();
        let text = read(&dir).unwrap();
        std::fs::write(settings_path(&dir), r#"{"model":"x"}"#).unwrap();
        assert!(save(&dir, &Json::Object(Vec::new()), &text, true).is_err());
        assert_eq!(r#"{"model":"x"}"#, settings(&dir));
    }

    /// Beside the one that reports. Claude Code waits for it, because it reads what it prints.
    #[test]
    fn claude_is_asked_with_each_prompt_and_an_agent_when_it_starts() {
        let temp = TempDir::new();
        let dir = temp.path("");
        let original = r#"{"hooks":{"SubagentStart":[{"hooks":[{"type":"command","command":"say hello"}]}]}}"#;
        std::fs::write(settings_path(&dir), original).unwrap();
        install(&dir, EXE, false).unwrap();
        install(&dir, EXE, false).unwrap();
        let text = settings(&dir);
        let now = Json::parse(&text).unwrap();
        for (event, others) in [("UserPromptSubmit", 0), ("SubagentStart", 1)] {
            let all: Vec<&Json> = now.get("hooks").unwrap().list(event).unwrap().iter().flat_map(|group| group.list("hooks").unwrap()).skip(others).collect();
            let how: Vec<_> = all.iter().map(|h| (h.list("args").unwrap().last() == Some(&Json::string(hook_translator::TIP_OPTION)), h.is_true("async"), h.integer("timeout").unwrap())).collect();
            assert_eq!(vec![(false, true, 15), (true, false, 3)], how, "{event}");
        }
        assert!(uninstall(&dir).unwrap());
        assert_eq!(original, Json::parse(&settings(&dir)).unwrap().compact());
    }

    #[test]
    fn answers_need_consent() {
        let temp = TempDir::new();
        let dir = temp.path("new");
        // How many there are, and of the last one: whether it asks, whether it is async, and its timeout.
        let asks = || {
            let text = settings(&dir);
            let now = Json::parse(&text).unwrap();
            let asks = now.get("hooks").unwrap().list("PermissionRequest").unwrap();
            let ask = &asks[asks.len() - 1].list("hooks").unwrap()[0];
            (asks.len(), ask.list("args").unwrap()[0] == Json::string("ask"), ask.is_true("async"), ask.integer("timeout").unwrap())
        };
        install(&dir, "/x/claude-reporter", false).unwrap();
        assert_eq!((1, false, true, 15), asks());
        install(&dir, "/x/claude-reporter", true).unwrap();
        assert_eq!((2, true, false, 3600), asks());
        install(&dir, "/x/claude-reporter", false).unwrap();
        assert_eq!((1, false, true, 15), asks());
    }
}
