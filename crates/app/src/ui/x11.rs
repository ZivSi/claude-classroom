//! The window on Linux, to look at a change without Windows. Does the same as win32.rs, as simply as possible.

use super::window::{push, App, Area, Cursor, Event, Key, MouseButton, MIN_HEIGHT, MIN_WIDTH};
use classroom_gfx::Point;
use std::error::Error;
use std::os::fd::AsRawFd;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::Arc;
use std::time::Instant;
use x11rb::connection::{Connection, RequestConnection};
use x11rb::protocol::xproto::*;
use x11rb::protocol::Event as XEvent;
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

x11rb::atom_manager! {
    Atoms: AtomsCookie { WM_PROTOCOLS, WM_DELETE_WINDOW, _NET_WM_NAME, _NET_WM_PID, _NET_WM_ICON, UTF8_STRING, CLIPBOARD, TARGETS, PASTED, }
}

/// The writing end of a pipe that wakes the loop, for signals too.
static PIPE: AtomicI32 = AtomicI32::new(-1);
static STOP: AtomicBool = AtomicBool::new(false);

fn poke() {
    // SAFETY: Writing one byte. A full pipe or a closed one only makes it fail.
    unsafe { libc::write(PIPE.load(Ordering::Relaxed), [1u8].as_ptr().cast(), 1) };
}

extern "C" fn on_signal(_: i32) {
    STOP.store(true, Ordering::Relaxed);
    poke();
}

/// Lets another thread start a tick. Many calls before that count as one.
#[derive(Clone)]
pub struct Waker(Arc<AtomicBool>);

impl Waker {
    pub fn wake(&self) {
        if !self.0.swap(true, Ordering::AcqRel) {
            poke();
        }
    }
}

pub struct Window {
    x: RustConnection,
    id: u32,
    gc: u32,
    depth: u8,
    atoms: Atoms,
    size: (u32, u32),
    scale: f64,
    buffer: Vec<u32>,
    buffer_size: (u32, u32),
    cursor: Cursor,
    cursors: Vec<(Cursor, u32)>,
    clipboard: String,
    called: Arc<AtomicBool>,
}

impl Window {
    /// The size of the content in pixels.
    pub fn size(&self) -> (u32, u32) {
        self.size
    }

    pub fn scale(&self) -> f64 {
        self.scale
    }

    pub fn handle(&self) -> isize {
        0
    }

    /// There are no notes here that could ask for it.
    pub fn to_front(&self) {}

    pub fn is_covered(&self) -> bool {
        false
    }

    pub fn waker(&self) -> Waker {
        Waker(self.called.clone())
    }

    pub fn set_cursor(&mut self, cursor: Cursor) {
        if self.cursor != cursor {
            self.cursor = cursor;
            let _ = self.show_cursor();
        }
    }

    fn show_cursor(&mut self) -> Result<(), Box<dyn Error>> {
        let shape = match self.cursor {
            Cursor::Default => 68,
            Cursor::Hand => 60,
            Cursor::Text => 152,
            Cursor::SizeAll => 52,
            Cursor::SizeWestEast => 108,
        };
        let known = self.cursors.iter().find(|c| c.0 == self.cursor).map(|c| c.1);
        let id = match known {
            Some(id) => id,
            None => {
                let (font, id) = (self.x.generate_id()?, self.x.generate_id()?);
                self.x.open_font(font, b"cursor")?;
                self.x.create_glyph_cursor(id, font, font, shape, shape + 1, 0, 0, 0, 0xFFFF, 0xFFFF, 0xFFFF)?;
                self.x.close_font(font)?;
                self.cursors.push((self.cursor, id));
                id
            }
        };
        self.x.change_window_attributes(self.id, &ChangeWindowAttributesAux::new().cursor(id))?;
        Ok(())
    }

    /// Gives the picture to a painter, with whether it still holds the last one, and shows the parts that it changed.
    pub fn paint(&mut self, painter: impl FnOnce(&mut [u32], bool) -> Vec<Area>) {
        let (width, height) = self.size;
        if width == 0 || height == 0 {
            return;
        }
        let kept = self.buffer_size == self.size && !self.buffer.is_empty();
        if !kept {
            self.buffer = Vec::new();
            self.buffer = vec![0; width as usize * height as usize];
            self.buffer_size = self.size;
        }
        for area in painter(&mut self.buffer, kept) {
            let _ = self.show(area);
        }
    }

