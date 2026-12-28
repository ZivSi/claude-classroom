//! Boxes, texts and controls, in a tree. Each card is one tree, which is made anew when its content changes. They know what
//! they look like and where they are, but nothing of what a click means: that is an `Act`, for the window.

use super::field;
use crate::main_window::Act;
use crate::timeline_view::TimelineView;
use classroom_gfx::{Align, Canvas, Color, Matrix, PathBuilder, Pen, Point, Rect, Size, Text, Weight};
use classroom_core::markdown::{Block, Part};
use classroom_core::{Mood, StepState};
use classroom_scene::figure_preview::FigurePreview;
use classroom_scene::label;
use std::rc::Rc;

pub const INK: Color = Color::hex("#3A0F2B");
pub const MUTED: Color = Color::hex("#7A3F60");
pub const ACCENT: Color = Color::hex("#C2255C");
/// As good as endless, for measuring.
const ENDLESS: f64 = 1e6;

/// Within the space that the parent gives.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Side {
    #[default]
    Stretch,
    Left,
    Center,
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Edges {
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
}

impl Edges {
    pub const fn new(left: f64, top: f64, right: f64, bottom: f64) -> Self {
        Edges { left, top, right, bottom }
    }
    pub const fn both(x: f64, y: f64) -> Self {
        Edges::new(x, y, x, y)
    }
}

/// Text that is laid out once its width is known.
#[derive(Clone)]
pub struct Words {
    text: Rc<str>,
    size: f64,
    color: Color,
    weight: Weight,
    mono: bool,
    center: bool,
    /// Room above it, and at its left, where the mark stands.
    gap: f64,
    indent: f64,
    mark: String,
    /// A soft box around it
    back: Option<Color>,
    laid: Option<(f64, Text)>,
}

impl Words {
    pub fn new(text: &str, size: f64, color: Color, weight: Weight) -> Self {
        Words { text: text.into(), size, color, weight, mono: false, center: false, gap: 0.0, indent: 0.0, mark: String::new(), back: None, laid: None }
    }

    /// One part of a Markdown file.
    pub fn block(part: &Part, is_first: bool) -> Self {
        let (size, weight, gap) = match part.block {
            Block::Heading(1) => (18.0, Weight::Bold, 14.0),
            Block::Heading(2) => (16.0, Weight::Bold, 14.0),
            Block::Heading(_) => (14.0, Weight::Bold, 12.0),
            Block::Plain | Block::Quote => (13.0, Weight::Regular, 8.0),
            Block::Item(_) => (13.0, Weight::Regular, 4.0),
            Block::Code => (12.0, Weight::Regular, 8.0),
        };
        let color = if part.block == Block::Quote { MUTED } else { INK };
        let mut words = Words::new(&part.text, size, color, weight);
        words.gap = if is_first { 0.0 } else { gap };
        words.mark = part.mark.clone();
        words.mono = part.block == Block::Code;
        words.back = match part.block {
            Block::Code => Some(Color::hex("#F1EEF4")),
            Block::Quote => Some(Color::hex("#E6F5EF")),
            _ => None,
        };
        words.indent = match part.block {
            Block::Item(depth) => 18.0 + 14.0 * depth as f64 + if part.mark.len() > 3 { 6.0 } else { 0.0 },
            _ => 0.0,
        };
        words
    }

    fn edge(&self) -> f64 {
        if self.back.is_some() { 8.0 } else { 0.0 }
    }

    /// From its own corner to the first letter.
    fn inside(&self) -> Point {
        Point::new(self.indent + self.edge(), self.gap + self.edge())
    }

    /// With everything around the letters.
    fn height(&self) -> f64 {
        self.laid.as_ref().map_or(0.0, |l| l.1.height()) + self.gap + self.edge() * 2.0
    }

    fn lay(&mut self, width: f64) -> &Text {
        if self.laid.as_ref().is_none_or(|l| l.0 != width) {
            self.laid = None;
        }
        let Words { text, size, color, weight, mono, center, laid, .. } = self;
        &laid
            .get_or_insert_with(|| {
                let made = if *mono { Text::wrapped_mono(text, *size, *color, *weight, width) } else { Text::wrapped(text, *size, *color, *weight, width) };
                (width, if *center { made.align(Align::Center) } else { made })
            })
            .1
    }
}

/// A place in selectable text: which part, and the byte in it.
pub type Spot = (usize, usize);

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Selection {
    pub from: Spot,
    pub to: Spot,
}

impl Selection {
    fn ordered(self) -> (Spot, Spot) {
        (self.from.min(self.to), self.from.max(self.to))
    }
}

/// What the person did with a card, by the words where it was.
#[derive(Default)]
pub struct Kept {
    chosen: Option<(Vec<Rc<str>>, Selection)>,
    scrolled: Vec<(Vec<Rc<str>>, f64)>,
}

#[derive(Clone, Copy, PartialEq)]
pub struct Look {
    pub fill: Color,
    pub over: Color,
    pub pressed: Color,
    pub border: Option<(f64, Color)>,
}

