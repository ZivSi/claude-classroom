//! Draws tables in many situations and writes down what is where, to compare them with earlier versions:
//! `cargo run --example tables -- folder [scale]`

mod common;

use classroom_core::{time, Question, Session, SessionStatus, SubAgent, Time, DAY, MINUTE};
use classroom_gfx::{Canvas, Color, Matrix, Point, Rect, Surface};
use classroom_scene::account_table::AccountTable;
use classroom_scene::figure::{Figure, FigureTheme};
use classroom_scene::iso::Camera;
use classroom_scene::place::{Place, Scene};
use classroom_scene::table_state::TableState;
use classroom_scene::{draw_order, night};
use std::collections::{HashMap, HashSet};
use std::f64::consts::PI;
use std::fmt::Write;
use std::rc::Rc;
use std::sync::Arc;

struct Album {
    folder: String,
    scale: f64,
    now: Time,
    figures: HashMap<String, Rc<Figure>>,
    log: String,
}

/// What differs between two pictures of a table.
#[derive(Default)]
struct Look<'a> {
    angle: f64,
    time: f64,
    night: f64,
    selected: Option<&'a str>,
    hovered: Option<&'a str>,
}

fn number(d: f64) -> String {
    format!("{:.3}", (d * 1000.0).round_ties_even() / 1000.0 + 0.0)
}

fn area(r: &Rect) -> String {
    [r.x, r.y, r.w, r.h].map(number).join(" ")
}

impl Album {
    fn one(&self, account: &str, i: usize) -> Session {
        use SessionStatus::*;
        let n = i as i64;
        let heard = if i % 7 == 4 { self.now - (1 + n % 4) * DAY } else { self.now };
        let agent = |a: usize| SubAgent { id: format!("a{a}"), name: String::new(), at: self.now, done: false };
        Session {
            machine: "PC".into(),
            session_id: format!("{account}-{i}"),
            account_id: account.into(),
            account_name: "someone@example.com".into(),
            status: [Working, Working, NeedsYou, Finished, Idle, Working, Quiet][i % 7],
            folder: format!("/code/project-{i}"),
            action: ["", "read main.rs", "cargo test", "grep"][i % 4].into(),
            action_since: self.now,
            first_seen: self.now,
            last_seen: heard,
            last_beat: (i % 9 == 8).then_some(self.now - 5 * MINUTE),
            last_sent_at: heard,
            context: Some(n * 37 % 200 * 1000),
            context_size: Some(200_000),
            agents: if i % 5 == 1 { (0..1 + i % 10).map(agent).collect() } else { Vec::new() },
            questions: if i % 5 == 1 { vec![Question { agent: "a0".into(), call: "x".into(), at: self.now, activity: None, action: None, error: None, reply: false }] } else { Vec::new() },
            ..Session::default()
        }
    }

    fn table(&mut self, state: TableState, all: Vec<Session>, kept: &[&str]) -> AccountTable {
        let all: Vec<Arc<Session>> = all.into_iter().map(Arc::new).collect();
        let kept: HashSet<String> = kept.iter().map(|k| k.to_string()).collect();
        let figure = &mut |s: &Session, agent: &str| {
            let theme = FigureTheme::ALL[*s.key().as_bytes().last().expect("a key") as usize % FigureTheme::ALL.len()];
            let name = format!("{}{agent}", s.key());
            self.figures.entry(name.clone()).or_insert_with(|| Rc::new(Figure::create(theme, &name))).clone()
        };
        AccountTable::new(state, &all, figure, &kept)
    }

    fn many(&mut self, state: TableState, numbers: impl Iterator<Item = usize>, kept: &[&str]) -> AccountTable {
        let account = state.account_id.clone();
        let all = numbers.map(|i| self.one(&account, i)).collect();
        self.table(state, all, kept)
    }

    fn draw(&mut self, name: &str, t: &AccountTable, look: Look) {
        let (camera, now) = (Camera::new(look.angle), self.now);
        night::set_level(look.night);
        let b = t.bounds(camera).inflate(60.0);
        let scene = Scene { camera, time: look.time, now, visible: b.inflate(1000.0), strip: None };
        let (width, height) = ((b.w * self.scale).ceil() as u32, (b.h * self.scale).ceil() as u32);
        let mut surface = Surface::new();
        let c = surface.begin(width, height, self.scale);
        c.with_transform(Matrix::translate(-b.x.floor(), -b.y.floor()), |c: &mut Canvas| {
            let area = b.inflate(10.0);
            c.fill_rect(Color::hex("#FFD9E1"), area);
            t.draw_shadow(c, camera);
            let mut parts = Vec::new();
            t.parts(&mut parts);
            for i in draw_order::sort(&parts, camera) {
                t.draw_part(i, c, &scene);
            }
            if look.night > 0.0 {
                c.fill_rect(night::veil(0.0), area);
                t.draw_light(c, &scene);
            }
            t.draw_plate(c, camera, now);
            t.draw_labels(c, &scene, look.selected, look.hovered, Some(30 * MINUTE));
        });
        let mut pixels = vec![0; (width * height) as usize];
        surface.finish(&mut pixels, false);
        if !name.is_empty() {
            common::save_png(&format!("{}/{name}.png", self.folder), width, height, &pixels).expect("it can be saved");
            self.write_down(name, t, camera, b).expect("text can always grow");
        }
    }

