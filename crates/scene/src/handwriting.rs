//! What a Claude writes on the whiteboard, as strokes of a pen: its present step and the next one, in a few large letters, and a small sketch.
//! Only what the session really says of itself, and nothing that could be a secret.

use crate::pastime::mix;
use classroom_core::{mission, Session, StepState as State, Time};
use classroom_gfx::Point;

/// Letters in a line, how far one is from the next, and how high they and the lines are.
pub(crate) const LETTERS: usize = 14;
pub(crate) const STEP: f64 = 16.6;
pub(crate) const HIGH: f64 = 25.0;
pub(crate) const LINE: f64 = 42.0;
pub(crate) const LINES: usize = 3;
/// A sketch takes the room of so many letters at the end of a line.
const SKETCH: usize = 4;

/// In capitals. Each is a list of strokes on a grid of 4 by 6, two digits for each point. "~" is a curve that is drawn towards the points
/// between its ends. ">" is an arrow.
const KNOWN: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789.-/_:+'?!(),>";
const SHAPES: &str = "002640 1232|0600 ~06464303 ~03434000|~454606004041|0600 ~06464000|46060040 0333|460600 0333|~454606004043 4323|0600 4640 0343|\
2620|~46400002|0600 460340|060040|0006234640|00064046|~264640000626|0006 ~06464303|~264640000626 2240|0006 ~06464303 2340|~4546060343400001|\
0646 2620|~060200404246|062046|0610243046|0640 4600|062346 2320|06460040|~264640000626|152620|~0506464200 0040|~0506464323 ~2343400001|30360242|\
460604 ~0444400001|~460600404303|064610|~264643030626 ~234340000323|~004046060343|2021|1333|0046|0040|2122 2425|0343 2125|2625|~0506464322 2021|\
2622 2021|~36161030|~16363010|2110|0343 254321";
/// On a grid of 9 by 6: a box with a tick, a graph, a light bulb, and one box that leads to another.
const SKETCHES: [&str; 4] = ["1016767010 254285", "060090 1133527596", "~411217878251 4151 4050 434553", "0204242202 3363 546352 7274949272"];

/// One line of the pen, in the units of the board: to the right and up. The number says which pen.
pub(crate) struct Stroke {
    pub points: Vec<Point>,
    pub pen: usize,
}

/// The strokes of a shape, one after the other.
fn trace(shape: &str, pen: usize, out: &mut Vec<Stroke>, place: &dyn Fn(f64, f64) -> Point) {
    for part in shape.split(' ') {
        let digits = part.trim_start_matches('~');
        let at: Vec<Point> = digits.as_bytes().as_chunks().0.iter().map(|[x, y]| place(f64::from(x - b'0'), f64::from(y - b'0'))).collect();
        let mut points = at.clone();
        if let (true, [first, .., last]) = (digits.len() < part.len(), &at[..]) {
            points = vec![*first];
            let mut from = *first;
            for i in 1..at.len() - 1 {
                let (by, to) = (at[i], if i + 2 == at.len() { *last } else { (at[i] + at[i + 1]) * 0.5 });
                points.extend([0.25, 0.5, 0.75, 1.0].map(|k: f64| from * ((1.0 - k) * (1.0 - k)) + by * (2.0 * k * (1.0 - k)) + to * (k * k)));
                from = to;
            }
        }
        out.push(Stroke { points, pen });
    }
}

/// `lines`: from the top. The origin is the lower left corner.
pub(crate) fn write(lines: &[String], sketch: usize, seed: u64) -> Vec<Stroke> {
    let mut out = Vec::new();
    // At the end of the lowest line that has room for it. A free line comes first.
    let room = |size: f64| {
        let (letters, most) = ((LETTERS as f64 / size) as usize, (LINES as f64 / size) as usize);
        let fits = lines.len() <= most && lines.iter().all(|l| l.len() <= letters);
        (0..most).rev().find(|n| lines.get(*n).is_none_or(|l| l.len() + SKETCH < letters)).filter(|_| fits)
    };
    // As large as it can be.
    let size = [1.5, 1.25].into_iter().find(|size| room(*size).is_some()).unwrap_or(1.0);
    let height = |line: usize| ((LINES - 1) as f64 * LINE + HIGH - (line as f64 * LINE + HIGH) * size).max(0.0);
    for (n, line) in lines.iter().take(LINES).enumerate() {
        for (i, letter) in line.chars().take(LETTERS).enumerate() {
            let Some(shape) = KNOWN.find(letter).and_then(|at| SHAPES.split('|').nth(at)) else { continue };
            // No letter by hand is like another.
            let chance = |bits: u32| (mix(seed ^ (n * 32 + i) as u64) >> bits) as u8 as f64 / 255.0 - 0.5;
            let (up, lean, high) = (chance(0) * 3.0, chance(8) * 0.16, (1.0 + chance(16) * 0.12) * HIGH);
            trace(shape, 0, &mut out, &|x, y| {
                let y = y / 6.0 * high;
                Point::new((i as f64 * STEP + x * 2.9 + y * lean) * size, height(n) + (up + y) * size)
            });
        }
    }
    if let Some(n) = room(size) {
        let right = LETTERS as f64 * STEP - 4.0;
        trace(SKETCHES[sketch % SKETCHES.len()], 1, &mut out, &|x, y| {
            Point::new(right + (x - 9.0) * 6.2 * size, height(n) + (y * 5.6 - 3.0) * size)
        });
    }
    out
}

