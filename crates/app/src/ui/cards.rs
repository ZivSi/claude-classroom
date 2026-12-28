//! Everything that floats above the room: where it is, and what the mouse and the keys do there.

use super::field;
use super::node::{combo_text, Kept, Kind, Node, Selection, State, BAR, BEAT_MOVES};
use super::window::{Cursor, Key, MouseButton};
use crate::main_window::Act;
use crate::timeline_view::TimelineView;
use classroom_gfx::{Canvas, Color, Pen, Point, Rect, Size, Text, Weight};
use std::time::{Duration, Instant};

/// From back to front.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Layer {
    Header,
    /// Something is wrong, and the place below the header belongs to the small Claude.
    Problem,
    Empty,
    Details,
    Timeline,
    Connect,
    Settings,
}

const LAYERS: [Layer; 7] = [Layer::Header, Layer::Problem, Layer::Empty, Layer::Details, Layer::Timeline, Layer::Connect, Layer::Settings];

/// The height of an entry in a list or menu.
const ROW: f64 = 28.0;
/// From one beat of a button to the next.
const BEAT: Duration = Duration::from_millis(1600);

type Target = (Layer, u32);

#[derive(Clone, Copy)]
enum Drag {
    /// A scroll bar, with the place on its thumb.
    Bar(Target, f64),
    /// Selecting, with what the first click selected.
    Text(Target, Selection),
    /// Selecting in a field.
    Field(Target),
}

enum Popup {
    Combo { target: Target, box_: Rect, items: Vec<String>, chosen: usize, over: Option<usize>, act: fn(usize) -> Act },
    /// "Copy" and the like. An entry without anything to do is grey.
    Menu { layer: Layer, at: Point, items: Vec<(&'static str, &'static str, Option<Done>)>, over: Option<usize> },
}

/// What the window has to do.
pub enum Done {
    Act(Act, Layer, u32),
    /// A row of the timeline was clicked.
    Row(String),
    /// What to say about the place in the timeline.
    Pointed(Option<String>),
    Copy(String),
    /// Also removes it from the field.
    Cut(String),
    /// Into the field that is written in.
    Paste,
}

pub struct Cards {
    trees: [Option<Node>; 7],
    size: Size,
    scale: f64,
    pointer: Option<Point>,
    over: Option<Target>,
    pressed: Option<Target>,
    focus: Option<Target>,
    /// Text in which something may be selected.
    selected: Option<Target>,
    bar: Option<Target>,
    drag: Option<Drag>,
    popup: Option<Popup>,
    tip: Option<(Instant, Point, &'static str)>,
    tip_drawn: bool,
    /// Where the person has just clicked. No hint comes over the answer to that until the mouse goes on.
    clicked: Option<Point>,
    clicks: (Option<Instant>, Point, u32),
    /// What the first of several quick clicks at one place was for.
    first: Option<Act>,
    in_timeline: bool,
    /// The window gets the keys.
    active: bool,
    /// Whether the last picture shows the caret.
    caret_drawn: bool,
    /// Since when a button beats, and when that needs the next picture.
    beats: Option<Instant>,
    beat_at: Option<Instant>,
    /// The buttons that answer a question: where they are in the picture, and since when.
    answers: Vec<(Act, Rect, Instant)>,
    /// A mouse button is down on the details card, so its buttons must not be exchanged now.
    pub pressing: bool,
    pub dirty: bool,
}

impl Cards {
    pub fn new() -> Self {
        Cards {
            trees: Default::default(), size: Size::new(1.0, 1.0), scale: 1.0, pointer: None, over: None, pressed: None, focus: None, selected: None, bar: None, drag: None,
            popup: None, tip: None, tip_drawn: false, clicked: None, clicks: (None, Point::new(0.0, 0.0), 0), first: None, in_timeline: false, active: true, caret_drawn: false, beats: None, beat_at: None, answers: Vec::new(), pressing: false, dirty: true,
        }
    }

    pub fn is_open(&self, layer: Layer) -> bool {
        self.tree(layer).is_some()
    }

    fn tree(&self, layer: Layer) -> Option<&Node> {
        self.trees[layer as usize].as_ref()
    }

    fn node(&self, (layer, id): Target) -> Option<&Node> {
        self.tree(layer)?.find(id)
    }

    fn node_mut(&mut self, (layer, id): Target) -> Option<&mut Node> {
        self.trees[layer as usize].as_mut()?.find_mut(id)
    }

    /// Changes the content of a card, or closes it. With `stay`, it stays scrolled where it was, and the same button stays pressed or chosen.
    pub fn set(&mut self, layer: Layer, tree: Option<Node>, stay: bool) {
        // Whoever writes goes on writing in the new card.
        let written = self.focus.filter(|t| t.0 == layer).and_then(|t| self.editor(t));
        let offset = if stay { self.tree(layer).and_then(outer_scroll) } else { None };
        let held = [self.pressed, self.focus].map(|t| t.filter(|t| stay && t.0 == layer).and_then(|t| stop(&self.node(t)?.kind)));
        let mut kept = Kept::default();
        if let Some(old) = self.tree(layer).filter(|_| stay) {
            old.list_kept(false, &mut kept);
        }
        for target in [&mut self.over, &mut self.pressed, &mut self.focus, &mut self.selected, &mut self.bar] {
            if target.is_some_and(|t| t.0 == layer) {
                *target = None;
            }
        }
        if matches!(&self.drag, Some(Drag::Bar(t, _) | Drag::Text(t, _) | Drag::Field(t)) if t.0 == layer) {
            self.drag = None;
        }
        let goes = match &self.popup {
            Some(Popup::Combo { target, .. }) => target.0 == layer,
            // A card can change under its menu, but takes it along when it closes.
            Some(Popup::Menu { layer: own, .. }) => *own == layer && tree.is_none(),
            None => false,
        };
        if goes {
            self.popup = None;
        }
        let top = self.top();
        let comes_or_goes = self.is_open(layer) != tree.is_some();
        self.trees[layer as usize] = tree;
        if let Some(tree) = &mut self.trees[layer as usize] {
            tree.number(&mut 0);
            self.selected = tree.take_kept(&mut kept).map(|id| (layer, id)).or(self.selected);
            self.focus = self.focus.or(written.and_then(|e| Some((layer, tree.field(&e)?))));
            let mut ids = Vec::new();
            tree.stops(&mut ids);
            let same = |held: &Act| ids.iter().find(|id| tree.find(**id).and_then(|n| stop(&n.kind)).as_ref() == Some(held));
            let again = held.map(|held| Some((layer, *same(&held?)?)));
            (self.pressed, self.focus) = (self.pressed.or(again[0]), self.focus.or(again[1]));
        }
        let has_beat = self.trees.iter().flatten().any(Node::has_beat);
        self.beats = has_beat.then(|| self.beats.unwrap_or_else(Instant::now));
        self.place(layer);
        // A header with a message can be higher than usual, and a card in the middle makes room for the one at the side.
        if self.top() != top || (layer == Layer::Details && comes_or_goes) {
            LAYERS.into_iter().skip(1).for_each(|below| self.place(below));
        }
        if let (Some(offset), Some(tree)) = (offset, &mut self.trees[layer as usize]) {
            scroll_outer(tree, offset, self.scale);
        }
        self.dirty = true;
        self.look_again();
    }

