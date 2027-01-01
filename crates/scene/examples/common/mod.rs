//! Made-up sessions and a way to look at a SceneView without a window.
#![allow(dead_code)] // Nobody uses all of it.

use classroom_core::{time, Session, SessionReport, SessionStatus, SessionStore, SubAgent, SystemClock, Todo, TodoStep, DAY, HOUR, MINUTE, SECOND};
use classroom_gfx::{Canvas, Size, Surface};
use classroom_scene::scene_view::SceneView;
use std::sync::Arc;

pub struct People {
    pub tables: Vec<Arc<Session>>,
    pub sofa: Vec<Arc<Session>>,
    pub kept: Vec<Arc<Session>>,
}

/// The same people as in the app with `--demo`.
pub fn demo() -> People {
    use SessionStatus::{Finished, Idle, NeedsYou, Working};
    let now = time::now();
    let store = SessionStore::new(Arc::new(SystemClock));
    let sessions = [
        ("Personal", "weather-app", "LAPTOP", Working, "Add a seven-day forecast to the main page"),
        ("Personal", "photo-sorter", "LAPTOP", NeedsYou, "Remove duplicate photos from the import"),
        ("Personal", "blog", "DESKTOP", Finished, "Fix the broken links in older posts"),
        ("Personal", "chess-bot", "DESKTOP", Working, "Speed up move generation"),
        ("Personal", "recipes", "LAPTOP", Idle, ""),
        ("Work", "billing-api", "WORK-PC", Working, "Add retries to the invoice export"),
        ("Work", "admin-portal", "WORK-PC", Working, "Move the user list to the new table"),
        ("Work", "infra", "BUILD-01", NeedsYou, "Plan the database upgrade"),
        ("Client", "shop-frontend", "WORK-PC", Finished, "Make the cart work on small screens"),
        ("Client", "stock-sync", "LAPTOP", Working, "Find out why the nightly sync is slow"),
    ];
    for (i, (account, project, machine, status, task)) in sessions.into_iter().enumerate() {
        let n = i as i64;
        store.apply(&SessionReport {
            sent_at: now,
            machine: machine.into(),
            session_id: format!("demo-{i}"),
            account_id: Some(account.into()),
            account_name: Some(account.into()),
            status: Some(status),
            folder: Some(format!("C:\\code\\{project}")),
            task: Some(task.into()),
            action: Some(if status != NeedsYou { "" } else if project == "infra" { "plan" } else { "rm" }.into()),
            context: Some(200_000 * (n * 37 % 100) / 100),
            context_size: Some(200_000),
            call: (i == 1).then(|| "demo-call".into()),
            ..Default::default()
        });
        let todo = plan_of(project);
        if todo.is_some() {
            store.apply(&SessionReport { sent_at: now + 1, machine: machine.into(), session_id: format!("demo-{i}"), todo, ..Default::default() });
        }
    }
    for (i, name) in ["Explore", "Explore", "Plan", "code-reviewer"].into_iter().enumerate() {
        store.apply(&SessionReport { sent_at: now, machine: "WORK-PC".into(), session_id: "demo-5".into(), agent: Some(format!("agent-{i}")), agent_name: Some(name.into()), ..Default::default() });
    }
    let ghost = SessionReport { sent_at: now, machine: "LAPTOP".into(), session_id: "demo-ghost".into(), ..Default::default() };
    store.apply(&SessionReport { account_id: Some("Client".into()), account_name: Some("Client".into()), folder: Some("C:\\code\\old-shop".into()), status: Some(Working), ..ghost.clone() });
    store.apply(&SessionReport { sent_at: now + SECOND, ended: true, ..ghost });
    let done = [("photo-sorter", "Find duplicate photos", 24), ("shop-frontend", "Make the cart work on phones", 26), ("weather-app", "Show the rain radar", 48), ("billing-api", "Round amounts the same way everywhere", 72), ("chess-bot", "Teach it to castle", 77)];
    let sofa = done.into_iter().enumerate().map(|(i, (project, task, hours))| {
        let at = now - hours * HOUR;
        Arc::new(Session {
            machine: "DESKTOP".into(),
            session_id: format!("demo-done-{i}"),
            folder: format!("/code/{project}"),
            task: task.into(),
            goal: task.into(),
            status: Finished,
            completed_at: Some(at),
            ended_at: Some(at),
            ..Default::default()
        })
    });
    let look = store.look();
    People { tables: look.tables, sofa: sofa.collect(), kept: look.kept }
}

/// What some of them have written down for themselves.
fn plan_of(project: &str) -> Option<Todo> {
    let steps = match project {
        "weather-app" => ["Read the forecast API", "Draw the week", "Test on phones"],
        "chess-bot" => ["Measure the speed", "Cache the moves", "Run all tests"],
        "admin-portal" => ["Move the table", "Check the filters", "Tell you"],
        "stock-sync" => ["Find slow queries", "Add an index", "Measure again"],
        _ => return None,
    };
    let step = |words: &str| TodoStep { words: words.into(), ..Default::default() };
    Some(Todo { all: true, told: true, steps: steps.into_iter().map(step).collect(), now: None, found: None })
}