/// The words of a text in capitals, or none if it cannot be written or does not belong on a board.
fn words(text: &str) -> Option<Vec<String>> {
    const NEVER: [&str; 5] = ["PASS", "SECRET", "TOKEN", "KEY", "CREDENTIAL"];
    let mut all = Vec::new();
    for word in text.split_ascii_whitespace() {
        let mut word = word.to_ascii_uppercase();
        if word.ends_with('…') {
            word.truncate(word.len() - '…'.len_utf8());
        }
        let is_known = word.bytes().all(|b| b != b'>' && KNOWN.as_bytes().contains(&b));
        let is_odd = word.len() > 8 && word.bytes().any(|b| b.is_ascii_digit());
        if !is_known || is_odd || NEVER.iter().any(|never| word.contains(never)) {
            return None;
        }
        word.truncate(LETTERS);
        if !word.is_empty() {
            all.push(word);
        }
    }
    (!all.is_empty()).then_some(all)
}

/// At most so many lines of whole words.
fn lines(words: &[String], most: usize, letters: usize) -> Vec<String> {
    let mut all: Vec<String> = Vec::new();
    for word in words {
        if let Some(line) = all.last_mut().filter(|l| l.len() + word.len() < letters) {
            *line = format!("{line} {word}");
        } else if all.len() < most && word.len() <= letters {
            all.push(word.clone());
        } else {
            break;
        }
    }
    all
}

/// What this session thinks of: its present step and the next one of its own list, or else what it does, or what it was started for.
/// The lines, and which sketch.
pub(crate) fn thought(session: &Session, now: Time) -> (Vec<String>, usize) {
    let steps = session.steps(now);
    let at = steps.iter().position(|s| s.state == State::Now);
    let step = at.and_then(|at| words(&steps[at].words));
    // A guess of ours is not what it thinks.
    let next = steps.iter().skip(at.map_or(0, |at| at + 1)).find(|s| s.state == State::Next).and_then(|s| words(&s.words));
    let next = next.map_or(Vec::new(), |words| lines(&words, 1, LETTERS - 2));
    let now = step.or_else(|| words(session.action_at(now))).or_else(|| words(&mission::in_two_words(session))).unwrap_or_default();
    let mut all = lines(&now, LINES - next.len(), LETTERS);
    all.extend(next.iter().map(|line| format!("> {line}")));
    let said = all.join(" ");
    let has = |signs: &[&str]| signs.iter().any(|s| said.contains(s));
    let sketch = if has(&["TEST", "CHECK", "VERIFY", "REVIEW"]) {
        0
    } else if has(&["SPEED", "FAST", "SLOW", "MEASURE", "MEMORY", "CHART"]) {
        1
    } else if has(&["READ", "FIND", "LOOK", "PLAN", "THINK", "SEARCH", "IDEA"]) || all.is_empty() {
        2
    } else {
        3
    };
    (all, sketch)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_letter_has_a_shape_and_stays_in_its_place() {
        assert_eq!(KNOWN.len(), SHAPES.split('|').count());
        let digits = SHAPES.split(['|', ' ']).chain(SKETCHES.iter().flat_map(|s| s.split(' '))).map(|p| p.trim_start_matches('~').len());
        assert!(digits.into_iter().all(|n| n >= 4 && n % 2 == 0));
        for letter in KNOWN.chars() {
            let all = write(&[letter.to_string(), " ".repeat(LETTERS)], 0, 7);
            let letter: Vec<Point> = all.iter().filter(|s| s.pen == 0).flat_map(|s| s.points.clone()).collect();
            let high = LINE * 2.0 - 3.0..LINE * 2.0 + HIGH + 4.0;
            assert!(!letter.is_empty() && letter.iter().all(|p| (-3.0..STEP).contains(&p.x) && high.contains(&p.y)));
        }
        let wide = write(&["W".repeat(LETTERS), "W".repeat(LETTERS), "W".repeat(9)], 3, 1);
        assert!(wide.iter().flat_map(|s| &s.points).all(|p| (-3.0..LETTERS as f64 * STEP + 1.0).contains(&p.x)));
    }

    #[test]
    fn only_short_true_and_harmless_words() {
        let of = |s: &str| words(s).map(|w| lines(&w, 2, LETTERS));
        assert_eq!(Some(vec!["READ THE".into(), "PROJECT".to_owned()]), of("Read the project"));
        assert_eq!(Some(vec!["ADD".into(), "NOTIFICATION-C".to_owned()]), of("Add notification-centers…"));
        for bad in ["password hunter2", "Rotate API keys", "deploy a8f3e9c1b7d2", "לתקן", "a@b.c", ""] {
            assert_eq!(None, words(bad), "{bad}");
        }
        // Without any words there is still the light bulb.
        assert_eq!((Vec::<String>::new(), 2), thought(&Session { goal: "日本".into(), ..Session::default() }, 0));
        assert!(!write(&[], 2, 0).is_empty());
        let session = Session { goal: "Speed up move generation".into(), ..Session::default() };
        assert_eq!((vec!["SPEED MOVE".to_owned()], 1), thought(&session, 0));
    }
}