pub enum Kind {
    Stack { spacing: f64, across: bool, children: Vec<Node> },
    /// Something at the right side, and the rest of the space for the other one.
    Dock { right: Box<Node>, fill: Box<Node> },
    /// From top to bottom, where one child takes the space that is left.
    Column { children: Vec<Node>, flexible: usize },
    Wrap { gap: f64, children: Vec<Node> },
    Words(Words),
    /// Text that can be selected and copied. More than one part when they look different.
    Selectable { parts: Vec<Words>, selection: Selection },
    Button { child: Box<Node>, look: Look, padding: Edges, act: Act },
    Check { child: Box<Node>, on: bool, act: Act },
    Combo { items: Vec<String>, chosen: usize, act: fn(usize) -> Act },
    Frame { child: Option<Box<Node>>, fill: Color, border: Option<(f64, Color)>, radius: f64, padding: Edges, shadow: bool },
    Scroll { child: Box<Node>, offset: f64 },
    /// Text to write. The hint shows as long as there is none, and the act is for the Enter key.
    Field { editor: field::Shared, hint: &'static str, act: Act },
    Preview(FigurePreview),
    /// The sign of a mood.
    Mood(Mood),
    /// The latest steps, as marks.
    Steps(Vec<bool>),
    /// One step on the line that connects it to the one before and the one after. Without a state, it stands for several.
    Step { child: Box<Node>, state: Option<StepState>, is_first: bool, is_last: bool },
    Icon(Icon, Color),
    /// The small box on a button that can be ticked.
    Tick(bool),
    /// A bar with its parts, each with its share from 0 to 1.
    Shares(Vec<(f64, Color)>),
    Dot(Color),
    /// On or off. It is a part of a button.
    Switch(Option<Color>),
    Timeline(TimelineView),
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Icon {
    /// A brain in a chip.
    Chip,
    /// A light bulb.
    Bulb,
}

pub struct Node {
    pub kind: Kind,
    pub margin: Edges,
    pub side: Side,
    pub upright: Side,
    pub width: Option<f64>,
    pub max_width: f64,
    pub height: Option<f64>,
    pub max_height: f64,
    /// What the text says about it when the mouse rests there.
    pub tip: Option<&'static str>,
    /// A button that wants to be seen.
    pub beats: bool,
    /// Counts through the tree. Zero until `number` is called.
    pub id: u32,
    size: Size,
    /// In the coordinates of the window, or of the content inside of a `Scroll`.
    pub bounds: Rect,
}

/// What the controls have to know about the person, to be drawn.
#[derive(Clone, Copy, Default)]
pub struct State {
    pub over: Option<u32>,
    pub pressed: Option<u32>,
    pub focus: Option<u32>,
    pub bar: Option<(u32, bool)>,
    /// The window gets the keys.
    pub active: bool,
    /// How far the present beat has come, from 0 to 1.
    pub beat: f64,
}

pub const BAR: f64 = 16.0;
/// This part of a beat needs new pictures. The rest is a pause.
pub const BEAT_MOVES: f64 = 0.75;
/// From the left of a step to its content, and from its top to the middle of its mark.
const STEP_LEFT: f64 = 30.0;
const STEP_MIDDLE: f64 = 14.0;
/// Around the text of a field.
const FIELD: Edges = Edges::both(11.0, 9.0);

fn up(v: f64, scale: f64) -> f64 {
    (v * scale - 0.001).ceil() / scale
}

fn round(v: f64, scale: f64) -> f64 {
    (v * scale).round() / scale
}

/// Where the thumb of a scroll bar is, and how long.
pub struct Bar {
    pub track: Rect,
    pub thumb: Rect,
    pub range: f64,
}

impl Node {
    pub fn new(kind: Kind) -> Node {
        Node {
            kind, margin: Edges::default(), side: Side::Stretch, upright: Side::Stretch, width: None, max_width: f64::INFINITY, height: None,
            max_height: f64::INFINITY, tip: None, beats: false, id: 0, size: Size::new(0.0, 0.0), bounds: Rect::new(0.0, 0.0, 0.0, 0.0),
        }
    }

    pub fn margin(mut self, margin: Edges) -> Node {
        self.margin = margin;
        self
    }
    pub fn side(mut self, side: Side) -> Node {
        self.side = side;
        self
    }
    pub fn upright(mut self, side: Side) -> Node {
        self.upright = side;
        self
    }
    pub fn with_width(mut self, width: f64) -> Node {
        self.width = Some(width);
        self
    }
    pub fn with_max_width(mut self, width: f64) -> Node {
        self.max_width = width;
        self
    }
    pub fn with_max_height(mut self, height: f64) -> Node {
        self.max_height = height;
        self
    }
    pub fn beating(mut self, beats: bool) -> Node {
        self.beats = beats;
        self
    }
    pub fn tip(mut self, tip: &'static str) -> Node {
        self.tip = Some(tip);
        self
    }

    /// Whether something in it beats.
    pub fn has_beat(&self) -> bool {
        self.beats || self.children().into_iter().any(Node::has_beat)
    }

    fn children_mut(&mut self) -> Vec<&mut Node> {
        match &mut self.kind {
            Kind::Stack { children, .. } | Kind::Column { children, .. } | Kind::Wrap { children, .. } => children.iter_mut().collect(),
            Kind::Dock { right, fill } => vec![right, fill],
            Kind::Button { child, .. } | Kind::Check { child, .. } | Kind::Scroll { child, .. } | Kind::Step { child, .. } => vec![child],
            Kind::Frame { child, .. } => child.iter_mut().map(|c| &mut **c).collect(),
            _ => Vec::new(),
        }
    }

    fn children(&self) -> Vec<&Node> {
        match &self.kind {
            Kind::Stack { children, .. } | Kind::Column { children, .. } | Kind::Wrap { children, .. } => children.iter().collect(),
            Kind::Dock { right, fill } => vec![right, fill],
            Kind::Button { child, .. } | Kind::Check { child, .. } | Kind::Scroll { child, .. } | Kind::Step { child, .. } => vec![child],
            Kind::Frame { child, .. } => child.iter().map(|c| &**c).collect(),
            _ => Vec::new(),
        }
    }

    /// Gives everybody a number, in the order of the tree.
    pub fn number(&mut self, next: &mut u32) {
        *next += 1;
        self.id = *next;
        for child in self.children_mut() {
            child.number(next);
        }
    }

    pub fn find_mut(&mut self, id: u32) -> Option<&mut Node> {
        if self.id == id {
            return Some(self);
        }
        self.children_mut().into_iter().find_map(|c| c.find_mut(id))
    }

    pub fn find(&self, id: u32) -> Option<&Node> {
        if self.id == id {
            return Some(self);
        }
        self.children().into_iter().find_map(|c| c.find(id))
    }

    /// The number of the field with this text.
    pub fn field(&self, wanted: &field::Shared) -> Option<u32> {
        match &self.kind {
            Kind::Field { editor, .. } => Rc::ptr_eq(editor, wanted).then_some(self.id),
            _ => self.children().into_iter().find_map(|c| c.field(wanted)),
        }
    }

    /// The timeline, if there is one in it.
    pub fn timeline(&mut self) -> Option<&mut TimelineView> {
        match self.kind {
            Kind::Timeline(ref mut view) => Some(view),
            _ => self.children_mut().into_iter().find_map(Node::timeline),
        }
    }

    /// What can be selected in it.
    fn said(&self) -> Option<Vec<Rc<str>>> {
        match &self.kind {
            Kind::Selectable { parts, .. } => Some(parts.iter().map(|p| p.text.clone()).collect()),
            _ => self.children().into_iter().find_map(Node::said),
        }
    }

    /// What the person has selected and scrolled in it, but not how far it is scrolled as a whole.
    pub fn list_kept(&self, is_inside: bool, kept: &mut Kept) {
        match &self.kind {
            Kind::Selectable { selection, .. } if selection.from != selection.to => kept.chosen = self.said().map(|said| (said, *selection)),
            Kind::Scroll { offset, .. } if is_inside && *offset > 0.0 => kept.scrolled.extend(self.said().map(|said| (said, *offset))),
            _ => {}
        }
        let is_inside = is_inside || matches!(self.kind, Kind::Scroll { .. });
        self.children().into_iter().for_each(|c| c.list_kept(is_inside, kept));
    }

    /// The same in a card that was made anew, where the same words are still there. Before `arrange`. Returns where something is selected.
    pub fn take_kept(&mut self, kept: &mut Kept) -> Option<u32> {
        let (id, said) = (self.id, self.said());
        match &mut self.kind {
            Kind::Selectable { selection, .. } => {
                let (_, chosen) = kept.chosen.take_if(|c| Some(&c.0) == said.as_ref())?;
                *selection = chosen;
                return Some(id);
            }
            Kind::Scroll { offset, .. } => {
                if let Some(at) = kept.scrolled.iter().position(|s| Some(&s.0) == said.as_ref()) {
                    *offset = kept.scrolled.remove(at).1;
                }
            }
            _ => {}
        }
        self.children_mut().into_iter().fold(None, |found, c| c.take_kept(kept).or(found))
    }

    /// How far everything around one of its parts is scrolled.
    pub fn scrolled(&self, id: u32) -> Option<f64> {
        if self.id == id {
            return Some(0.0);
        }
        let own = if let Kind::Scroll { offset, .. } = &self.kind { *offset } else { 0.0 };
        self.children().into_iter().find_map(|c| c.scrolled(id)).map(|s| s + own)
    }

    /// Returns whether that changes something.
    pub fn set_text(&mut self, text: &str) -> bool {
        let Kind::Words(words) = &mut self.kind else { return false };
        if &*words.text == text {
            return false;
        }
        (words.text, words.laid) = (text.into(), None);
        true
    }

    /// Other words on a button. It never gets smaller, so what stands beside it stays in place.
    pub fn relabel(&mut self, label: &str) {
        let before = self.bounds.w;
        let Kind::Button { child, .. } = &mut self.kind else { return };
        child.set_text(label);
        if let Kind::Words(words) = &mut child.kind {
            (words.center, words.laid) = (true, None);
        }
        self.width = None;
        if self.measure(Size::new(ENDLESS, ENDLESS), 1.0).w - self.margin.left - self.margin.right < before {
            self.width = Some(before);
        }
    }

    /// Takes over the texts of these steps, which are built alike. Returns whether that changes something.
    pub fn renew_steps(&mut self, new: &Node) -> bool {
        let mut steps = Vec::new();
        new.list_steps(&mut steps);
        self.take_steps(&mut steps.into_iter())
    }

    fn list_steps<'a>(&'a self, list: &mut Vec<&'a Node>) {
        match self.kind {
            Kind::Step { .. } => list.push(self),
            _ => self.children().into_iter().for_each(|c| c.list_steps(list)),
        }
    }

    fn take_steps<'a>(&mut self, new: &mut impl Iterator<Item = &'a Node>) -> bool {
        match self.kind {
            Kind::Step { .. } => new.next().is_some_and(|n| self.take_texts(n)),
            _ => self.children_mut().into_iter().fold(false, |changed, c| c.take_steps(new) | changed),
        }
    }

