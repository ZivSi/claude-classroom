//! Whatever arrives, nothing may panic.
use crate::random_life::Random;
use crate::*;
use classroom_core::{envelope, mission};

const KEY: envelope::Key = [7; 32];

/// Seals any bytes as a report, like somebody who knows the key.
fn seal(plain: &[u8]) -> Vec<u8> {
    use aes_gcm::aead::AeadInOut;
    use aes_gcm::{Aes256Gcm, KeyInit};
    let mut text = plain.to_vec();
    let tag = Aes256Gcm::new(&KEY.into()).encrypt_inout_detached(&[1; 12].into(), b"claude-classroom/1", text.as_mut_slice().into()).unwrap();
    [&[1; 12][..], &tag, &text].concat()
}

fn use_everything(t: &Test, timeline: &mut Timeline) {
    let now = t.now();
    let look = t.store.look();
    for s in look.tables.iter().chain(&look.sofa) {
        let _ = (s.status_at(now), s.project().len(), s.fullness(), s.crew_at(now).len(), s.action_at(now).len(), s.t3_link(), mission::in_two_words(s));
    }
    timeline.note(&look.tables, now);
    timeline.shares(now - HOUR);
}

const PIECES: [&str; 26] = [
    "null", "true", "0", "-1", "99", "1e999", "9223372036854775807", "-9223372036854775808", "9223372036854775808", "\"\"", "\"*\"", "\"\\ud83d\"", "\"\\u0000\"", "\"Gone\"",
    "\"needsyou\"", "\"0001-01-01T00:00:00Z\"", "\"9999-12-31T23:59:59.9999999Z\"", "\"9999-12-31T23:59:59-14:00\"", "\"2026-01-01T12:00:00Z\"", "[]", "{}", "[null]", "[{}]", "{\"a\":[[[[]]]]}",
    "\"😀\"", ",",
];

#[test]
fn changed_reports_and_files() {
    let mut random = Random(1);
    let (report, sessions, line) = (include_str!("../golden/report.json"), include_str!("../golden/sessions.json"), include_str!("../golden/timeline.json"));
    let t = test();
    let mut timeline = Timeline::new();
    let mut understood = 0;
    for round in 0..30_000 {
        let source = [report, report, report, sessions, line][round % 5];
        let mut data = source.as_bytes().to_vec();
        for _ in 0..1 + random.next(3) {
            let at = random.next(data.len() as i64) as usize;
            match random.next(4) {
                0 => data[at] = random.next(256) as u8,
                1 => drop(data.drain(at..(at + random.next(20) as usize).min(data.len()))),
                2 => drop(data.splice(at..at, PIECES[random.next(26) as usize].bytes())),
                _ => {
                    // Another value for a whole field.
                    let Some(start) = data[at..].iter().position(|b| *b == b':').map(|i| at + i + 1) else { continue };
                    let end = data[start..].iter().position(|b| b",}]".contains(b)).map_or(data.len(), |i| start + i);
                    data.splice(start..end, PIECES[random.next(26) as usize].bytes());
                }
            }
            if data.is_empty() {
                break;
            }
        }
        match round % 5 {
            3 => t.store.load(&String::from_utf8_lossy(&data)),
            4 => timeline.load(&String::from_utf8_lossy(&data), t.now()),
            _ => {
                if let Ok(r) = envelope::open_report(&seal(&data), &KEY) {
                    understood += 1;
                    t.store.apply(&r);
                    t.store.apply(&SessionReport { beat: !r.beat, ended: false, ..r });
                }
            }
        }
        if round % 50 == 0 {
            t.clock.add(random.next(100) * SECOND - 10 * SECOND);
            use_everything(&t, &mut timeline);
            let again = t.another();
            again.load(&t.store.save());
            Timeline::new().load(&timeline.save(), t.now());
        }
        if round % 1000 == 0 {
            t.store.snapshot().iter().for_each(|s| t.store.remove(s.key()));
        }
    }
    assert!(understood > 1000, "{understood}");
}

#[test]
fn reasons_for_a_refusal() {
    use envelope::Refusal::*;
    for (json, reason) in [
        (r#"{"sentAt":"2026-01-01T12:00:00Z","machine":"a","sessionId":null}"#, Incomplete),
        (r#"{"sentAt":"2026-01-01T12:00:00Z","machine":null,"sessionId":"s"}"#, Incomplete),
        (r#"{"sentAt":"2026-01-01T12:00:00Z","machine":"a","sessionId":"s","status":-1}"#, Incomplete),
        (r#"{"sentAt":"2026-01-01T12:00:00Z","machine":"a","sessionId":"s","status":"Dancing"}"#, NotAReport),
        (r#"{"machine":"a","sessionId":"s"}"#, NotAReport),
        ("null", NotAReport),
    ] {
        assert_eq!(Err(reason), envelope::open_report(&seal(json.as_bytes()), &KEY), "{json}");
    }
}

#[test]
fn nothing_turns_the_words_on_the_screen_around() {
    let clean = |text: &str| classroom_core::text::clean(text, 80);
    assert_eq!("Open  moc.live  now", clean("Open \u{202E}moc.live\u{202C} now\u{2069}"));
    // Marks that languages and emoji need stay.
    assert_eq!("שלום\u{200F}! 👩\u{200D}💻", clean("שלום\u{200F}! 👩\u{200D}💻"));
}

#[test]
fn what_nobody_sees_is_not_sent() {
    let sent = |text: &str| text.chars().filter(|c| !classroom_core::text::is_unseen(*c)).collect::<String>();
    let hidden: String = " rm -rf".chars().filter_map(|c| char::from_u32(0xE0000 + u32::from(c))).collect();
    assert_eq!("Use main, dlrow", sent(&format!("Use\u{200B} main{hidden},\u{FE01}\u{E0101} \u{202E}dlrow\u{202C}\u{2069}\u{FEFF}")));
    for fine in ["שלום\u{200F}! \u{61C}", "می\u{200C}خواهم", "👩\u{200D}💻 ❤\u{FE0F} 🇩🇪", "a\u{A0}b\n\tc 日本 e\u{301}"] {
        assert_eq!(fine, sent(fine));
    }
}

#[test]
fn any_bytes() {
    let mut random = Random(2);
    for _ in 0..20_000 {
        let data: Vec<u8> = (0..random.next(120)).map(|_| random.next(256) as u8).collect();
        assert!(envelope::open_report(&data, &KEY).is_err());
        assert_eq!(None, envelope::open_ask(&data, &KEY));
        assert_eq!(None, envelope::open_answer(&data, &KEY));
        assert!(envelope::open_report(&seal(&data), &KEY).is_err());
        let text = String::from_utf8_lossy(&data);
        let _ = (Ask::describe(&text), Ask::visible(&text), time::parse(&text), envelope::parse_key(&text));
        for max in 0..8 {
            assert!(classroom_core::text::len(&classroom_core::text::clean(&text, max)) <= max.max(1));
        }
    }
    // Deep nesting must not use up the stack.
    for deep in ["[".repeat(60_000), "{\"a\":".repeat(12_000), format!("{{\"docs\":{}", "[".repeat(60_000))] {
        assert!(envelope::open_report(&seal(deep.as_bytes()), &KEY).is_err());
        assert_eq!(None, Ask::describe(&deep));
        Timeline::new().load(&deep, NOON);
        test().store.load(&deep);
    }
}
