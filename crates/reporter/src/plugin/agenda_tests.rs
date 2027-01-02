//! Most of these show a bug that the first version had.

use super::*;
use crate::testing::TempDir;
use serde_json::json;

const NOW: Time = 1_780_000_000_000;

fn load(temp: &TempDir) -> Agenda {
    Agenda::load(Path::new(&temp.path("")), NOW)
}

fn put(temp: &TempDir, text: &str) {
    std::fs::write(temp.path(FILE), text).unwrap();
}

/// With this file, which has just got longer.
fn with(temp: &TempDir, text: &str) -> Agenda {
    put(temp, text);
    let agenda = load(temp);
    lock(&agenda.state).is_longer = true;
    agenda
}

fn file(temp: &TempDir) -> String {
    std::fs::read_to_string(temp.path(FILE)).unwrap_or_default()
}

fn ours(agenda: &Agenda) -> Vec<String> {
    lock(&agenda.doc).page.ours().map(|(_, words, _)| words.to_owned()).collect()
}

fn waiting(agenda: &Agenda) -> Vec<String> {
    lock(&agenda.state).heard.iter().map(|h| h.words.clone()).collect()
}

fn topics(count: usize) -> String {
    (0..count).map(|i| format!("- Topic{i} thing{i} matters{i}. (2026-05-{:02})\n", i % 20 + 1)).collect()
}

fn new(line: &str, message: u64, quote: &str) -> Value {
    json!({ "part": "Goals", "line": line, "here": false, "message": message, "quote": quote })
}

fn here(line: &str, quote: &str) -> Value {
    json!({ "part": "Goals", "line": line, "here": true, "message": 1, "quote": quote })
}

/// Asks, and gives this answer.
fn answer(agenda: &Agenda, said: &str, never: &[String], now: Time) -> Result<bool, &'static str> {
    let ask = agenda.next(never, now).expect("it is time");
    let result = agenda.learn(&ask, said, never, now);
    agenda.is_over(&ask, result);
    result
}

/// One message, and what the model makes of it.
fn hears(agenda: &Agenda, message: &str, project: &str, never: &[String], line: Value) -> Result<bool, &'static str> {
    let now = NOW + DAY;
    agenda.hear(message, project, now - EVERY);
    lock(&agenda.state).compacted_at = now;
    answer(agenda, &json!({ "add": [line] }).to_string(), never, now)
}

fn grow(agenda: &Agenda, now: Time) -> Result<bool, &'static str> {
    agenda.hear(&format!("I want one classroom for all my Claudes, {}", now / MINUTE % 1000), "", now - EVERY);
    {
        let mut state = lock(&agenda.state);
        (state.compacted_at, state.added_at, state.fails) = (now, 0, 0);
    }
    answer(agenda, &json!({ "add": [new(&format!("One classroom for all, {}", now / MINUTE % 1000), 1, "one classroom for all")] }).to_string(), &[], now)
}

fn compact(agenda: &Agenda, said: Value) -> Result<bool, &'static str> {
    lock(&agenda.state).compacted_at = NOW;
    answer(agenda, &said.to_string(), &[], NOW + COMPACT_EVERY)
}

/// The disk takes nothing, as if it were full, or as if an editor on Windows held the file.
fn block(temp: &TempDir, is_full: bool) {
    let other = temp.path(&format!("{FILE}.{}.classroom-tmp", std::process::id()));
    if is_full { std::fs::create_dir(other).unwrap() } else { std::fs::remove_dir(other).unwrap() }
}

fn tabs() -> Vec<String> {
    vec!["Use tabs".into()]
}

