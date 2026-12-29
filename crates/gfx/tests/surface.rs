use classroom_gfx::*;

/// Numbers that only look random.
struct Dice(u64);
impl Dice {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_mul(0x5851_F42D_4C95_7F2D).wrapping_add(0x1405_7B7E_F767_814F);
        self.0 >> 33 ^ self.0 >> 20
    }
    fn to(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    fn between(&mut self, a: f64, b: f64) -> f64 {
        a + (self.next() % 100_000) as f64 / 100_000.0 * (b - a)
    }
    fn point(&mut self) -> Point {
        Point::new(self.between(-60.0, 460.0), self.between(-60.0, 360.0))
    }
    fn color(&mut self) -> Color {
        let alpha = [255, 255, 255, 128, 30, 0][self.to(6)];
        Color::argb(alpha, self.next() as u8, self.next() as u8, self.next() as u8)
    }
}

#[derive(Clone)]
struct Thing {
    kind: usize,
    a: Point,
    b: Point,
    color: Color,
    size: f64,
}
struct World {
    pictures: Vec<Picture>,
    brushes: Vec<Brush>,
    curve: Geometry,
}
impl World {
    fn new(dice: &mut Dice) -> World {
        let p = Point::new;
        let stops = [(0.0, Color::hex("#A0FFDFA0")), (0.45, Color::hex("#50FFCF9A")), (1.0, Color::hex("#00FFC59A"))];
        let picture = |dice: &mut Dice| {
            let picture = Picture::new();
            for _ in 0..8 {
                let at = p(dice.between(-30.0, 30.0), dice.between(-30.0, 30.0));
                picture.add_polygon(&[at, at + p(30.0, 4.0), at + p(17.0, 28.0)], dice.color());
                picture.add_ellipse(Rect::new(at.x, at.y, 20.0, 14.0), dice.color());
                picture.add_line(at, p(0.0, 0.0), Pen::new(dice.color(), 2.5).round());
            }
            picture
        };
        World {
            pictures: (0..4).map(|_| picture(dice)).collect(),
            brushes: vec![Brush::linear(&stops, p(0.0, 0.0), p(0.3, 1.0)), Brush::radial(&stops)],
            curve: PathBuilder::new().begin(p(0.0, 0.0), true).cubic_to(p(60.0, -50.0), p(60.0, 90.0), p(0.0, 60.0)).arc_to(p(-20.0, 5.0), 30.0, 40.0, 20.0, true, true).end(true).build(),
        }
    }
    fn draw(&self, c: &mut Canvas, things: &[Thing]) {
        c.fill_rect(Color::hex("#FFD9E1"), c.visible());
        for (n, t) in things.iter().enumerate() {
            let area = Rect::from_points(t.a, t.b);
            let pen = (n % 3 == 0).then_some(Pen { color: t.color, width: t.size / 5.0, round_cap: n % 2 == 0, round_join: n % 4 == 0 });
            match t.kind {
                0 => c.fill_rect(t.color, area),
                1 => c.rect(t.color, pen, area, t.size, t.size),
                2 => c.ellipse(&self.brushes[n % 2], pen, t.a, t.size * 2.0, t.size),
                3 => c.line(Pen::new(t.color, t.size / 4.0), t.a, t.b),
                4 => c.with_transform(Matrix::rotate(t.size) * Matrix::translate(t.a.x, t.a.y), |c| c.geometry(&self.brushes[n % 2], pen, &self.curve)),
                5 => c.text(&Text::new("Working on it", t.size, t.color, Weight::SemiBold, 100.0), t.a),
                6 => c.with_transform(Matrix::rotate(t.size / 20.0) * Matrix::translate(t.a.x, t.a.y), |c| c.text(&Text::mono("cd x", t.size, t.color, Weight::Bold, 100.0), t.b * 0.1)),
                7 => c.shadow(area, t.size, t.size, 5.0, t.color),
                8 => c.with_opacity(t.size / 40.0, |c| c.with_clip(area, |c| c.with_transform(Matrix::translate(t.a.x, t.a.y), |c| self.pictures[n % 4].draw(c)))),
                _ => c.with_transform(Matrix::translate(t.a.x, t.a.y), |c| self.pictures[n % 4].draw(c)),
            }
        }
    }
}
fn thing(dice: &mut Dice) -> Thing {
    Thing { kind: dice.to(11), a: dice.point(), b: dice.point(), color: dice.color(), size: dice.between(0.0, 40.0) }
}

