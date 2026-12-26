//! How long a picture of a room with 60 figures takes: `bench [threads] [part of a size and name]`.
use classroom_gfx::*;
use std::f64::consts::TAU;
use std::time::Instant;

/// As many shapes as a figure with its chair, computer and part of the table.
fn figure(seed: usize, angle: f64) -> Vec<Picture> {
    let part = |n: usize, size: f64| {
        let picture = Picture::new();
        for i in 0..n {
            let (a, k) = ((i * 7 + seed) as f64 + angle, 1.0 - i as f64 / n as f64 * 0.7);
            let (x, y) = (a.cos() * size * (1.0 - k), a.sin() * size * (1.0 - k));
            let sides = if i % 5 == 0 { 24 } else { 4 };
            let points: Vec<Point> = (0..sides)
                .map(|s| {
                    let t = angle + s as f64 * TAU / sides as f64;
                    Point::new(x + t.cos() * size * k * 0.6, y + t.sin() * size * k * 0.6)
                })
                .collect();
            picture.add_polygon(&points, Color::rgb((60 + i * 37 % 190) as u8, (90 + seed * 13 % 160) as u8, (i * 11 % 255) as u8));
        }
        picture
    };
    vec![part(60, 40.0), part(70, 45.0), part(50, 32.0)]
}

struct Room {
    figures: Vec<Vec<Picture>>,
    round: Brush,
}

impl Room {
    fn new(angle: f64) -> Room {
        let round = Brush::linear(&[(0.0, Color::hex("#FF8080")), (0.5, Color::hex("#FFC0C0")), (1.0, Color::hex("#801010"))], Point::new(0.0, 0.0), Point::new(1.0, 0.0));
        Room { figures: (0..60).map(|i| figure(i, angle)).collect(), round }
    }
    fn draw(&self, c: &mut Canvas, w: f64, h: f64, time: f64, view: Matrix, still: bool) {
        c.fill_rect(Color::hex("#FFD9E1"), Rect::new(0.0, 0.0, w, h));
        let fit = (w / 1600.0).min(h / 950.0);
        let view = Matrix::scale(fit, fit) * view;
        Picture::begin(view.m11, still);
        let place = |i: usize| Point::new(80.0 + (i % 10) as f64 * 160.0, 100.0 + (i / 10) as f64 * 150.0);
        c.with_transform(view, |c| {
            for row in 0..6 {
                c.rect(Color::hex("#F4B6C6"), None, Rect::new(10.0, 60.0 + row as f64 * 150.0, 1580.0, 90.0), 30.0, 30.0);
            }
            for (i, figure) in self.figures.iter().enumerate() {
                let (p, t) = (place(i), time * 2.0 + i as f64);
                let moves = i % 3 != 0;
                c.with_transform(Matrix::translate(p.x, p.y), |c| {
                    figure[0].draw(c);
                    let bob = if moves { (t.sin() * 2.0 * view.m11).round() / view.m11 } else { 0.0 };
                    c.with_transform(Matrix::translate(0.0, bob), |c| {
                        figure[1].draw(c);
                        c.ellipse(&self.round, None, Point::new(0.0, -10.0), 18.0, 20.0);
                        c.ellipse(Color::WHITE, None, Point::new(-6.0, -12.0), 4.0, 5.0);
                        c.ellipse(Color::WHITE, None, Point::new(6.0, -12.0), 4.0, 5.0);
                        let arm = if moves { t.sin() * 5.0 } else { 0.0 };
                        c.line(Pen::hex("#803050", 6.0).round(), Point::new(-20.0, 5.0), Point::new(-30.0, 15.0 + arm));
                        c.line(Pen::hex("#803050", 6.0).round(), Point::new(20.0, 5.0), Point::new(30.0, 15.0 - arm));
                    });
                    figure[2].draw(c);
                });
            }
            for i in 0..60 {
                let p = place(i) + Point::new(-64.0, 45.0);
                c.rect(Color::hex("#22A0205F"), None, Rect::new(p.x, p.y + 3.0, 128.0, 50.0), 14.0, 14.0);
                c.rect(Color::WHITE, None, Rect::new(p.x, p.y, 128.0, 50.0), 14.0, 14.0);
                c.text(&Text::new(&format!("project-{i}"), 15.5, Color::hex("#3A0F2B"), Weight::SemiBold, 108.0), p + Point::new(11.0, 5.0));
                c.text(&Text::new("Working", 13.5, Color::hex("#2457D6"), Weight::SemiBold, 88.0), p + Point::new(30.0, 26.5));
                if i % 2 == 0 {
                    c.rect(Color::WHITE, Some(Pen::hex("#D9709F", 2.0)), Rect::new(p.x, p.y - 130.0, 120.0, 28.0), 10.0, 10.0);
                    c.text(&Text::mono("cargo test", 14.5, Color::hex("#3A0F2B"), Weight::Bold, 200.0), p + Point::new(10.0, -125.0));
                }
            }
        });
        Picture::end();
    }
}

