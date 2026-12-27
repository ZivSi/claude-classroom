//! Text that the person writes. It lives longer than the card that shows it, because cards are made anew all the time.

use super::node::{ACCENT, INK, MUTED};
use super::window::Key;
use classroom_core::text;
use classroom_gfx::{Canvas, Color, Point, Rect, Text, Weight};
use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;
use std::time::{Duration, Instant};

pub type Shared = Rc<RefCell<Editor>>;

const SIZE: f64 = 14.0;
const LINES: f64 = 5.0;
const STEPS: usize = 50;
const BLINK: Duration = Duration::from_millis(530);
/// Like Windows: after a while the caret stays, so that a forgotten window can sleep.
const BLINKS: u32 = 18;

pub struct Editor {
    text: String,
    /// Places are in bytes, and always between two characters.
    caret: usize,
    /// Where the selection began.
    anchor: usize,
    /// In UTF-16 units.
    max: usize,
    /// What it was before, with caret and anchor.
    undo: Vec<(String, usize, usize)>,
    /// The last change was a typed letter, so the next one belongs to the same step.
    typing: bool,
    /// Where the caret wants to be when it goes up and down.
    column: Option<f64>,
    offset: f64,
    laid: Option<(f64, Text)>,
    /// The word or line that a double or triple click chose.
    first: Range<usize>,
    moved: Instant,
}

/// Belongs to the character before it, so that the caret never stands between them.
fn joins(before: char, c: char) -> bool {
    before == '\u{200D}'
        || matches!(c, '\u{200D}' | '\u{300}'..='\u{36F}' | '\u{591}'..='\u{5BD}' | '\u{64B}'..='\u{65F}' | '\u{20D0}'..='\u{20FF}' | '\u{FE00}'..='\u{FE0F}' | '\u{1F3FB}'..='\u{1F3FF}')
}

/// Words, signs and spaces.
fn kind(c: char) -> u8 {
    match c {
        '\n' => 3,
        c if c.is_whitespace() => 2,
        c if c.is_alphanumeric() || c == '_' || joins(' ', c) => 1,
        _ => 0,
    }
}

impl Editor {
    fn new(max: usize) -> Editor {
        Editor { text: String::new(), caret: 0, anchor: 0, max, undo: Vec::new(), typing: false, column: None, offset: 0.0, laid: None, first: 0..0, moved: Instant::now() }
    }

