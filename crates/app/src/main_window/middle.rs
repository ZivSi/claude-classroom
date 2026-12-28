//! The cards in the middle: the timeline, the settings and connecting. And what an empty room says.

use super::details::{part, words_of, CREAM};
use super::{card, long_card, title_row, Act, MainWindow, PROBLEM};
use crate::services::{connect, lock, net};
use crate::timeline_view::{self, TimelineView};
use crate::ui::cards::Layer;
use crate::ui::node::*;
use classroom_core::time::now;
use classroom_core::{ABOUT_SUGGESTIONS, HOUR, SHOWN};
use classroom_gfx::{Color, Weight};
use classroom_scene::figure::FigureTheme;
use classroom_scene::figure_preview::FigurePreview;
use classroom_scene::night;

const TIMELINE_HELP: &str = "Click somebody for details.";

const MIDDLE: [Layer; 3] = [Layer::Connect, Layer::Settings, Layer::Timeline];

/// The page has the same words (`themesCard` in `plugin/page/room.js`).
const REMINDER: &str = "Keep a reminder on my screen while a Claude needs me";
const ABOUT_REMINDER: &str = "A Claude can wait for your answer. A small note then stays on your screen until you answer, or close the note.";

impl MainWindow {
    pub(super) fn is_middle_open(&self) -> bool {
        MIDDLE.iter().any(|layer| self.cards.is_open(*layer))
    }

    pub(super) fn close_middle(&mut self) {
        for layer in MIDDLE {
            self.cards.set(layer, None, false);
        }
    }

    /// Only one of them is open.
    fn show_only(&mut self, layer: Layer) {
        for other in MIDDLE {
            if other != layer && self.cards.is_open(other) {
                self.cards.set(other, None, false);
            }
        }
    }

    pub(super) fn show_timeline(&mut self) {
        self.show_only(Layer::Timeline);
        let mut ranges = Vec::new();
        for hours in [1, 4, 12] {
            let label = if hours == 1 { "1 hour".to_owned() } else { format!("{hours} hours") };
            ranges.push(if hours == self.timeline_hours { primary_button(&label, Act::Hours(hours)) } else { button(&label, Act::Hours(hours)) });
        }
        for (color, name) in [(timeline_view::WORKED, "worked"), (timeline_view::WAITED, "waited for you")] {
            let mut sample = Node::new(Kind::Frame { child: None, fill: color, border: None, radius: 4.0, padding: Edges::default(), shadow: false });
            (sample.width, sample.height) = (Some(14.0), Some(14.0));
            ranges.push(sample.margin(Edges::new(10.0, 0.0, 0.0, 0.0)).upright(Side::Center));
            ranges.push(text(name, 13.0, INK, Weight::Regular));
        }
        let bars = scroll(Node::new(Kind::Timeline(TimelineView::default()))).margin(Edges::new(0.0, 14.0, 0.0, 8.0));
        let content = Node::new(Kind::Column {
            children: vec![
                title_row("Timeline", Act::CloseCard), row(8.0, ranges).margin(Edges::new(0.0, 14.0, 0.0, 0.0)), bars, text(TIMELINE_HELP, 13.0, MUTED, Weight::Regular),
            ],
            flexible: 2,
        });
        let mut card = card(content, 620.0).with_max_width(620.0);
        card.width = None;
        self.cards.set(Layer::Timeline, Some(card), false);
        self.fill_timeline();
    }

    pub(super) fn fill_timeline(&mut self) {
        let shares = self.timeline.shares(now() - self.timeline_hours * HOUR);
        let theme = self.scene.characters();
        let mut said = None;
        let (scene, resting) = (&self.scene, &self.resting);
        if let Some(view) = self.cards.timeline() {
            view.show(shares, theme, |key| scene.has(key) || resting.iter().any(|s| s.key() == key));
            said = view.describe();
        }
        self.cards.place(Layer::Timeline);
        self.cards.dirty = true;
        if said.is_some() {
            self.say_in_timeline(said);
        }
    }

    pub(super) fn say_in_timeline(&mut self, said: Option<String>) {
        self.cards.set_line(Layer::Timeline, 3, said.as_deref().unwrap_or(TIMELINE_HELP));
    }

