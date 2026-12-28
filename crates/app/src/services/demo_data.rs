//! Made-up sessions for "--demo", to see the room without connecting anything.

use std::sync::Arc;
use std::time::Duration;

use classroom_core::{
    time, Ask, AskDesk, Clock, FakeClock, Outcome, PromptDesk, Ready, SavedSessions, SavedTimeline, Session, SessionReport, SessionStatus,
    SessionStore, Span, SpanKind, StepState, Time, Timeline, Todo, TodoStep, TokenTotals, Trouble, DAY, HOUR, MINUTE, SECOND,
};

const ACTIONS: [&str; 10] = ["cd · find", "read Program.cs", "", "git status", "edit Board.cs", "dotnet test", "", "grep", "ls", "search web"];

const AGENT_NAMES: [&str; 6] = ["Explore", "Explore", "Plan", "code-reviewer", "Explore", "test-runner"];

fn some(text: &str) -> Option<String> {
    Some(text.into())
}

/// Gives every working robot its next action. When busy, sessions finish and start again, and agents come and go.
pub fn step(store: &SessionStore, step: usize, busy: bool) {
    if busy {
        // One after the other finishes. After a rest, they start on something new.
        let now = time::now();
        let set = |s: &Session, status| {
            store.apply(&SessionReport { sent_at: now, machine: s.machine.clone(), session_id: s.session_id.clone(), action: some(""), status: Some(status), ..Default::default() });
        };
        let alone: Vec<_> = store.snapshot().into_iter().filter(|s| s.agents.is_empty()).collect();
        let ready: Vec<_> = alone.iter().filter(|s| s.status == SessionStatus::Working).collect();
        if step % 2 == 1 && ready.len() > 3 {
            if let Some(s) = ready.get(step.wrapping_mul(5) % ready.len()) {
                set(s, SessionStatus::Finished);
            }
        }
        // Nobody is here to send them to the sofa.
        for s in alone.iter().filter(|s| s.completed_at.is_some_and(|at| now - at > 6 * SECOND)) {
            store.dismiss(s.key());
        }
        if let Some(s) = alone.iter().find(|s| s.completed_at.is_some_and(|at| now - at > 38 * SECOND)) {
            set(s, SessionStatus::Working);
        }
        if step == 1 {
            for a in 0..3 {
                agent(store, "demo-3", a, false);
            }
        }
        if step > 0 {
            agent(store, "demo-5", 3 + step / 2, false);
            if let Some(number) = (step / 2).checked_sub(1) {
                agent(store, "demo-5", number, true);
            }
        }
    }
    let working = store.snapshot().into_iter().filter(|s| s.status == SessionStatus::Working && s.ended_at.is_none());
    for (i, s) in working.enumerate() {
        let action = ACTIONS.get(step.wrapping_add(i * 3) % ACTIONS.len()).copied().unwrap_or_default();
        // With a status, like from a real hook, it becomes a step on its card.
        let status = Some(SessionStatus::Working);
        store.apply(&SessionReport { sent_at: time::now(), machine: s.machine.clone(), session_id: s.session_id.clone(), status, action: some(action), ..Default::default() });
    }
}

/// A question that can be answered in the app.
pub fn ask(desk: Arc<AskDesk>) {
    let ask = Ask {
        id: "0".repeat(32),
        sent_at: time::now(),
        session_id: "demo-1".into(),
        agent: String::new(),
        call: "demo-call".into(),
        tool: "Bash".into(),
        text: "find photos/import -name '* (1).jpg' -print -delete\n\ndescription: Delete 14 duplicate files".into(),
        asked_at: time::MIN,
    };
    // Without a thread there is no question, which harms nothing.
    let _ = std::thread::Builder::new().stack_size(128 * 1024).spawn(move || while let (None, true) = desk.receive(ask.clone(), &|| false) {});
}

/// Answers prompts in the demo, so that everything can be tried without any computer.
pub fn answer_prompts(prompts: Arc<PromptDesk>, store: Arc<SessionStore>) {
    // Without a thread nobody takes prompts, which harms nothing.
    let _ = std::thread::Builder::new().stack_size(128 * 1024).spawn(move || {
        let mut done = None;
        loop {
            let sessions = (0..20).flat_map(|i| [format!("demo-{i}"), format!("demo-done-{i}")]).collect();
            let ready = Ready { id: "0".repeat(32), reader: "demo".into(), sent_at: time::now(), sessions, done: done.take() };
            let Some(prompt) = prompts.receive(ready, &|| false) else {
                // It also returns at once when the clock stands still.
                std::thread::sleep(Duration::from_millis(50));
                continue;
            };
            if prompt.settle {
                done = Some(Outcome { id: prompt.id, problem: String::new() });
                continue;
            }
            std::thread::sleep(Duration::from_millis(1500));
            let own = prompt.session_id.starts_with("demo-done").then(|| "Personal".to_owned());
            store.apply(&SessionReport {
                sent_at: time::now(), machine: "DESKTOP".into(), session_id: prompt.session_id, account_id: own.clone(), account_name: own, task: Some(prompt.text),
                status: Some(SessionStatus::Working), ..Default::default()
            });
            done = Some(Outcome { id: prompt.id, problem: String::new() });
        }
    });
}