    fn show(&self, area: Area) -> Result<(), Box<dyn Error>> {
        let (width, height) = (self.buffer_size.0 as i32, self.buffer_size.1 as i32);
        let (left, top) = (area.x.clamp(0, width), area.y.clamp(0, height));
        let (right, bottom) = ((area.x + area.width).clamp(left, width), (area.y + area.height).clamp(top, height));
        if left == right || top == bottom {
            return Ok(());
        }
        let row = (right - left) as usize * 4;
        // A request has a largest size.
        let rows = ((self.x.maximum_request_bytes().min(1 << 18) - 64) / row).max(1) as i32;
        let mut y = top;
        while y < bottom {
            let end = (y + rows).min(bottom);
            let mut bytes = Vec::with_capacity(row * (end - y) as usize);
            for line in y..end {
                let from = line as usize * width as usize;
                for pixel in self.buffer.get(from + left as usize..from + right as usize).unwrap_or_default() {
                    bytes.extend_from_slice(&pixel.to_le_bytes());
                }
            }
            self.x.put_image(ImageFormat::Z_PIXMAP, self.id, self.gc, (right - left) as u16, (end - y) as u16, left as i16, y as i16, 0, self.depth, &bytes)?;
            y = end;
        }
        Ok(())
    }

    /// Frees the picture, for as long as nobody sees the window.
    pub fn forget_picture(&mut self) {
        self.buffer = Vec::new();
        self.buffer_size = (0, 0);
    }

    pub fn set_clipboard(&mut self, text: &str) -> bool {
        self.clipboard = text.to_owned();
        self.x.set_selection_owner(self.id, self.atoms.CLIPBOARD, x11rb::CURRENT_TIME).is_ok()
    }

    /// What another program has copied arrives later, as if somebody typed it.
    pub fn paste(&mut self) -> Option<String> {
        if self.clipboard.is_empty() {
            let _ = self.x.convert_selection(self.id, self.atoms.CLIPBOARD, self.atoms.UTF8_STRING, self.atoms.PASTED, x11rb::CURRENT_TIME);
        }
        (!self.clipboard.is_empty()).then(|| self.clipboard.clone())
    }

    fn pasted(&self) -> Result<String, Box<dyn Error>> {
        let property = self.x.get_property(true, self.id, self.atoms.PASTED, AtomEnum::ANY, 0, 40_000)?.reply()?;
        Ok(String::from_utf8_lossy(&property.value).into_owned())
    }

    /// Only for input methods, which this window does not have.
    pub fn set_caret(&mut self, _: Point) {}

    /// Another program pastes.
    fn hand_over(&self, r: &SelectionRequestEvent) -> Result<(), Box<dyn Error>> {
        let property = if r.property == x11rb::NONE { r.target } else { r.property };
        let mut done = property;
        if r.target == self.atoms.TARGETS {
            self.x.change_property32(PropMode::REPLACE, r.requestor, property, AtomEnum::ATOM, &[self.atoms.TARGETS, self.atoms.UTF8_STRING])?;
        } else if r.target == self.atoms.UTF8_STRING || r.target == u32::from(AtomEnum::STRING) {
            self.x.change_property8(PropMode::REPLACE, r.requestor, property, r.target, self.clipboard.as_bytes())?;
        } else {
            done = x11rb::NONE;
        }
        let answer = SelectionNotifyEvent {
            response_type: SELECTION_NOTIFY_EVENT, sequence: 0, time: r.time, requestor: r.requestor, selection: r.selection, target: r.target, property: done,
        };
        self.x.send_event(false, r.requestor, EventMask::NO_EVENT, answer)?;
        Ok(())
    }
}

/// The keyboard as the server describes it.
struct Keys {
    first: u8,
    per_key: usize,
    symbols: Vec<u32>,
}

impl Keys {
    fn load(x: &RustConnection) -> Result<Keys, Box<dyn Error>> {
        let first = x.setup().min_keycode;
        let map = x.get_keyboard_mapping(first, x.setup().max_keycode - first + 1)?.reply()?;
        Ok(Keys { first, per_key: map.keysyms_per_keycode as usize, symbols: map.keysyms })
    }

    fn symbol(&self, code: u8, level: usize) -> u32 {
        let at = code.saturating_sub(self.first) as usize * self.per_key + level;
        if level < self.per_key { self.symbols.get(at).copied().unwrap_or(0) } else { 0 }
    }