    fn take_texts(&mut self, new: &Node) -> bool {
        let changed = matches!(&new.kind, Kind::Words(words) if self.set_text(&words.text));
        self.children_mut().into_iter().zip(new.children()).fold(changed, |changed, (mine, new)| mine.take_texts(new) | changed)
    }

    /// What the Tab key goes through.
    pub fn stops(&self, list: &mut Vec<u32>) {
        if matches!(self.kind, Kind::Button { .. } | Kind::Check { .. } | Kind::Combo { .. } | Kind::Field { .. }) {
            list.push(self.id);
        }
        for child in self.children() {
            child.stops(list);
        }
    }

    /// Returns the size that it wants, with its margin.
    pub fn measure(&mut self, space: Size, s: f64) -> Size {
        let m = self.margin;
        let mut inner = Size::new((space.w - m.left - m.right).max(0.0), (space.h - m.top - m.bottom).max(0.0));
        inner.w = self.width.unwrap_or(inner.w.min(self.max_width));
        inner.h = self.height.unwrap_or(inner.h.min(self.max_height));
        let mut size = self.measure_content(inner, s);
        size.w = up(self.width.unwrap_or(size.w.min(self.max_width).min(inner.w)), s);
        size.h = up(self.height.unwrap_or(size.h.min(inner.h)), s);
        self.size = size;
        Size::new(size.w + m.left + m.right, size.h + m.top + m.bottom)
    }

