//! Files and messages of earlier versions, which must stay readable.
use crate::*;
use classroom_core::envelope::{self, Refusal};
use serde_json::Value;

const REPORT: &str = include_str!("../golden/report.json");
const SESSIONS: &str = include_str!("../golden/sessions.json");
const TIMELINE: &str = include_str!("../golden/timeline.json");

fn key() -> envelope::Key {
    envelope::parse_key(&"0123456789abcdef".repeat(4)).unwrap()
}

fn json(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

#[test]
fn reports() {
    let report = envelope::open_report(include_bytes!("../golden/report.bin"), &key()).unwrap();
    assert_eq!(("PC <1> & 'ü'", "s1", NOON + 120, Some(NOON - 1500)), (report.machine.as_str(), report.session_id.as_str(), report.sent_at, report.happened_at));
    // Every field, with the same names and values.
    assert_eq!(json(REPORT), serde_json::to_value(&report).unwrap());
    // More digits than we keep, and another time zone.
    let ticks = envelope::open_report(include_bytes!("../golden/ticks.bin"), &key()).unwrap();
    assert_eq!((NOON + 123, ""), (ticks.sent_at, ticks.session_id.as_str()));
    let status99 = include_bytes!("../golden/status99.bin");
    assert_eq!(Err(Refusal::Incomplete), envelope::open_report(status99, &key()));
    assert_eq!(Err(Refusal::NotAReport), envelope::open_report(status99, &[0; 32]));
    // Without a required field.
    assert_eq!(Err(Refusal::NotAReport), envelope::open_report(include_bytes!("../golden/nameless.bin"), &key()));
}

#[test]
fn questions_and_answers() {
    let ask = envelope::open_ask(include_bytes!("../golden/ask.bin"), &key()).unwrap();
    assert_eq!(("1", NOON, "s1", "x", "c"), (ask.id.as_str(), ask.sent_at, ask.session_id.as_str(), ask.agent.as_str(), ask.call.as_str()));
    assert_eq!(("Bash", "rm -rf ü", time::MIN), (ask.tool.as_str(), ask.text.as_str(), ask.asked_at));
    let answer = envelope::open_answer(include_bytes!("../golden/answer.bin"), &key()).unwrap();
    assert_eq!(Answer { id: "1".into(), allow: true }, answer);
}

#[test]
fn saved_sessions() {
    let t = test();
    t.clock.add(SECOND);
    t.store.load(SESSIONS);
    let saved = t.store.save();
    // These were written, too, but are calculated.
    let mut expected = json(SESSIONS);
    for list in ["sessions", "completed"] {
        for session in expected[list].as_array_mut().unwrap() {
            for name in ["key", "project", "lastHeard", "fullness"] {
                session.as_object_mut().unwrap().remove(name);
            }
        }
    }
    // It is from when finished tasks went to the sofa by themselves.
    expected["dismissals"] = true.into();
    for session in expected["completed"].as_array_mut().unwrap() {
        session["dismissed"] = true.into();
    }
    assert_eq!(expected, json(&saved));

    let old = test();
    old.store.load(include_str!("../golden/sessions-v1.json"));
    assert_eq!(["s1", "s2"], *old.store.snapshot().iter().map(|s| s.key().to_string()).collect::<Vec<_>>());
}

#[test]
fn saved_timeline() {
    let mut timeline = Timeline::new();
    timeline.load(TIMELINE, NOON + MINUTE);
    assert_eq!(1, timeline.shares(NOON).len(), "the other one did nothing");
    assert_eq!(json(TIMELINE), json(&timeline.save()));
}