/// A made-up morning.
pub fn fill_timeline(timeline: &mut Timeline, store: &SessionStore) {
    let now = time::now();
    let mut saved = SavedTimeline::default();
    for (i, s) in (1_i64..).zip(&store.look().tables) {
        let mut at = now + (-25 - i * 47 % 200) * MINUTE;
        let mut part = 0;
        while at < now {
            let kind = match part {
                _ if part % 5 == 3 => SpanKind::Waiting,
                _ if part % 3 == 2 => SpanKind::Open,
                _ => SpanKind::Working,
            };
            let minutes = if kind == SpanKind::Waiting { 2 + (i + part) * 7 % 9 } else { 6 + (i * 13 + part * 17) % 23 };
            let to = at + minutes * MINUTE;
            saved.spans.push(Span { key: s.key().into(), kind, from: at, to: to.min(now) });
            at = to;
            part += 1;
        }
        saved.names.insert(s.key().into(), [s.name().into(), s.account_name.clone()]);
    }
    timeline.load_saved(saved, now);
}

fn agent(store: &SessionStore, session: &str, number: usize, done: bool) {
    store.apply(&SessionReport {
        sent_at: time::now(),
        machine: "WORK-PC".into(),
        session_id: session.into(),
        agent: Some(format!("agent-{number}")),
        agent_name: AGENT_NAMES.get(number % AGENT_NAMES.len()).map(|n| (*n).into()),
        agent_done: done,
        ..Default::default()
    });
}

/// Finished tasks of earlier days.
fn yesterday(now: Time, count: usize) -> SavedSessions {
    let tasks = [
        ("photo-sorter", "Find duplicate photos", 1.0),
        ("shop-frontend", "Make the cart work on phones", 1.1),
        ("weather-app", "Show the rain radar", 2.0),
        ("billing-api", "Round amounts the same way everywhere", 3.0),
        ("chess-bot", "Teach it to castle", 3.2),
        ("blog", "Move the pictures to webp", 4.0),
        ("infra", "Renew the certificates", 5.0),
    ];
    let completed = tasks.iter().take(count).enumerate().map(|(i, (project, task, days))| {
        let at = now - (days * DAY as f64) as i64;
        Session {
            machine: "DESKTOP".into(),
            session_id: format!("demo-done-{i}"),
            // The same as at the tables, or a session that goes on would get a table of its own.
            account_id: "Personal".into(),
            account_name: "Personal".into(),
            folder: format!("/code/{project}"),
            task: (*task).into(),
            goal: (*task).into(),
            status: SessionStatus::Finished,
            started_at: at - HOUR,
            completed_at: Some(at),
            ended_at: Some(at),
            ..Default::default()
        }
    });
    SavedSessions { saved_at: now, completed: completed.collect(), ..Default::default() }
}

/// One that has written down its steps and begun some minutes ago. A store with a clock of its own lets it live through them.
fn with_plan(id: &str, task: &str, now: Time) -> Option<Session> {
    let steps = [
        ("Read the import", "It first has to know how photos get in, to see where duplicates come from.", 45),
        ("Compare photos", "To find pictures that are the same although their names differ.", 190),
        ("Copy originals", "So that nothing is lost if a picture was no duplicate after all.", 72),
        ("Delete duplicates", "You asked for it, and 14 pictures are there twice.", 20),
        ("Skip known photos", "So that the next import does not bring the duplicates back.", 0),
        ("Run the tests", "To see whether the import still works.", 0),
    ];
    let clock = Arc::new(FakeClock::new(now - steps.iter().map(|s| s.2).sum::<i64>() * SECOND));
    let store = SessionStore::new(clock.clone());
    let report = || {
        let sent_at = Clock::now(&*clock);
        SessionReport { sent_at, session_id: id.into(), status: Some(SessionStatus::Working), ..Default::default() }
    };
    store.apply(&SessionReport { task: some(task), tip: some("A folder with a few test photos. Then I can try it out without yours."), ..report() });
    for (at, (.., seconds)) in steps.iter().enumerate().filter(|s| s.1.2 > 0) {
        let state = |i| if i < at { StepState::Done } else if i == at { StepState::Now } else { StepState::Next };
        let step = |i, words: &str, why: &str| TodoStep { words: words.into(), why: why.into(), state: Some(state(i)), ..Default::default() };
        let list = steps.iter().enumerate().map(|(i, (words, why, _))| step(i, words, why));
        store.apply(&SessionReport { todo: Some(Todo { all: true, steps: list.collect(), ..Todo::default() }), ..report() });
        clock.add(seconds * SECOND);
    }
    let session = store.snapshot().pop()?;
    // In the room it comes now, in the order of the others.
    Some(Session::clone(&session)).map(|s| Session { first_seen: time::now(), ..s })
}