    /// What is typed goes into this field from now on.
    pub fn write_in(&mut self, layer: Layer, editor: &field::Shared) {
        if let Some(id) = self.tree(layer).and_then(|tree| tree.field(editor)) {
            editor.borrow_mut().wake();
            (self.focus, self.dirty) = (Some((layer, id)), true);
        }
    }

    pub fn resize(&mut self, size: Size, scale: f64) {
        (self.size, self.scale) = (size, scale);
        self.popup = None;
        for layer in LAYERS {
            self.place(layer);
        }
        self.dirty = true;
    }

    /// Where the space below the header begins. Always at the same place, unless a message there needs more.
    pub fn top(&self) -> f64 {
        self.tree(Layer::Header).map_or(0.0, |tree| tree.bounds.bottom() + 8.0).max(92.0)
    }

    /// Lays a card out again after its content has changed.
    pub fn place(&mut self, layer: Layer) {
        let (size, s, top) = (self.size, self.scale, self.top());
        let details = self.tree(Layer::Details).map(|tree| tree.bounds.x);
        let Some(tree) = &mut self.trees[layer as usize] else { return };
        match layer {
            Layer::Header => {
                let space = Size::new((size.w - 56.0).max(0.0), size.h);
                let height = tree.measure(space, s).h;
                tree.arrange(Rect::new(28.0, 20.0, space.w, height), s);
            }
            // At the bottom left, beside the card.
            Layer::Problem => {
                let wants = tree.measure(Size::new((size.w - 456.0).clamp(0.0, 480.0), size.h), s);
                tree.arrange(Rect::new(20.0, (size.h - wants.h - 14.0).max(0.0), wants.w, wants.h), s);
            }
            Layer::Empty => {
                let wants = tree.measure(size, s);
                tree.arrange(Rect::new((size.w - wants.w) / 2.0, (size.h - wants.h) / 2.0, wants.w, wants.h), s);
            }
            _ => {
                let space = Rect::new(24.0, top, (size.w - 48.0).max(0.0), (size.h - top - 24.0).max(0.0));
                let wants = tree.measure(space.size(), s);
                let middle = space.x + (space.w - wants.w) / 2.0;
                let x = match details {
                    _ if layer == Layer::Details => space.right() - wants.w,
                    // Beside the card of a session, where there is room for both.
                    Some(left) if left - 16.0 - wants.w >= space.x => middle.min(left - 16.0 - wants.w),
                    _ => middle,
                };
                let y = if matches!(layer, Layer::Connect | Layer::Settings) { space.y + (space.h - wants.h) / 2.0 } else { space.y };
                tree.arrange(Rect::new(x, y, wants.w, wants.h), s);
            }
        }
    }

    /// The timeline, if it is open.
    pub fn timeline(&mut self) -> Option<&mut TimelineView> {
        self.trees[Layer::Timeline as usize].as_mut()?.timeline()
    }

    /// Changes the text of a button.
    pub fn set_label(&mut self, layer: Layer, id: u32, label: &str) {
        if let Some(node) = self.node_mut((layer, id)) {
            node.relabel(label);
            self.place(layer);
            self.dirty = true;
        }
    }

    /// Shows the new times of the steps on a card, and leaves all the rest as it is.
    pub fn renew_steps(&mut self, layer: Layer, new: &Node) {
        if self.trees[layer as usize].as_mut().is_some_and(|tree| tree.renew_steps(new)) {
            self.place(layer);
            self.dirty = true;
        }
    }

    /// Changes a line of text in a card that is a column.
    pub fn set_line(&mut self, layer: Layer, line: usize, text: &str) {
        let Some(Kind::Frame { child: Some(child), .. }) = self.trees[layer as usize].as_mut().map(|t| &mut t.kind) else { return };
        let Kind::Column { children, .. } = &mut child.kind else { return };
        if children.get_mut(line).is_some_and(|n| n.set_text(text)) {
            self.place(layer);
            self.dirty = true;
        }
    }

    // Writing

    fn editor(&self, target: Target) -> Option<field::Shared> {
        match &self.node(target)?.kind {
            Kind::Field { editor, .. } => Some(editor.clone()),
            _ => None,
        }
    }

    /// The field that gets what is typed.
    fn written(&self) -> Option<(Target, field::Shared)> {
        self.focus.and_then(|t| Some((t, self.editor(t)?)))
    }

    /// After every change: the field grows with its text, and the caret stays in view.
    fn edited(&mut self, target: Target) {
        self.place(target.0);
        if let Some(editor) = self.editor(target) {
            editor.borrow_mut().show_caret();
        }
        self.bring_into_view(target);
        self.dirty = true;
    }

    /// Typed or pasted. Without a field to write in, nothing happens.
    pub fn write(&mut self, text: &str) {
        self.active = true;
        if let Some((target, editor)) = self.written().filter(|_| self.popup.is_none()) {
            editor.borrow_mut().insert(text);
            self.edited(target);
        }
    }

    /// Removes what is selected in the field.
    pub fn erase(&mut self) {
        if let Some((target, editor)) = self.written() {
            editor.borrow_mut().erase();
            self.edited(target);
        }
    }

    /// Where the caret is in the window, for input methods.
    pub fn caret(&self) -> Option<Point> {
        let (target, editor) = self.written()?;
        let area = self.node(target)?.field_area();
        let caret = editor.borrow().caret();
        Some(Point::new(area.x + caret.x, area.y + caret.bottom() - self.scrolled(target)))
    }

    /// A point in the window, as the field sees it.
    fn in_field(&self, target: Target, p: Point) -> Point {
        let area = self.node(target).map_or(Rect::new(0.0, 0.0, 0.0, 0.0), Node::field_area);
        Point::new(p.x - area.x, p.y + self.scrolled(target) - area.y)
    }

    pub fn activated(&mut self) {
        self.active = true;
        if let Some((_, editor)) = self.written() {
            editor.borrow_mut().wake();
            self.dirty = true;
        }
    }

    /// Whether the caret is there now, and when that changes.
    fn blink(&self) -> (bool, Option<Instant>) {
        self.written().filter(|_| self.active).map_or((false, None), |(_, e)| e.borrow().blink())
    }

    // The mouse

    /// What is under a point, the outermost first. None if only the room is there.
    fn path_at(&self, p: Point) -> Option<(Layer, Vec<(u32, Point)>)> {
        for layer in LAYERS.into_iter().rev() {
            let Some(tree) = self.tree(layer) else { continue };
            let mut path = Vec::new();
            if tree.path_to(p, &mut path) && path.iter().any(|(id, _)| tree.find(*id).is_some_and(Node::is_solid)) {
                return Some((layer, path));
            }
        }
        None
    }

    /// Finds what is under the mouse now.
    fn look_again(&mut self) {
        if let Some(p) = self.pointer {
            self.moved(p);
        }
    }

