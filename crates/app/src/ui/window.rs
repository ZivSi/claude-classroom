//! The window of the system. Only one of these per program: Windows, or X11 to look at a change on Linux.

use std::time::Instant;

#[cfg(windows)]
pub use super::win32::{open_folder, run, Waker, Window};
#[cfg(not(windows))]
pub use super::x11::{open_folder, run, Waker, Window};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MouseButton {
    Left,
    Right,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Key {
    Escape,
    Tab,
    Enter,
    Space,
    Up,
    Down,
    PageUp,
    PageDown,
    Home,
    End,
    Left,
    Right,
    Backspace,
    Delete,
    A,
    C,
    V,
    X,
    Z,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Cursor {
    #[default]
    Default,
    Hand,
    Text,
    SizeAll,
    SizeWestEast,
}

/// Places are in units of 1/96 inch, from the top left corner of the content.
#[cfg_attr(not(windows), allow(dead_code))] // X11 does not have all of them.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Event {
    /// The size, the scale or the picture is gone. Draw everything again.
    Resized,
    /// Minimised or shown again.
    Minimized(bool),
    Moved { x: f64, y: f64 },
    Pressed { x: f64, y: f64, button: MouseButton, ctrl: bool, shift: bool },
    Released { x: f64, y: f64, button: MouseButton },
    Left,
    CaptureLost,
    /// Positive: away from the person.
    Wheel { x: f64, y: f64, by: f64 },
    Key { key: Key, ctrl: bool, shift: bool },
    /// A typed character, as the keyboard layout or an input method makes it. Enter and Tab only come as keys.
    Typed(char),
    /// The window gets the keys now.
    Activated,
    /// The window is no longer the one that gets the keys.
    Deactivated,
    /// Another thread called Waker::wake.
    Woken,
    /// The computer slept, or its clock or light may have changed.
    Resumed,
    /// The window closes, or the person signs out. The last chance to save.
    Closing,
}

/// The mouse button that is down. A second one does nothing until the first is let go, or it would let go of what the first holds.
#[derive(Default)]
pub struct HeldButton(Option<MouseButton>);

impl HeldButton {
    /// Whether an event counts.
    pub fn allows(&mut self, event: &Event) -> bool {
        match *event {
            Event::Pressed { button, .. } => *self.0.get_or_insert(button) == button,
            Event::Released { button, .. } => self.0.take_if(|held| *held == button).is_some(),
            Event::CaptureLost => {
                self.0 = None;
                true
            }
            _ => true,
        }
    }
}

pub trait App {
    fn event(&mut self, window: &mut Window, event: Event);
    /// Does what is due and draws if something changed. Returns when to call it again without any event.
    fn tick(&mut self, window: &mut Window) -> Option<Instant>;
}

/// A part of the picture, in pixels.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Area {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

pub const MIN_WIDTH: f64 = 640.0;
pub const MIN_HEIGHT: f64 = 460.0;

/// Adds an event. Of several mouse moves in a row, only the last one matters.
pub(super) fn push(queue: &mut Vec<Event>, event: Event) {
    if let (Some(last @ Event::Moved { .. }), Event::Moved { .. }) = (queue.last_mut(), event) {
        *last = event;
    } else if event != Event::Resized || queue.last() != Some(&Event::Resized) {
        queue.push(event);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_second_mouse_button_does_nothing() {
        use MouseButton::{Left, Right};
        let mut held = HeldButton::default();
        let press = |button| Event::Pressed { x: 0.0, y: 0.0, button, ctrl: false, shift: false };
        let release = |button| Event::Released { x: 0.0, y: 0.0, button };
        let events = [release(Left), press(Left), press(Right), release(Right), release(Left), press(Right), Event::CaptureLost, release(Right), press(Left)];
        assert_eq!(events.map(|e| held.allows(&e)), [false, true, false, false, true, true, true, false, true]);
    }
}