/// Painting only what changed gives exactly the same as painting everything, with any number of threads.
#[test]
fn changes_give_the_whole_picture() {
    let mut dice = Dice(7);
    let world = World::new(&mut dice);
    for round in 0..12 {
        let (w, h) = (300 + dice.to(200), 200 + dice.to(200));
        let scale = [1.0, 1.25, 1.5, 1.75][round % 4];
        let (mut kept, mut fresh) = (Surface::new(), Surface::new());
        kept.set_threads(1 + round % 4);
        let mut things: Vec<Thing> = (0..25).map(|_| thing(&mut dice)).collect();
        let mut buffer = vec![0x123456; w * h];
        for frame in 0..25 {
            for _ in 0..dice.to(3) {
                let at = dice.to(things.len());
                match dice.to(3) {
                    0 => things[at] = thing(&mut dice),
                    1 => things[at].a.x += dice.between(-2.0, 2.0),
                    _ => things.swap(at, 0),
                }
            }
            let before = buffer.clone();
            // Images are made while drawing, so first until there are no new ones: both have to draw the same.
            let mut warm = Surface::new();
            for _ in 0..if frame % 9 > 1 { 12 } else { 0 } {
                Picture::begin(scale, true);
                world.draw(warm.begin(w as u32, h as u32, scale), &things);
                Picture::end();
            }
            Picture::begin(scale, frame % 9 > 1);
            world.draw(kept.begin(w as u32, h as u32, scale), &things);
            world.draw(fresh.begin(w as u32, h as u32, scale), &things);
            Picture::end();
            let changed = kept.finish(&mut buffer, true);
            let mut whole = vec![0xABCDEF; w * h];
            fresh.finish(&mut whole, false);
            assert!(buffer == whole, "round {round}, frame {frame}, by {}", difference(&buffer, &whole));
            // And it says where something changed.
            let mut told = vec![false; w * h];
            for r in changed {
                assert!(r.x + r.w <= w as u32 && r.y + r.h <= h as u32 && r.w > 0 && r.h > 0);
                (r.y..r.y + r.h).for_each(|y| told[y as usize * w + r.x as usize..][..r.w as usize].fill(true));
            }
            assert!((0..w * h).all(|i| told[i] || before[i] == buffer[i]), "round {round}, frame {frame}");
        }
    }
}

/// Somebody moves in front of what stands still, for a long time. Now and then something below changes, or somebody rests for a while.
#[test]
fn what_stays_below_is_not_mixed_up() {
    let mut dice = Dice(11);
    let world = World::new(&mut dice);
    for (w, h, frames) in [(330, 250, 260), (1500, 1100, 12)] {
        let (mut kept, mut fresh) = (Surface::new(), Surface::new());
        let mut things: Vec<Thing> = (0..30).map(|_| thing(&mut dice)).collect();
        let mut buffer = vec![0x123456; w * h];
        for frame in 0..frames {
            // The last ones are above all others.
            for (moving, one) in things.iter_mut().enumerate().skip(27) {
                if frame / 40 % 3 != moving % 3 {
                    one.a = Point::new(150.0 + (frame as f64 / 9.0 + moving as f64).sin() * 120.0, 120.0 + frame as f64 % 50.0);
                }
            }
            if frame % 23 == 22 {
                let at = dice.to(27);
                things[at] = thing(&mut dice);
            }
            world.draw(kept.begin(w as u32, h as u32, 1.25), &things);
            world.draw(fresh.begin(w as u32, h as u32, 1.25), &things);
            kept.finish(&mut buffer, true);
            let mut whole = vec![0xABCDEF; w * h];
            fresh.finish(&mut whole, false);
            assert!(buffer == whole, "frame {frame}, by {}", difference(&buffer, &whole));
        }
    }
}

fn paint(w: u32, h: u32, scale: f64, draw: impl Fn(&mut Canvas)) -> Vec<u32> {
    let mut surface = Surface::new();
    let mut buffer = vec![0; (w * h) as usize];
    draw(surface.begin(w, h, scale));
    surface.finish(&mut buffer, false);
    buffer
}
fn difference(a: &[u32], b: &[u32]) -> i32 {
    let parts = |p: &u32| [0, 8, 16].map(|s| (p >> s & 255) as i32);
    a.iter().zip(b).flat_map(|(a, b)| (0..3).map(move |i| (parts(a)[i] - parts(b)[i]).abs())).max().unwrap_or(0)
}