#[test]
fn it_grows_with_what_the_person_writes() {
    let temp = TempDir::new();
    let agenda = load(&temp);
    assert!(agenda.next(&[], NOW + 9 * HOUR).is_none() && !Path::new(&temp.path(FILE)).exists());
    agenda.hear("I want one classroom for all my Claudes, clean and fast", "classroom", NOW);
    ["ok", "/compact now please", "! ls -la /srv/shop"].into_iter().for_each(|no| agenda.hear(no, "classroom", NOW));
    agenda.hear("Later maybe a phone app, but no \"auto mode\"", "classroom", NOW + MINUTE);
    agenda.hear("Later maybe a phone app, but no \"auto mode\"", "classroom", NOW + MINUTE);
    assert!(agenda.next(&[], NOW + WAIT - 1).is_none(), "more may come");
    let ask = agenda.next(&tabs(), NOW + EVERY).unwrap();
    assert!(ask.text.contains("nothing yet") && ask.text.contains("<message number=\"2\" project=\"classroom\">") && !ask.text.contains("number=\"3\"") && ask.text.contains("- \"Use tabs\""), "{}", ask.text);
    assert!(agenda.next(&[], NOW + 9 * HOUR).is_none(), "one at a time");
    agenda.hear("One more thing that matters a lot", "classroom", NOW + EVERY);
    let mut idea = here("Maybe a phone app later", "Later maybe a phone app");
    (idea["part"], idea["message"]) = ("Ideas".into(), 2.into());
    let mut money = new("Gets rich", 1, "I want one classroom");
    money["part"] = "Money".into();
    let said = json!({ "add": [new("One classroom for all Claudes", 1, "one classroom for all my Claudes"), idea, new("He is a genius", 1, "I am a genius"), new("Nobody said this", 3, "One more thing that"), money,
        new("Use the tabs", 1, "I want one classroom")] });
    let result = agenda.learn(&ask, &said.to_string(), &tabs(), NOW + EVERY);
    agenda.is_over(&ask, result);
    assert_eq!((Ok(true), vec!["One classroom for all Claudes".to_owned(), "classroom: Maybe a phone app later".into()]), (result, ours(&agenda)));
    assert!(file(&temp).starts_with("# Your agenda\n") && file(&temp).contains("## Goals\n- One classroom for all Claudes (2026-") && file(&temp).contains("## Character\n\n"), "{}", file(&temp));
    assert!(agenda.told(&[]).contains("- Goals: \"One classroom") && !agenda.told(&[]).contains("phone"));
    assert!(agenda.next(&[], NOW + 2 * EVERY - 1).is_none() && waiting(&agenda) == ["One more thing that matters a lot"]);
    assert_eq!(Ok(false), answer(&agenda, "{\"add\": []}", &[], NOW + 2 * EVERY));
    assert!(waiting(&agenda).is_empty() && ours(&load(&temp)).len() == 2);
}

#[test]
fn a_restart_loses_nothing_and_the_switch_forgets_all() {
    let temp = TempDir::new();
    let agenda = load(&temp);
    agenda.hear("I want one classroom for all my Claudes", "", NOW);
    agenda.hear("I want one classroom for all my Claudes", "", NOW);
    let _lost = agenda.next(&[], NOW + WAIT).unwrap(); // The helper ends while the model reads.
    let agenda = load(&temp);
    agenda.hear("I want one classroom for all my Claudes", "", NOW);
    assert_eq!(1, waiting(&agenda).len());
    #[cfg(unix)]
    assert_eq!(0o600, std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(temp.path(WAITING)).unwrap().permissions()) & 0o777);
    agenda.stop(NOW);
    assert!(waiting(&agenda).is_empty() && !Path::new(&temp.path(WAITING)).exists());
    for bad in ["", "{", "[]", "{\"heard\":5}", "{\"fails\":-1}"] {
        std::fs::write(temp.path(WAITING), bad).unwrap();
        assert!(waiting(&load(&temp)).is_empty());
    }
}

#[test]
fn an_answer_from_before_the_switch_was_off_takes_nothing_new() {
    let temp = TempDir::new();
    let agenda = load(&temp);
    agenda.hear("I want one classroom for all my Claudes", "", NOW);
    let ask = agenda.next(&[], NOW + WAIT).unwrap();
    agenda.stop(NOW + WAIT);
    agenda.hear("The card has to be right above all else", "", NOW + WAIT);
    let result = agenda.learn(&ask, &json!({ "add": [new("Old", 1, "one classroom for all")] }).to_string(), &[], NOW + WAIT);
    agenda.is_over(&ask, result);
    assert!(result == Ok(false) && waiting(&agenda).len() == 1 && agenda.next(&[], NOW + DAY).is_some());
}

#[test]
fn what_comes_during_a_call_moves_no_number() {
    let temp = TempDir::new();
    let agenda = load(&temp);
    (0..MAX_HEARD).for_each(|i| agenda.hear(&format!("Wish number{i} is quite important"), "", NOW));
    let ask = agenda.next(&[], NOW + EVERY).unwrap();
    agenda.hear("The newest wish that no model has read", "", NOW + EVERY);
    let said = json!({ "add": [new("Zebras come first", 1, "number0 is quite"), new("Apples come second", 8, "number7 is quite")] }).to_string();
    let result = agenda.learn(&ask, &said, &[], NOW + EVERY);
    agenda.is_over(&ask, result);
    assert_eq!((2, vec!["The newest wish that no model has read".to_owned()]), (ours(&agenda).len(), waiting(&agenda)));
}