    fn measure_content(&mut self, space: Size, s: f64) -> Size {
        match &mut self.kind {
            Kind::Stack { spacing, across, children } => {
                let (mut long, mut wide) = (0.0, 0.0f64);
                for (i, child) in children.iter_mut().enumerate() {
                    let size = child.measure(if *across { Size::new(ENDLESS, space.h) } else { Size::new(space.w, ENDLESS) }, s);
                    long += if *across { size.w } else { size.h } + if i > 0 { *spacing } else { 0.0 };
                    wide = wide.max(if *across { size.h } else { size.w });
                }
                if *across { Size::new(long, wide) } else { Size::new(wide, long) }
            }
            Kind::Dock { right, fill } => {
                let r = right.measure(space, s);
                let f = fill.measure(Size::new((space.w - r.w).max(0.0), space.h), s);
                Size::new(r.w + f.w, r.h.max(f.h))
            }
            Kind::Column { children, flexible } => {
                let (mut height, mut width) = (0.0, 0.0f64);
                for i in (0..children.len()).filter(|i| i != flexible).chain([*flexible]) {
                    let Some(child) = children.get_mut(i) else { continue };
                    let size = child.measure(Size::new(space.w, (space.h - height).max(0.0)), s);
                    height += size.h;
                    width = width.max(size.w);
                }
                Size::new(width, height)
            }
            Kind::Wrap { gap, children } => {
                let (mut x, mut y, mut row, mut width) = (0.0, 0.0, 0.0f64, 0.0f64);
                for child in children {
                    let size = child.measure(space, s);
                    if x > 0.0 && x + size.w > space.w + 0.01 {
                        (x, y, row) = (0.0, y + row + *gap, 0.0);
                    }
                    x += size.w + *gap;
                    row = row.max(size.h);
                    width = width.max(x - *gap);
                }
                Size::new(width, y + row)
            }
            Kind::Words(words) => {
                let text = words.lay(space.w);
                Size::new(up(text.width(), s), up(text.height(), s))
            }
            Kind::Selectable { parts, .. } => {
                let (mut width, mut height) = (0.0f64, 0.0);
                for part in parts {
                    let around = part.inside().x + part.edge();
                    let text = part.lay((space.w - around).max(1.0)).width() + around;
                    width = width.max(if part.back.is_some() { space.w } else { text });
                    height += part.height();
                }
                Size::new(up(width, s), up(height, s))
            }
            Kind::Button { child, look, padding, .. } => {
                let edge = look.border.map_or(1.0, |b| b.0);
                let (x, y) = (padding.left + padding.right + edge * 2.0, padding.top + padding.bottom + edge * 2.0);
                let size = child.measure(Size::new((space.w - x).max(0.0), (space.h - y).max(0.0)), s);
                Size::new(size.w + x, size.h + y)
            }
            Kind::Check { child, .. } => {
                let size = child.measure(Size::new((space.w - 28.0).max(0.0), space.h), s);
                Size::new(size.w + 28.0, size.h.max(32.0))
            }
            Kind::Combo { .. } => Size::new(200.0, 32.0),
            Kind::Frame { child, border, padding, .. } => {
                let edge = border.map_or(0.0, |b| b.0);
                let (x, y) = (padding.left + padding.right + edge * 2.0, padding.top + padding.bottom + edge * 2.0);
                let size = child.as_mut().map_or(Size::new(0.0, 0.0), |c| c.measure(Size::new((space.w - x).max(0.0), (space.h - y).max(0.0)), s));
                Size::new(size.w + x, size.h + y)
            }
            Kind::Scroll { child, .. } => {
                let size = child.measure(Size::new(space.w, ENDLESS), s);
                Size::new(size.w, size.h.min(space.h))
            }
            Kind::Field { editor, .. } => {
                let height = editor.borrow_mut().lay((space.w - FIELD.left - FIELD.right).max(20.0));
                Size::new(space.w, height + FIELD.top + FIELD.bottom)
            }
            Kind::Mood(_) => Size::new(20.0, 20.0),
            Kind::Shares(_) => Size::new(space.w, 8.0),
            Kind::Dot(_) => Size::new(8.0, 8.0),
            Kind::Steps(steps) => Size::new(steps.len() as f64 * label::STEP, 8.0),
            Kind::Step { child, .. } => {
                let size = child.measure(Size::new((space.w - STEP_LEFT).max(0.0), space.h), s);
                Size::new(size.w + STEP_LEFT, size.h)
            }
            Kind::Icon(..) => Size::new(25.0, 25.0),
            Kind::Tick(_) => Size::new(14.0, 14.0),
            Kind::Switch(_) => Size::new(28.0, 16.0),
            Kind::Preview(_) => Size::new(FigurePreview::WIDTH, FigurePreview::HEIGHT),
            Kind::Timeline(view) => Size::new(space.w, view.height()),
        }
    }

    /// The place for it, with its margin. `measure` comes first.
    pub fn arrange(&mut self, place: Rect, s: f64) {
        let m = self.margin;
        let space = Rect::new(place.x + m.left, place.y + m.top, (place.w - m.left - m.right).max(0.0), (place.h - m.top - m.bottom).max(0.0));
        let along = |side: Side, from: f64, space: f64, size: f64, limit: f64| {
            let length = if side == Side::Stretch { space.min(limit) } else { size };
            let at = match side {
                Side::Left => from,
                // Stretched, it is in the centre when a limit keeps it smaller.
                Side::Center | Side::Stretch => from + (space - length) / 2.0,
            };
            (round(at, s), up(length, s))
        };
        let (x, w) = if self.width.is_some() && self.side == Side::Stretch { along(Side::Center, space.x, space.w, self.size.w, 0.0) } else { along(self.side, space.x, space.w, self.size.w, self.max_width) };
        let (y, h) = if self.height.is_some() && self.upright == Side::Stretch { along(Side::Center, space.y, space.h, self.size.h, 0.0) } else { along(self.upright, space.y, space.h, self.size.h, self.max_height) };
        self.bounds = Rect::new(x, y, w, h);
        let b = self.bounds;
        match &mut self.kind {
            Kind::Stack { spacing, across, children } => {
                let mut at = if *across { b.x } else { b.y };
                for child in children {
                    let size = child.outer();
                    if *across {
                        child.arrange(Rect::new(at, b.y, size.w, b.h), s);
                        at += size.w + *spacing;
                    } else {
                        child.arrange(Rect::new(b.x, at, b.w, size.h), s);
                        at += size.h + *spacing;
                    }
                }
            }
            Kind::Dock { right, fill } => {
                let width = right.outer().w;
                right.arrange(Rect::new(b.right() - width, b.y, width, b.h), s);
                fill.arrange(Rect::new(b.x, b.y, (b.w - width).max(0.0), b.h), s);
            }
            Kind::Column { children, .. } => {
                let mut at = b.y;
                for child in children {
                    let height = child.outer().h;
                    child.arrange(Rect::new(b.x, at, b.w, height), s);
                    at += height;
                }
            }
            Kind::Wrap { gap, children } => {
                let (mut x, mut y, mut row) = (0.0, 0.0, 0.0f64);
                for child in children {
                    let size = child.outer();
                    if x > 0.0 && x + size.w > b.w + 0.01 {
                        (x, y, row) = (0.0, y + row + *gap, 0.0);
                    }
                    child.arrange(Rect::new(b.x + x, b.y + y, size.w, size.h), s);
                    x += size.w + *gap;
                    row = row.max(size.h);
                }
            }
            Kind::Words(words) => {
                if words.center {
                    words.lay(b.w);
                }
            }
            Kind::Button { child, look, padding, .. } => {
                let edge = look.border.map_or(1.0, |b| b.0);
                child.arrange(b.deflate_sides(padding.left + edge, padding.top + edge, padding.right + edge, padding.bottom + edge), s);
            }
            Kind::Check { child, .. } => child.arrange(Rect::new(b.x + 28.0, b.y, (b.w - 28.0).max(0.0), b.h), s),
            Kind::Step { child, .. } => child.arrange(Rect::new(b.x + STEP_LEFT, b.y, (b.w - STEP_LEFT).max(0.0), b.h), s),
            Kind::Frame { child: Some(child), border, padding, .. } => {
                let edge = border.map_or(0.0, |b| b.0);
                child.arrange(b.deflate_sides(padding.left + edge, padding.top + edge, padding.right + edge, padding.bottom + edge), s);
            }
            Kind::Scroll { child, offset } => {
                let height = child.outer().h;
                *offset = offset.clamp(0.0, (height - b.h).max(0.0));
                child.arrange(Rect::new(b.x, b.y, b.w, height.max(b.h)), s);
            }
            Kind::Timeline(view) => view.width = b.w,
            _ => {}
        }
    }

