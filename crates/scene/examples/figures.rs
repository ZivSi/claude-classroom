//! Draws sheets with everybody and everything small in the room, to compare them with earlier versions:
//! `cargo run --example figures -- out.png [scale] [images]` writes out-looks.png, out-poses.png, out-things.png and out-texts.png.

mod common;

use classroom_core::{Session, SessionStatus, SubAgent, Time, DAY, MINUTE, SECOND};
use classroom_gfx::{Canvas, Color, Matrix, Picture, Point, Rect, Surface};
use classroom_scene::computer::Computer;
use classroom_scene::figure::{Figure, FigureTheme};
use classroom_scene::figure_preview::FigurePreview;
use classroom_scene::iso::{p3, Camera, Sprite};
use classroom_scene::shared_screen::{self, DeskKit};
use classroom_scene::{alert_bubble, bubble, drinks, dust, ghost, label, night};
use std::time::Instant;

const ALL: [SessionStatus; 6] =
    [SessionStatus::Working, SessionStatus::NeedsYou, SessionStatus::Finished, SessionStatus::Idle, SessionStatus::Quiet, SessionStatus::Gone];
const ANGLES: [f64; 6] = [0.0, 0.8, 1.6, 2.6, 3.1, -0.9];
const WIDE: f64 = 1600.0;

type Drawing = Box<dyn Fn(&mut Canvas)>;

#[derive(Default)]
struct Sheet {
    cells: Vec<(f64, f64, Drawing)>,
}

fn at(c: &mut Canvas, x: f64, y: f64, draw: impl FnOnce(&mut Canvas)) {
    c.with_transform(Matrix::translate(x, y), draw);
}

impl Sheet {
    fn cell(&mut self, w: f64, h: f64, draw: impl Fn(&mut Canvas) + 'static) {
        self.cells.push((w, h, Box::new(draw)));
    }