    pub(super) fn stays(&self) -> Vec<(i64, String)> {
        let mut stays: Vec<(i64, String)> =
            [(1, "After 1 minute"), (10, "After 10 minutes"), (60, "After 1 hour"), (0, "Only when I press ×")].into_iter().map(|(m, t)| (m, t.to_owned())).collect();
        let own = self.settings.ghost_minutes;
        if stays.iter().all(|s| s.0 != own) {
            stays.push((own, format!("After {own} minutes")));
        }
        stays
    }

    pub(super) fn show_settings(&mut self) {
        self.show_only(Layer::Settings);
        let stays = self.stays();
        let chosen = stays.iter().position(|s| s.0 == self.settings.ghost_minutes).unwrap_or(0);
        let ghosts = Node::new(Kind::Combo { items: stays.into_iter().map(|s| s.1).collect(), chosen, act: Act::GhostMinutes }).side(Side::Left);
        let mut themes = Vec::new();
        for theme in FigureTheme::ALL {
            let border = if self.scene.characters() == theme { ACCENT } else { PLAIN.fill };
            let look = Look { border: Some((3.0, border)), ..PLAIN };
            let content = column(4.0, vec![Node::new(Kind::Preview(FigurePreview::new(theme))), centered(theme.name(), 13.0, INK, Weight::SemiBold)]);
            themes.push(button_with(content, look, Edges::both(8.0, 6.0), Act::Theme(theme)));
        }
        let is_open = self.explains_reminder;
        let mut ask = button_with(centered("?", 12.0, if is_open { Color::WHITE } else { INK }, Weight::Bold), if is_open { PRIMARY } else { PLAIN }, Edges::default(), Act::AboutReminder)
            .tip("What does this do?");
        (ask.width, ask.height) = (Some(22.0), Some(22.0));
        let mut reminder = vec![row(8.0, vec![check(REMINDER, self.settings.notify_needs_you, Act::NotifyNeedsYou), ask.upright(Side::Center)])];
        if is_open {
            reminder.push(text(ABOUT_REMINDER, 13.0, MUTED, Weight::Regular).margin(Edges::new(28.0, 0.0, 0.0, 6.0)));
        }
        let content = column(12.0, vec![
            title_row("Settings", Act::CloseCard),
            Node::new(Kind::Wrap { gap: 10.0, children: themes }),
            dock(ghosts, text("Ghosts of ended sessions leave", 13.0, INK, Weight::Regular)),
            column(0.0, vec![
                check("Dark in the evening", self.settings.evenings, Act::Evenings),
                column(2.0, reminder),
                check("Notify me when a session is finished", self.settings.notify_finished, Act::NotifyFinished),
            ]),
        ]);
        self.cards.set(Layer::Settings, Some(long_card(content, 460.0)), true);
    }

    /// What the "?" beside the switch of the suggestions says.
    pub(super) fn show_about_suggestions(&mut self) {
        self.show_only(Layer::Settings);
        let mut content = vec![title_row("Suggestions", Act::CloseCard)];
        content.extend(ABOUT_SUGGESTIONS.iter().map(|words| text(words, 14.0, INK, Weight::Regular)));
        // As on the card of a Claude.
        for (i, boost) in SHOWN.iter().enumerate() {
            content.insert(2 + i, part(CREAM, column(5.0, words_of(boost))));
        }
        self.cards.set(Layer::Settings, Some(long_card(column(12.0, content), 420.0)), false);
    }

    fn install_arguments(&self) -> Vec<String> {
        // The name stays the same when the router hands out another address.
        let hub = format!("{}:{}", net::host_name(), self.settings.port);
        let mut all: Vec<String> = ["install", "--hub", &hub, "--key", &self.settings.key].map(str::to_owned).into();
        // With it, the first connection works even where names are not found.
        let address = net::local_address();
        if address.parse().is_ok_and(|a: std::net::IpAddr| !a.is_loopback() && classroom_core::near::is_near(a)) {
            all.extend(["--address".into(), address]);
        }
        if self.connect_answers {
            all.extend(["--allow-answers", "--allow-prompts"].map(str::to_owned));
        }
        all
    }

