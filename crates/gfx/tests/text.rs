use classroom_gfx::*;

const INK: Color = Color::BLACK;
const WEIGHTS: [Weight; 4] = [Weight::Regular, Weight::Medium, Weight::SemiBold, Weight::Bold];

fn wrapped(text: &str, width: f64) -> Text {
    Text::wrapped(text, 13.0, INK, Weight::Regular, width)
}

/// The file has the widths in font units, as HarfBuzz lays out the original fonts.
#[test]
fn as_wide_as_with_harfbuzz() {
    let mut wrong = String::new();
    for line in include_str!("widths.txt").lines() {
        let parts: Vec<&str> = line.splitn(5, '\t').collect();
        for (weight, units) in WEIGHTS.iter().zip(&parts) {
            let expected: f64 = units.parse().unwrap();
            let width = Text::new(parts[4], 281.6, INK, *weight, f64::INFINITY).width() * 10.0;
            // Medium and SemiBold are in between the other two, with rounding.
            if (width - expected).abs() > 1.0 + parts[4].chars().count() as f64 * if matches!(weight, Weight::Regular | Weight::Bold) { 0.02 } else { 1.0 } {
                wrong += &format!("{} {weight:?}: {width} instead of {expected}\n", parts[4]);
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong}");
}

/// Existing windows are laid out for these sizes.
#[test]
fn sizes_stay_the_same() {
    let near = |a: f64, b: f64| assert!((a - b).abs() < 0.03, "{a} instead of {b}");
    let text = Text::new("payment-service", 15.5, INK, Weight::SemiBold, 108.0);
    near(text.width(), 102.787);
    near(text.height(), 18.759);
    near(text.baseline(), 15.016);
    assert!(text.is_trimmed());
    near(Text::new("trailing  ", 13.0, INK, Weight::Regular, 1e9).width(), 41.678);
    near(Text::new("line one\nline two", 13.0, INK, Weight::Regular, 200.0).width(), 47.938);
    assert_eq!(Text::new("x", 13.0, INK, Weight::Regular, 3.0).width(), 0.0);
    let text = wrapped("The quick brown fox jumps over the lazy dog, and-so-on/with/a/path/that/is/long.md", 120.0);
    assert_eq!(text.line_count(), 5);
    near(text.width(), 113.51);
    near(text.height(), 78.665);
    assert_eq!(wrapped("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa bb", 100.0).line_count(), 4);
    assert_eq!(wrapped("one  two   three\n\nfour ", 60.0).line_count(), 4);
}

#[test]
fn never_wider_than_allowed() {
    for text in ["a-very-long-project-name", "WWWWWWWWWWWW", "日本語のプロジェクト名", "שלום עולם שלום", "👍👍👍👍👍 ok"] {
        let whole = Text::new(text, 14.0, INK, Weight::Bold, f64::INFINITY).width();
        for max in [0.0, 5.0, 17.0, 40.0, 77.7] {
            let text = Text::new(text, 14.0, INK, Weight::Bold, max);
            assert!(text.width() <= max + 0.01, "{} {max} {}", text.text(), text.width());
            assert_eq!(text.is_trimmed(), whole > max);
        }
    }
}

#[test]
fn places_in_the_text() {
    let long = "first line ends\nand päth/to/ümlauts goes on --> for a while, 12:30\n\nlast";
    for text in [wrapped(long, 90.0), Text::wrapped_mono(long, 12.5, INK, Weight::Regular, 90.0)] {
        let mut last = (-1.0, -1.0);
        for (i, c) in long.char_indices() {
            let at = text.caret(i);
            assert!((at.y, at.x) >= last, "{i} {c:?} {at:?} {last:?}");
            last = (at.y, at.x);
            let found = text.index_at(Point::new(at.x + 0.01, at.y + 5.0));
            // In the middle of an arrow there is no place.
            assert!(found == i || long[i..].starts_with(['-', '>']) && found.abs_diff(i) <= 3, "{i} {c:?} {found}");
        }
        assert_eq!(text.index_at(Point::new(1e9, 1e9)), long.len());
        assert_eq!(text.index_at(Point::new(-5.0, -5.0)), 0);
        let all = text.selection(0..long.len());
        assert!(all.len() >= text.line_count() - 1);
        assert!(all.iter().all(|r| r.w > 0.0 && r.right() < 110.0));
        assert!(text.selection(3..3).is_empty());
        assert_eq!(&long[text.word_at(20)], "päth");
        text.selection(0..usize::MAX);
        text.caret(usize::MAX);
        text.word_at(usize::MAX);
    }
}

#[test]
fn strange_text() {
    let mut buffer = vec![0; 200 * 100];
    let mut surface = Surface::new();
    let long = "x".repeat(100_000);
    for text in ["", " ", "\n", "\r\n\r\n", "\t\ta", "\u{0}\u{7}\u{1b}[31m", "\u{FFFF}\u{10FFFF}", "e\u{301}\u{200D}\u{FE0F}", "🏳️‍🌈 مرحبا abc", "\u{202E}abc", &long] {
        for size in [f64::NAN, -1.0, 0.0, 0.3, 13.0, 1e300] {
            for width in [f64::NAN, -1.0, 0.0, 50.0, f64::INFINITY] {
                let c = surface.begin(200, 100, 1.0);
                for text in [Text::new(text, size, INK, Weight::Medium, width), Text::mono(text, size, INK, Weight::Bold, width)] {
                    c.text(&text, Point::new(5.0, 5.0));
                }
                if text.len() < 100 {
                    c.text(&wrapped(text, width).align(Align::Center), Point::new(5.0, 5.0));
                }
                surface.finish(&mut buffer, true);
            }
        }
    }
    assert!(wrapped(&long, 100.0).line_count() > 1000);
}

/// The first letters of these are at the right, in both fonts, whether or not the font has them itself.
#[cfg(windows)]
#[test]
fn from_right_to_left() {
    for text in ["שלום עולם", "مرحبا بالعالم"] {
        for text in [Text::new(text, 20.0, INK, Weight::Regular, 1e9), Text::mono(text, 20.0, INK, Weight::Regular, 1e9), Text::mono(text, 20.0, INK, Weight::Bold, 1e9)] {
            assert!(text.caret(0).x > text.width() - 1.0, "{} {:?}", text.text(), text.caret(0));
            let (first, second) = (text.selection(0..2), text.selection(2..4));
            assert!(first[0].x >= second[0].right() - 0.1, "{first:?} {second:?}");
        }
    }
}