    /// Returns whether the mouse is on a card, or holds something of it, and what to do.
    pub fn moved(&mut self, p: Point) -> (bool, Option<Done>) {
        self.pointer = Some(p);
        if let Some(drag) = self.drag {
            self.drag_to(drag, p);
            return (true, None);
        }
        if let Some(popup) = &mut self.popup {
            match popup {
                Popup::Combo { box_, items, over, .. } => {
                    let new = item_at(list_rect(*box_, items.len(), self.size), items.len(), p);
                    if new.is_some() && *over != new {
                        *over = new;
                        self.dirty = true;
                    }
                }
                Popup::Menu { at, items, over, .. } => {
                    let new = item_at(menu_rect(*at, items.len(), self.size), items.len(), p);
                    self.dirty |= std::mem::replace(over, new) != new;
                }
            }
            return (true, None);
        }
        let found = self.path_at(p);
        let (mut over, mut bar, mut tip, mut row) = (None, None, None, None);
        if let Some((layer, path)) = &found {
            for (id, at) in path {
                let Some(node) = self.node((*layer, *id)) else { continue };
                tip = node.tip.or(tip);
                match node.kind {
                    Kind::Button { .. } | Kind::Check { .. } | Kind::Combo { .. } | Kind::Selectable { .. } | Kind::Field { .. } => over = Some((*layer, *id)),
                    Kind::Timeline(_) => row = Some(Point::new(at.x - node.bounds.x, at.y - node.bounds.y)),
                    Kind::Scroll { .. } if node.bar().is_some_and(|b| b.track.contains(*at)) => bar = Some((*layer, *id)),
                    _ => {}
                }
            }
        }
        if self.pressed.is_some() && self.pressed != over {
            over = None;
        }
        self.dirty |= std::mem::replace(&mut self.over, over) != over;
        self.dirty |= std::mem::replace(&mut self.bar, bar) != bar;
        self.clicked = self.clicked.filter(|at| at.distance(p) < 5.0);
        match (tip.filter(|_| self.clicked.is_none()), &self.tip) {
            (None, Some(_)) => {
                self.tip = None;
                self.dirty = true;
            }
            (Some(text), None) => self.tip = Some((Instant::now() + Duration::from_millis(400), p, text)),
            // From one button straight to the next: its hint is there at once if the other one was.
            (Some(text), Some((at, _, old))) if text != *old => {
                self.tip = Some(((*at).max(Instant::now()), p, text));
                (self.tip_drawn, self.dirty) = (false, true);
            }
            (Some(_), Some((at, ..))) if *at > Instant::now() => {
                if let Some(tip) = &mut self.tip {
                    tip.1 = p;
                }
            }
            _ => {}
        }
        let mut done = None;
        if row.is_some() || self.in_timeline {
            self.in_timeline = row.is_some();
            let mut moved = false;
            if let Some(view) = self.timeline() {
                moved = view.point(row);
                done = Some(Done::Pointed(view.describe()));
            }
            self.dirty |= moved;
        }
        (found.is_some(), done)
    }

    fn drag_to(&mut self, drag: Drag, p: Point) {
        let scale = self.scale;
        match drag {
            // Bars inside of other bars are not dragged far enough for the scrolling around them to matter.
            Drag::Bar(target, grab) => {
                let Some(node) = self.node_mut(target) else { return };
                let Some(bar) = node.bar() else { return };
                let space = bar.track.h - BAR * 2.0 - bar.thumb.h;
                let by = if space > 0.0 { (p.y - grab - bar.thumb.y) / space * bar.range } else { 0.0 };
                self.dirty |= node.scroll_by(by, scale);
            }
            Drag::Text(target, first) => {
                let shift = self.scrolled(target);
                let Some(node) = self.node_mut(target) else { return };
                let spot = node.spot_at(Point::new(p.x, p.y + shift));
                let new = if spot < first.from { Selection { from: first.to, to: spot } } else { Selection { from: first.from, to: spot.max(first.to) } };
                self.dirty |= node.select(new);
            }
            Drag::Field(target) => {
                let Some(editor) = self.editor(target) else { return };
                let p = self.in_field(target, p);
                let mut editor = editor.borrow_mut();
                editor.drag(p);
                editor.show_caret();
                self.dirty = true;
            }
        }
    }

    /// The mouse left the window.
    pub fn left(&mut self) -> Option<Done> {
        self.pointer = None;
        self.dirty |= self.over.is_some() || self.bar.is_some() || self.tip.is_some();
        (self.over, self.bar, self.tip) = (None, None, None);
        if !std::mem::take(&mut self.in_timeline) {
            return None;
        }
        if let Some(view) = self.timeline() {
            view.point(None);
        }
        self.dirty = true;
        Some(Done::Pointed(None))
    }

    /// How far everything around it is scrolled.
    fn scrolled(&self, (layer, id): Target) -> f64 {
        self.tree(layer).and_then(|t| t.scrolled(id)).unwrap_or(0.0)
    }

    /// Returns whether the click was on a card, and what to do.
    pub fn press(&mut self, p: Point, button: MouseButton, shift: bool) -> (bool, Option<Done>) {
        self.pointer = Some(p);
        (self.tip, self.clicked) = (None, Some(p));
        self.dirty = true;
        if let Some(popup) = self.popup.take() {
            // A click elsewhere only closes it.
            match popup {
                Popup::Combo { target, box_, items, act, .. } => {
                    if let Some(i) = item_at(list_rect(box_, items.len(), self.size), items.len(), p) {
                        return (true, Some(Done::Act(act(i), target.0, target.1)));
                    }
                }
                Popup::Menu { at, mut items, .. } => {
                    let count = items.len();
                    let chosen = item_at(menu_rect(at, count, self.size), count, p).and_then(|i| items.get_mut(i)?.2.take());
                    return (true, chosen);
                }
            }
            return (true, None);
        }
        self.focus = None;
        self.active = true;
        let found = self.path_at(p);
        let Some((layer, path)) = found else {
            self.clear_selection();
            return (false, None);
        };
        self.pressing = layer == Layer::Details;
        let now = Instant::now();
        let again = self.clicks.0.is_some_and(|t| now - t < Duration::from_millis(500)) && self.clicks.1.distance(p) < 5.0;
        self.clicks = (Some(now), p, if again { self.clicks.2 % 3 + 1 } else { 1 });
        let count = self.clicks.2;
        let first = self.first.take().filter(|_| again);
        for (id, at) in path.into_iter().rev() {
            let target = (layer, id);
            let Some(node) = self.node(target) else { continue };
            match &node.kind {
                Kind::Scroll { .. } if button == MouseButton::Left => {
                    let Some(bar) = node.bar().filter(|b| b.track.contains(at)) else { continue };
                    let page = node.bounds.h;
                    let by = if at.y < bar.track.y + BAR {
                        -16.0
                    } else if at.y > bar.track.bottom() - BAR {
                        16.0
                    } else if at.y < bar.thumb.y {
                        -page
                    } else if at.y > bar.thumb.bottom() {
                        page
                    } else {
                        self.drag = Some(Drag::Bar(target, at.y - bar.thumb.y));
                        self.bar = Some(target);
                        return (true, None);
                    };
                    let scale = self.scale;
                    if let Some(node) = self.node_mut(target) {
                        node.scroll_by(by, scale);
                    }
                    return (true, None);
                }
                Kind::Selectable { .. } => {
                    if button == MouseButton::Right {
                        let (spot, chosen) = (node.spot_at(at), node.selection());
                        let inside = self.selected == Some(target) && spot >= chosen.from.min(chosen.to) && spot <= chosen.from.max(chosen.to);
                        let text = if inside { node.selected_text() } else { String::new() };
                        // A click beside the chosen text drops it.
                        if !inside {
                            self.clear_selection();
                        }
                        let copy = (!text.is_empty()).then_some(Done::Copy(text));
                        self.popup = Some(Popup::Menu { layer, at: p, items: vec![("Copy", "Ctrl+C", copy)], over: None });
                        return (true, None);
                    }
                    let new = match count {
                        2 => node.word_at(at),
                        3 => node.line_at(at),
                        _ => {
                            let spot = node.spot_at(at);
                            Selection { from: if shift && self.selected == Some(target) { node.selection().from } else { spot }, to: spot }
                        }
                    };
                    self.clear_selection();
                    self.selected = Some(target);
                    if let Some(node) = self.node_mut(target) {
                        node.select(new);
                    }
                    let first = if new.from <= new.to { new } else { Selection { from: new.from, to: new.from } };
                    self.drag = Some(Drag::Text(target, if count == 1 { Selection { from: first.from, to: first.from } } else { first }));
                    return (true, None);
                }
                Kind::Field { editor, .. } => {
                    let editor = editor.clone();
                    self.clear_selection();
                    self.focus = Some(target);
                    let at = self.in_field(target, p);
                    let mut editor = editor.borrow_mut();
                    if button == MouseButton::Left {
                        editor.press(at, count, shift);
                        self.drag = Some(Drag::Field(target));
                        return (true, None);
                    }
                    if !editor.is_on_selection(at) {
                        editor.press(at, 1, false);
                    }
                    let text = || Some(editor.selected().to_owned()).filter(|t| !t.is_empty());
                    let items = vec![("Cut", "Ctrl+X", text().map(Done::Cut)), ("Copy", "Ctrl+C", text().map(Done::Copy)), ("Paste", "Ctrl+V", Some(Done::Paste))];
                    self.popup = Some(Popup::Menu { layer, at: p, items, over: None });
                    return (true, None);
                }
                Kind::Button { .. } | Kind::Check { .. } if button == MouseButton::Left => {
                    let act = stop(&node.kind);
                    // The first click can bring another button to this place, and the second one is not for that.
                    if first.is_some() && first != act {
                        self.first = first;
                        return (true, None);
                    }
                    self.first = act;
                    (self.pressed, self.over) = (Some(target), Some(target));
                    self.clear_selection();
                    return (true, None);
                }
                Kind::Combo { .. } if button == MouseButton::Left => {
                    self.open_combo(target);
                    return (true, None);
                }
                _ => {}
            }
        }
        self.clear_selection();
        (true, None)
    }

