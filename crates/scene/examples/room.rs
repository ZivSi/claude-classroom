//! Draws the room with the people of `--demo` into a PNG file:
//! `cargo run --example room -- out.png [width height scale] [people=30] [rest=14] [night=1] [turn=0.6] [zoom=2,640,400] [hover=640,400] [time=3000]
//! [walk] [theme=Claude] [insets=24,96,24,24] [select=demo-3] [teacher="What to do"]` and
//! [one]: all of them at one table. [call] [write]: somebody phones or goes to the whiteboard at the beginning of that time.
//! [serious]: serious mode. `walk`: someone goes to the sofa, and after 60% of the time someone else comes back.

mod common;

use classroom_core::{Session, SessionStatus};
use classroom_gfx::Point;
use classroom_scene::figure::FigureTheme;
use classroom_scene::night;
use common::{People, Screen};
use std::sync::Arc;

fn main() -> std::io::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let numbers: Vec<f64> = args.iter().skip(1).filter_map(|a| a.parse().ok()).collect();
    let option = |name: &str| -> Option<Vec<f64>> {
        args.iter().find_map(|a| a.strip_prefix(name)?.strip_prefix('=')).map(|v| v.split(',').filter_map(|n| n.parse().ok()).collect())
    };
    let number = |i: usize, usual: f64| numbers.get(i).copied().unwrap_or(usual);
    let people = option("people").and_then(|n| n.first().copied()).map_or_else(common::demo, |n| common::crowd(n as usize));
    let people = match option("rest").as_deref() {
        Some([rest]) => People { sofa: common::people(0, *rest as usize).sofa, ..people },
        _ => people,
    };
    let one = |all: Vec<Arc<Session>>| all.iter().map(|s| Arc::new(Session { account_id: "one".into(), ..(**s).clone() })).collect();
    let people = if args.iter().any(|a| a == "one") { People { tables: one(people.tables), ..people } } else { people };
    night::set_level(option("night").and_then(|n| n.first().copied()).unwrap_or(0.0));
    let mut screen = Screen::new(&people, number(0, 1280.0) as u32, number(1, 800.0) as u32, number(2, 1.0));
    let middle = Point::new(640.0, 400.0);
    screen.view.serious = args.iter().any(|a| a == "serious");
    // Until teams have spread out
    for _ in 0..60 {
        screen.frame(50);
    }
    if let Some(turn) = option("turn") {
        screen.view.pointer_pressed(middle, true, false);
        screen.view.pointer_moved(middle - Point::new(turn.first().copied().unwrap_or(0.0) / 0.006, 0.0));
        screen.view.pointer_released(middle, true);
    }
    if let Some([steps, x, y]) = option("zoom").as_deref() {
        screen.view.wheel(Point::new(*x, *y), *steps);
    }
    let word = |name: &str| args.iter().find_map(|a| a.strip_prefix(name)?.strip_prefix('=')).map(str::to_owned);
    if let Some(theme) = word("theme").and_then(|t| FigureTheme::parse(&t)) {
        screen.view.set_characters(theme);
        screen.view.set_sessions(&people.tables, &people.sofa, &people.kept);
    }
    if let Some([left, top, right, bottom]) = option("insets").as_deref() {
        screen.view.set_insets(*left, *top, *right, *bottom);
    }
    (screen.view.selected_key, screen.view.teacher) = (word("select"), word("teacher"));
    screen.view.set_has_teacher(screen.view.teacher.is_some());
    let frames = option("time").and_then(|n| n.first().copied()).unwrap_or(3000.0) as usize / 50;
    let mut people = people;
    if args.iter().any(|a| a == "walk") {
        for key in ["demo-2", "demo-8"] {
            people = rest(people, key);
        }
        screen.view.set_sessions(&people.tables, &people.sofa, &people.kept);
    }
    if args.iter().any(|a| a == "call") {
        screen.view.call_now();
    }
    if args.iter().any(|a| a == "write") {
        screen.view.write_now();
    }
    for i in 0..frames {
        if i == frames * 6 / 10 && !people.kept.is_empty() {
            people = work(people, "demo-8");
            screen.view.set_sessions(&people.tables, &people.sofa, &people.kept);
        }
        screen.frame(50);
    }
    if let Some([x, y]) = option("hover").as_deref() {
        screen.view.pointer_moved(Point::new(*x, *y));
        screen.frame(0);
    }
    common::save_png(args.first().map_or("room.png", |a| a), screen.width, screen.height, &screen.pixels)
}

/// Someone has finished, and gets up.
fn rest(mut people: People, key: &str) -> People {
    if let Some(i) = people.tables.iter().position(|s| s.key() == key) {
        let mut session = (*people.tables.remove(i)).clone();
        session.completed_at = Some(session.last_seen);
        let session = Arc::new(session);
        people.sofa.insert(0, session.clone());
        people.kept.push(session);
    }
    people
}

/// Someone has something to do again.
fn work(mut people: People, key: &str) -> People {
    if let Some(i) = people.kept.iter().position(|s| s.key() == key) {
        let mut session = (*people.kept.remove(i)).clone();
        (session.completed_at, session.status) = (None, SessionStatus::Working);
        people.sofa.retain(|s| s.key() != key);
        people.tables.push(Arc::new(session));
    }
    people
}