    fn key(&self, code: u8) -> Option<Key> {
        Some(match self.symbol(code, 0) {
            0xFF1B => Key::Escape,
            0xFF09 => Key::Tab,
            0xFF0D | 0xFF8D => Key::Enter,
            0x20 => Key::Space,
            0xFF52 => Key::Up,
            0xFF54 => Key::Down,
            0xFF55 => Key::PageUp,
            0xFF56 => Key::PageDown,
            0xFF50 => Key::Home,
            0xFF57 => Key::End,
            0xFF51 => Key::Left,
            0xFF53 => Key::Right,
            0xFF08 => Key::Backspace,
            0xFFFF => Key::Delete,
            0x61 => Key::A,
            0x63 => Key::C,
            0x76 => Key::V,
            0x78 => Key::X,
            0x7A => Key::Z,
            _ => return None,
        })
    }

    /// Without dead keys. Good enough to look at a change.
    fn typed(&self, code: u8, shift: bool, lock: bool, third: bool) -> Option<char> {
        let symbol = |shift: bool| {
            let level = if third { 4 } else { 0 };
            Some(self.symbol(code, level + shift as usize)).filter(|s| *s != 0).unwrap_or_else(|| self.symbol(code, level))
        };
        let as_char = |symbol: u32| match symbol {
            0x20..=0x7E | 0xA0..=0xFF => char::from_u32(symbol),
            0x0100_0000..=0x0110_FFFF => char::from_u32(symbol - 0x0100_0000),
            0x20AC => Some('\u{20AC}'),
            _ => None,
        };
        let letter = as_char(symbol(false)).is_some_and(char::is_alphabetic);
        as_char(symbol(shift != (lock && letter)))
    }
}

pub fn open_folder(folder: &Path) {
    if let Ok(mut child) = std::process::Command::new("xdg-open").arg(folder).spawn() {
        std::thread::spawn(move || child.wait());
    }
}

/// Opens the window and stays until it is closed.
pub fn run(title: &str, _single: bool, create: impl FnOnce(&mut Window) -> Box<dyn App>) {
    if let Err(e) = try_run(title, create) {
        eprintln!("The window cannot be used: {e}");
        std::process::exit(1);
    }
}

/// The bitmaps of an icon file as X11 wants them: width, height, and the pixels from the top. Leaves out the PNG in it.
fn icons(file: &[u8]) -> Vec<u32> {
    let number = |at: usize| Some(u32::from_le_bytes(file.get(at..at + 4)?.try_into().ok()?));
    let mut all = Vec::new();
    for entry in file.get(6..).unwrap_or_default().as_chunks::<16>().0.iter().take(file.get(4).copied().unwrap_or(0) as usize) {
        let (size, start) = (entry[0] as usize, u32::from_le_bytes([entry[12], entry[13], entry[14], entry[15]]) as usize);
        // The size of its header, which a PNG does not have
        if size == 0 || number(start) != Some(40) {
            continue;
        }
        let pixels: Vec<u32> = (0..size * size).filter_map(|i| number(start + 40 + ((size - 1 - i / size) * size + i % size) * 4)).collect();
        if pixels.len() == size * size {
            all.extend([size as u32; 2]);
            all.extend(pixels);
        }
    }
    all
}

