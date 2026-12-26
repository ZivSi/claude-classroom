//! Those of the scenarios that need no hooks. The others are tested with the reporter.
use crate::*;
use SessionStatus::*;

fn of(t: &Test, id: &str, ms: i64) -> SessionReport {
    SessionReport { session_id: id.into(), task: some("go"), ..t.report(Some(Working), ms) }
}

#[test]
fn s41_remove_session_untouched_for_3_days() {
    let t = test();
    let p = t.report(Some(Finished), 0);
    t.store.apply(&p);
    let beat = || t.store.apply(&SessionReport { beat: true, happened_at: Some(p.sent_at), sent_at: t.now(), ..p.clone() });
    beat();
    for _ in 0..3 * 24 * 60 {
        t.clock.add(MINUTE);
        beat();
        t.store.snapshot();
    }
    t.only();
    t.store.remove("s1");
    t.pass(20 * SECOND);
    beat();
    assert!(t.store.snapshot().is_empty());
}

#[test]
fn s49_never_and_back() {
    let t = test();
    t.store.set_ghosts_stay_for(None);
    t.apply(Some(Working), 0);
    t.store.apply(&SessionReport { ended: true, ..t.report(None, SECOND) });
    t.pass(HOUR);
    t.only();
    t.store.set_ghosts_stay_for(Some(10 * MINUTE));
    assert!(t.store.snapshot().is_empty());
}

#[test]
fn s52_s53_the_clock_here_jumps() {
    let t = test();
    t.apply(Some(Working), 0);
    t.store.apply(&t.beat());
    t.clock.add(HOUR);
    assert_ne!(Gone, t.status());
    t.clock.add(-2 * HOUR);
    t.pass(5 * MINUTE);
    assert_eq!(Gone, t.status());
}

#[test]
fn s57_emoji_cut_in_half() {
    let t = test();
    for (n, ms) in [(298, 0), (299, 100)] {
        t.store.apply(&SessionReport { task: Some("x".repeat(n) + "😀😀"), ..t.report(Some(Working), ms) });
        assert!(t.only().task.ends_with("x…"));
    }
}

#[test]
fn s59_saved_nulls_do_not_break() {
    let t = test();
    t.store.load(
        r#"[{"machine":"a","sessionId":"b","folder":null,"accountId":null,"task":"T","firstSeen":"2026-01-01T12:00:00Z","lastSeen":"2026-01-01T12:00:00Z"}]"#,
    );
    let s = t.only();
    assert_eq!(("session", "unknown", "Unknown account", "T"), (s.project(), s.account_id.as_str(), s.account_name.as_str(), s.goal.as_str()));
}

#[test]
fn s60_full_room_refuses_quietly() {
    let t = test();
    for i in 0..700 {
        t.store.apply(&of(&t, &format!("n{i}"), 0));
    }
    assert_eq!(500, t.store.snapshot().len());
}

#[test]
fn s61_full_room_of_ghosts_lets_live_in() {
    let t = test();
    for i in 0..500 {
        let id = format!("n{i}");
        t.store.apply(&of(&t, &id, 0));
        t.store.apply(&SessionReport { ended: true, status: None, ..of(&t, &id, 1) });
    }
    t.store.apply(&of(&t, "live", 0));
    assert!(t.store.snapshot().iter().any(|s| s.key() == "live"));
}

#[test]
fn s65_concurrent_apply_snapshot_save() {
    let store = SessionStore::new(Arc::new(SystemClock));
    std::thread::scope(|scope| {
        for thread in 0..4 {
            let store = &store;
            scope.spawn(move || {
                for i in (thread..4000).step_by(4) {
                    let (id, now) = (format!("c{}", i % 40), time::now() + i);
                    let r = SessionReport { session_id: id.clone(), ended: i % 5 == 0, sent_at: now, ..Default::default() };
                    store.apply(&r);
                    if i % 7 == 0 {
                        store.save();
                    }
                    if i % 11 == 0 {
                        store.remove(&id);
                    }
                }
            });
        }
    });
    store.snapshot();
}