    fn outer(&self) -> Size {
        Size::new(self.size.w + self.margin.left + self.margin.right, self.size.h + self.margin.top + self.margin.bottom)
    }

    /// The scroll bar, if there is something to scroll.
    pub fn bar(&self) -> Option<Bar> {
        let Kind::Scroll { child, offset } = &self.kind else { return None };
        let (b, length) = (self.bounds, child.bounds.h + child.margin.top + child.margin.bottom);
        let range = length - b.h;
        if range < 0.5 || b.h <= BAR * 2.0 {
            return None;
        }
        let track = Rect::new(b.right() - BAR, b.y, BAR, b.h);
        let space = b.h - BAR * 2.0;
        let thumb = (space * b.h / length).max(BAR.min(space));
        Some(Bar { track, thumb: Rect::new(track.x, b.y + BAR + (space - thumb) * (offset / range).clamp(0.0, 1.0), BAR, thumb), range })
    }

    /// Returns whether it moved.
    pub fn scroll_by(&mut self, by: f64, s: f64) -> bool {
        if let Kind::Field { editor, .. } = &self.kind {
            return editor.borrow_mut().scroll(by);
        }
        let range = self.bar().map_or(0.0, |b| b.range);
        let Kind::Scroll { offset, .. } = &mut self.kind else { return false };
        let new = round((*offset + by).clamp(0.0, range), s).clamp(0.0, range);
        std::mem::replace(offset, new) != new
    }

    /// Everything under a point, the outermost first, each with the point as it sees it.
    pub fn path_to(&self, p: Point, path: &mut Vec<(u32, Point)>) -> bool {
        if !self.bounds.contains(p) {
            return false;
        }
        path.push((self.id, p));
        if self.bar().is_some_and(|b| b.track.contains(p)) {
            return true;
        }
        let inside = match &self.kind {
            Kind::Scroll { offset, .. } => Point::new(p.x, p.y + offset),
            _ => p,
        };
        let _ = self.children().into_iter().rev().any(|c| c.path_to(inside, path));
        true
    }

    /// Whether it stops the mouse from reaching what is behind it.
    pub fn is_solid(&self) -> bool {
        matches!(self.kind, Kind::Button { .. } | Kind::Check { .. } | Kind::Combo { .. } | Kind::Frame { .. } | Kind::Scroll { .. } | Kind::Field { .. })
    }

    /// Where the text of a field is, inside of its edge.
    pub fn field_area(&self) -> Rect {
        self.bounds.deflate_sides(FIELD.left, FIELD.top, FIELD.right, FIELD.bottom)
    }

    // Selecting

    pub fn spot_at(&self, p: Point) -> Spot {
        let Kind::Selectable { parts, .. } = &self.kind else { return (0, 0) };
        let mut top = self.bounds.y;
        let last = parts.len().saturating_sub(1);
        for (i, part) in parts.iter().enumerate() {
            let Some((_, text)) = &part.laid else { continue };
            if p.y < top + part.height() || i == last {
                return (i, text.index_at(Point::new(p.x - self.bounds.x, p.y - top) - part.inside()));
            }
            top += part.height();
        }
        (0, 0)
    }

    pub fn word_at(&self, p: Point) -> Selection {
        let (i, at) = self.spot_at(p);
        let Kind::Selectable { parts, .. } = &self.kind else { return Selection::default() };
        let word = parts.get(i).and_then(|p| p.laid.as_ref()).map_or(0..0, |l| l.1.word_at(at));
        Selection { from: (i, word.start), to: (i, word.end) }
    }

    /// The line of the text, not of the screen.
    pub fn line_at(&self, p: Point) -> Selection {
        let (i, at) = self.spot_at(p);
        let Kind::Selectable { parts, .. } = &self.kind else { return Selection::default() };
        let text = parts.get(i).map_or("", |p| &*p.text);
        let from = text.get(..at).and_then(|t| t.rfind('\n')).map_or(0, |n| n + 1);
        let to = text.get(at..).and_then(|t| t.find('\n')).map_or(text.len(), |n| at + n);
        Selection { from: (i, from), to: (i, to) }
    }

    pub fn everything(&self) -> Selection {
        let Kind::Selectable { parts, .. } = &self.kind else { return Selection::default() };
        Selection { from: (0, 0), to: (parts.len().saturating_sub(1), parts.last().map_or(0, |p| p.text.len())) }
    }

    pub fn selection(&self) -> Selection {
        if let Kind::Selectable { selection, .. } = &self.kind { *selection } else { Selection::default() }
    }

    /// Returns whether that changes something.
    pub fn select(&mut self, new: Selection) -> bool {
        let Kind::Selectable { selection, .. } = &mut self.kind else { return false };
        std::mem::replace(selection, new) != new
    }

    pub fn selected_text(&self) -> String {
        let Kind::Selectable { parts, selection } = &self.kind else { return String::new() };
        let (from, to) = selection.ordered();
        let mut all = String::new();
        for (i, part) in parts.iter().enumerate().take(to.0 + 1).skip(from.0) {
            if i > from.0 {
                all.push('\n');
            }
            let start = if i == from.0 { from.1 } else { 0 };
            let end = if i == to.0 { to.1 } else { part.text.len() };
            all.push_str(part.text.get(start..end).unwrap_or_default());
        }
        all
    }

    // Drawing