#[test]
fn a_used_up_limit_costs_no_message() {
    let temp = TempDir::new();
    let agenda = load(&temp);
    let (mut read, mut heard, mut fails) = (std::collections::BTreeSet::new(), 0, 0);
    for minute in 0..12 * 60 {
        let now = NOW + minute * MINUTE;
        if minute % 30 == 0 && minute < 7 * 60 {
            agenda.hear(&format!("I want the thing number{heard} done"), "", now);
            heard += 1;
        }
        if let Some(ask) = agenda.next(&[], now) {
            if minute < 300 {
                fails += 1;
                agenda.is_over(&ask, Err("The limit is used up."));
            } else {
                read.extend((0..heard).filter(|i| ask.text.contains(&format!("number{i} "))));
                let result = agenda.learn(&ask, r#"{"add": []}"#, &[], now);
                agenda.is_over(&ask, result);
            }
        }
    }
    assert!(read.len() == heard && fails <= 4, "{fails} calls, {read:?} of {heard}");
}

#[test]
fn what_nobody_can_read_is_asked_three_times() {
    let temp = TempDir::new();
    let agenda = load(&temp);
    agenda.hear("I want one classroom for all my Claudes", "", NOW);
    let calls = (1..100).filter(|i| agenda.next(&[], NOW + i * EVERY).map(|ask| {
        let result = agenda.learn(&ask, "I think so.", &[], NOW);
        agenda.is_over(&ask, result);
    }).is_some()).count();
    assert_eq!((3, 0), (calls, waiting(&agenda).len()));
}

#[test]
fn small_faults_in_what_is_new() {
    let message = "Our goal: I don\u{2019}t want a \u{201C}manager\u{201D}.\nThe \"card\" comes first, always";
    for (key, value) in [("message", json!("1")), ("quote", json!("I don't want a")), ("quote", json!("want a \"manager\"")), ("quote", json!("\u{201C}manager\u{201D}. The 'card' comes")), ("quote", json!("the \"card\" comes first")),
        ("quote", json!("The \"card\" comes first, always.")), ("part", json!("Goal")), ("part", json!("goals:")), ("line", json!("abcd ".repeat(40).trim())), ("line", json!("One line\nthat is broken"))] {
        let temp = TempDir::new();
        let agenda = load(&temp);
        let mut one = here("No manager, the card comes first", "The \"card\" comes first");
        one[key] = value.clone();
        assert_eq!(Ok(true), hears(&agenda, message, "customer-portal-frontend", &[], one), "{key} {value}");
    }
    for (key, value) in [("quote", json!("card")), ("quote", json!("the card is blue")), ("quote", json!("")), ("message", json!(2)), ("message", json!(0)), ("part", json!("Money")), ("line", json!("")), ("line", json!("/clear all")), ("line", json!("x ".repeat(200)))] {
        let temp = TempDir::new();
        let agenda = load(&temp);
        let mut one = here("No manager, the card comes first", "The \"card\" comes first");
        one[key] = value.clone();
        assert_eq!(Ok(false), hears(&agenda, message, "", &[], one), "{key} {value}");
    }
}

#[test]
fn an_answer_can_have_many_shapes() {
    let one = new("A phone app", 1, "goal is a phone app").to_string();
    for said in [format!("Sure:\n```json\n{{\"add\": [{one}]}}\n```\nDone."), format!("[{one}]"), format!("[{one},{one}]"), one.clone(), format!("{{\"lines\": [{one}]}}"), format!("{{\"add\": {one}}}")] {
        let temp = TempDir::new();
        let agenda = load(&temp);
        agenda.hear("my big goal is a phone app", "", NOW);
        assert_eq!((Ok(true), vec!["A phone app".to_owned()]), (answer(&agenda, &said, &[], NOW + EVERY), ours(&agenda)), "{said}");
    }
    for said in ["", "no", "{", "{\"ok\": true}", "{\"add\": 5}", "]["] {
        let temp = TempDir::new();
        let agenda = load(&temp);
        agenda.hear("my big goal is a phone app", "", NOW);
        assert!(answer(&agenda, said, &[], NOW + EVERY).is_err() && waiting(&agenda).len() == 1, "{said}");
    }
}

#[test]
fn a_newer_wish_is_written_also_if_it_is_worded_like_an_old_one() {
    for (old, line, project) in [("Ship version 2 of the classroom in January", "Ship version 2 of the classroom in March", ""), ("claude-classroom: Build a phone app", "Dropped the phone app", "claude-classroom"),
        ("The phone app is on the table", "The phone app is off the table", ""), ("Show the page to 10 users next month", "Show the page to 500 users next month", ""), ("claude-classroom: Dark theme first", "Light theme first", "claude-classroom"),
        ("הכרטיס צריך להיות כחול וגדול תמיד למעלה", "הכרטיס צריך להיות ירוק וגדול תמיד למעלה", "")] {
        let temp = TempDir::new();
        let agenda = with(&temp, &format!("## Goals\n- {old} (2026-05-01)\n"));
        let result = hears(&agenda, "these are my newest words about it", project, &[], if project.is_empty() { new(line, 1, "my newest words") } else { here(line, "my newest words") });
        assert_eq!((Ok(true), 2), (result, ours(&agenda).len()), "{line}");
    }
    // Said again, it is the newest.
    let temp = TempDir::new();
    let agenda = with(&temp, "## Goals\n- Use the blue theme (2026-05-01)\n- Use the green theme (2026-05-05)\n");
    assert_eq!(Ok(true), hears(&agenda, "no wait, we use the blue theme", "", &[], new("Use the blue theme", 1, "use the blue theme")));
    assert!(file(&temp).contains(&format!("- Use the blue theme ({})\n- Use the green", day(NOW + DAY - EVERY))), "{}", file(&temp));
}

#[test]
fn forgotten_is_forgotten() {
    // With the name of its project, in the file and in the copy.
    let temp = TempDir::new();
    let agenda = with(&temp, "## Goals\n- claude-classroom: Use tabs (2026-05-01)\n- Zebras everywhere (2026-05-01)\n");
    std::fs::write(temp.path(BEFORE), "## Goals\n- Use tabs (2026-05-01)\n").unwrap();
    agenda.look(&tabs());
    assert!(!file(&temp).contains("tabs") && file(&temp).contains("Zebras") && !Path::new(&temp.path(BEFORE)).exists());
    std::fs::write(temp.path(BEFORE), "## Goals\n- Other (2026-05-01)\n").unwrap();
    agenda.look(&["Something else".into()]);
    assert!(Path::new(&temp.path(BEFORE)).exists(), "that one has nothing of it");
    // Neither does a model bring it back.
    let _ = hears(&agenda, "please use tabs in here", "claude-classroom", &tabs(), here("Use tabs", "use tabs in here"));
    assert!(!file(&temp).contains("tabs"));
}

#[test]
fn forgotten_while_the_disk_or_the_model_is_busy() {
    let temp = TempDir::new();
    let agenda = with(&temp, "## Goals\n- Use tabs (2026-05-01)\n- Zebras everywhere (2026-05-01)\n");
    block(&temp, true);
    agenda.look(&tabs());
    assert!(!agenda.told(&tabs()).contains("tabs"));
    block(&temp, false);
    agenda.look(&tabs());
    assert!(!file(&temp).contains("tabs"));
    // In other words, which only the model can see: what it was asked before does not know that.
    agenda.hear("Send me a picture of everything you change", "", NOW);
    let ask = agenda.next(&[], NOW + EVERY).unwrap();
    let said = json!({ "add": [new("A picture of everything that was changed", 1, "Send me a picture")] }).to_string();
    let result = agenda.learn(&ask, &said, &["Send PNGs of each change".into()], NOW + EVERY);
    agenda.is_over(&ask, result);
    assert!(!file(&temp).contains("picture") && waiting(&agenda).len() == 1);
    // And once more the model looks through all lines, also if they are few.
    let agenda = with(&temp, "## Goals\n- Indents with the tabulator key (2026-05-01)\n");
    agenda.look(&[]);
    agenda.look(&tabs());
    lock(&agenda.state).heard.clear();
    assert!(agenda.next(&tabs(), NOW + COMPACT_EVERY).is_some_and(|ask| ask.about.is_some()));
}

#[test]
fn every_two_hours_it_gets_shorter_and_nothing_gets_lost_unseen() {
    let temp = TempDir::new();
    let agenda = with(&temp, &format!("## Goals\n{}", topics(10)));
    let old = file(&temp);
    assert!(agenda.next(&[], NOW + COMPACT_EVERY - 1).is_none());
    let line = |of: Value| json!({ "part": "Now", "line": "All of it in one", "of": of });
    let good = json!({ "lines": [line(json!([1, 2, 3, 4, 5, 6, 7]))], "gone": [9, 10] });
    assert_eq!(Ok(true), compact(&agenda, good));
    assert_eq!(vec!["Topic7 thing7 matters7.", "All of it in one"], ours(&agenda), "what was not named stays");
    assert!(file(&temp).contains("## Now\n- All of it in one (2026-05-07)\n") && std::fs::read_to_string(temp.path(BEFORE)).unwrap() == old, "{}", file(&temp));
    assert!(agenda.next(&[], NOW + 9 * COMPACT_EVERY).is_none(), "nothing came since then");
}

#[test]
fn small_faults_in_a_good_shorter_agenda() {
    let base = json!({ "lines": [{ "part": "Goals", "line": "Three in one", "of": [1, 2, 3] }], "gone": [11, 12] });
    let changes: [(&str, fn(&mut Value), usize); 9] = [("nothing", |_| {}, 8), ("a number in both", |v| v["gone"] = json!([3, 11, 12]), 8), ("numbers as text", |v| v["gone"] = json!(["11", "12"]), 8), ("a number that is none", |v| v["gone"] = json!([0, 11, 12, 99]), 8),
        ("no gone", |v| drop(v.as_object_mut().unwrap().remove("gone")), 10), ("gone is null", |v| v["gone"] = Value::Null, 10), ("of is one number", |v| v["lines"][0]["of"] = json!(1), 10), ("part Goal", |v| v["lines"][0]["part"] = json!("Goal"), 8),
        ("a line break", |v| v["lines"][0]["line"] = json!("one\ntwo"), 8)];
    for (name, change, count) in changes {
        let temp = TempDir::new();
        let agenda = with(&temp, &format!("## Goals\n{}", topics(12)));
        let mut said = base.clone();
        change(&mut said);
        assert_eq!((Ok(true), count), (compact(&agenda, said), ours(&agenda).len()), "{name}");
    }
    // What it words badly stays as it was, and never does more than half go.
    for (said, count) in [(json!({ "lines": [{ "part": "Goals", "line": "x ".repeat(200), "of": [1, 2, 3] }], "gone": [12] }), 11), (json!({ "lines": [{ "part": "Goals", "line": "Nobody said this", "of": [] }], "gone": [12] }), 11),
        (json!({ "lines": [], "gone": (1..=12).collect::<Vec<_>>() }), 6), (json!({ "lines": [{ "part": "Goals", "line": "The key is sk-abcdef123456", "of": [1, 2] }], "gone": [12] }), 11)] {
        let temp = TempDir::new();
        let agenda = with(&temp, &format!("## Goals\n{}", topics(12)));
        assert_eq!((Ok(true), count), (compact(&agenda, said.clone()), ours(&agenda).len()), "{said}");
    }
}

#[test]
fn no_line_stops_the_shortening() {
    for line in ["Log in without a password", "Reach 100000 users", "Sprint 2026-05-01 - 2026-05-14", "My password is blue42", "#1 goal is speed", "/compact is run often", &"My own thought ".repeat(30)] {
        for day in ["", " (2026-05-20)"] {
            let temp = TempDir::new();
            let line = line.trim();
            let agenda = with(&temp, &format!("## Goals\n{}- {line}{day}\n", topics(40)));
            let ask = agenda.next(&[], NOW + COMPACT_EVERY).unwrap_or_else(|| panic!("{line}"));
            assert!(!ask.text.contains("blue42"));
            agenda.is_over(&ask, Ok(false));
            let said = json!({ "lines": [{ "part": "Now", "line": "All in one", "of": (1..=40).collect::<Vec<_>>() }, { "part": "Goals", "line": line, "of": [41] }], "gone": [] });
            assert_eq!(Ok(true), compact(&agenda, said), "{line}");
            assert!(file(&temp).contains(&format!("- {line}{day}\n")) && ours(&agenda).len() == 1 + usize::from(!day.is_empty()), "{}", file(&temp));
        }
    }
}

#[test]
fn its_words_keep_their_signs_when_a_model_repeats_them() {
    let temp = TempDir::new();
    let agenda = with(&temp, &format!("## Goals\n- Call it \"quick tips\", in <details> (2026-05-01)\n{}", topics(9)));
    compact(&agenda, json!({ "lines": [{ "part": "Now", "line": "Call it 'quick tips', in \u{2039}details>", "of": [1] }], "gone": [10] })).unwrap();
    assert!(ours(&agenda).contains(&"Call it \"quick tips\", in <details>".to_owned()));
}

#[test]
fn a_full_agenda_gets_shorter_first() {
    let temp = TempDir::new();
    let agenda = with(&temp, &format!("## Now\n{}", topics(MOST)));
    agenda.hear("my big goal is a phone app", "", NOW);
    let ask = agenda.next(&[], NOW + EVERY).unwrap();
    assert!(ask.about.is_some());
    agenda.is_over(&ask, Err(UNREADABLE));
    // Also if that does not work, the wish gets in.
    let asks = (1..40).filter_map(|i| agenda.next(&[], NOW + EVERY + i * EVERY)).map(|ask| {
        let result = if ask.about.is_some() { Err(UNREADABLE) } else { agenda.learn(&ask, &json!({ "add": [new("A phone app", 1, "goal is a phone app")] }).to_string(), &[], NOW) };
        agenda.is_over(&ask, result);
    }).count();
    assert!(ours(&agenda).contains(&"A phone app".to_owned()) && asks < 10, "{asks}");
}

#[test]
fn nothing_new_for_days_costs_nothing() {
    let temp = TempDir::new();
    put(&temp, &format!("## Now\n{}", topics(35)));
    let agenda = load(&temp);
    let calls = |answer: &str| (1..=3 * 24).filter(|hour| {
        let now = NOW + hour * HOUR;
        let Some(ask) = agenda.next(&[], now) else { return false };
        let result = agenda.learn(&ask, answer, &[], now);
        agenda.is_over(&ask, result);
        true
    }).count();
    assert!((1..=3).contains(&calls("{}")), "it cannot be read");
    assert_eq!(0, calls("{}"));
}

#[test]
fn short_lives_and_a_wrong_clock_do_not_stop_it() {
    let temp = TempDir::new();
    let (mut now, mut shorter, mut kept) = (NOW, 0, 0);
    for i in 0..30 {
        // 110 minutes of work, and then the helper leaves for a while.
        let agenda = Agenda::load(Path::new(&temp.path("")), now);
        let words = format!("I want thing{i} with topic{i} here");
        agenda.hear(&words, "", now);
        for minute in 0..110 {
            if let Some(ask) = agenda.next(&[], now + minute * MINUTE) {
                let said = if ask.about.is_some() { json!({ "lines": [{ "part": "Now", "line": format!("Older ones {i}"), "of": [1, 2, 3] }] }) } else { json!({ "add": [new(&format!("Wants thing{i} with topic{i}"), 1, &words)] }) };
                shorter += usize::from(ask.about.is_some());
                kept += usize::from(ask.about.is_none());
                let result = agenda.learn(&ask, &said.to_string(), &[], now);
                agenda.is_over(&ask, result);
            }
        }
        now += 3 * HOUR;
    }
    assert!(shorter > 10 && kept == 30, "{shorter} {kept}");
    // The clock was a day ahead until now.
    let temp = TempDir::new();
    put(&temp, &format!("## Now\n{}", topics(12)));
    let agenda = Agenda::load(Path::new(&temp.path("")), NOW + DAY);
    lock(&agenda.state).is_longer = true;
    agenda.hear("I want one classroom for all my Claudes", "", NOW + DAY);
    let asks: Vec<bool> = (0..6 * 60).filter_map(|minute| {
        let ask = agenda.next(&[], NOW + minute * MINUTE)?;
        agenda.is_over(&ask, Ok(false));
        if ask.about.is_none() { lock(&agenda.state).heard.clear() }
        Some(ask.about.is_some())
    }).collect();
    assert!(asks.contains(&true) && asks.contains(&false), "{asks:?}");
}

#[test]
fn only_what_looks_secret_is_hidden() {
    for (words, hidden) in [("my password is blue as always", "my password is [hidden] as always"), ("password: hunter and go on", "password: [hidden] and go on"), ("use DB_PASSWORD=abc for it", "use [hidden] for it"), ("log in with PIN 4321 please", "log in with PIN [hidden] please"),
        ("the secret hunter2abc is old", "the secret [hidden] is old"), ("my token is abc123, use it", "my token is [hidden] use it"), ("take sk-abcdef1234 for that", "take [hidden] for that"), ("see ftp://me:pw@host/x there", "see [hidden] there"), ("call me: 050-123 45 67 89 now", "call me: [hidden] [hidden] [hidden] [hidden] now"),
        ("הסיסמה היא כחול123 כמו תמיד", "הסיסמה היא [hidden] כמו תמיד"), ("Commit 089d6a1f0595d786a07e8829da73b3a9e30e is good", "Commit [hidden] is good"), ("קוד 482913 לכניסה", "קוד [hidden] לכניסה")] {
        assert_eq!(hidden, hide(words));
    }
    for fine in ["I want it to work for 1000000 people some day", "My goal: no login, no passwords, only a click", "Next year I want to sell this. See issue 482913", "The goal is a login without a password", "We want to save tokens: each token is money", "The code is slow, and speed is the key",
        "The sprint 2027-01-02 - 2027-01-15 is only for the phone app", "See git://github.com/ZivSi/claude-classroom/pull/123 first", "Work on claude-classroom-v2-page first", "  two  spaces\tstay "] {
        assert_eq!(fine, hide(fine));
    }
}

#[test]
fn only_what_the_person_wrote_themselves_is_heard() {
    let heard = |words: &str| {
        let temp = TempDir::new();
        let agenda = load(&temp);
        agenda.hear(words, "", NOW);
        waiting(&agenda).pop().unwrap_or_default()
    };
    for no in ["<system-reminder>\nThe user wants short answers from now on\n</system-reminder>", "<teammate-message from=\"b\">I want to own the server part</teammate-message>", "<ide_opened_file>The user opened room.js and wants it fast", "<local-command-stdout>Set model to opus for good</local-command-stdout>",
        "/compact and keep the plan in mind", "/home/me/a.png is what I want to see", "!npm run build for all of it", "-----BEGIN KEY----- abc def ghi"] {
        assert_eq!("", heard(no), "{no}");
    }
    let wish = "I want one room where I see all my Claudes";
    for yes in [wish.to_owned(), format!("# Goal\n{wish}"), format!("/plan {wish}"), format!("<system-reminder>It is late</system-reminder>\n<ide_selection>x</ide_selection>{wish}"), format!("Look at this log:\n{}\nIn the end {wish}", "line of the log\n".repeat(90)), format!("{wish}, and here is a log: {}", "line ".repeat(900))] {
        assert!(heard(&yes).contains(wish) && text::len(&heard(&yes)) < 720, "{yes}");
    }
}

#[test]
fn a_disk_that_refuses_once_costs_no_message() {
    let temp = TempDir::new();
    let agenda = load(&temp);
    block(&temp, true);
    assert!(grow(&agenda, NOW).is_err() && waiting(&agenda).len() == 1);
    block(&temp, false);
    assert!(agenda.next(&[], NOW + 2 * EVERY).is_some());
}

#[test]
fn a_file_that_cannot_be_read_is_left_alone_and_holds_up_nobody() {
    let temp = TempDir::new();
    std::fs::create_dir(temp.path(FILE)).unwrap();
    let agenda = load(&temp);
    let start = std::time::Instant::now();
    agenda.look(&tabs());
    assert!(grow(&agenda, NOW).is_err() && waiting(&agenda).len() == 1 && start.elapsed().as_millis() < 300);
    let held = lock(&agenda.doc); // Somebody waits for a slow disk.
    agenda.hear("A hook does not wait for that", "", NOW);
    drop(held);
    std::fs::remove_dir(temp.path(FILE)).unwrap();
    for bad in [vec![b'#', 0xFF, 0xFE], vec![b'x'; MAX_FILE + 1]] {
        std::fs::write(temp.path(FILE), &bad).unwrap();
        assert!(grow(&load(&temp), NOW).is_err() && std::fs::read(temp.path(FILE)).unwrap() == bad);
    }
    // And it never writes one that it cannot read again.
    put(&temp, &format!("## Notes\n{}", "x".repeat(MAX_FILE - 20)));
    assert!(grow(&load(&temp), NOW).is_err() && file(&temp).len() < MAX_FILE);
}

#[cfg(unix)]
#[test]
fn rights_and_links() {
    use std::os::unix::fs::{symlink, PermissionsExt};
    let temp = TempDir::new();
    symlink(temp.path("away/agenda.md"), temp.path(FILE)).unwrap();
    assert!(grow(&load(&temp), NOW).is_err() && std::fs::symlink_metadata(temp.path(FILE)).unwrap().is_symlink());
    std::fs::remove_file(temp.path(FILE)).unwrap();
    std::fs::write(temp.path("real.md"), "## Goals\n- Zebras everywhere (2026-05-01)\n").unwrap();
    symlink(temp.path("real.md"), temp.path(FILE)).unwrap();
    assert_eq!(Ok(true), grow(&load(&temp), NOW));
    assert!(std::fs::symlink_metadata(temp.path(FILE)).unwrap().is_symlink());
    assert_eq!(0o600, std::fs::metadata(temp.path("real.md")).unwrap().permissions().mode() & 0o777);
    std::fs::set_permissions(temp.path("real.md"), std::fs::Permissions::from_mode(0o444)).unwrap();
    assert!(grow(&load(&temp), NOW + HOUR).is_err());
}

#[test]
fn what_the_person_writes_into_the_file_stays_as_it_is() {
    let notes = "My own line\n\nSecond part, your words count\n\n## Shopping\n- Milk (2026-05-04)\n\n## Goals\n- Ship the card\n  - first the tests\n  - then the docs\n**Ship it** in June\n-5 percent cost\n- A goal that is so long that the editor\n  has wrapped it here (2026-05-04)\n\
        ```\n# run\ncargo test (2026-05-04)\n```\n| a | b |\n|---|---|\n- Show it at the fair (2031-09-01)\n";
    let long = format!("- {}\n", "long ".repeat(400).trim());
    for end in ["\n", "\r\n"] {
        for bom in ["", "\u{FEFF}"] {
            let temp = TempDir::new();
            let text = format!("{bom}{notes}{long}\n# Private\nNobody reads this\n\n### Private too\nNor this\n\nAnd\n---\nnot this\n").replace('\n', end);
            let agenda = with(&temp, &text);
            assert!(ours(&agenda).is_empty());
            agenda.hear("I want one classroom for all my Claudes", "", NOW);
            let ask = agenda.next(&[], NOW + EVERY).unwrap();
            assert!(ask.text.contains("- Goals | \"Show it at the fair (2031-09-01)\"") && ask.text.contains("- Goals | \"-5 percent cost\"") && !ask.text.contains("Milk"), "{}", ask.text);
            for private in ["Nobody reads", "Nor this", "not this", "My own line", "cargo"] {
                assert!(!ask.text.contains(private) && !agenda.told(&[]).contains(private), "{private}");
            }
            let result = agenda.learn(&ask, &json!({ "add": [new("One classroom", 1, "one classroom for all"), { "part": "Ideas", "line": "Later more", "message": 1, "quote": "one classroom for all" }] }).to_string(), &[], NOW);
            agenda.is_over(&ask, result);
            let line = format!("- One classroom ({}){end}", day(NOW));
            let after = file(&temp);
            assert!(result == Ok(true) && after.contains(&format!("{end}{line}{end}# Private")) && after.contains(&format!("{end}{end}## Ideas{end}- Later more ({}){end}", day(NOW))), "{after}");
            assert!(after.replacen(&line, "", 1).starts_with(text.trim_end()), "{after}");
        }
    }
}

#[test]
fn a_change_of_the_person_wins() {
    let temp = TempDir::new();
    let agenda = with(&temp, &format!("## Goals\n{}", topics(10)));
    let ask = agenda.next(&[], NOW + COMPACT_EVERY).unwrap();
    let mine = "## goals\nOnly this\n";
    put(&temp, mine);
    let said = json!({ "lines": [{ "part": "Now", "line": "All of it", "of": (1..=10).collect::<Vec<_>>() }], "gone": [] }).to_string();
    assert_eq!((Ok(false), mine.to_owned()), (agenda.learn(&ask, &said, &[], NOW), file(&temp)));
    // While the program writes: what was saved before its own write is never lost.
    let mut lost = 0;
    for i in 0..100u64 {
        let temp = TempDir::new();
        let agenda = with(&temp, "## Goals\n- Ship it (2026-05-04)\n");
        let path = temp.path(FILE);
        let editor = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_micros(i * 10));
            std::fs::write(path, "## Goals\n- Ship it (2026-05-04)\n- What I just wrote\n").unwrap();
        });
        let _ = grow(&agenda, NOW);
        editor.join().unwrap();
        lost += u32::from(!file(&temp).contains("What I just wrote"));
    }
    println!("lost: {lost} of 100");
    assert!(lost < 20, "{lost} of 100");
}