/// With one thread, the time of the processor: other programs do not count.
#[cfg(target_os = "linux")]
fn cpu() -> f64 {
    #[link(name = "c")]
    extern "C" {
        fn clock_gettime(clock: i32, time: *mut [i64; 2]) -> i32;
    }
    let mut t = [0i64; 2];
    // SAFETY: two numbers of 64 bits, as on every 64-bit Linux.
    unsafe { clock_gettime(3, &mut t) };
    t[0] as f64 * 1000.0 + t[1] as f64 / 1e6
}
#[cfg(not(target_os = "linux"))]
fn cpu() -> f64 {
    0.0
}

fn main() {
    let threads: Option<usize> = std::env::args().nth(1).and_then(|a| a.parse().ok());
    let only = std::env::args().nth(2).unwrap_or_default();
    let begin = Instant::now();
    let now = || if threads == Some(1) && cpu() > 0.0 { cpu() } else { begin.elapsed().as_secs_f64() * 1000.0 };
    println!("milliseconds per picture: to record it, all together, and how much of the window was painted");
    for (w, h) in [(1280u32, 800u32), (1920, 1080), (3840, 2160)] {
        let mut surface = Surface::new();
        if let Some(n) = threads {
            surface.set_threads(n);
        }
        let mut buffer = vec![0u32; (w * h) as usize];
        let room = Room::new(0.0);
        let frames = 60;
        for (name, kind) in [("nothing moves", 0), ("20 stand, 40 move", 1), ("dragging", 2), ("zooming", 3), ("turning", 4)] {
            if !format!("{w} {name}").contains(&only) {
                continue;
            }
            let turned: Vec<Room> = if kind == 4 { (0..8).map(|i| Room::new(0.1 + i as f64 * 0.01)).collect() } else { vec![] };
            let (mut total, mut recorded, mut area, mut worst) = (0.0, 0.0, 0u64, 0.0f64);
            for frame in 0..frames + 20 {
                let f = frame as f64;
                let time = if kind == 0 { 0.0 } else { f * 0.05 };
                let zoom = 1.0 + f * 0.004;
                let view = match kind {
                    2 => Matrix::translate(f * 3.0, f * 2.0),
                    3 => Matrix::scale(zoom, zoom),
                    _ => Matrix::IDENTITY,
                };
                let start = now();
                let c = surface.begin(w, h, 1.0);
                if kind == 4 { &turned[frame % 8] } else { &room }.draw(c, w as f64, h as f64, time, view, kind < 3);
                let half = now() - start;
                let changed = surface.finish(&mut buffer, true);
                let took = now() - start;
                // At first, images are made.
                if frame >= 20 {
                    (total, recorded, worst) = (total + took, recorded + half, worst.max(took));
                    area += changed.iter().map(|r| r.w as u64 * r.h as u64).sum::<u64>();
                }
            }
            let n = frames as f64;
            println!("{w}x{h} {name:18} {:6.2} {:6.2} (worst {worst:.1}) {:4.0} %", recorded / n, total / n, area as f64 / n / (w * h) as f64 * 100.0);
        }
        Picture::forget_all();
    }
    if let Ok(status) = std::fs::read_to_string("/proc/self/status") {
        println!("{}", status.lines().filter(|l| l.starts_with("VmHWM") || l.starts_with("VmRSS")).collect::<Vec<_>>().join(", "));
    }
}
