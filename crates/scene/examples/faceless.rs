//! Draws a sheet with those who have no face and no limbs, in what they do, from the front and from behind:
//! `cargo run --example faceless -- out.png [scale] [theme=Cubes] [night]`. Without a theme: some sessions of all three.

mod common;

use classroom_core::SessionStatus::{self, *};
use classroom_gfx::{Canvas, Color, Matrix, Point, Rect, Surface, Text, Weight};
use classroom_scene::computer::Computer;
use classroom_scene::figure::{Figure, FigureTheme};
use classroom_scene::figure_preview::FigurePreview;
use classroom_scene::iso::{p3, Camera};
use classroom_scene::{ghost, night};

const WIDE: f64 = 1500.0;
const CELL: (f64, f64) = (150.0, 175.0);

/// With its computer, as at a table.
fn at_table(c: &mut Canvas, f: &Figure, camera: Camera, status: SessionStatus, time: f64, has_kit: bool) {
    let computer = |c: &mut Canvas| {
        let aside = (-camera.facing(p3(0.0, 1.0, 0.0)) / 0.6).clamp(0.0, 1.0);
        let at = camera.project(p3(16.0 * aside, 68.0 + 22.0 * aside, 82.0));
        if !has_kit {
            c.with_transform(Matrix::translate(at.x, at.y), |c| Computer::new(f.color(), 0.3).draw(c, camera, status, false, time));
        }
    };
    if camera.facing(p3(0.0, 1.0, 0.0)) > 0.0 {
        f.draw_at_table(c, camera, status, time);
        f.draw_hands(c, camera, status, time);
        computer(c);
    } else {
        computer(c);
        f.draw_hands(c, camera, status, time);
        f.draw_at_table(c, camera, status, time);
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let scale = args.get(1).and_then(|a| a.parse().ok()).unwrap_or(1.0);
    let theme = args.iter().find_map(|a| a.strip_prefix("theme=")).and_then(FigureTheme::parse);
    let dark = args.iter().any(|a| a == "night");
    type Cell = (String, Box<dyn Fn(&mut Canvas)>);
    let mut cells: Vec<Cell> = Vec::new();
    let mut add = |words: String, draw: Box<dyn Fn(&mut Canvas)>| cells.push((words, draw));
    if let Some(theme) = theme {
        for (words, turn) in [("front", 0.0), ("behind", 3.1)] {
            let camera = Camera::new(turn);
            for status in [Working, NeedsYou, Finished, Idle, Failed] {
                let f = Figure::create(theme, "a");
                add(format!("{status:?}, {words}"), Box::new(move |c| at_table(c, &f, camera, status, 2.0, false)));
            }
            let f = Figure::create(theme, "a");
            add(format!("gone, {words}"), Box::new(move |c| ghost::draw(c, camera, &f, 1.0)));
            for (what, tests) in [("tests", true), ("plans", false)] {
                let f = Figure::create(theme, "a");
                for time in [6.0, 8.0, 9.0, 13.0] {
                    if tests { f.dress(true, camera, time, 0) } else { f.plan(true, camera, time, 0) }
                }
                add(format!("{what}, {words}"), Box::new(move |c| at_table(c, &f, camera, Working, 13.0, true)));
            }
            let f = Figure::create(theme, "a");
            add(format!("glides, {words}"), Box::new(move |c| f.draw_walking(c, camera, 30.0, 1.0, 1.0, 1.0, false)));
            let f = Figure::create(theme, "a");
            f.reach.set(Some(p3(14.0, 62.0, 112.0)));
            add(format!("writes, {words}"), Box::new(move |c| f.draw_walking(c, camera, 30.0, 1.0, 1.0, 1.0, false)));
        }
        for turn in [0.8, 1.6, 2.4, -0.8, -1.6] {
            let f = Figure::create(theme, "a");
            add(format!("turned {turn}"), Box::new(move |c| at_table(c, &f, Camera::new(turn), Working, 2.0, false)));
        }
        for turn in [0.0, 3.1] {
            let f = Figure::create(theme, "a");
            add("rests".into(), Box::new(move |c| f.draw_resting(c, Camera::new(turn), 1.0)));
        }
        let picture = FigurePreview::new(theme);
        add("preview".into(), Box::new(move |c| c.with_transform(Matrix::translate(-55.0, -120.0), |c| picture.draw(c))));
        let picture = FigurePreview::new(theme);
        add("face".into(), Box::new(move |c| c.with_transform(Matrix::translate(-22.0, -100.0), |c| picture.draw_face(c))));
    } else {
        for theme in [FigureTheme::Cubes, FigureTheme::Orbs, FigureTheme::Slabs] {
            for (words, turn) in [("front", 0.0), ("behind", 3.1)] {
                for i in 0..10 {
                    let f = Figure::create(theme, &format!("session-{i}"));
                    let (status, name) = ([Working, NeedsYou, Finished, Idle, Failed][i % 5], theme.name());
                    add(format!("{name}, {status:?}, {words}"), Box::new(move |c| at_table(c, &f, Camera::new(turn), status, 2.0 + i as f64, false)));
                }
            }
        }
    }
    let high = (cells.len() as f64 / 10.0).ceil() * CELL.1;
    let (width, height) = ((WIDE * scale) as u32, (high * scale) as u32);
    let mut pixels = vec![0u32; (width * height) as usize];
    let mut surface = Surface::new();
    let c = surface.begin(width, height, scale);
    c.fill_rect(Color::hex("#D9ECFB"), Rect::new(0.0, 0.0, WIDE, high));
    for (i, (words, draw)) in cells.iter().enumerate() {
        let corner = Point::new((i % 10) as f64 * CELL.0, (i / 10) as f64 * CELL.1);
        c.text(&Text::new(words, 11.0, Color::hex("#3A0F2B"), Weight::Medium, CELL.0), corner + Point::new(4.0, 2.0));
        c.with_transform(Matrix::translate(corner.x + 70.0, corner.y + 165.0), draw);
    }
    if dark {
        night::set_level(1.0);
        c.fill_rect(night::veil(0.0), Rect::new(0.0, 0.0, WIDE, high));
    }
    surface.finish(&mut pixels, false);
    if let Err(e) = common::save_png(args.first().map_or("out.png", |a| a), width, height, &pixels) {
        eprintln!("{e}");
    }
}