    fn save(&self, file: &str, scale: f64, images: bool) {
        let (mut x, mut y, mut row) = (0.0, 0.0, 0.0f64);
        let mut places = Vec::new();
        for (w, h, _) in &self.cells {
            if x + w > WIDE {
                (x, y, row) = (0.0, y + row, 0.0);
            }
            places.push((x, y));
            x += w;
            row = row.max(*h);
        }
        let high = y + row;
        let (width, height) = ((WIDE * scale).ceil() as u32, (high * scale).ceil() as u32);
        let mut buffer = vec![0u32; (width * height) as usize];
        let mut surface = Surface::new();
        // Pictures become images only after some time.
        for frame in 0..if images { 60 } else { 1 } {
            let start = Instant::now();
            let c = surface.begin(width, height, scale);
            if images {
                Picture::begin(scale, true);
            }
            c.fill_rect(Color::hex("#FFD9E1"), Rect::new(0.0, 0.0, WIDE, high));
            for ((x, y), (w, h, draw)) in places.iter().zip(&self.cells) {
                c.with_clip(Rect::new(*x, *y, *w, *h), |c| at(c, *x, *y, draw));
            }
            if images {
                Picture::end();
            }
            let recorded = start.elapsed();
            surface.finish(&mut buffer, false);
            if frame % 59 == 0 {
                println!("{file}: {width} x {height}, recorded in {recorded:?}, all in {:?}", start.elapsed());
            }
        }
        if let Err(e) = common::save_png(file, width, height, &buffer) {
            eprintln!("{file}: {e}");
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let name = args.first().map_or("out.png", |a| a).trim_end_matches(".png").to_string();
    let scale = args.get(1).and_then(|a| a.parse().ok()).unwrap_or(1.0);
    let images = args.len() > 2;
    for (part, sheet) in [("looks", looks()), ("poses", poses()), ("things", things()), ("texts", texts())] {
        sheet.save(&format!("{name}-{part}.png"), scale, images);
    }
}

fn looks() -> Sheet {
    let mut s = Sheet::default();
    for theme in FigureTheme::ALL {
        for i in 0..24 {
            let f = Figure::create(theme, &if i == 23 { "h\u{e9}\u{6f22}\u{1f600}".to_string() } else { format!("session-{i}") });
            let turn = if i % 4 == 3 { 2.6 } else { 0.0 };
            let status = if i < 12 { SessionStatus::Finished } else { SessionStatus::Working };
            s.cell(100.0, 140.0, move |c| at(c, 48.0, 130.0, |c| c.with_transform(Matrix::scale(0.75, 0.75), |c| f.draw(c, Camera::new(turn), status, 1.5))));
        }
    }
    s
}

fn poses() -> Sheet {
    let mut s = Sheet::default();
    for theme in FigureTheme::ALL {
        for k in 0..3 {
            for angle in ANGLES {
                let f = Figure::create(theme, &format!("pose{k}"));
                let status = ALL[[0, 1, 3][k]];
                f.has_mouse.set(k == 2);
                if k == 2 && angle > 1.0 {
                    f.reach.set(Some(p3(60.0, 60.0, 95.0)));
                }
                s.cell(160.0, 220.0, move |c| {
                    at(c, 80.0, 190.0, |c| {
                        f.draw_at_table(c, Camera::new(angle), status, 2.3 + angle);
                        f.draw_hands(c, Camera::new(angle), status, 2.3 + angle);
                    })
                });
            }
        }
        for status in ALL {
            let f = Figure::create(theme, "pose4");
            s.cell(160.0, 220.0, move |c| {
                at(c, 80.0, 190.0, |c| {
                    f.draw_at_table(c, Camera::new(0.0), status, 4.1);
                    f.draw_hands(c, Camera::new(0.0), status, 4.1);
                })
            });
        }
        for i in 0..4 {
            let f = Figure::create(theme, "pose4");
            let legs = if i == 3 { 0.5 } else { 1.0 };
            s.cell(160.0, 200.0, move |c| at(c, 80.0, 180.0, |c| f.draw_walking(c, Camera::new(i as f64 * 1.3), (10 + i * 13) as f64, 1.0, 2.0, legs, false)));
        }
        for i in 0..2 {
            let f = Figure::create(theme, &format!("pose{i}"));
            let n = i as f64;
            s.cell(160.0, 220.0, move |c| at(c, 80.0, 200.0, |c| ghost::draw(c, Camera::new(n * 0.8), &f, 1.1 + n)));
        }
        for i in 0..2 {
            let f = Figure::create(theme, &format!("pose{i}"));
            s.cell(160.0, 200.0, move |c| {
                Sprite::set_coarse(true);
                at(c, 80.0, 190.0, |c| f.draw(c, Camera::new(0.4 + i as f64 * 2.5), SessionStatus::Finished, 1.0));
                Sprite::set_coarse(false);
            });
        }
        let preview = FigurePreview::new(theme);
        s.cell(110.0, 100.0, move |c| preview.draw(c));
    }
    s
}

fn things() -> Sheet {
    let mut s = Sheet::default();
    for angle in ANGLES {
        let camera = Camera::new(angle);
        for status in ALL {
            let computer = Computer::new(Color::hex("#2F63E8"), 1.3);
            s.cell(90.0, 90.0, move |c| at(c, 45.0, 55.0, |c| computer.draw(c, camera, status, 0.9)));
        }
        for draw in [drinks::draw_mug, drinks::draw_can] {
            s.cell(80.0, 90.0, move |c| at(c, 35.0, 60.0, |c| draw(c, camera)));
        }
        let kit = DeskKit::new(Color::hex("#19A68A"), if angle > 1.0 { 0.76 } else { 1.0 });
        s.cell(90.0, 90.0, move |c| at(c, 45.0, 45.0, |c| kit.draw(c, camera)));
        s.cell(80.0, 90.0, move |c| {
            night::set_level(1.0);
            at(c, 40.0, 70.0, |c| night::draw_lamp(c, camera));
            night::set_level(0.0);
        });
    }
    let team = ["#C9F08A", "#2F63E8", "#F0603A", "#9A35D6"].map(Color::hex);
    for angle in ANGLES {
        let status = if angle == 0.8 { SessionStatus::NeedsYou } else { SessionStatus::Working };
        s.cell(260.0, 170.0, move |c| at(c, 130.0, 115.0, |c| shared_screen::draw_screen(c, Camera::new(angle), status, 7.7 + angle, &team)));
    }
    for i in 1..=4 {
        let level = i as f64 / 4.0;
        s.cell(160.0, 120.0, move |c| at(c, 80.0, 60.0, |c| dust::draw(c, level, 70.0, 40.0)));
        s.cell(120.0, 120.0, move |c| at(c, 10.0, 10.0, |c| dust::draw_web(c, level, 90.0)));
        s.cell(100.0, 120.0, move |c| at(c, 50.0, 60.0, |c| dust::draw(c, level, 36.0, 11.0)));
    }
    for i in 0..6 {
        s.cell(265.0, 265.0, move |c| alert_bubble::draw(c, Point::new(138.0, 232.0), i as f64 * 0.17));
    }
    for level in [0.2, 0.6, 1.0] {
        let robot = Figure::create(FigureTheme::Robots, "night");
        let computer = Computer::new(robot.color(), 1.3);
        s.cell(530.0, 400.0, move |c| {
            night::set_level(level);
            at(c, 150.0, 260.0, |c| robot.draw(c, Camera::new(0.0), SessionStatus::Working, 1.0));
            for (x, angle) in [(130.0, 0.0), (330.0, 3.1)] {
                at(c, x, 320.0, |c| computer.draw(c, Camera::new(angle), SessionStatus::Working, 1.0));
            }
            at(c, 250.0, 330.0, |c| night::draw_lamp(c, Camera::new(0.0)));
            c.fill_rect(night::veil(0.0), Rect::new(20.0, 20.0, 490.0, 360.0));
            night::draw_light(c, Point::new(250.0, 300.0));
            c.fill_rect(night::floor(), Rect::new(0.0, 0.0, 20.0, 400.0));
            c.fill_rect(night::title(), Rect::new(30.0, 0.0, 20.0, 20.0));
            c.fill_rect(night::subtitle(), Rect::new(60.0, 0.0, 20.0, 20.0));
            night::set_level(0.0);
        });
    }
    s
}

fn texts() -> Sheet {
    let mut s = Sheet::default();
    let now: Time = 20000 * DAY;
    for i in 0..10 {
        let agents = (0..if i == 7 { 11 } else { 0 }).map(|n| SubAgent { id: format!("a{n}"), name: String::new(), at: now, done: false }).collect();
        let session = Session {
            session_id: "x".into(),
            folder: ["/home/me/web-shop", "C:\\work\\a-very-long-project-name-here", "", "/x/Größe"][i % 4].into(),
            status: *ALL.get(i).unwrap_or(&SessionStatus::Working),
            last_seen: now,
            first_seen: now,
            last_sent_at: now,
            ended_at: (i == 5).then_some(now - 30 * SECOND),
            agents,
            ..Default::default()
        };
        let stay = if i == 5 { 5 } else { 1 } * MINUTE;
        s.cell(150.0, 70.0, move |c| label::draw(c, Point::new(75.0, 32.0), &session, now, 1.7, i == 8, i == 9, Some(stay)));
    }
    for (action, asking) in [("", false), ("", true), ("grep", false), ("git push", true), ("cargo test --workspace --all", false)] {
        s.cell(200.0, 80.0, move |c| bubble::draw(c, Point::new(100.0, 60.0), action, asking, 0.8));
    }
    for mission in ["Fix login", "Dark mode", "Größe ändern"] {
        let room = Rect::new(0.0, 0.0, 200.0, 80.0);
        s.cell(200.0, 80.0, move |c| bubble::draw_mission(c, Matrix::IDENTITY, Point::new(100.0, 60.0), mission, room, &[]));
    }
    s
}
