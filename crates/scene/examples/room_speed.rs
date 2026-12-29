//! Measures how long a picture of the room takes, for the scene and for the painting:
//! `cargo run --release --example room_speed -- [threads] [people] [theme=Robots] [serious]`. Also a room in which everybody rests or has finished,
//! and nobody works.

mod common;

use classroom_core::{Session, SessionStatus};
use classroom_gfx::Point;
use classroom_scene::figure::FigureTheme;
use common::Screen;
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

const FRAMES: usize = 60;

/// Counts how often memory is asked for.
struct Counting;
static COUNT: AtomicUsize = AtomicUsize::new(0);
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        COUNT.fetch_add(1, Ordering::Relaxed);
        System.alloc(layout)
    }
    unsafe fn dealloc(&self, at: *mut u8, layout: Layout) {
        System.dealloc(at, layout)
    }
}
#[global_allocator]
static ALLOCATOR: Counting = Counting;

/// Draws some pictures, with something done before each, and prints how long they took.
fn measure(name: &str, screen: &mut Screen, ms: i64, mut before: impl FnMut(&mut Screen, usize)) {
    let allocations = COUNT.load(Ordering::Relaxed);
    let mut all: Vec<(f64, f64, f64)> = (0..FRAMES)
        .map(|i| {
            before(screen, i);
            screen.frame(ms)
        })
        .collect();
    let allocations = (COUNT.load(Ordering::Relaxed) - allocations) / FRAMES;
    let average = |f: fn(&(f64, f64, f64)) -> f64| all.iter().map(f).sum::<f64>() / FRAMES as f64;
    let (scene, paint, changed) = (average(|f| f.0), average(|f| f.1), average(|f| f.2) * 100.0);
    all.sort_by(|a, b| (a.0 + a.1).total_cmp(&(b.0 + b.1)));
    let slowest = all.last().map_or(0.0, |f| f.0 + f.1);
    print!(" | {name} {scene:5.2} + {paint:5.2} ({slowest:5.1}) {changed:3.0}% {allocations}");
}

fn main() {
    let threads = std::env::args().nth(1).and_then(|a| a.parse().ok());
    let only: Option<usize> = std::env::args().nth(2).and_then(|a| a.parse().ok());
    let theme = std::env::args().find_map(|a| FigureTheme::parse(a.strip_prefix("theme=")?)).unwrap_or_default();
    println!("{}: milliseconds for scene + painting (slowest picture), and how much of the window changed, and allocations", theme.name());
    for (width, height, scale) in [(1280, 800, 1.0), (1920, 1080, 1.0), (3840, 2160, 2.0)] {
        for count in [8, 30, 60] {
            if only.is_some_and(|n| n != count) {
                continue;
            }
            let is_serious = std::env::args().any(|a| a == "serious");
            print!("{width:4} x {height:4}, {count:2} people");
            let people = common::crowd(count);
            let mut screen = Screen::new(&people, width, height, scale);
            screen.view.set_characters(theme);
            screen.view.set_sessions(&people.tables, &people.sofa, &people.kept);
            screen.view.serious = is_serious;
            if let Some(threads) = threads {
                screen.surface.set_threads(threads);
            }
            for _ in 0..80 {
                screen.frame(50);
            }
            let middle = Point::new(width as f64 / scale / 2.0, height as f64 / scale / 2.0);
            measure("rest", &mut screen, 50, |_, _| {});
            screen.view.call_now();
            for _ in 0..80 {
                screen.frame(50);
            }
            measure("call", &mut screen, 50, |_, _| {});
            for _ in 0..200 {
                screen.frame(50);
            }
            screen.view.write_now();
            for _ in 0..1200 {
                screen.frame(50);
                if screen.view.writer().is_some_and(|w| w.1) {
                    break;
                }
            }
            for _ in 0..40 {
                screen.frame(50);
            }
            measure("board", &mut screen, 50, |_, _| {});
            for _ in 0..1000 {
                screen.frame(50);
            }
            screen.view.wheel(middle, 4.0);
            for _ in 0..80 {
                screen.frame(16);
            }
            measure("near", &mut screen, 50, |_, _| {});
            screen.view.pointer_pressed(middle, false, false);
            measure("move", &mut screen, 16, |s, i| s.view.pointer_moved(middle + Point::new((i as f64 * 0.2).sin() * 90.0, i as f64)));
            screen.view.pointer_released(middle, false);
            measure("zoom", &mut screen, 16, |s, i| if i % 5 == 0 { s.view.wheel(middle, if i < 25 { -1.0 } else { 1.0 }) });
            screen.view.show_all();
            for _ in 0..40 {
                screen.frame(50);
            }
            screen.view.selected_key = Some("crowd-4".into());
            for _ in 0..80 {
                screen.frame(50);
            }
            measure("select", &mut screen, 50, |_, _| {});
            screen.view.teacher = Some("Answer its question about the plan. Then it can go on by itself.".into());
            for _ in 0..20 {
                screen.frame(50);
            }
            measure("teacher", &mut screen, 50, |_, _| {});
            (screen.view.selected_key, screen.view.teacher) = (None, None);
            for _ in 0..80 {
                screen.frame(50);
            }
            screen.view.pointer_pressed(middle, true, false);
            measure("turn", &mut screen, 16, |s, i| s.view.pointer_moved(middle + Point::new(10.0 + i as f64 * 7.0, 0.0)));
            for (name, status) in [("idle", SessionStatus::Idle), ("finished", SessionStatus::Finished)] {
                let calm: Vec<_> = people.tables.iter().map(|s| Arc::new(Session { status, agents: Vec::new(), ..(**s).clone() })).collect();
                let mut screen = Screen::new(&people, width, height, scale);
                screen.view.serious = is_serious;
                screen.view.set_characters(theme);
                screen.view.set_sessions(&calm, &people.sofa, &people.kept);
                for _ in 0..80 {
                    screen.frame(200);
                }
                let each = screen.view.next_frame().map_or(0, |n| n.as_millis() as i64);
                measure(name, &mut screen, each, |_, _| {});
                print!(" every {each} ms");
            }
            println!();
        }
    }
}