#[test]
fn an_image_looks_like_its_shapes() {
    let mut dice = Dice(3);
    let world = World::new(&mut dice);
    for scale in [0.4, 1.0, 1.5, 3.0] {
        let draw = |c: &mut Canvas| {
            c.fill_rect(Color::hex("#FFD9E1"), c.visible());
            for (i, picture) in world.pictures.iter().enumerate() {
                let at = Point::new((70.0 + i as f64 * 60.0) / scale, 90.0 / scale);
                c.with_transform(Matrix::translate(at.x, at.y), |c| picture.draw(c));
            }
        };
        let direct = paint(320, 180, scale, draw);
        let mut painted = Vec::new();
        for _ in 0..12 {
            // It takes two times at the same size, and there is only so much time for it.
            Picture::begin(scale, true);
            painted = paint(320, 180, scale, draw);
            Picture::end();
        }
        let d = difference(&direct, &painted);
        assert!(d <= 6, "{d} at {scale}");
    }
}

#[test]
fn hidden_things_change_nothing() {
    let mut surface = Surface::new();
    let mut buffer = vec![0; 640 * 480];
    let mut frame = |x: f64, opacity: f64, card: Color| {
        let c = surface.begin(640, 480, 1.0);
        c.fill_rect(Color::WHITE, Rect::new(0.0, 0.0, 640.0, 480.0));
        c.ellipse(Color::BLACK, None, Point::new(200.0 + x, 200.0), 20.0, 20.0);
        c.rect(card, None, Rect::new(60.0, 60.0, 400.0, 300.0), 18.0, 18.0);
        c.with_opacity(opacity, |c| c.fill_rect(Color::rgb(x as u8, 0, 0), Rect::new(500.0, 0.0, 100.0, 100.0)));
        c.fill_rect(Color::BLACK, Rect::new(700.0 + x, 0.0, 50.0, 50.0));
        surface.finish(&mut buffer, true).len()
    };
    assert_eq!(frame(0.0, 0.0, Color::WHITE), 1);
    assert_eq!(frame(5.0, 0.0, Color::WHITE), 0);
    assert_eq!(frame(9.0, f64::NAN, Color::WHITE), 0);
    assert!(frame(9.0, 0.5, Color::WHITE) > 0);
    // What hides nothing must not hide anything.
    assert!(frame(9.0, 0.5, Color::hex("#80FFFFFF")) > 0);
    assert!(frame(19.0, 0.5, Color::hex("#80FFFFFF")) > 0);
}

/// Everything has to come through unharmed, whatever the numbers are.
#[test]
fn impossible_numbers() {
    let mut dice = Dice(99);
    let world = World::new(&mut dice);
    let odd = [f64::NAN, f64::INFINITY, -f64::INFINITY, 0.0, -0.0, 1e-300, 1e300, -1e300, 1e10, -1e10, 5e6, -5e6, 0.5, 100.0, -3.0, 64.0];
    let mut surface = Surface::new();
    let mut buffer = vec![0; 300 * 200];
    let curious = PathBuilder::new().line_to(Point::new(1.0, f64::NAN)).quad_to(Point::new(1e300, 0.0), Point::default()).end(true).arc_to(Point::new(5.0, 5.0), 0.0, 3.0, f64::NAN, true, false).build();
    for round in 0..3000 {
        let scale = if round % 10 == 0 { odd[dice.to(16)] } else { 1.0 };
        let c = surface.begin(300, 200, scale);
        let mut n = || odd[dice.to(16)];
        let (p, q, r) = (Point::new(n(), n()), Point::new(n(), n()), Point::new(n(), n()));
        let m = if round % 3 == 0 { Matrix::new(n(), n(), n(), n(), n(), n()) } else { Matrix::translate(n(), n()) };
        let area = Rect::new(n(), n(), n(), n());
        let pen = Pen { color: Color::BLACK, width: n(), round_cap: round % 2 == 0, round_join: round % 4 == 0 };
        let (rx, ry) = (n(), n());
        Picture::begin(1.0, true);
        c.with_transform(m, |c| {
            for clip in [c.visible(), area] {
                c.with_clip(clip, |c| {
                    c.fill_rect(&world.brushes[0], area);
                    c.rect(&world.brushes[1], Some(pen), area, rx, ry);
                    c.ellipse(Color::WHITE, Some(pen), p, rx, ry);
                    c.line(pen, p, q);
                    c.polygon(Color::hex("#80112233"), Some(pen), &[p, q, r]);
                    c.shadow(area, rx, ry, q.x, Color::BLACK);
                    c.geometry(Color::BLACK, Some(pen), &curious);
                    c.geometry(Color::BLACK, None, &world.curve);
                    c.text(&Text::new("abc", rx, Color::BLACK, Weight::Bold, ry), p);
                    world.pictures[round % 4].draw(c);
                });
            }
        });
        Picture::end();
        surface.finish(&mut buffer, round % 7 > 0);
    }
    // A buffer that is too small, and no window at all
    surface.begin(300, 200, 1.0);
    assert!(surface.finish(&mut buffer[..10], true).is_empty());
    surface.begin(0, 200, 1.0);
    assert!(surface.finish(&mut buffer, true).is_empty());
    Picture::forget_all();
}