    pub fn shared(max: usize) -> Shared {
        Rc::new(RefCell::new(Editor::new(max)))
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    fn chosen(&self) -> Range<usize> {
        self.caret.min(self.anchor)..self.caret.max(self.anchor)
    }

    pub fn selected(&self) -> &str {
        self.text.get(self.chosen()).unwrap_or_default()
    }

    // Changing

    fn remember(&mut self, typing: bool) {
        if !(typing && self.typing) {
            if self.undo.len() >= STEPS {
                self.undo.remove(0);
            }
            self.undo.push((self.text.clone(), self.caret, self.anchor));
        }
        self.typing = typing;
    }

    fn replace(&mut self, range: Range<usize>, new: &str) {
        let end = range.start + new.len();
        self.text.replace_range(range, new);
        self.laid = None;
        self.go(end, false);
        self.first = end..end; // The mouse may still be selecting.
    }

    /// A typed letter, or pasted text. Returns whether that changed something.
    pub fn insert(&mut self, new: &str) -> bool {
        let new: String = new.replace("\r\n", "\n").replace('\r', "\n").replace('\t', "    ").chars().filter(|c| !c.is_control() && !text::is_unseen(*c) || *c == '\n').collect();
        let range = self.chosen();
        let room = (self.max + text::len(self.selected())).saturating_sub(text::len(&self.text));
        let new = text::head(&new, room);
        if new.is_empty() {
            return false;
        }
        let mut letters = new.chars();
        let one = letters.next().is_some_and(|c| c != '\n') && letters.next().is_none();
        self.remember(one && range.is_empty());
        self.replace(range, new);
        true
    }

    /// Removes what is selected.
    pub fn erase(&mut self) {
        let range = self.chosen();
        if !range.is_empty() {
            self.remember(false);
            self.replace(range, "");
        }
    }

    // Moving

    fn go(&mut self, to: usize, choose: bool) {
        self.caret = to.min(self.text.len());
        if !choose {
            self.anchor = self.caret;
        }
        self.column = None;
        self.moved = Instant::now();
    }

    fn after(&self, at: usize) -> usize {
        let mut rest = self.text[at..].char_indices();
        let Some((_, mut before)) = rest.next() else { return at };
        for (i, c) in rest {
            if !joins(before, c) {
                return at + i;
            }
            before = c;
        }
        self.text.len()
    }

    fn before(&self, at: usize) -> usize {
        let mut back = self.text[..at].char_indices().rev().peekable();
        while let Some((i, c)) = back.next() {
            if !back.peek().is_some_and(|(_, b)| joins(*b, c)) {
                return i;
            }
        }
        0
    }

    fn word_after(&self, at: usize) -> usize {
        let rest = &self.text[at..];
        let first = rest.chars().next().map(kind);
        let end = rest.char_indices().find(|(_, c)| Some(kind(*c)) != first).map_or(rest.len(), |(i, _)| i);
        self.text.len() - rest[end..].trim_start_matches([' ', '\t']).len()
    }

    fn word_before(&self, at: usize) -> usize {
        let start = self.text[..at].trim_end_matches([' ', '\t']);
        let last = start.chars().next_back().map(kind);
        start.char_indices().rev().take_while(|(_, c)| Some(kind(*c)) == last).last().map_or(start.len(), |(i, _)| i)
    }

    /// The place at a point of the text. The end of a wrapped line is also the start of the next one, so stay in this one.
    fn place_at(&self, p: Point) -> usize {
        let Some((_, laid)) = &self.laid else { return self.caret };
        let y = p.y.clamp(0.0, (laid.height() - 1.0).max(0.0));
        let mut at = laid.index_at(Point::new(p.x, y)).min(self.text.len());
        while !self.text.is_char_boundary(at) {
            at -= 1;
        }
        if laid.caret(at).y > y { self.before(at) } else { at }
    }

    /// Returns whether the key was used. The clipboard and Enter are not its business.
    pub fn key(&mut self, key: Key, ctrl: bool, shift: bool) -> bool {
        let range = self.chosen();
        let caret = self.caret;
        match key {
            Key::A if ctrl => (self.anchor, self.caret) = (0, self.text.len()),
            Key::Z if ctrl => {
                if let Some((text, caret, anchor)) = self.undo.pop() {
                    (self.text, self.laid) = (text, None);
                    self.go(caret, false);
                    self.anchor = anchor.min(self.text.len());
                    self.first = self.anchor..self.anchor;
                }
            }
            Key::Backspace | Key::Delete => {
                if range.is_empty() {
                    let to = match (key, ctrl) {
                        (Key::Backspace, true) => self.word_before(caret),
                        (Key::Backspace, false) => self.before(caret),
                        (_, true) => self.word_after(caret),
                        (_, false) => self.after(caret),
                    };
                    if to != caret {
                        self.remember(false);
                        self.replace(to.min(caret)..to.max(caret), "");
                    }
                } else {
                    self.erase();
                }
            }
            Key::Left | Key::Right => {
                let to = match (key, ctrl) {
                    (Key::Left, false) if !shift && !range.is_empty() => range.start,
                    (_, false) if !shift && !range.is_empty() => range.end,
                    (Key::Left, false) => self.before(caret),
                    (Key::Left, true) => self.word_before(caret),
                    (_, false) => self.after(caret),
                    (_, true) => self.word_after(caret),
                };
                self.go(to, shift);
            }
            Key::Home | Key::End => {
                let x = if key == Key::Home { -1.0 } else { 1e6 };
                let to = match (ctrl, key) {
                    (true, Key::Home) => 0,
                    (true, _) => self.text.len(),
                    _ => self.place_at(Point::new(x, self.spot().y + 1.0)),
                };
                self.go(to, shift);
            }
            Key::Up | Key::Down | Key::PageUp | Key::PageDown => {
                let Some((_, laid)) = &self.laid else { return true };
                let (spot, height) = (laid.caret(caret), laid.height());
                let by = if matches!(key, Key::Up | Key::Down) { 1.0 } else { LINES - 1.0 } * laid.line_height();
                let y = spot.y + 1.0 + if matches!(key, Key::Up | Key::PageUp) { -by } else { by };
                let x = self.column.unwrap_or(spot.x);
                let to = if y < 0.0 { 0 } else if y > height { self.text.len() } else { self.place_at(Point::new(x, y)) };
                self.go(to, shift);
                self.column = Some(x);
            }
            _ => return false,
        }
        self.typing = false;
        self.moved = Instant::now();
        true
    }

    // The mouse. Points are seen from the top left corner of what is in view.

    pub fn press(&mut self, p: Point, count: u32, shift: bool) {
        let at = self.place_at(Point::new(p.x, p.y + self.offset));
        self.typing = false;
        if shift && count == 1 {
            self.go(at, true);
            self.first = self.anchor..self.anchor;
            return;
        }
        self.first = match (count, &self.laid) {
            (2, Some((_, laid))) => laid.word_at(at),
            (3, _) => self.text[..at].rfind('\n').map_or(0, |i| i + 1)..self.text[at..].find('\n').map_or(self.text.len(), |i| at + i),
            _ => at..at,
        };
        self.go(self.first.start, false);
        self.go(self.first.end, true);
    }

    pub fn drag(&mut self, p: Point) {
        let at = self.place_at(Point::new(p.x, p.y + self.offset));
        let back = at < self.first.start;
        self.anchor = if back { self.first.end } else { self.first.start };
        self.go(if back { at } else { at.max(self.first.end) }, true);
    }

    pub fn is_on_selection(&self, p: Point) -> bool {
        let (at, range) = (self.place_at(Point::new(p.x, p.y + self.offset)), self.chosen());
        !range.is_empty() && range.start <= at && at <= range.end
    }

    /// Returns whether it moved.
    pub fn scroll(&mut self, by: f64) -> bool {
        let new = (self.offset + by).clamp(0.0, self.hidden());
        std::mem::replace(&mut self.offset, new) != new
    }

    fn hidden(&self) -> f64 {
        self.laid.as_ref().map_or(0.0, |(_, t)| (t.height() - t.line_height() * LINES).max(0.0))
    }

    // The picture

    /// Returns the height that is seen: two lines at first, and five at most.
    pub fn lay(&mut self, width: f64) -> f64 {
        if self.laid.as_ref().is_none_or(|l| l.0 != width) {
            self.laid = Some((width, Text::wrapped(&self.text, SIZE, INK, Weight::Regular, width)));
            self.show_caret();
        }
        self.laid.as_ref().map_or(0.0, |(_, t)| t.height().min(t.line_height() * LINES).max(t.line_height() * 2.0))
    }

    /// Scrolls to where the person writes.
    pub fn show_caret(&mut self) {
        if let Some((_, laid)) = &self.laid {
            let spot = laid.caret(self.caret);
            self.offset = self.offset.min(spot.y).max(spot.bottom() - laid.line_height() * LINES).clamp(0.0, self.hidden());
        }
    }

    fn spot(&self) -> Rect {
        self.laid.as_ref().map_or(Rect::new(0.0, 0.0, 0.0, 0.0), |(_, t)| t.caret(self.caret))
    }

    /// Where the caret is, seen like the mouse.
    pub fn caret(&self) -> Rect {
        self.spot().translate(Point::new(0.0, -self.offset))
    }

    /// The caret is there again, for example because the window came to the front.
    pub fn wake(&mut self) {
        self.moved = Instant::now();
    }

    /// Whether the caret is there at the moment, and when that changes.
    pub fn blink(&self) -> (bool, Option<Instant>) {
        let count = (self.moved.elapsed().as_millis() / BLINK.as_millis()).min(BLINKS as u128) as u32;
        if count >= BLINKS { (true, None) } else { (count.is_multiple_of(2), Some(self.moved + BLINK * (count + 1))) }
    }

    pub fn draw(&self, c: &mut Canvas, area: Rect, hint: &str, active: bool) {
        let Some((width, laid)) = &self.laid else { return };
        let at = Point::new(area.x, area.y - self.offset);
        c.with_clip(area.inflate(1.0), |c| {
            if self.text.is_empty() {
                c.text(&Text::new(hint, SIZE, MUTED, Weight::Regular, *width), at);
            }
            let range = self.chosen();
            if !range.is_empty() {
                for part in laid.selection(range) {
                    c.fill_rect(if active { ACCENT.with_alpha(0x48) } else { Color::hex("#EADDE2") }, part.translate(at));
                }
            }
            c.text(laid, at);
            if active && self.blink().0 {
                let spot = self.spot().translate(at);
                c.fill_rect(INK, Rect::new(spot.x.floor(), spot.y, 1.0, spot.h));
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with(text: &str) -> Editor {
        let mut e = Editor::new(100);
        e.insert(text);
        e.lay(200.0);
        e
    }

    #[test]
    fn writes_and_takes_back() {
        let mut e = with("");
        for c in ["H", "a", "l", "l", "ö", " ", "😀"] {
            e.insert(c);
        }
        assert_eq!(e.text(), "Hallö 😀");
        for _ in 0..3 {
            e.key(Key::Backspace, false, false);
        }
        assert_eq!(e.text(), "Hall");
        for _ in 0..3 {
            e.key(Key::Z, true, false);
        }
        assert_eq!(e.text(), "Hallö 😀");
        for _ in 0..9 {
            e.key(Key::Z, true, false);
        }
        assert_eq!(e.text(), "");
        assert!(!e.insert("\u{8}\u{1b}"), "no control characters");
        e.insert("a\r\nb\tc");
        assert_eq!(e.text(), "a\nb    c");
        assert!(!e.insert("\u{E0072}\u{E006D}\u{202E}"), "nobody would see that this is sent");
    }

    #[test]
    fn never_cuts_characters() {
        let mut e = with("a👩‍💻e\u{301}👍🏽z");
        let mut places = vec![e.caret];
        while e.caret > 0 {
            e.key(Key::Left, false, false);
            places.push(e.caret);
        }
        assert_eq!(places.len(), 6);
        for at in places.into_iter().rev() {
            assert_eq!(e.caret, at);
            e.key(Key::Right, false, false);
        }
        e.key(Key::Home, true, false);
        e.key(Key::Delete, false, false);
        e.key(Key::Delete, false, false);
        assert_eq!(e.text(), "e\u{301}👍🏽z");
    }

    #[test]
    fn keeps_to_the_limit() {
        let mut e = with(&"x".repeat(99));
        assert!(!e.insert("😀"), "two units do not fit any more");
        assert!(e.insert("ab"));
        assert_eq!(e.text().len(), 100);
        assert!(!e.insert("c"));
        e.key(Key::A, true, false);
        assert!(e.insert("new"), "what is selected makes room");
        assert_eq!(e.text(), "new");
    }

    #[test]
    fn goes_by_words_and_lines() {
        let mut e = with("one two, three\nfour");
        e.key(Key::Home, true, false);
        let mut stops = Vec::new();
        for _ in 0..6 {
            e.key(Key::Right, true, false);
            stops.push(e.caret);
        }
        assert_eq!(stops, [4, 7, 9, 14, 15, 19]);
        e.key(Key::Left, true, true);
        assert_eq!(e.selected(), "four");
        e.key(Key::Up, false, false);
        assert_eq!(e.caret, 0);
        e.key(Key::End, false, true);
        assert_eq!(e.selected(), "one two, three");
        e.key(Key::Down, false, false);
        assert_eq!(e.caret, 19);
    }

    #[test]
    fn wraps_grows_and_scrolls() {
        let mut e = with(&"many words ".repeat(9));
        let line = e.laid.as_ref().map(|l| l.1.line_height()).unwrap();
        assert!(e.lay(80.0) <= line * LINES + 0.01);
        assert!(e.caret().bottom() <= line * LINES + 0.01 && e.offset > 0.0);
        e.key(Key::Home, true, false);
        e.show_caret();
        assert_eq!(e.offset, 0.0);
        // The end of a wrapped line stays on that line.
        e.key(Key::End, false, false);
        assert_eq!(e.caret().y, 0.0);
        assert!(e.caret > 3);
        e.press(Point::new(3.0, 3.0), 2, false);
        assert_eq!(e.selected(), "many");
        e.drag(Point::new(60.0, 3.0 + line));
        assert!(e.selected().starts_with("many "), "{:?}", e.selected());
        assert!((with("").lay(80.0) - line * 2.0).abs() < 0.01);
    }

    #[test]
    fn random_keys_do_no_harm() {
        let keys = [Key::Left, Key::Right, Key::Up, Key::Down, Key::Home, Key::End, Key::PageUp, Key::PageDown, Key::Backspace, Key::Delete, Key::A, Key::Z];
        let words = ["a", "ä", "\n", "😀", "👩‍💻", " ", "->", "שלום", "e\u{301}", "中文"];
        let mut seed = 7u32;
        let mut next = |n: usize| {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
            (seed >> 16) as usize % n
        };
        let mut e = with("");
        for _ in 0..6000 {
            match next(5) {
                0 | 1 => _ = e.insert(words[next(words.len())]),
                2 | 3 => _ = e.key(keys[next(keys.len())], next(2) == 0, next(2) == 0),
                _ => {
                    let p = Point::new(next(120) as f64 - 10.0, next(120) as f64 - 10.0);
                    if next(2) == 0 { e.press(p, 1 + next(3) as u32, next(2) == 0) } else { e.drag(p) }
                }
            }
            e.lay(90.0);
            assert!(e.text.is_char_boundary(e.caret) && e.text.is_char_boundary(e.anchor));
        }
    }
}