    pub fn draw(&self, c: &mut Canvas, state: &State) {
        let b = self.bounds;
        if !c.visible().intersects(if matches!(self.kind, Kind::Frame { shadow: true, .. }) { b.inflate(50.0) } else { b.inflate(8.0) }) {
            return;
        }
        let over = state.over == Some(self.id);
        let pressed = state.pressed == Some(self.id);
        match &self.kind {
            Kind::Words(words) => {
                if let Some((_, text)) = &words.laid {
                    c.text(text, Point::new(b.x, b.y + ((b.h - text.height()) / 2.0).max(0.0).floor()));
                }
            }
            Kind::Selectable { parts, selection } => {
                let (from, to) = selection.ordered();
                let (mut top, seen) = (b.y, c.visible());
                for (i, part) in parts.iter().enumerate() {
                    let Some((_, text)) = &part.laid else { continue };
                    let height = part.height();
                    if top < seen.bottom() && top + height > seen.y {
                        let at = Point::new(b.x, top) + part.inside();
                        if let Some(back) = part.back {
                            c.rect(back, None, Rect::new(b.x, top + part.gap, b.w, height - part.gap), 8.0, 8.0);
                        }
                        if !part.mark.is_empty() {
                            let mark = Text::new(&part.mark, part.size, ACCENT, Weight::SemiBold, part.indent);
                            c.text(&mark, at - Point::new(mark.width() + 6.0, 0.0));
                        }
                        if from != to && i >= from.0 && i <= to.0 {
                            let start = if i == from.0 { from.1 } else { 0 };
                            let end = if i == to.0 { to.1 } else { part.text.len() };
                            for area in text.selection(start..end) {
                                c.fill_rect(ACCENT, area.translate(at));
                            }
                        }
                        c.text(text, at);
                    }
                    top += height;
                }
            }
            Kind::Button { child, look, .. } => {
                let fill = if pressed && over { look.pressed } else if over { look.over } else { look.fill };
                let draw = |c: &mut Canvas| {
                    match look.border {
                        Some((width, color)) => {
                            // The background reaches under the border.
                            c.rect(fill, None, b, 10.0, 10.0);
                            c.rect(Color::TRANSPARENT, Some(Pen::new(color, width)), b.deflate(width / 2.0), 10.0 - width / 2.0, 10.0 - width / 2.0);
                        }
                        // Half of the invisible border around it
                        None => c.rect(fill, None, b.deflate(0.5), 9.5, 9.5),
                    }
                    child.draw(c, state);
                };
                if self.beats {
                    // A ring that spreads and fades. It stays off the buttons beside it.
                    let part = (state.beat / BEAT_MOVES).min(1.0);
                    let ring = Color::hex("#22C55E").with_alpha(((1.0 - part) * 255.0) as u8);
                    c.rect(Color::TRANSPARENT, Some(Pen::new(ring, 3.0)), b.inflate(part * 5.0), 10.0 + part * 5.0, 10.0 + part * 5.0);
                }
                let scale = if pressed && over { 0.98 } else if self.beats { beat_scale(state.beat) } else { 1.0 };
                if scale != 1.0 {
                    let middle = b.center();
                    let m = Matrix::translate(-middle.x, -middle.y) * Matrix::scale(scale, scale) * Matrix::translate(middle.x, middle.y);
                    c.with_transform(m, draw);
                } else {
                    draw(c);
                }
            }
            Kind::Check { child, on, .. } => {
                let square = Rect::new(b.x, b.y + 6.0 + ((b.h - 32.0) / 2.0).max(0.0).floor(), 20.0, 20.0);
                if *on {
                    c.rect(if over { Color::hex("#DF5686") } else { ACCENT }, None, square, 3.0, 3.0);
                    let tick = PathBuilder::new().begin(square.top_left() + Point::new(4.4, 10.2), false).line_to(square.top_left() + Point::new(8.2, 13.9)).line_to(square.top_left() + Point::new(15.6, 6.3)).end(false).build();
                    c.geometry(Color::TRANSPARENT, Some(Pen::new(Color::WHITE, 1.1)), &tick);
                } else {
                    let color = if over { Color::BLACK } else { Color::hex("#666666") };
                    c.rect(if over && pressed { Color::hex("#CCCCCC") } else { Color::WHITE }, Some(Pen::new(color, 1.0)), square.deflate(0.5), 2.5, 2.5);
                }
                child.draw(c, state);
            }
            Kind::Combo { items, chosen, .. } => {
                let color = if over { Color::hex("#333333") } else { Color::hex("#666666") };
                c.rect(Color::WHITE, Some(Pen::new(color, 1.0)), b.deflate(0.5), 2.5, 2.5);
                if let Some(item) = items.get(*chosen) {
                    combo_text(c, item, b);
                }
                let at = Point::new(b.right() - 20.5, b.y + 13.5);
                let arrow = PathBuilder::new().begin(at, false).line_to(at + Point::new(5.75, 5.75)).line_to(at + Point::new(11.5, 0.0)).end(false).build();
                c.geometry(Color::TRANSPARENT, Some(Pen::new(Color::hex("#333333"), 1.0)), &arrow);
            }
            Kind::Frame { child, fill, border, radius, shadow, .. } => {
                if *shadow {
                    c.shadow(b, *radius, 34.0, 10.0, Color::hex("#40C0306F"));
                }
                match border {
                    Some((width, color)) => c.rect(*fill, Some(Pen::new(*color, *width)), b.deflate(width / 2.0), radius - width / 2.0, radius - width / 2.0),
                    None => c.rect(*fill, None, b, *radius, *radius),
                }
                if let Some(child) = child {
                    child.draw(c, state);
                }
            }
            Kind::Scroll { child, offset } => {
                c.with_clip(b, |c| c.with_transform(Matrix::translate(0.0, -offset), |c| child.draw(c, state)));
                self.draw_bar(c, state);
            }
            Kind::Field { editor, hint, .. } => {
                let focus = state.focus == Some(self.id);
                let (width, color) = if focus { (2.0, ACCENT) } else { (1.0, Color::hex(if over { "#7A3F60" } else { "#C9A3B5" })) };
                c.rect(Color::WHITE, Some(Pen::new(color, width)), b.deflate(width / 2.0), 9.5, 9.5);
                editor.borrow().draw(c, self.field_area(), hint, focus && state.active);
            }
            Kind::Mood(mood) => label::draw_mood(c, Point::new(b.x + 10.0, b.y + 10.0), *mood),
            Kind::Shares(parts) => {
                const GAP: f64 = 2.0;
                const LEAST: f64 = 5.0;
                let parts: Vec<_> = parts.iter().filter(|p| p.0 > 0.0).collect();
                let room = b.w - GAP * parts.len().saturating_sub(1) as f64 - LEAST * parts.len() as f64;
                let mut x = b.x;
                for (share, color) in parts {
                    let wide = LEAST + room.max(0.0) * share;
                    c.rect(*color, None, Rect::new(x, b.y, wide, b.h), 4.0, 4.0);
                    x += wide + GAP;
                }
            }
            Kind::Dot(color) => c.ellipse(*color, None, Point::new(b.x + 4.0, b.y + 4.0), 4.0, 4.0),
            Kind::Steps(steps) => label::draw_steps(c, Point::new(b.x + 4.0, b.y + 4.0), steps),
            Kind::Step { child, state: step, is_first, is_last } => {
                draw_mark(c, b, *step, *is_first, *is_last);
                child.draw(c, state);
            }
            Kind::Icon(icon, color) => c.with_transform(Matrix::translate(b.x, b.y), |c| draw_icon(c, *icon, *color)),
            Kind::Tick(on) => {
                c.rect(if *on { ACCENT } else { Color::WHITE }, None, b, 4.0, 4.0);
                if *on {
                    let tick = PathBuilder::new().begin(b.top_left() + Point::new(3.4, 7.2), false).line_to(b.top_left() + Point::new(5.9, 9.7)).line_to(b.top_left() + Point::new(10.6, 4.6)).end(false).build();
                    c.geometry(Color::TRANSPARENT, Some(Pen::new(Color::WHITE, 1.8).round()), &tick);
                }
            }
            Kind::Switch(on) => {
                let (fill, knob, x) = if let Some(knob) = *on { (Color::WHITE, knob, b.right() - 8.0) } else { (Color::hex("#C9A3B5"), Color::WHITE, b.x + 8.0) };
                c.rect(fill, None, b, 8.0, 8.0);
                c.ellipse(knob, None, Point::new(x, b.y + 8.0), 5.5, 5.5);
            }
            Kind::Preview(figure) => c.with_transform(Matrix::translate(b.x, b.y), |c| figure.draw(c)),
            Kind::Timeline(view) => c.with_transform(Matrix::translate(b.x, b.y), |c| view.draw(c)),
            _ => {
                for child in self.children() {
                    child.draw(c, state);
                }
            }
        }
        if state.focus == Some(self.id) && !matches!(self.kind, Kind::Field { .. }) {
            c.rect(Color::TRANSPARENT, Some(Pen::new(Color::BLACK, 2.0)), b, 0.0, 0.0);
        }
    }

