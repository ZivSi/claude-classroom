//! What a Markdown file looks like on a card: headings, lists, code and quotes, without the signs that make them.
//! The page in T3 Code does the same in `plugin/page/room.js`.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Block {
    /// How deep: 1 to 6.
    Heading(u8),
    Plain,
    /// How far in, in steps.
    Item(u8),
    /// Also a table, with a dot between two cells: a card is too narrow for columns.
    Code,
    Quote,
}

#[derive(PartialEq, Eq, Debug)]
pub struct Part {
    pub block: Block,
    /// In front of an entry of a list: a dot, its number, or a box.
    pub mark: String,
    pub text: String,
}

/// Only those in view are drawn, so none is very long.
const MOST_LINES: usize = 50;

#[derive(Default)]
struct Parts {
    all: Vec<Part>,
    /// The next line can go on with the last part, which has that many.
    lines: usize,
}

impl Parts {
    fn start(&mut self, block: Block, mark: String, text: String) {
        self.all.push(Part { block, mark, text });
        self.lines = 1;
    }

    /// One more line of the last part if that is one of these, or a new part.
    fn go_on(&mut self, block: Block, text: &str) {
        let open = self.lines > 0 && self.lines < MOST_LINES;
        match self.all.last_mut().filter(|last| open && (last.block == block || block == Block::Plain && matches!(last.block, Block::Item(_) | Block::Quote))) {
            Some(last) => {
                // Only lines of code stay as they are.
                last.text.push(if block == Block::Code { '\n' } else { ' ' });
                last.text += text;
                self.lines += 1;
            }
            None => self.start(block, String::new(), text.to_owned()),
        }
    }
}

pub fn parts(content: &str) -> Vec<Part> {
    let mut parts = Parts::default();
    // The sign that has opened a part with code, and how many of it
    let mut fence: Option<(char, usize)> = None;
    for line in content.lines() {
        let words = line.trim();
        let depth = line.len() - line.trim_start().len();
        let sign = words.chars().next().unwrap_or(' ');
        let run = words.chars().take_while(|c| *c == sign).count();
        // All signs that are looked for take one byte.
        let rest = if sign.is_ascii() { words.get(run..).unwrap_or_default() } else { words };
        if let Some((open, long)) = fence {
            if sign == open && run >= long && rest.is_empty() {
                (fence, parts.lines) = (None, 0);
            } else {
                parts.go_on(Block::Code, line);
            }
        } else if matches!(sign, '`' | '~') && run >= 3 && !rest.contains('`') {
            (fence, parts.lines) = (Some((sign, run)), 0);
        } else if words.is_empty() || matches!(sign, '-' | '*' | '_') && run >= 3 && rest.is_empty() {
            parts.lines = 0;
        } else if sign == '#' && run <= 6 && rest.starts_with(' ') {
            parts.start(Block::Heading(run as u8), String::new(), plain(rest.trim_end_matches('#').trim()));
            parts.lines = 0;
        } else if sign == '|' {
            // The line below the names of the columns says nothing.
            if words.contains(|c| !matches!(c, '|' | '-' | ':' | ' ')) {
                let cells: Vec<_> = words.trim_matches('|').split('|').map(|cell| plain(cell.trim())).collect();
                parts.go_on(Block::Code, &cells.join("  ·  "));
            }
        } else if sign == '>' {
            parts.go_on(Block::Quote, &plain(words[1..].trim()));
        } else if let Some((mark, rest)) = item(words) {
            parts.start(Block::Item((depth / 2).min(4) as u8), mark, plain(rest));
        } else {
            parts.go_on(Block::Plain, &plain(words));
        }
    }
    parts.all
}

fn item(words: &str) -> Option<(String, &str)> {
    let (first, rest) = words.split_once(' ')?;
    let rest = rest.trim_start();
    if matches!(first, "-" | "*" | "+") {
        for (sign, mark) in [("[ ] ", "☐"), ("[x] ", "☑"), ("[X] ", "☑")] {
            if let Some(rest) = rest.strip_prefix(sign) {
                return Some((mark.into(), rest));
            }
        }
        return Some(("•".into(), rest));
    }
    let number = first.strip_suffix(['.', ')'])?;
    (number.len() < 4 && !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit())).then(|| (format!("{number}."), rest))
}

/// Without the signs for bold letters and code, and with only the words of a link.
fn plain(words: &str) -> String {
    let mut all = String::with_capacity(words.len());
    // Between two "`", everything stays.
    for (i, piece) in words.split('`').enumerate() {
        if i % 2 == 1 {
            all += piece;
            continue;
        }
        let mut rest = piece;
        while let Some(at) = rest.find('[') {
            let (before, from) = rest.split_at(at);
            all += &without_stars(before);
            let link = from.split_once("](").filter(|(name, _)| !name[1..].contains(['[', ']']));
            let Some((name, (_, after))) = link.and_then(|(name, more)| Some((&name[1..], more.split_once(')')?))) else {
                all.push('[');
                rest = &from[1..];
                continue;
            };
            all += &without_stars(name);
            rest = after;
        }
        all += &without_stars(rest);
    }
    all
}

/// Without those around bold and slanted words. "2 * 3" keeps its star.
fn without_stars(words: &str) -> String {
    let mut all = String::with_capacity(words.len());
    let mut rest = words;
    let mut before = ' ';
    while let Some(at) = rest.find('*') {
        let (front, from) = rest.split_at(at);
        all += front;
        before = front.chars().next_back().unwrap_or(before);
        let more = from.trim_start_matches('*');
        let count = from.len() - more.len();
        let after = more.chars().next().unwrap_or(' ');
        // At the start or the end of a word, but not alone.
        let is_sign = count > 1 || before.is_alphanumeric() != after.is_alphanumeric() && !(before == ' ' && after == ' ');
        if !is_sign {
            all.push('*');
        }
        rest = more;
    }
    all + rest
}