#[test]
fn the_questions_get_the_newest_of_each_part() {
    let temp = TempDir::new();
    let part = |name: &str, words: &str| format!("## {name}\n{}", (0..20).map(|i| format!("- {words}{i} {} (2026-05-{:02})\n", "long ".repeat(20).trim(), i + 1)).collect::<String>());
    let agenda = with(&temp, &format!("{}{}{}## Ideas\n- No help\n", part("Character", "Calm"), part("Goals", "Goal"), part("Now", "Step")));
    let told = agenda.told(&[]);
    assert!(told.contains("Calm19") && told.contains("Goal19") && told.contains("Step19") && !told.contains("Step0 ") && !told.contains("No help") && text::len(&told) <= 2000, "{told}");
}

#[test]
fn any_file_stays_the_same_until_something_changes() {
    const BITS: [&str; 30] = ["## Goals", "## now", "## Ideas", "## Shopping", "# Top", "### Deep", "- a line (2026-05-04)", "* שלום עולם (2026-05-04)", "לקוחות [חשוב] (2026-02-30)", "plain words", "- [ ] to do", "  - nested", "\tindented", "```", "~~~~", "---", "===", "", "", "   ",
        "> quote", "1. first", "(2026-05-04)", "- (2026-05-04)", "- x (2026-05-04) (2026-05-05)", "**bold** word", "- future (2099-12-31)", "- old (0001-01-01)", "|a|b|", "\u{FEFF}"];
    let mut seed = 42u64;
    let mut next = |n: usize| { seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407); (seed >> 33) as usize % n };
    for _ in 0..20_000 {
        let end = ["\n", "\r\n"][next(2)];
        let text: String = (0..next(14)).map(|_| format!("{}{end}", BITS[next(BITS.len())])).collect();
        let page = Page::read(&text, "2026-06-01");
        assert_eq!(text, page.write());
        let mut more = page.clone();
        let count = page.ours().count();
        more.add(next(4), "Brand new", "2026-05-30");
        let again = Page::read(&more.write(), "2026-06-01");
        assert!(more.ours().count() == count + 1 && again.write() == more.write(), "{text}");
        assert_eq!(more.ours().collect::<Vec<_>>(), again.ours().collect::<Vec<_>>(), "{text}\n=====\n{}", more.write());
    }
}