    fn draw_bar(&self, c: &mut Canvas, state: &State) {
        let Some(bar) = self.bar() else { return };
        let Some((_, held)) = state.bar.filter(|b| b.0 == self.id) else {
            c.fill_rect(Color::hex("#7A7A7A"), Rect::new(bar.track.right() - 4.0, bar.thumb.y, 2.0, bar.thumb.h));
            return;
        };
        c.fill_rect(Color::hex("#E8E8E8"), bar.track);
        c.fill_rect(if held { Color::hex("#5C5C5C") } else { Color::hex("#8C8C8C") }, bar.thumb);
        let mut arrow = |y: f64, tip: f64| {
            let x = bar.track.x + 8.0;
            let shape = PathBuilder::new().begin(Point::new(x - 3.5, y), false).line_to(Point::new(x, y + tip)).line_to(Point::new(x + 3.5, y)).end(false).build();
            c.geometry(Color::TRANSPARENT, Some(Pen::new(Color::hex("#5C5C5C"), 1.0)), &shape);
        };
        arrow(bar.track.y + 10.0, -3.5);
        arrow(bar.track.bottom() - 10.0, 3.5);
    }
}

/// The button grows and shrinks once with each beat, and then rests.
fn beat_scale(beat: f64) -> f64 {
    let part = if beat < 0.2 { beat / 0.2 } else { ((0.45 - beat) / 0.25).max(0.0) };
    1.0 + 0.06 * part * part * (3.0 - 2.0 * part)
}

/// The mark of a step in its area, and its piece of the line, which goes on in the areas above and below.
fn draw_mark(c: &mut Canvas, b: Rect, state: Option<StepState>, is_first: bool, is_last: bool) {
    const LINE: Color = Color::hex("#E8C6D5");
    let at = Point::new(b.x + 10.0, b.y + STEP_MIDDLE);
    let green = label::mood(Mood::Good).0;
    // The steps that are folded above are done, and only their line is the first. Those below are still to come.
    let is_past = state == Some(StepState::Done) || (state.is_none() && is_first);
    let mut line = |from: f64, to: f64, color| c.line(Pen::new(color, 2.0), Point::new(at.x, from), Point::new(at.x, to));
    if !is_first {
        line(b.y, at.y - 9.0, if is_past || state == Some(StepState::Now) { green } else { LINE });
    }
    if !is_last {
        line(at.y + 9.0, b.bottom(), if is_past { green } else { LINE });
    }
    match state {
        Some(StepState::Done) => label::draw_mood(c, at, Mood::Good),
        Some(StepState::Now) => {
            let blue = label::mood(Mood::Calm).0;
            c.ellipse(Color::TRANSPARENT, Some(Pen::new(blue, 2.0)), at, 9.0, 9.0);
            c.ellipse(blue, None, at, 5.0, 5.0);
        }
        Some(StepState::Next) => c.ellipse(Color::TRANSPARENT, Some(Pen::hex("#A8718E", 2.0)), at, 8.0, 8.0),
        Some(StepState::Guess) => {
            let mut dashes = PathBuilder::new();
            for i in 0..8 {
                let on_ring = |part: f64| at + Point::new(part.cos(), part.sin()) * 8.0;
                let from = f64::from(i) * std::f64::consts::FRAC_PI_4;
                dashes.begin(on_ring(from), false).line_to(on_ring(from + 0.22)).line_to(on_ring(from + 0.44)).end(false);
            }
            c.geometry(Color::TRANSPARENT, Some(Pen::hex("#BD8FA6", 1.6)), &dashes.build());
        }
        None => {
            for y in [-5.0, 0.0, 5.0] {
                c.ellipse(if is_past { green } else { Color::hex("#B98AA2") }, None, Point::new(at.x, at.y + y), 1.6, 1.6);
            }
        }
    }
}