/// The sum of all shares is the area, also across the borders of tiles.
#[test]
fn covers_exactly_the_area() {
    let area = |draw: &dyn Fn(&mut Canvas)| paint(400, 300, 1.0, draw).iter().map(|p| (p & 255) as f64 / 255.0).sum::<f64>();
    let near = |a: f64, b: f64| assert!((a - b).abs() < b * 0.004 + 0.5, "{a} instead of {b}");
    let (p, white) = (Point::new, Color::WHITE);
    near(area(&|c| c.ellipse(white, None, p(191.3, 128.0), 90.0, 70.0)), std::f64::consts::PI * 6300.0);
    near(area(&|c| c.polygon(white, None, &[p(10.2, 5.0), p(390.7, 100.0), p(64.0, 290.0)])), 0.5 * (380.5f64 * 285.0 - 53.8 * 95.0));
    near(area(&|c| c.fill_rect(white, Rect::new(10.25, 63.5, 200.5, 0.5))), 100.25);
    near(area(&|c| c.line(Pen::new(white, 3.0), p(20.0, 20.0), p(320.0, 245.0))), 375.0 * 3.0);
    near(area(&|c| c.line(Pen::new(white, 20.0).round(), p(50.0, 100.0), p(250.0, 100.0))), 4000.0 + std::f64::consts::PI * 100.0);
    near(area(&|c| c.rect(Brush::None, Some(Pen::new(white, 2.0)), Rect::new(50.0, 50.0, 200.0, 100.0), 0.0, 0.0)), 1200.0);
    near(area(&|c| c.rect(Brush::None, Some(Pen::new(white, 10.0)), Rect::new(50.0, 50.0, 200.0, 100.0), 20.0, 20.0)), 10.0 * (600.0 - 160.0 + 40.0 * std::f64::consts::PI));
}

#[test]
fn shapes_know_their_place() {
    let p = Point::new;
    let ring = Picture::new();
    ring.add_ellipse(Rect::new(10.0, 10.0, 40.0, 20.0), Color::BLACK);
    let b = ring.bounds();
    assert!((b.x - 10.0).abs() < 0.01 && (b.w - 40.0).abs() < 0.02 && (b.h - 20.0).abs() < 0.02, "{b:?}");
    let arc = PathBuilder::new().begin(p(0.0, 0.0), false).arc_to(p(20.0, 0.0), 10.0, 10.0, 0.0, false, true).end(false).build().bounds();
    assert!((arc.y + 10.0).abs() < 0.05 && arc.h < 10.05, "{arc:?}"); // Clockwise from left to right goes over the top
    let m = Matrix::rotate(0.3) * Matrix::scale(2.0, 3.0) * Matrix::translate(5.0, 6.0);
    assert!(m.invert().unwrap().apply(m.apply(p(3.0, 4.0))).distance(p(3.0, 4.0)) < 1e-9);
    assert!(Matrix::scale(0.0, 1.0).invert().is_none());
    assert_eq!(Color::hex("#12345678"), Color::argb(0x12, 0x34, 0x56, 0x78));
    assert_eq!(Color::hex("#12é45"), Color::BLACK);
}