    pub(super) fn connect_here(&mut self) {
        let Some(reporter) = connect::own_reporter().filter(|_| !self.connecting) else { return };
        let (arguments, news, waker) = (self.install_arguments(), self.news.clone(), self.waker.clone());
        let started = std::thread::Builder::new().stack_size(256 * 1024).spawn(move || {
            *lock(&news.connected) = Some(connect::connect_here(&reporter, &arguments));
            waker.wake();
        });
        (self.connecting, self.connected) = (started.is_ok(), started.err().map(|e| Err(e.to_string())));
        self.show_connecting();
    }

    /// Wherever the button is.
    pub(super) fn show_connecting(&mut self) {
        if self.cards.is_open(Layer::Connect) {
            self.show_connect();
        }
        if self.cards.is_open(Layer::Empty) {
            self.show_empty_room();
        }
    }

    /// The button that connects this computer, and how that went.
    fn connect_button(&self, side: Side) -> Vec<Node> {
        let mut all = vec![primary_button(if self.connecting { "Connecting…" } else { "Connect this computer" }, Act::ConnectHere).side(side)];
        if let Some(result) = &self.connected {
            let (said, color) = match result {
                Ok(said) => (said, Color::hex("#15803D")),
                Err(said) => (said, PROBLEM),
            };
            all.push(if side == Side::Center { centered(said, 13.0, color, Weight::SemiBold) } else { text(said, 13.0, color, Weight::SemiBold) });
        }
        all
    }

    pub(super) fn show_empty_room(&mut self) {
        let (title, words) = if night::is_dark() { (Color::WHITE, Color::hex("#F6DCE8")) } else { (INK, MUTED) };
        let mut all = vec![
            centered("The classroom is empty", 26.0, title, Weight::Bold),
            centered("Connect a computer to see its Claude Code sessions here.", 15.0, words, Weight::Regular),
        ];
        if connect::own_reporter().is_some() {
            all.extend(self.connect_button(Side::Center));
            all.push(button("Another computer", Act::ShowConnect).side(Side::Center));
        } else {
            all.push(primary_button("Connect a computer", Act::ShowConnect).side(Side::Center));
        }
        self.cards.set(Layer::Empty, Some(column(12.0, all).with_max_width(460.0)), false);
    }

    pub(super) fn show_connect(&mut self) {
        self.show_only(Layer::Connect);
        let small = |t: &str| text(t, 12.0, MUTED, Weight::Regular);
        let own = connect::own_reporter();
        let mut content = vec![
            title_row("Connect", Act::CloseCard),
            column(0.0, vec![
                check("Let me answer questions and send prompts from this app", self.connect_answers, Act::Answers),
                small("Whoever uses this app can then run commands on that computer.").margin(Edges::new(28.0, 0.0, 0.0, 0.0)),
            ]),
        ];
        if own.is_some() {
            content.extend(self.connect_button(Side::Left));
        }
        let choice = |name: &str, windows: bool| {
            let act = Act::ForWindows(windows);
            if self.connect_windows == windows { primary_button(name, act) } else { button(name, act) }
        };
        content.push(dock(row(8.0, vec![choice("Windows", true), choice("macOS, Linux", false)]), text("Another computer", 16.0, INK, Weight::Bold)).margin(Edges::new(0.0, 6.0, 0.0, 0.0)));
        let program = if self.connect_windows { ".\\claude-reporter.exe" } else { "./claude-reporter" };
        content.push(text("Copy the reporter there, open a terminal in its folder, and run:", 13.0, INK, Weight::Regular));
        let command = format!("{program} {}", self.install_arguments().join(" "));
        content.push(frame(selectable(&command, 12.5, true), Color::hex("#FFF0F3"), None, 10.0, Edges::both(12.0, 10.0)));
        let mut buttons = vec![button("Copy", Act::Copy(command))];
        if let Some(folder) = own.as_ref().and_then(|p| p.parent()).filter(|_| cfg!(windows) && self.connect_windows) {
            buttons.push(button("Open the folder of the reporter", Act::OpenFolder(folder.to_path_buf())));
        }
        content.push(row(8.0, buttons));
        content.push(small("Both computers must be on the same network. The command contains your pairing key: do not share it."));
        self.cards.set(Layer::Connect, Some(long_card(column(14.0, content), 620.0)), true);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_page_says_the_same_about_the_reminder() {
        let page = include_str!("../../../../plugin/page/room.js");
        assert!(page.contains(super::REMINDER) && page.contains(super::ABOUT_REMINDER));
    }
}