/// In a square of 25.
fn draw_icon(c: &mut Canvas, icon: Icon, color: Color) {
    let p = Point::new;
    match icon {
        Icon::Chip => {
            // The same shape as on the page in T3 Code (`plugin/page/index.html`), there in a square of 24.
            c.with_transform(Matrix::scale(25.0 / 24.0, 25.0 / 24.0), |c| {
                let pen = Pen::new(color, 1.4).round();
                for at in [8.0, 16.0] {
                    for (from, to) in [(0.2, 2.2), (21.8, 23.8)] {
                        c.line(pen, p(at, from), p(at, to));
                        c.line(pen, p(from, at), p(to, at));
                    }
                }
                c.rect(Color::TRANSPARENT, Some(pen), Rect::new(2.2, 2.2, 19.6, 19.6), 4.5, 4.5);
                // A brain from above: the line between its halves, the bumps of each, and two folds.
                let mut brain = PathBuilder::new();
                for side in [-1.0, 1.0] {
                    let p = |x: f64, y: f64| Point::new(12.0 + side * x, y);
                    brain.begin(p(0.0, 5.95), false);
                    for [a, b, c, d, x, y] in [[0.45, 4.16, 3.15, 3.94, 3.92, 5.84], [5.94, 5.95, 6.83, 7.97, 5.94, 9.54], [7.84, 10.54, 7.84, 13.23, 6.16, 14.24],
                        [6.72, 16.37, 5.15, 18.05, 3.36, 17.82], [2.69, 19.84, 0.34, 19.84, 0.0, 18.05]] {
                        brain.cubic_to(p(a, b), p(c, d), p(x, y));
                    }
                    brain.line_to(p(0.0, 5.95)).end(false);
                    brain.begin(p(2.35, 8.86), false).cubic_to(p(2.91, 9.98), p(4.14, 10.32), p(5.71, 9.65)).end(false);
                    brain.begin(p(2.46, 14.91), false).cubic_to(p(2.91, 13.79), p(4.26, 13.34), p(5.94, 14.13)).end(false);
                }
                c.geometry(Color::TRANSPARENT, Some(pen), &brain.build());
            });
        }
        Icon::Bulb => c.with_transform(Matrix::scale(25.0 / 24.0, 25.0 / 24.0), |c| {
            let pen = Pen::new(color, 1.6).round();
            let mut glass = PathBuilder::new();
            glass.begin(p(9.0, 17.0), false);
            for [a, b, d, e, x, y] in [[9.0, 14.5, 5.5, 13.5, 5.5, 9.5], [5.5, 5.8, 8.4, 3.0, 12.0, 3.0], [15.6, 3.0, 18.5, 5.8, 18.5, 9.5], [18.5, 13.5, 15.0, 14.5, 15.0, 17.0]] {
                glass.cubic_to(p(a, b), p(d, e), p(x, y));
            }
            c.geometry(Color::TRANSPARENT, Some(pen), &glass.end(true).build());
            c.line(pen, p(9.8, 20.4), p(14.2, 20.4));
        }),
    }
}

/// An entry of a combo box, in the box or in its list.
pub fn combo_text(c: &mut Canvas, item: &str, row: Rect) {
    let text = Text::new(item, 13.0, Color::BLACK, Weight::Regular, (row.w - 44.0).max(0.0));
    c.text(&text, Point::new(row.x + 12.0, (row.y + (row.h - text.height()) / 2.0).floor()));
}

// Small building blocks

pub fn text(text: &str, size: f64, color: Color, weight: Weight) -> Node {
    Node::new(Kind::Words(Words::new(text, size, color, weight))).upright(Side::Center)
}

pub fn centered(text: &str, size: f64, color: Color, weight: Weight) -> Node {
    let mut words = Words::new(text, size, color, weight);
    words.center = true;
    Node::new(Kind::Words(words)).upright(Side::Center)
}

pub fn selectable(text: &str, size: f64, mono: bool) -> Node {
    let mut words = Words::new(text, size, INK, Weight::Regular);
    words.mono = mono;
    selectable_parts(vec![words])
}

pub fn selectable_parts(parts: Vec<Words>) -> Node {
    Node::new(Kind::Selectable { parts, selection: Selection::default() })
}

pub fn column(spacing: f64, children: Vec<Node>) -> Node {
    Node::new(Kind::Stack { spacing, across: false, children })
}

pub fn row(spacing: f64, children: Vec<Node>) -> Node {
    Node::new(Kind::Stack { spacing, across: true, children })
}

pub fn dock(right: Node, fill: Node) -> Node {
    Node::new(Kind::Dock { right: Box::new(right), fill: Box::new(fill) })
}

pub fn scroll(child: Node) -> Node {
    Node::new(Kind::Scroll { child: Box::new(child), offset: 0.0 })
}

pub fn check(label: &str, on: bool, act: Act) -> Node {
    Node::new(Kind::Check { child: Box::new(text(label, 13.0, INK, Weight::Regular)), on, act })
}

pub const PLAIN: Look = Look { fill: Color::hex("#FFE9EE"), over: Color::hex("#FFDCE5"), pressed: Color::hex("#FFCEDB"), border: None };
pub const PRIMARY: Look = Look { fill: ACCENT, over: Color::hex("#A81C4D"), pressed: Color::hex("#8E1640"), border: None };

pub fn button(label: &str, act: Act) -> Node {
    button_with(text(label, 13.0, INK, Weight::SemiBold), PLAIN, Edges::both(14.0, 7.0), act)
}

pub fn primary_button(label: &str, act: Act) -> Node {
    button_with(text(label, 13.0, Color::WHITE, Weight::SemiBold), PRIMARY, Edges::both(14.0, 7.0), act)
}

pub fn button_with(child: Node, look: Look, padding: Edges, act: Act) -> Node {
    Node::new(Kind::Button { child: Box::new(child), look, padding, act }).side(Side::Left).upright(Side::Center)
}

pub fn frame(child: Node, fill: Color, border: Option<(f64, Color)>, radius: f64, padding: Edges) -> Node {
    Node::new(Kind::Frame { child: Some(Box::new(child)), fill, border, radius, padding, shadow: false })
}