    /// Shows the list of a combo box. False if it is something else.
    fn open_combo(&mut self, target: Target) -> bool {
        let Some(Node { kind: Kind::Combo { items, chosen, act }, bounds, .. }) = self.node(target) else { return false };
        let box_ = bounds.translate(Point::new(0.0, -self.scrolled(target)));
        self.popup = Some(Popup::Combo { target, box_, items: items.clone(), chosen: *chosen, over: None, act: *act });
        self.dirty = true;
        true
    }

    fn clear_selection(&mut self) {
        if let Some(target) = self.selected.take() {
            if let Some(node) = self.node_mut(target) {
                node.select(Selection::default());
            }
            self.dirty = true;
        }
    }

    pub fn release(&mut self, p: Point, button: MouseButton) -> Option<Done> {
        self.pressing = false;
        if button != MouseButton::Left {
            return None;
        }
        self.dirty |= self.pressed.is_some() || self.drag.is_some();
        self.drag = None;
        let pressed = self.pressed.take();
        let (layer, path) = self.path_at(p).unwrap_or((Layer::Header, Vec::new()));
        if let Some(target) = pressed {
            if layer == target.0 && path.iter().any(|(id, _)| *id == target.1) {
                return self.click(target);
            }
        } else if self.in_timeline && self.popup.is_none() {
            let at = path.iter().find_map(|(id, at)| {
                let node = self.node((layer, *id)).filter(|n| matches!(n.kind, Kind::Timeline(_)))?;
                Some(Point::new(at.x - node.bounds.x, at.y - node.bounds.y))
            });
            return at.and_then(|at| self.timeline()?.key_at(at)).map(|key| Done::Row(key.to_string()));
        }
        None
    }

    fn click(&mut self, target: Target) -> Option<Done> {
        match &self.node(target)?.kind {
            Kind::Button { act, .. } | Kind::Check { act, .. } | Kind::Field { act, .. } => Some(Done::Act(act.clone(), target.0, target.1)),
            _ => None,
        }
    }

    /// The mouse was taken away in the middle of something.
    pub fn capture_lost(&mut self) {
        (self.pressed, self.drag, self.pressing, self.dirty) = (None, None, false, true);
    }

    /// Returns whether the mouse is on a card.
    pub fn wheel(&mut self, p: Point, by: f64) -> bool {
        if self.popup.is_some() {
            return true;
        }
        let Some((layer, path)) = self.path_at(p) else { return false };
        let scale = self.scale;
        for (id, _) in path.into_iter().rev() {
            if self.node_mut((layer, id)).is_some_and(|n| n.scroll_by(-by * 50.0, scale)) {
                self.dirty = true;
                break;
            }
        }
        self.look_again();
        true
    }

    // The keys

    /// Returns whether the key was used here, and what to do.
    pub fn key(&mut self, key: Key, ctrl: bool, shift: bool) -> (bool, Option<Done>) {
        if let Some(popup) = &mut self.popup {
            self.dirty = true;
            match (key, popup) {
                (Key::Escape | Key::Tab, _) => self.popup = None,
                (Key::Down, Popup::Combo { over, chosen, items, .. }) => *over = Some((over.unwrap_or(*chosen) + 1).min(items.len().saturating_sub(1))),
                (Key::Up, Popup::Combo { over, chosen, .. }) => *over = Some(over.unwrap_or(*chosen).saturating_sub(1)),
                (Key::Enter | Key::Space, Popup::Combo { over, chosen, act, target, .. }) => {
                    let done = Done::Act(act(over.unwrap_or(*chosen)), target.0, target.1);
                    self.popup = None;
                    return (true, Some(done));
                }
                (Key::Enter, Popup::Menu { items, over, .. }) => {
                    let done = items.get_mut(over.unwrap_or(0)).and_then(|i| i.2.take());
                    self.popup = None;
                    return (true, done);
                }
                _ => {}
            }
            return (true, None);
        }
        self.active = true;
        // Escape and Tab are for the card.
        if let Some((target, editor)) = self.written().filter(|_| !matches!(key, Key::Escape | Key::Tab)) {
            let selected = || Some(editor.borrow().selected().to_owned()).filter(|t| !t.is_empty());
            match key {
                Key::Enter if shift || ctrl => self.write("\n"),
                Key::Enter => return (true, self.click(target)),
                Key::C if ctrl => return (true, selected().map(Done::Copy)),
                Key::X if ctrl => return (true, selected().map(Done::Cut)),
                Key::V if ctrl => return (true, Some(Done::Paste)),
                _ => {
                    let used = editor.borrow_mut().key(key, ctrl, shift);
                    if used {
                        self.edited(target);
                    }
                }
            }
            return (true, None);
        }
        match key {
            Key::C if ctrl => {
                let text = self.selected.and_then(|t| self.node(t)).map(Node::selected_text).unwrap_or_default();
                (true, (!text.is_empty()).then_some(Done::Copy(text)))
            }
            Key::A if ctrl => {
                if let Some(node) = self.selected.and_then(|t| self.node_mut(t)) {
                    let all = node.everything();
                    self.dirty |= node.select(all);
                }
                (true, None)
            }
            Key::Tab => {
                self.next_stop(shift);
                (true, None)
            }
            Key::Enter | Key::Space => {
                let Some(target) = self.focus else { return (false, None) };
                if self.node(target).is_none() {
                    return (false, None);
                }
                (true, if self.open_combo(target) { None } else { self.click(target) })
            }
            Key::Up | Key::Down => {
                let Some(target) = self.focus else { return (false, None) };
                let Some(Kind::Combo { items, chosen, act }) = self.node(target).map(|n| &n.kind) else { return (false, None) };
                let new = if key == Key::Up { chosen.saturating_sub(1) } else { (chosen + 1).min(items.len().saturating_sub(1)) };
                (true, (new != *chosen).then(|| Done::Act(act(new), target.0, target.1)))
            }
            Key::PageUp | Key::PageDown => {
                let Some((layer, _)) = self.focus.or(self.selected) else { return (false, None) };
                let scale = self.scale;
                if let Some(tree) = &mut self.trees[layer as usize] {
                    let page = tree.bounds.h - 44.0;
                    let from = outer_scroll(tree).unwrap_or(0.0);
                    scroll_outer(tree, from + if key == Key::PageUp { -page } else { page }, scale);
                    self.dirty = true;
                }
                (true, None)
            }
            _ => (false, None),
        }
    }