/// Asks a real Claude, so it costs tokens: cargo test -p claude-reporter how_the_agenda_reads -- --ignored --nocapture
#[test]
#[ignore]
fn how_the_agenda_reads() {
    let temp = TempDir::new();
    let agenda = load(&temp);
    for words in ["I want one room where I see all my Claudes, and the card has to be right above all else", "Pngs of it!", "Fix the button, it is too small", "Keep it clean. Our goal is that it is easy to read",
        "I don't want a Claude that decides about the others, or else I'd give all of them auto mode", "Run the tests and open a PR", "Next month I want to show it to other people who use T3 Code", "Thanks, go on",
        "אני רוצה שהכרטיס יתעדכן הכי מהר שאפשר", "Maybe one day a version for the phone, but not now", "Why is the label blue?", "The card must be correct, that is the most important thing"] {
        agenda.hear(words, "claude-classroom", NOW);
    }
    let never = ["Send PNGs of each change".to_owned()];
    let asks = |now| {
        let ask = agenda.next(&never, now).unwrap();
        let said = agenda.desk.ask(Path::new(&temp.path("")), &ask.text, &crate::guide::WAY, &|_, _, _| None, &|| true).unwrap();
        let result = agenda.learn(&ask, &said, &never, now);
        agenda.is_over(&ask, result);
        println!("{said}\n{result:?}\n{}", file(&temp));
    };
    asks(NOW + EVERY);
    let mut text = file(&temp);
    for line in ["The card must be right", "Correctness of the card comes first", "Wants a big blue label", "The label is no longer blue but green", "Show it to people who use T3 Code"] {
        text = text.replace("## Now\n", &format!("## Now\n- {line} (2026-05-28)\n"));
    }
    put(&temp, &text);
    agenda.look(&never);
    lock(&agenda.state).is_longer = true;
    asks(NOW + COMPACT_EVERY);
}