fn try_run(title: &str, create: impl FnOnce(&mut Window) -> Box<dyn App>) -> Result<(), Box<dyn Error>> {
    let mut pipe = [0i32; 2];
    // SAFETY: A pipe for us alone. The signal handler only writes to it.
    unsafe {
        if libc::pipe2(pipe.as_mut_ptr(), libc::O_NONBLOCK | libc::O_CLOEXEC) != 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        PIPE.store(pipe[1], Ordering::Relaxed);
        let handler = on_signal as extern "C" fn(i32) as libc::sighandler_t;
        libc::signal(libc::SIGTERM, handler);
        libc::signal(libc::SIGINT, handler);
    }
    let (x, screen) = x11rb::connect(None)?;
    let atoms = Atoms::new(&x)?.reply()?;
    let screen = x.setup().roots.get(screen).ok_or("no screen")?.clone();
    let settings = x.get_property(false, screen.root, AtomEnum::RESOURCE_MANAGER, AtomEnum::STRING, 0, 100_000)?.reply()?.value;
    let dots = String::from_utf8_lossy(&settings).lines().find_map(|l| l.strip_prefix("Xft.dpi:")?.trim().parse::<f64>().ok());
    let scale = (dots.unwrap_or(96.0) / 96.0).clamp(0.5, 8.0);
    let (width, height) = ((1280.0 * scale) as u16, (800.0 * scale) as u16);
    let (id, gc) = (x.generate_id()?, x.generate_id()?);
    let events = EventMask::EXPOSURE | EventMask::STRUCTURE_NOTIFY | EventMask::POINTER_MOTION | EventMask::BUTTON_PRESS | EventMask::BUTTON_RELEASE
        | EventMask::KEY_PRESS | EventMask::LEAVE_WINDOW | EventMask::FOCUS_CHANGE;
    x.create_window(
        x11rb::COPY_DEPTH_FROM_PARENT, id, screen.root,
        ((screen.width_in_pixels as i32 - width as i32) / 2) as i16, ((screen.height_in_pixels as i32 - height as i32) / 2) as i16,
        width, height, 0, WindowClass::INPUT_OUTPUT, x11rb::COPY_FROM_PARENT, &CreateWindowAux::new().event_mask(events),
    )?;
    x.create_gc(gc, id, &CreateGCAux::new().graphics_exposures(0))?;
    x.change_property8(PropMode::REPLACE, id, AtomEnum::WM_NAME, AtomEnum::STRING, title.as_bytes())?;
    x.change_property8(PropMode::REPLACE, id, atoms._NET_WM_NAME, atoms.UTF8_STRING, title.as_bytes())?;
    x.change_property8(PropMode::REPLACE, id, AtomEnum::WM_CLASS, AtomEnum::STRING, b"ClaudeClassroom\0ClaudeClassroom\0")?;
    x.change_property32(PropMode::REPLACE, id, atoms._NET_WM_PID, AtomEnum::CARDINAL, &[std::process::id()])?;
    x.change_property32(PropMode::REPLACE, id, atoms.WM_PROTOCOLS, AtomEnum::ATOM, &[atoms.WM_DELETE_WINDOW])?;
    x.change_property32(PropMode::REPLACE, id, atoms._NET_WM_ICON, AtomEnum::CARDINAL, &icons(include_bytes!("../../../../installer/app.ico")))?;
    // Only the smallest size: flag 16, then places 5 and 6
    let mut hints = [0u32; 18];
    (hints[0], hints[5], hints[6]) = (16, (MIN_WIDTH * scale) as u32, (MIN_HEIGHT * scale) as u32);
    x.change_property32(PropMode::REPLACE, id, AtomEnum::WM_NORMAL_HINTS, AtomEnum::WM_SIZE_HINTS, &hints)?;
    let mut keys = Keys::load(&x)?;
    let mut window = Window {
        x, id, gc, depth: screen.root_depth, atoms, size: (width as u32, height as u32), scale, buffer: Vec::new(), buffer_size: (0, 0),
        cursor: Cursor::Default, cursors: Vec::new(), clipboard: String::new(), called: Arc::default(),
    };
    let mut app = create(&mut window);
    window.x.map_window(id)?;
    window.x.flush()?;
    let mut queue = vec![Event::Resized];
    let mut early = None;
    let mut stay = || -> Result<(), Box<dyn Error>> {
        loop {
            while let Some(event) = match early.take() {
                Some(event) => Some(event),
                None => window.x.poll_for_event()?,
            } {
                let place = |x: i16, y: i16| (x as f64 / scale, y as f64 / scale);
                let has = |state: KeyButMask, mask: KeyButMask| u16::from(state) & u16::from(mask) != 0;
                match event {
                    XEvent::Expose(e) => window.show(Area { x: e.x as i32, y: e.y as i32, width: e.width as i32, height: e.height as i32 })?,
                    XEvent::ConfigureNotify(e) => {
                        let size = (e.width as u32, e.height as u32);
                        if size != window.size {
                            window.size = size;
                            push(&mut queue, Event::Resized);
                        }
                    }
                    XEvent::UnmapNotify(_) => push(&mut queue, Event::Minimized(true)),
                    XEvent::MapNotify(_) => push(&mut queue, Event::Minimized(false)),
                    XEvent::MotionNotify(e) => {
                        let (x, y) = place(e.event_x, e.event_y);
                        push(&mut queue, Event::Moved { x, y });
                    }
                    XEvent::ButtonPress(e) => {
                        let (x, y) = place(e.event_x, e.event_y);
                        let button = if e.detail == 1 { MouseButton::Left } else { MouseButton::Right };
                        match e.detail {
                            1 | 3 => push(&mut queue, Event::Pressed { x, y, button, ctrl: has(e.state, KeyButMask::CONTROL), shift: has(e.state, KeyButMask::SHIFT) }),
                            4 => push(&mut queue, Event::Wheel { x, y, by: 1.0 }),
                            5 => push(&mut queue, Event::Wheel { x, y, by: -1.0 }),
                            _ => {}
                        }
                    }
                    XEvent::ButtonRelease(e) if e.detail == 1 || e.detail == 3 => {
                        let (x, y) = place(e.event_x, e.event_y);
                        push(&mut queue, Event::Released { x, y, button: if e.detail == 1 { MouseButton::Left } else { MouseButton::Right } });
                    }
                    XEvent::LeaveNotify(e) if e.mode == NotifyMode::NORMAL => push(&mut queue, Event::Left),
                    XEvent::FocusIn(_) => push(&mut queue, Event::Activated),
                    XEvent::MappingNotify(_) => keys = Keys::load(&window.x)?,
                    XEvent::SelectionClear(_) => window.clipboard.clear(),
                    XEvent::SelectionNotify(e) if e.property != x11rb::NONE => window.pasted()?.chars().for_each(|c| push(&mut queue, Event::Typed(c))),
                    XEvent::FocusOut(_) => push(&mut queue, Event::Deactivated),
                    XEvent::KeyPress(e) => {
                        let (ctrl, shift) = (has(e.state, KeyButMask::CONTROL), has(e.state, KeyButMask::SHIFT));
                        if let Some(key) = keys.key(e.detail) {
                            push(&mut queue, Event::Key { key, ctrl, shift });
                        }
                        if let Some(c) = keys.typed(e.detail, shift, has(e.state, KeyButMask::LOCK), has(e.state, KeyButMask::MOD5)).filter(|_| !ctrl) {
                            push(&mut queue, Event::Typed(c));
                        }
                    }
                    XEvent::SelectionRequest(e) => window.hand_over(&e)?,
                    XEvent::ClientMessage(e) if e.data.as_data32().first() == Some(&window.atoms.WM_DELETE_WINDOW) => STOP.store(true, Ordering::Relaxed),
                    // Somebody else closed it.
                    XEvent::DestroyNotify(e) if e.window == id => STOP.store(true, Ordering::Relaxed),
                    _ => {}
                }
            }
            if window.called.swap(false, Ordering::AcqRel) {
                push(&mut queue, Event::Woken);
            }
            for event in std::mem::take(&mut queue) {
                app.event(&mut window, event);
            }
            if STOP.load(Ordering::Relaxed) {
                return Ok(());
            }
            let next = app.tick(&mut window);
            window.x.flush()?;
            // Drawing may have read events from the connection already, so the wait would miss them.
            early = window.x.poll_for_event()?;
            if early.is_some() {
                continue;
            }
            let wait = match next {
                Some(next) => next.saturating_duration_since(Instant::now()).as_micros().div_ceil(1000).min(60_000) as i32,
                None => -1,
            };
            let mut sources = [
                libc::pollfd { fd: window.x.stream().as_raw_fd(), events: libc::POLLIN, revents: 0 },
                libc::pollfd { fd: pipe[0], events: libc::POLLIN, revents: 0 },
            ];
            // SAFETY: Both files are open, and the buffer is as large as said.
            unsafe {
                libc::poll(sources.as_mut_ptr(), 2, wait);
                let mut bytes = [0u8; 64];
                while libc::read(pipe[0], bytes.as_mut_ptr().cast(), 64) > 0 {}
            }
        }
    };
    // Also when the connection is lost: the app saves its state.
    let result = stay();
    app.event(&mut window, Event::Closing);
    result
}

#[cfg(test)]
mod tests {
    #[test]
    fn reads_the_icon() {
        let all = super::icons(include_bytes!("../../../../installer/app.ico"));
        assert_eq!(all.len(), [64, 48, 32, 16].iter().map(|s| 2 + s * s).sum::<usize>());
        assert_eq!(all[..2], [64, 64]);
        assert!(super::icons(&[0, 0, 1, 0, 9]).is_empty());
    }
}
