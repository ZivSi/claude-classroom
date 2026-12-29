//! Whoever runs tests: `cargo run --release --example laboratory -- out.png` draws everybody at the bench from several sides, in all four acts.
//! `turns=` takes 8 angles. `-- out.png room [theme=Smirks] [turn=0.6] [zoom=4,640,400] [people=12] [time=3000]
//! [doing=read a.rs] [testers=4]` draws a room of them, and `-- speed` measures it.

mod common;

use classroom_core::{time, Session, SessionStatus, SubAgent};
use classroom_gfx::{Color, Matrix, Point, Rect, Surface};
use classroom_scene::figure::{Figure, FigureTheme};
use classroom_scene::iso::Camera;
use common::{People, Screen};
use std::sync::Arc;

/// The first `testers` do it, the others read.
fn room(count: usize, action: &str, testers: usize, teams: bool) -> People {
    let now = time::now();
    let action = |i: usize| if i < testers { action } else { "read a.rs" };
    let session = |i: usize| Session {
        session_id: format!("lab-{i}"),
        account_id: format!("account-{}", i % 2),
        account_name: format!("someone{}@example.com", i % 2),
        status: SessionStatus::Working,
        folder: format!("/code/project-{i}"),
        action: action(i).into(),
        plan_mode: action(i) == "planning",
        testing_until: if classroom_core::is_test(action(i)) { now + time::DAY } else { time::MIN },
        first_seen: now + i as i64,
        last_seen: now,
        last_sent_at: now,
        agents: (0..if teams && i == 4 { 2 } else { 0 })
            .map(|a| SubAgent { id: format!("a{a}"), name: String::new(), at: now, done: false })
            .collect(),
        ..Default::default()
    };
    People { tables: (0..count).map(|i| Arc::new(session(i))).collect(), sofa: Vec::new(), kept: Vec::new() }
}

fn speed() {
    for (width, height, scale) in [(1280, 800, 1.0), (1920, 1080, 1.0)] {
        for near in [false, true] {
            print!("{width} x {height}, {}:", if near { "close" } else { "whole room" });
            for action in ["read a.rs", "cargo test"] {
                let mut screen = Screen::new(&room(12, action, 12, false), width, height, scale);
                screen.surface.set_threads(1);
                if near {
                    screen.view.wheel(Point::new(width as f64 / 2.0, height as f64 / 2.0), 4.0);
                }
                for _ in 0..80 {
                    screen.frame(50);
                }
                let all: Vec<_> = (0..640).map(|_| screen.frame(50)).collect();
                let mean = |f: fn(&(f64, f64, f64)) -> f64| all.iter().map(f).sum::<f64>() / all.len() as f64;
                print!("  {action}: {:.2} + {:.2} ms, {:.0}% changes", mean(|f| f.0), mean(|f| f.1), mean(|f| f.2) * 100.0);
            }
            println!();
        }
    }
}

fn main() -> std::io::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let file = args.first().map_or("lab.png", |a| a);
    let word = |name: &str| args.iter().find_map(|a| a.strip_prefix(name)?.strip_prefix('=')).map(str::to_owned);
    let numbers = |name: &str| word(name).map(|v| v.split(',').filter_map(|n| n.parse::<f64>().ok()).collect::<Vec<_>>()).unwrap_or_default();
    if file == "speed" {
        speed();
        return Ok(());
    }
    if args.get(1).is_some_and(|a| a == "room") {
        let count = numbers("people").first().map_or(12, |n| *n as usize);
        let testers = numbers("testers").first().map_or(count, |n| *n as usize);
        let people = room(count, &word("doing").unwrap_or("cargo test".to_owned()), testers, true);
        let mut screen = Screen::new(&people, 1280, 800, 1.0);
        if let Some(theme) = word("theme").and_then(|t| FigureTheme::parse(&t)) {
            screen.view.set_characters(theme);
            screen.view.set_sessions(&people.tables, &people.sofa, &people.kept);
        }
        if let Some(turn) = numbers("turn").first() {
            let middle = Point::new(640.0, 400.0);
            screen.view.pointer_pressed(middle, true, false);
            screen.view.pointer_moved(middle - Point::new(turn / 0.006, 0.0));
            screen.view.pointer_released(middle, true);
        }
        for _ in 0..60 {
            screen.frame(50);
        }
        if let [steps, x, y] = numbers("zoom")[..] {
            screen.view.wheel(Point::new(x, y), steps);
        }
        if word("testers").is_some() {
            screen.view.write_now();
        }
        let steps = numbers("time").first().map_or(60, |n| *n as usize / 50);
        for i in 0..steps {
            if word("testers").is_some() && i + 110 == steps {
                screen.view.call_now(); // In the middle of the talk at the end
            }
            screen.frame(50);
        }
        return common::save_png(file, screen.width, screen.height, &screen.pixels);
    }
    let turns = Some(numbers("turns")).filter(|t| t.len() == 8).unwrap_or(vec![0.0, 0.0, 0.0, 0.0, 0.9, -0.8, 2.6, 3.1]);
    let (wide, high) = (190.0, 210.0);
    let themes: Vec<FigureTheme> = FigureTheme::ALL.into_iter().filter(|t| word("theme").is_none_or(|w| w == t.name())).collect();
    let scale = numbers("scale").first().copied().unwrap_or(1.0);
    let (width, height) = ((wide * 8.0 * scale) as u32, (high * themes.len() as f64 * scale) as u32);
    let mut pixels = vec![0; (width * height) as usize];
    let mut surface = Surface::new();
    let c = surface.begin(width, height, scale);
    c.fill_rect(Color::hex("#CFE6FA"), Rect::new(0.0, 0.0, 9999.0, 9999.0));
    for (row, theme) in themes.into_iter().enumerate() {
        for (i, turn) in turns.iter().enumerate() {
            let (figure, camera) = (Figure::create(theme, &format!("session-{i}")), Camera::new(*turn));
            // The seats are 1.4 acts apart.
            let time = 100.0 * 8.0 - 1.4 * 8.0 * i as f64 + 8.0 * (i % 4) as f64 + numbers("at").first().copied().unwrap_or(3.4);
            // It takes a moment
            for time in [time - 1.0, time] {
                if word("doing").is_some_and(|d| d == "planning") { figure.plan(true, camera, time, i) } else { figure.dress(true, camera, time, i) }
            }
            c.with_transform(Matrix::translate(wide * i as f64 + 80.0, high * row as f64 + 185.0), |c| {
                // As in the room: the table with all that is on it comes before those who look away from the viewer.
                let ahead = camera.facing(classroom_scene::iso::p3(0.0, 1.0, 0.0)) > 0.0;
                for body in [ahead, !ahead] {
                    if body {
                        figure.draw_at_table(c, camera, SessionStatus::Working, time);
                    } else {
                        figure.draw_hands(c, camera, SessionStatus::Working, time);
                    }
                }
            });
        }
    }
    surface.finish(&mut pixels, false);
    common::save_png(file, width, height, &pixels)
}