/// That many at three tables, most of them at work, one of ten with a team, and a third as many on the sofa.
pub fn crowd(count: usize) -> People {
    let rest = (count / 3).min(9);
    people(count - rest, rest)
}

/// The same with any number at the tables and in the lounge.
pub fn people(count: usize, rest: usize) -> People {
    let now = time::now();
    let session = |i: usize| Session {
        machine: "PC".into(),
        session_id: format!("crowd-{i}"),
        account_id: format!("account-{}", i % 3),
        account_name: format!("someone{}@example.com", i % 3),
        status: match i % 8 { 5 => SessionStatus::NeedsYou, 6 => SessionStatus::Idle, 7 => SessionStatus::Finished, _ => SessionStatus::Working },
        folder: format!("/code/project-{i}"),
        action: ["", "read main.rs", "cargo test", "grep"][i % 4].into(),
        action_since: now,
        first_seen: now - 10 * MINUTE + i as i64,
        last_seen: now,
        last_sent_at: now,
        context: Some(i as i64 * 37 % 200 * 1000),
        context_size: Some(200_000),
        agents: (0..if i % 10 == 4 { 3 } else { 0 }).map(|a| SubAgent { id: format!("a{a}"), name: String::new(), at: now, done: false }).collect(),
        ..Default::default()
    };
    let sofa = (0..rest).map(|i| Arc::new(Session { session_id: format!("done-{i}"), status: SessionStatus::Finished, completed_at: Some(now - i as i64 * DAY / 2), ..session(i) }));
    People { tables: (0..count).map(|i| Arc::new(session(i))).collect(), sofa: sofa.collect(), kept: Vec::new() }
}

/// A window that nobody sees.
pub struct Screen {
    pub view: SceneView,
    pub surface: Surface,
    pub width: u32,
    pub height: u32,
    pub scale: f64,
    pub pixels: Vec<u32>,
    pub ticks: i64,
    pub start: i64,
}

impl Screen {
    pub fn new(people: &People, width: u32, height: u32, scale: f64) -> Screen {
        let mut view = SceneView::new();
        let start = time::now();
        view.set_pastimes(false);
        view.set_time(0, start);
        view.resize(Size::new(width as f64 / scale, height as f64 / scale), scale);
        view.set_sessions(&people.tables, &people.sofa, &people.kept);
        Screen { view, surface: Surface::new(), width, height, scale, pixels: vec![0; (width * height) as usize], ticks: 0, start }
    }

    /// Without a picture.
    pub fn later(&mut self, ms: i64) {
        self.ticks += ms;
        self.view.set_time(self.ticks, self.start + self.ticks);
    }

    /// `ms` later. Returns how long it took to record and to paint, in milliseconds, and how much changed.
    pub fn frame(&mut self, ms: i64) -> (f64, f64, f64) {
        self.later(ms);
        let begin = std::time::Instant::now();
        let c: &mut Canvas = self.surface.begin(self.width, self.height, self.scale);
        self.view.draw(c);
        let recorded = begin.elapsed().as_secs_f64() * 1000.0;
        let changed: u64 = self.surface.finish(&mut self.pixels, true).iter().map(|r| r.w as u64 * r.h as u64).sum();
        (recorded, begin.elapsed().as_secs_f64() * 1000.0 - recorded, changed as f64 / self.pixels.len() as f64)
    }
}

/// Without compression, which is enough here.
pub fn save_png(file: &str, width: u32, height: u32, pixels: &[u32]) -> std::io::Result<()> {
    let mut raw = Vec::new();
    for row in pixels.chunks(width as usize) {
        raw.push(0);
        raw.extend(row.iter().flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8]));
    }
    let mut data = vec![0x78, 1];
    let count = raw.len().div_ceil(65535);
    for (i, block) in raw.chunks(65535).enumerate() {
        data.push((i + 1 == count) as u8);
        data.extend((block.len() as u16).to_le_bytes());
        data.extend((!(block.len() as u16)).to_le_bytes());
        data.extend(block);
    }
    let (a, b) = raw.iter().fold((1u32, 0u32), |(a, b), v| ((a + *v as u32) % 65521, (b + (a + *v as u32) % 65521) % 65521));
    data.extend((b << 16 | a).to_be_bytes());
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut chunk = |name: &[u8], body: &[u8]| {
        out.extend((body.len() as u32).to_be_bytes());
        let checked = [name, body].concat();
        let crc = checked.iter().fold(!0u32, |crc, v| (0..8).fold(crc ^ *v as u32, |c, _| if c & 1 == 1 { 0xEDB88320 ^ (c >> 1) } else { c >> 1 }));
        out.extend(checked);
        out.extend((!crc).to_be_bytes());
    };
    chunk(b"IHDR", &[&width.to_be_bytes()[..], &height.to_be_bytes()[..], &[8, 2, 0, 0, 0]].concat());
    chunk(b"IDAT", &data);
    chunk(b"IEND", &[]);
    std::fs::write(file, out)
}