pub fn fill(store: &SessionStore, busy: bool) {
    use SessionStatus::{Finished, Idle, NeedsYou, Working};
    let now = time::now();
    store.load_saved(yesterday(now, if busy { 3 } else { 5 }));
    let sessions = [
        ("Personal", "weather-app", "LAPTOP", Working, "Add a seven-day forecast to the main page", "Bash: dotnet test"),
        ("Personal", "photo-sorter", "LAPTOP", NeedsYou, "Remove duplicate photos from the import", "Allow Bash: delete 14 duplicate files?"),
        ("Personal", "blog", "DESKTOP", Finished, "Fix the broken links in older posts", ""),
        ("Personal", "chess-bot", "DESKTOP", Working, "Speed up move generation", "Edit: Board.cs"),
        ("Personal", "recipes", "LAPTOP", Idle, "", ""),
        ("Work", "billing-api", "WORK-PC", Working, "Add retries to the invoice export", "Subagent · Grep: ExportAsync"),
        ("Work", "admin-portal", "WORK-PC", Working, "Move the user list to the new table", "Thinking"),
        ("Work", "infra", "BUILD-01", NeedsYou, "Plan the database upgrade", "Plan ready for review"),
        ("Client", "shop-frontend", "WORK-PC", Finished, "Make the cart work on small screens", ""),
        ("Client", "stock-sync", "LAPTOP", Working, "Find out why the nightly sync is slow", "Read: SyncJob.cs"),
    ];
    for (i, (account, project, machine, status, task, activity)) in (0_i64..).zip(sessions) {
        let status = match (busy, i % 4) {
            (false, _) => status,
            (true, 2) => Finished,
            (true, _) => Working,
        };
        let action = match (status == NeedsYou, project) {
            (true, "infra") => "plan",
            (true, _) => "rm",
            (false, _) => "",
        };
        let planned = (i == 1).then(|| with_plan("demo-1", task, now)).flatten();
        // A new prompt would begin a new list.
        let task = if planned.is_some() { None } else { some(task) };
        if let Some(session) = planned {
            store.load_saved(SavedSessions { saved_at: now, sessions: vec![session], ..Default::default() });
        }
        store.apply(&SessionReport {
            sent_at: now,
            machine: machine.into(),
            session_id: format!("demo-{i}"),
            account_id: some(account),
            account_name: some(account),
            status: Some(status),
            folder: Some(format!(r"C:\code\{project}")),
            task,
            activity: some(activity),
            action: some(action),
            model: some("example-model"),
            started_at: Some(now + (-7 - i * 11) * MINUTE),
            context: Some(200_000 * (i * 37 % 100) / 100),
            context_size: Some(200_000),
            call: (i == 1).then(|| "demo-call".into()),
            tokens: Some(TokenTotals { input: 1200 + i * 310, output: 8400 + i * 2750, cache_read: 410_000 + i * 96_000, cache_write: 38_000 + i * 5_100 }),
            ..Default::default()
        });
    }
    // One that does not find its way.
    let lost = |after: i64, trouble: Option<Trouble>| SessionReport {
        sent_at: now + after, machine: "DESKTOP".into(), session_id: "demo-3".into(), status: Some(Working), action: some("git status"), action_done: true, trouble,
        said: some("This folder is not the repository. Let me look one level higher."), ..Default::default()
    };
    for after in 1..=3 {
        store.apply(&lost(after, Some(Trouble { kind: "gitRepo".into(), about: String::new() })));
    }
    // One with a team.
    for i in 0..4 {
        agent(store, "demo-5", i, false);
    }
    if !busy {
        // One that said goodbye.
        store.apply(&SessionReport {
            sent_at: now,
            machine: "LAPTOP".into(),
            session_id: "demo-ghost".into(),
            account_id: some("Client"),
            account_name: some("Client"),
            folder: some(r"C:\code\old-shop"),
            status: Some(Working),
            ..Default::default()
        });
        store.apply(&SessionReport { sent_at: now + SECOND, machine: "LAPTOP".into(), session_id: "demo-ghost".into(), ended: true, ..Default::default() });
        return;
    }
    for (i, account, folder, task) in [(0, "Work", "/code/reports", "Create the monthly report"), (1, "Client", "/code/newsletter", "Write the spring newsletter")] {
        store.apply(&SessionReport {
            sent_at: now,
            machine: "LAPTOP".into(),
            session_id: format!("demo-more-{i}"),
            account_id: some(account),
            account_name: some(account),
            folder: some(folder),
            status: Some(Working),
            task: some(task),
            ..Default::default()
        });
    }
}
