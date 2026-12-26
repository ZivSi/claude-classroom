//! Draws text in many languages, to look at: `languages out.ppm`. Also prints how wide it is.
use classroom_gfx::*;
use std::io::Write;

fn main() {
    let texts = ["Working · 12:30 → done", "שלום עולם 123 abc", "مرحبا بالعالم", "abc שלום def", "日本語のテキスト 中文 한국어", "ok 👍 🎉 done", "ไทย हिन्दी", "Привет Ελλάδα"];
    let (w, h) = (640u32, 520u32);
    let mut surface = Surface::new();
    let mut buffer = vec![0u32; (w * h) as usize];
    let c = surface.begin(w, h, 1.0);
    c.fill_rect(Color::WHITE, c.visible());
    for (i, text) in texts.iter().enumerate() {
        let y = 10.0 + i as f64 * 44.0;
        for (x, text) in [(10.0, Text::new(text, 20.0, Color::BLACK, Weight::Regular, 300.0)), (330.0, Text::mono(text, 16.0, Color::BLACK, Weight::Bold, 300.0))] {
            println!("{:?} {:.2} x {:.2}", text.text(), text.width(), text.height());
            for r in text.selection(0..4) {
                c.fill_rect(Color::hex("#FFD080"), Rect::new(r.x + x, r.y + y, r.w, r.h));
            }
            c.text(&text, Point::new(x, y));
        }
    }
    c.text(&Text::wrapped_mono("fn main() { println!(\"hello\"); }\n// שלום עולם and more text that wraps", 14.0, Color::BLACK, Weight::Regular, 300.0), Point::new(10.0, 380.0));
    c.text(&Text::new("Big שלום 日本", 56.0, Color::rgb(180, 40, 90), Weight::Bold, 600.0), Point::new(10.0, 440.0));
    surface.finish(&mut buffer, false);
    if let Some(path) = std::env::args().nth(1) {
        let mut out = format!("P6 {w} {h} 255\n").into_bytes();
        out.extend(buffer.iter().flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8]));
        std::fs::File::create(path).and_then(|mut f| f.write_all(&out)).expect("cannot write");
    }
}