    fn next_stop(&mut self, back: bool) {
        let mut stops: Vec<Target> = Vec::new();
        for layer in LAYERS {
            if let Some(tree) = self.tree(layer) {
                let mut ids = Vec::new();
                tree.stops(&mut ids);
                stops.extend(ids.into_iter().map(|id| (layer, id)));
            }
        }
        let at = self.focus.or(self.selected).and_then(|f| stops.iter().position(|s| *s == f));
        let next = match at {
            Some(at) if back => (at + stops.len() - 1) % stops.len().max(1),
            Some(at) => (at + 1) % stops.len().max(1),
            None if back => stops.len().saturating_sub(1),
            None => 0,
        };
        self.focus = stops.get(next).copied();
        self.dirty = true;
        if let Some(target) = self.focus {
            if let Some(editor) = self.editor(target) {
                editor.borrow_mut().wake();
            }
            self.bring_into_view(target);
        }
    }

    fn bring_into_view(&mut self, target: Target) {
        let (shift, scale) = (self.scrolled(target), self.scale);
        let Some(b) = self.node(target).map(|n| n.bounds) else { return };
        if let Some(tree) = &mut self.trees[target.0 as usize] {
            let card = tree.bounds.deflate(22.0);
            let by = if b.y - shift < card.y { b.y - shift - card.y } else { (b.bottom() - shift - card.bottom()).max(0.0) };
            if let (true, Some(from)) = (by != 0.0, outer_scroll(tree)) {
                scroll_outer(tree, from + by, scale);
            }
        }
    }

    /// The window is no longer in front.
    pub fn deactivated(&mut self) {
        self.active = false;
        if self.popup.take().is_some() || self.tip.take().is_some() || self.written().is_some() {
            self.dirty = true;
        }
    }

    /// When something has to be drawn without any event.
    pub fn next(&self) -> Option<Instant> {
        [self.tip.filter(|t| t.0 > Instant::now()).map(|t| t.0), self.blink().1, self.beat_at].into_iter().flatten().min()
    }

    /// A hint waits to be shown and has not been drawn yet, or the caret blinks.
    pub fn is_due(&self) -> bool {
        (!self.tip_drawn && self.tip.is_some_and(|t| t.0 <= Instant::now())) || self.blink().0 != self.caret_drawn || self.beat_at.is_some_and(|at| at <= Instant::now())
    }

    /// None: whatever the room wants.
    pub fn cursor(&self) -> Option<Cursor> {
        if matches!(self.drag, Some(Drag::Text(..) | Drag::Field(_))) {
            return Some(Cursor::Text);
        }
        let over = self.over.filter(|_| self.popup.is_none()).and_then(|t| self.node(t));
        if over.is_some_and(|n| matches!(n.kind, Kind::Selectable { .. } | Kind::Field { .. })) {
            return Some(Cursor::Text);
        }
        if self.in_timeline {
            let hand = self.tree(Layer::Timeline).zip(self.pointer).is_some_and(|(t, p)| is_timeline_row(t, p));
            return Some(if hand { Cursor::Hand } else { Cursor::Default });
        }
        None
    }

    /// The buttons that answer a question, and where they are now.
    fn answer_buttons(&self) -> Vec<(Act, Rect)> {
        let mut ids = Vec::new();
        if let Some(tree) = self.tree(Layer::Details) {
            tree.stops(&mut ids);
        }
        let mut found = Vec::new();
        for target in ids.into_iter().map(|id| (Layer::Details, id)) {
            if let Some(Node { kind: Kind::Button { act: act @ Act::Answer(..), .. }, bounds, .. }) = self.node(target) {
                found.push((act.clone(), bounds.translate(Point::new(0.0, -self.scrolled(target)))));
            }
        }
        found
    }

    /// For how long the picture has shown this answer at the place where it is now.
    pub fn seen_for(&self, question: &str, allow: bool) -> Option<Duration> {
        let is_it = |act: &Act| matches!(act, Act::Answer(id, yes) if id == question && *yes == allow);
        let (_, place) = self.answer_buttons().into_iter().find(|b| is_it(&b.0))?;
        self.answers.iter().find(|b| is_it(&b.0) && b.1 == place).map(|b| b.2.elapsed())
    }