    fn write_down(&mut self, name: &str, t: &AccountTable, camera: Camera, b: Rect) -> std::fmt::Result {
        let (now, log) = (self.now, &mut self.log);
        let floor: Vec<String> = t.footprints().iter().map(area).collect();
        writeln!(log, "{name}: {} / {} / {} lively {}", area(&t.bounds(camera)), area(&t.final_bounds(camera)), floor.join(", "), t.is_lively(now, 0.0))?;
        for s in t.seats() {
            let key = s.session.key();
            if let (Some((chair, behind)), Some(tip)) = (t.way_out(key), t.mission_tip(camera, key, now)) {
                let places = [s.position.x, s.position.y, chair.x, chair.y, behind.x, behind.y].map(number).join(" ");
                writeln!(log, "  {key} {places} tip {} {}", number(tip.x), number(tip.y))?;
            }
        }
        let mut y = b.y.floor();
        while y < b.bottom() {
            let mut x = b.x.floor();
            while x < b.right() {
                let p = Point::new(x, y);
                let found = [t.hit(camera, p, now, false), t.hit(camera, p, now, true), t.hit_close(camera, p, now)];
                if found.iter().any(|f| f.is_some()) {
                    let [figure, label, close] = found.each_ref().map(|f| f.as_ref().map_or("-", |s| s.key()));
                    let helper = found[0].as_ref().and_then(|f| t.hit_helper(camera, f.key(), p, now));
                    writeln!(log, "  {x} {y} {figure} {label} {close} {}", helper.as_deref().unwrap_or("-"))?;
                }
                x += 17.0;
            }
            y += 13.0;
        }
        Ok(())
    }
}

fn rest(t: &mut AccountTable) {
    for _ in 0..300 {
        t.grow(0.05);
    }
}

fn main() -> std::io::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let folder = args.first().cloned().unwrap_or_else(|| ".".into());
    let scale = args.get(1).and_then(|a| a.parse().ok()).unwrap_or(1.0);
    let mut album = Album { folder, scale, now: time::now(), figures: HashMap::new(), log: String::new() };
    let a = &mut album;

    let mut big = a.many(TableState::new("account-0"), 0..14, &[]);
    rest(&mut big);
    for (k, angle) in [0.0, 0.5, 1.6, 2.6, -1.2].into_iter().enumerate() {
        a.draw(&format!("turn{k}"), &big, Look { angle, time: 2.3 + k as f64, ..Look::default() });
    }
    a.draw("night", &big, Look { time: 7.7, night: 1.0, ..Look::default() });
    a.draw("evening", &big, Look { angle: 0.3, time: 7.9, night: 0.2, ..Look::default() });

    let mut four = a.many(TableState::new("b"), 0..4, &["b-3"]);
    a.draw("start", &four, Look { time: 2.0, selected: Some("b-0"), hovered: Some("b-2"), ..Look::default() });
    for seconds in [0.05, 0.05, 0.3] {
        four.grow(seconds);
    }
    a.draw("crew", &four, Look { time: 2.1, ..Look::default() });
    rest(&mut four);
    a.draw("rest", &four, Look { time: 2.2, selected: Some("b-1"), hovered: Some("b-0"), ..Look::default() });
    a.draw("back", &four, Look { angle: PI, time: 2.3, ..Look::default() });

    let mut state = a.many(TableState::new("c"), 0..3, &[]).into_state();
    for i in 0..6 {
        let mut t = a.many(state, (0..11).map(|i| i * 2), &[]);
        for _ in 0..i {
            t.grow(0.05);
        }
        a.draw(&format!("grow{i}"), &t, Look { time: 3.0 + i as f64, ..Look::default() });
        state = t.into_state();
    }

    let someone = |a: &Album, i: usize, status| Session { status, agents: Vec::new(), questions: Vec::new(), last_beat: None, ..a.one("d", i) };
    let mut state = TableState::new("d");
    for first in [SessionStatus::Working, SessionStatus::Finished] {
        let all = vec![someone(a, 0, first), someone(a, 1, SessionStatus::Working), someone(a, 2, SessionStatus::Working)];
        state = a.table(state, all, &[]).into_state();
    }
    let all = vec![someone(a, 0, SessionStatus::Finished), someone(a, 1, SessionStatus::Working), someone(a, 2, SessionStatus::Working)];
    let five = a.table(state, all, &[]);
    a.draw("", &five, Look { time: 1.0, ..Look::default() });
    a.draw("", &five, Look { time: 2.6, ..Look::default() });
    for p in [0.05, 0.12, 0.3, 0.42, 0.5] {
        a.draw(&format!("five{p}"), &five, Look { angle: if p > 0.4 { 0.6 } else { 0.0 }, time: 2.6 + 5.0 * p, ..Look::default() });
    }

    let gone = (0..4).map(|i| Session { ended_at: Some(a.now - MINUTE - i as i64 * 588_000), ..a.one("e", i) }).collect();
    let ghosts = a.table(TableState::new("e"), gone, &[]);
    a.draw("ghosts", &ghosts, Look { time: 1.4, ..Look::default() });
    a.draw("ghosts2", &ghosts, Look { angle: 1.4, time: 5.4, ..Look::default() });
    std::fs::write(format!("{}/log.txt", album.folder), &album.log)
}
