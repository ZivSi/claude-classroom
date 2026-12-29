//! Draws two steps of the usual walk and, below it, of the one in serious mode, for each theme:
//! `cargo run --example walk -- out.png [scale] [turn] [theme]`

mod common;

use classroom_gfx::{Color, Matrix, Rect, Surface};
use classroom_scene::figure::{Figure, FigureTheme};
use classroom_scene::iso::Camera;
use classroom_scene::serious;

fn main() -> std::io::Result<()> {
    const FRAMES: usize = 8;
    let args: Vec<String> = std::env::args().skip(1).collect();
    let number = |i: usize, usual: f64| args.get(i).and_then(|a| a.parse().ok()).unwrap_or(usual);
    let (scale, turn) = (number(1, 1.0), number(2, 0.6));
    let themes: Vec<FigureTheme> = args.get(3).and_then(|t| FigureTheme::parse(t)).map_or(FigureTheme::ALL.to_vec(), |t| vec![t]);
    let (wide, high) = (FRAMES as f64 * 110.0, themes.len() as f64 * 340.0);
    let (width, height) = ((wide * scale) as u32, (high * scale) as u32);
    let mut surface = Surface::new();
    let c = surface.begin(width, height, scale);
    c.fill_rect(Color::hex("#F4F6FA"), Rect::new(0.0, 0.0, wide, high));
    for (row, theme) in themes.iter().enumerate() {
        let figure = Figure::create(*theme, "session-1");
        for (line, (level, length)) in [(0.0, 46.0), (1.0, 56.0)].into_iter().enumerate() {
            serious::set_level(level);
            for i in 0..FRAMES {
                let at = Matrix::translate(55.0 + i as f64 * 110.0, 150.0 + line as f64 * 170.0 + row as f64 * 340.0);
                c.with_transform(at, |c| {
                    c.ellipse(Color::hex("#30807090"), None, classroom_gfx::Point::default(), 34.0, 15.0);
                    figure.draw_walking(c, Camera::new(turn), i as f64 / FRAMES as f64 * length, 1.0, 1.0, 1.0, false);
                });
            }
        }
    }
    serious::set_level(0.0);
    let mut pixels = vec![0; (width * height) as usize];
    surface.finish(&mut pixels, true);
    common::save_png(args.first().map_or("walk.png", |a| a), width, height, &pixels)
}