    pub fn draw(&mut self, c: &mut Canvas) {
        self.dirty = false;
        let before = std::mem::take(&mut self.answers);
        for (act, place) in self.answer_buttons() {
            let since = before.iter().find(|b| b.0 == act && b.1 == place).map_or_else(Instant::now, |b| b.2);
            self.answers.push((act, place, since));
        }
        self.caret_drawn = self.blink().0;
        self.tip_drawn = self.tip.is_some_and(|t| t.0 <= Instant::now());
        let beat = self.beats.map_or(0.0, |since| since.elapsed().as_secs_f64() / BEAT.as_secs_f64()).fract();
        let wait = if beat < BEAT_MOVES { Duration::from_millis(33) } else { BEAT.mul_f64(1.0 - beat) };
        self.beat_at = self.beats.map(|_| Instant::now() + wait);
        for layer in LAYERS {
            let Some(tree) = self.tree(layer) else { continue };
            let here = |t: Option<Target>| t.filter(|t| t.0 == layer).map(|t| t.1);
            let held = matches!(self.drag, Some(Drag::Bar(..)));
            let over = if self.popup.is_some() || self.drag.is_some() { None } else { here(self.over) };
            tree.draw(c, &State { over, pressed: here(self.pressed), focus: here(self.focus), bar: here(self.bar).map(|id| (id, held)), active: self.active, beat });
        }
        if let Some(popup) = &self.popup {
            popup.draw(c, self.size);
        }
        if let Some((_, p, text)) = self.tip.filter(|t| t.0 <= Instant::now()) {
            let text = Text::wrapped(text, 12.0, Color::BLACK, Weight::Regular, 320.0);
            let area = tip_rect(p, Size::new(text.width().ceil() + 18.0, text.height().ceil() + 14.0), self.size);
            draw_box(c, area, Color::hex("#CCCCCC"));
            c.text(&text, Point::new(area.x + 9.0, area.y + 6.0));
        }
    }
}

impl Popup {
    fn draw(&self, c: &mut Canvas, window: Size) {
        match self {
            Popup::Combo { box_, items, chosen, over, .. } => {
                let list = list_rect(*box_, items.len(), window);
                draw_box(c, list, Color::hex("#D6D6D6"));
                for (i, item) in items.iter().enumerate() {
                    let row = Rect::new(list.x, list.y + 5.0 + ROW * i as f64, list.w, ROW);
                    let fill = row.deflate_sides(1.0, 0.0, 1.0, 0.0);
                    if i == *chosen {
                        c.fill_rect(if *over == Some(i) { Color::hex("#D67C9D") } else { Color::hex("#E0A0B7") }, fill);
                    } else if *over == Some(i) {
                        c.fill_rect(Color::hex("#DADADA"), fill);
                    }
                    combo_text(c, item, row);
                }
            }
            Popup::Menu { at, items, over, .. } => {
                let area = menu_rect(*at, items.len(), window);
                draw_box(c, area, Color::hex("#D6D6D6"));
                for (i, (name, keys, done)) in items.iter().enumerate() {
                    let row = Rect::new(area.x + 1.0, area.y + 5.0 + ROW * i as f64, area.w - 2.0, ROW);
                    if *over == Some(i) && done.is_some() {
                        c.fill_rect(Color::hex("#DADADA"), row);
                    }
                    let (dark, light) = if done.is_some() { (Color::BLACK, Color::hex("#666666")) } else { (Color::hex("#A3A3A3"), Color::hex("#A3A3A3")) };
                    let name = Text::new(name, 14.0, dark, Weight::Regular, 60.0);
                    let y = (row.y + (row.h - name.height()) / 2.0).floor();
                    c.text(&name, Point::new(area.x + 12.0, y));
                    c.text(&Text::new(keys, 14.0, light, Weight::Regular, 60.0), Point::new(area.x + 71.0, y));
                }
            }
        }
    }
}

/// The background of a list, a menu or a hint.
fn draw_box(c: &mut Canvas, area: Rect, edge: Color) {
    c.rect(Color::hex("#F2F2F2"), Some(Pen::new(edge, 1.0)), area.deflate(0.5), 3.5, 3.5);
}

fn is_timeline_row(node: &Node, p: Point) -> bool {
    let mut path = Vec::new();
    node.path_to(p, &mut path);
    path.iter().any(|(id, at)| match node.find(*id) {
        Some(Node { kind: Kind::Timeline(view), bounds, .. }) => view.key_at(Point::new(at.x - bounds.x, at.y - bounds.y)).is_some(),
        _ => false,
    })
}

/// Where the list of a combo box opens: below it, or above it where there is no room.
fn list_rect(b: Rect, count: usize, window: Size) -> Rect {
    let height = ROW * count as f64 + 10.0;
    let y = if b.bottom() + height > window.h && b.y - height >= 0.0 { b.y - height } else { b.bottom() };
    Rect::new(b.x, y, b.w, height)
}

/// Where a hint is: below the mouse, or above it where there is no room, so that it never covers what it is about.
fn tip_rect(p: Point, size: Size, window: Size) -> Rect {
    let (below, above) = (p.y + 20.0, p.y - size.h - 8.0);
    let y = if below + size.h + 2.0 > window.h && above >= 0.0 { above } else { below };
    Rect::new(p.x.min(window.w - size.w - 2.0).max(0.0).round(), y.round(), size.w, size.h)
}

fn menu_rect(at: Point, count: usize, window: Size) -> Rect {
    let height = ROW * count as f64 + 10.0;
    Rect::new(at.x.min(window.w - 127.0).max(0.0).round(), at.y.min(window.h - height).max(0.0).round(), 127.0, height)
}

/// Which entry of such a list or menu is at a point.
fn item_at(area: Rect, count: usize, p: Point) -> Option<usize> {
    let row = (p.y - area.y - 5.0) / ROW;
    (area.contains(p) && row >= 0.0 && row < count as f64).then_some(row as usize)
}

/// How far the content of a card is scrolled as a whole.
fn outer_scroll(tree: &Node) -> Option<f64> {
    match &tree.kind {
        Kind::Frame { child: Some(child), .. } => match &child.kind {
            Kind::Scroll { offset, .. } => Some(*offset),
            _ => None,
        },
        _ => None,
    }
}

fn scroll_outer(tree: &mut Node, to: f64, scale: f64) {
    if let Kind::Frame { child: Some(child), .. } = &mut tree.kind {
        if let Kind::Scroll { offset, .. } = &child.kind {
            let by = to - offset;
            child.scroll_by(by, scale);
        }
    }
}

/// What makes a button the same one on a card that was made anew.
fn stop(kind: &Kind) -> Option<Act> {
    match kind {
        Kind::Button { act, .. } | Kind::Check { act, .. } => Some(act.clone()),
        Kind::Combo { act, .. } => Some(act(0)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::super::node::{button, column, scroll, selectable, text as label, Edges};
    use super::*;
    use classroom_gfx::Surface;

    fn words(text: &str) -> Node {
        label(text, 13.0, Color::BLACK, Weight::Regular)
    }

    #[test]
    fn an_answer_counts_only_where_it_was_seen() {
        let mut cards = Cards::new();
        cards.resize(Size::new(800.0, 600.0), 1.0);
        let card = |ids: &[&str]| Some(column(10.0, ids.iter().map(|id| button("Allow once", Act::Answer((*id).to_owned(), true))).collect()));
        let draw = |cards: &mut Cards| cards.draw(Surface::new().begin(800, 600, 1.0));
        cards.set(Layer::Details, card(&["a", "b"]), false);
        assert!(cards.seen_for("b", true).is_none(), "not drawn yet");
        draw(&mut cards);
        std::thread::sleep(Duration::from_millis(30));
        draw(&mut cards);
        assert!(cards.seen_for("a", true).is_some_and(|t| t.as_millis() >= 30));
        assert!(cards.seen_for("a", false).is_none());
        // The second one moves to the place of the first.
        cards.set(Layer::Details, card(&["b"]), true);
        assert!(cards.seen_for("b", true).is_none(), "the picture still shows the other one there");
        draw(&mut cards);
        assert!(cards.seen_for("b", true).is_some_and(|t| t.as_millis() < 30));
        assert!(cards.seen_for("a", true).is_none());
        cards.set(Layer::Details, None, false);
        draw(&mut cards);
        cards.set(Layer::Details, card(&["b"]), false);
        assert!(cards.seen_for("b", true).is_none(), "a card that opens again starts anew");
    }

    #[test]
    fn the_time_of_a_step_goes_on_in_its_place() {
        let mut cards = Cards::new();
        cards.resize(Size::new(400.0, 300.0), 1.0);
        let steps = |time: &str| {
            let one = |time: &str| Node::new(Kind::Step { child: Box::new(words(time)), state: None, is_first: false, is_last: false });
            column(0.0, (0..40).map(|i| one(if i == 39 { time } else { "1 min" })).collect())
        };
        let content = scroll(column(5.0, vec![words("Task"), steps("1 s")]));
        let card = Node::new(Kind::Frame {
            child: Some(Box::new(content)), fill: Color::WHITE, border: None, radius: 0.0, padding: Edges::default(), shadow: false,
        });
        cards.set(Layer::Details, Some(card), false);
        let middle = cards.tree(Layer::Details).unwrap().bounds.center();
        assert!(cards.wheel(middle, -5.0));
        let offset = |cards: &Cards| cards.tree(Layer::Details).and_then(outer_scroll);
        assert_eq!(offset(&cards), Some(250.0));
        cards.dirty = false;
        cards.renew_steps(Layer::Details, &steps("1 s"));
        assert!(!cards.dirty, "nothing to draw");
        cards.renew_steps(Layer::Details, &steps("2 s"));
        assert!(cards.dirty && offset(&cards) == Some(250.0));
        cards.renew_steps(Layer::Timeline, &steps("3 s"));
        cards.renew_steps(Layer::Details, &words("No steps yet."));
    }

    #[test]
    fn a_button_that_beats_asks_for_pictures_until_it_stops() {
        let mut cards = Cards::new();
        cards.resize(Size::new(800.0, 600.0), 1.0);
        let next = |beats| Some(button("Next step", Act::NextStep).beating(beats));
        let draw = |cards: &mut Cards| cards.draw(Surface::new().begin(800, 600, 1.0));
        cards.set(Layer::Header, next(true), true);
        draw(&mut cards);
        assert!(cards.next().is_some_and(|at| at <= Instant::now() + BEAT));
        // News do not start the beat anew.
        let since = cards.beats;
        cards.set(Layer::Header, next(true), true);
        cards.set(Layer::Details, Some(words("News")), true);
        assert!(since.is_some() && cards.beats == since);
        cards.set(Layer::Header, next(false), true);
        draw(&mut cards);
        assert!(cards.next().is_none() && !cards.is_due(), "nothing moves, so nothing is drawn");
    }

    #[test]
    fn what_is_selected_and_scrolled_inside_survives_a_new_card() {
        let mut cards = Cards::new();
        cards.resize(Size::new(800.0, 600.0), 1.0);
        let command = "rm -r build\n".repeat(40);
        let card = |time: &str, said: &str| {
            let command = scroll(selectable(&command, 13.0, true)).with_max_height(100.0);
            let content = scroll(column(5.0, vec![words(time), selectable(said, 13.0, false), command]));
            Some(Node::new(Kind::Frame {
                child: Some(Box::new(content)), fill: Color::WHITE, border: None, radius: 0.0, padding: Edges::default(), shadow: false,
            }))
        };
        cards.set(Layer::Details, card("1 min", "All done"), true);
        let place = |cards: &Cards, n: u32| cards.node((Layer::Details, n)).unwrap().bounds;
        let (said, command) = (place(&cards, 5), place(&cards, 6));
        cards.press(said.center(), MouseButton::Left, false);
        cards.key(Key::A, true, false);
        cards.release(said.center(), MouseButton::Left);
        assert!(cards.wheel(command.center(), -2.0));
        let offset = |cards: &Cards| cards.node((Layer::Details, 7)).map(|n| n.bounds).and(cards.tree(Layer::Details)?.scrolled(7));
        assert_eq!(offset(&cards), Some(100.0));
        cards.set(Layer::Details, card("2 min", "All done"), true);
        assert_eq!(offset(&cards), Some(100.0), "the person still reads there");
        assert!(matches!(cards.key(Key::C, true, false), (true, Some(Done::Copy(t))) if t == "All done"));
        cards.set(Layer::Details, card("3 min", "Something else"), true);
        assert!(matches!(cards.key(Key::C, true, false), (true, None)));
        cards.set(Layer::Details, card("3 min", "Something else"), false);
        assert_eq!(offset(&cards), Some(0.0), "another card begins at its top");
    }

    /// Two buttons side by side with a hint each, and one below.
    fn chips(names: [&str; 2]) -> Option<Node> {
        let chip = |id: &'static str, name: &str, tip| button(name, Act::Boost(id)).tip(tip);
        Some(column(10.0, vec![super::super::node::row(0.0, vec![chip("a", names[0], "First"), chip("b", names[1], "Second")]), button("Send", Act::More)]))
    }

    fn places(cards: &Cards) -> Vec<Rect> {
        let (tree, mut ids) = (cards.tree(Layer::Details).unwrap(), Vec::new());
        tree.stops(&mut ids);
        ids.into_iter().map(|id| tree.find(id).unwrap().bounds).collect()
    }

    #[test]
    fn a_hint_belongs_to_the_button_under_the_mouse() {
        let mut cards = Cards::new();
        cards.resize(Size::new(800.0, 600.0), 1.0);
        cards.set(Layer::Details, chips(["One", "Two"]), false);
        let at = places(&cards);
        let says = |cards: &Cards| cards.tip.map(|t| t.2);
        cards.moved(at[0].center());
        assert_eq!(says(&cards), Some("First"));
        cards.moved(at[1].center());
        assert_eq!(says(&cards), Some("Second"), "without a gap between them");
        // A click brings news, and no hint covers them while the mouse rests there.
        cards.press(at[1].center(), MouseButton::Left, false);
        cards.release(at[1].center(), MouseButton::Left);
        cards.set(Layer::Details, chips(["One", "Two"]), true);
        assert_eq!(says(&cards), None);
        cards.moved(at[0].center());
        assert_eq!(says(&cards), Some("First"));
    }

    #[test]
    fn a_hint_never_covers_the_mouse() {
        let (window, size) = (Size::new(640.0, 460.0), Size::new(338.0, 60.0));
        for (x, y) in [(10.0, 10.0), (630.0, 200.0), (400.0, 390.0), (5.0, 455.0)] {
            let area = tip_rect(Point::new(x, y), size, window);
            assert!(!area.contains(Point::new(x, y)) && area.x >= 0.0 && area.y >= 0.0 && area.right() <= 640.0 && area.bottom() <= 460.0, "{x} {y}");
        }
    }

    #[test]
    fn the_second_of_two_quick_clicks_hits_no_other_button() {
        let mut cards = Cards::new();
        cards.resize(Size::new(800.0, 600.0), 1.0);
        cards.set(Layer::Details, chips(["One", "Two"]), false);
        let at = places(&cards)[1].center();
        let click = |cards: &mut Cards| {
            cards.press(at, MouseButton::Left, false);
            cards.release(at, MouseButton::Left)
        };
        assert!(matches!(click(&mut cards), Some(Done::Act(Act::Boost("b"), ..))));
        assert!(matches!(click(&mut cards), Some(Done::Act(Act::Boost("b"), ..))), "a switch can be clicked quickly");
        // Now the button that sends stands there.
        cards.set(Layer::Details, Some(button("Send", Act::More)), true);
        let send = places(&cards)[0];
        assert!(send.contains(at));
        assert!(click(&mut cards).is_none() && click(&mut cards).is_none());
        cards.clicks.0 = Instant::now().checked_sub(Duration::from_secs(1));
        assert!(matches!(click(&mut cards), Some(Done::Act(Act::More, ..))));
    }

    #[test]
    fn a_button_with_new_words_moves_nothing_beside_it() {
        let mut cards = Cards::new();
        cards.resize(Size::new(800.0, 600.0), 1.0);
        cards.set(Layer::Details, chips(["Copy for Claude", "8 more ways"]), false);
        let (before, mut ids) = (places(&cards), Vec::new());
        cards.tree(Layer::Details).unwrap().stops(&mut ids);
        cards.set_label(Layer::Details, ids[0], "Copied");
        assert_eq!(places(&cards), before);
        cards.set_label(Layer::Details, ids[0], "Much longer than it was before");
        assert!(places(&cards)[0].w > before[0].w);
    }

    #[test]
    fn a_card_in_the_middle_leaves_the_one_at_the_side_free() {
        let mut cards = Cards::new();
        let card = |width: f64| Some(words("Card").with_width(width));
        let x = |cards: &Cards, layer| cards.tree(layer).unwrap().bounds;
        cards.resize(Size::new(1280.0, 800.0), 1.0);
        cards.set(Layer::Timeline, card(620.0), false);
        assert_eq!(x(&cards, Layer::Timeline).x, 330.0);
        cards.set(Layer::Details, card(360.0), false);
        assert!(x(&cards, Layer::Timeline).right() < x(&cards, Layer::Details).x);
        cards.set(Layer::Details, None, false);
        assert_eq!(x(&cards, Layer::Timeline).x, 330.0);
        // Without room for both, it is in the middle.
        cards.set(Layer::Details, card(360.0), false);
        cards.resize(Size::new(800.0, 600.0), 1.0);
        assert_eq!(x(&cards, Layer::Timeline).x, 90.0);
    }

    #[test]
    fn a_high_header_covers_no_card() {
        let mut cards = Cards::new();
        cards.resize(Size::new(700.0, 500.0), 1.0);
        cards.set(Layer::Details, Some(button("Close", Act::CloseCard)), false);
        let top = |cards: &Cards| cards.tree(Layer::Details).unwrap().bounds.y;
        assert_eq!((cards.top(), top(&cards)), (92.0, 92.0));
        cards.set(Layer::Header, Some(words(&"A long message. ".repeat(60))), true);
        assert!(top(&cards) > 100.0 && top(&cards) >= cards.tree(Layer::Header).unwrap().bounds.bottom());
        cards.set(Layer::Header, Some(words("Classroom")), true);
        assert_eq!(top(&cards), 92.0);
    }

    #[test]
    fn a_menu_leaves_with_its_card() {
        let mut cards = Cards::new();
        cards.resize(Size::new(800.0, 600.0), 1.0);
        let editor = field::Editor::shared(100);
        cards.set(Layer::Details, prompt_card(&editor, "More"), false);
        let id = cards.tree(Layer::Details).and_then(|t| t.field(&editor)).unwrap();
        let at = cards.node((Layer::Details, id)).unwrap().bounds.center();
        cards.press(at, MouseButton::Right, false);
        cards.set(Layer::Details, prompt_card(&editor, "Less"), true);
        cards.set(Layer::Timeline, None, false);
        assert!(cards.popup.is_some());
        cards.set(Layer::Details, None, false);
        assert!(cards.popup.is_none());
    }

    #[test]
    fn a_button_stays_pressed_and_chosen_when_its_card_is_made_anew() {
        let mut cards = Cards::new();
        cards.resize(Size::new(800.0, 600.0), 1.0);
        let buttons = || [button("Timeline", Act::ShowTimeline), button("Settings", Act::ShowSettings)];
        let header = |first: &str| Some(column(10.0, [words(first)].into_iter().chain(buttons()).collect()));
        cards.set(Layer::Header, header("1 working"), true);
        let settings = |cards: &Cards| {
            let mut ids = Vec::new();
            cards.tree(Layer::Header).unwrap().stops(&mut ids);
            cards.node((Layer::Header, ids[1])).unwrap().bounds.center()
        };
        let at = settings(&cards);
        cards.press(at, MouseButton::Left, false);
        cards.set(Layer::Header, header("2 working"), true);
        assert!(matches!(cards.release(at, MouseButton::Left), Some(Done::Act(Act::ShowSettings, ..))));
        cards.next_stop(true);
        cards.set(Layer::Header, header("3 working"), true);
        assert!(matches!(cards.key(Key::Enter, false, false), (true, Some(Done::Act(Act::ShowSettings, ..)))));
        // Not on another card.
        cards.press(at, MouseButton::Left, false);
        cards.set(Layer::Header, header("4 working"), false);
        assert!(cards.release(at, MouseButton::Left).is_none());
    }

    fn prompt_card(editor: &field::Shared, more: &str) -> Option<Node> {
        let field = Node::new(Kind::Field { editor: editor.clone(), hint: "Write", act: Act::SendPrompt("s".into()) });
        Some(column(10.0, vec![button(more, Act::More), field.with_width(300.0), button("Send", Act::SendPrompt("s".into()))]))
    }

    #[test]
    fn what_is_written_survives_a_new_card() {
        let mut cards = Cards::new();
        cards.resize(Size::new(800.0, 600.0), 1.0);
        let editor = field::Editor::shared(100);
        cards.set(Layer::Details, prompt_card(&editor, "More"), false);
        let place = |cards: &Cards| {
            let id = cards.tree(Layer::Details).and_then(|t| t.field(&editor)).unwrap();
            cards.node((Layer::Details, id)).unwrap().bounds
        };
        cards.write("x");
        assert_eq!(editor.borrow().text(), "", "nobody has clicked it");
        let b = place(&cards);
        cards.press(b.center(), MouseButton::Left, false);
        cards.release(b.center(), MouseButton::Left);
        for c in ["H", "i", " "] {
            cards.write(c);
        }
        // The space bar and other keys must not press anything.
        assert!(matches!(cards.key(Key::Space, false, false), (true, None)));
        cards.set(Layer::Details, prompt_card(&editor, "Less"), true);
        cards.set(Layer::Header, Some(button("Other", Act::ShowConnect)), false);
        cards.write("you");
        assert_eq!(editor.borrow().text(), "Hi you");
        assert!(cards.caret().is_some());
        // It grows, and Enter sends.
        for _ in 0..4 {
            assert!(matches!(cards.key(Key::Enter, false, true), (true, None)));
        }
        assert_eq!(editor.borrow().text(), "Hi you\n\n\n\n");
        assert!(place(&cards).h > b.h + 30.0);
        assert!(matches!(cards.key(Key::Enter, false, false), (true, Some(Done::Act(Act::SendPrompt(_), ..)))));
        cards.key(Key::A, true, false);
        assert!(matches!(cards.key(Key::X, true, false), (true, Some(Done::Cut(t))) if t.starts_with("Hi you")));
        cards.erase();
        assert_eq!(editor.borrow().text(), "");
        // Escape closes the card, which is up to the window.
        assert!(!cards.key(Key::Escape, false, false).0);
        cards.press(Point::new(700.0, 500.0), MouseButton::Left, false);
        assert!(cards.next().is_none() && !cards.is_due() || cards.caret_drawn, "without a caret nothing blinks");
        assert!(cards.caret().is_none());
    }

    #[test]
    fn tab_and_the_right_button_reach_the_field() {
        let mut cards = Cards::new();
        cards.resize(Size::new(800.0, 600.0), 1.0);
        let editor = field::Editor::shared(100);
        cards.set(Layer::Details, prompt_card(&editor, "More"), false);
        cards.key(Key::Tab, false, false);
        cards.key(Key::Tab, false, false);
        cards.write("words");
        assert_eq!(editor.borrow().text(), "words");
        let id = cards.tree(Layer::Details).and_then(|t| t.field(&editor)).unwrap();
        let p = cards.node((Layer::Details, id)).unwrap().bounds.center();
        cards.press(p, MouseButton::Right, false);
        cards.release(p, MouseButton::Right);
        let done = cards.press(Point::new(p.x + 20.0, p.y + 5.0 + ROW * 2.5), MouseButton::Left, false);
        assert!(matches!(done, (true, Some(Done::Paste))));
        // The other window gets the keys now.
        assert!(cards.next().is_some());
        cards.deactivated();
        assert!(cards.next().is_none());
    }
}
