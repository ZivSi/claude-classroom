//! The rules of the person, and what was noticed and is not kept yet. Only on this computer, in one file. Nothing here makes a rule by itself:
//! the person keeps what was offered, or writes it.

use super::room::lock;
use crate::files::{read_patiently, write_file};
use crate::{fingerprint, log};
use classroom_core::{envelope, local_doc, text, time, Offer, Rule};
use serde::{Deserialize, Serialize};
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

/// This file is there while the classroom knows the way of the person.
pub const SWITCH: &str = "way";
pub const FILE: &str = "way.json";
/// What stood there and could not be understood: the decisions of the person are not just thrown away.
pub const DAMAGED: &str = "way.json.damaged";
const MAX_RULES: usize = 100;
const MAX_OFFERS: usize = 20;
const MAX_NEVER: usize = 100;
/// So many words are never offered again, the latest ones.
const MAX_GONE: usize = 500;
pub const MAX_WORDS: usize = 200;
const MAX_KEY: usize = 80;
const MAX_FOLDER: usize = 1000;
/// More than all of that can ever take.
const MAX_FILE: u64 = 2 * 1024 * 1024;
const MAX_DOC: u64 = 256 * 1024;
const DOC: &str = "CLAUDE.md";

const TOO_LONG: &str = "That is too long. Say it in at most 200 letters.";
const FULL: &str = "There are 100 rules already. Forget one of them first.";
const NOT_SAVED: &str = "The disk did not take that, so it holds only until the classroom restarts.";
const NO_DOC: &str = "There is no CLAUDE.md in this project that can be read.";
const NOTHING_NEW: &str = "No new rule stands in the CLAUDE.md of this project.";

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct All {
    /// The newest first.
    rules: Vec<Rule>,
    /// The oldest first.
    offers: Vec<Offer>,
    /// What the person has forgotten, or did not want after saying it, the newest first. With its words, so that the same wish is known in other words too.
    never: Vec<Rule>,
    /// What was replaced, or dropped from a file, the oldest first. Only hashes, because only the very same words have to be known.
    gone: Vec<String>,
}

#[derive(Default)]
pub struct Way {
    /// It works the same while this is off: whoever shows or uses a rule has to look here first.
    pub is_on: AtomicBool,
    /// Empty: nothing is saved.
    folder: PathBuf,
    /// The file is there and could not be read, so it is not written over.
    is_locked: bool,
    all: Mutex<All>,
}

impl Way {
    pub fn load(folder: &Path) -> Way {
        let file = folder.join(FILE);
        let all = match std::fs::metadata(&file) {
            Ok(m) if m.is_file() && m.len() <= MAX_FILE => read_patiently(&file).map(|bytes| All::load(&bytes)),
            Err(e) => Err(e),
            Ok(_) => Ok(None),
        };
        let trouble = match &all {
            Ok(None) => std::fs::rename(&file, folder.join(DAMAGED)).map_or_else(|e| format!("damaged, and stays there: {e}"), |()| format!("damaged, and is now {DAMAGED}")),
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => format!("there, but cannot be read: {e}"),
            _ => String::new(),
        };
        if !trouble.is_empty() {
            log(folder.parent().unwrap_or(folder), &format!("plugin: {FILE} is {trouble}"));
        }
        let is_readable = all.as_ref().map_or_else(|e| e.kind() == std::io::ErrorKind::NotFound, |_| true);
        let all = Mutex::new(all.ok().flatten().unwrap_or_default());
        Way { is_on: AtomicBool::new(folder.join(SWITCH).exists()), folder: folder.into(), is_locked: !is_readable, all }
    }

    pub fn is_on(&self) -> bool {
        self.is_on.load(Ordering::Relaxed)
    }

    /// The newest first.
    pub fn rules(&self) -> Vec<Rule> {
        lock(&self.all).rules.clone()
    }

    /// Those that count for work in this folder.
    pub fn for_work(&self, folder: &str) -> Vec<Rule> {
        let rules = self.rules();
        let main = if rules.iter().any(|r| !r.folder.is_empty()) { in_main(folder) } else { None };
        rules.into_iter().filter(|r| r.folder.is_empty() || is_within(folder, &r.folder) || main.as_ref().is_some_and(|main| is_within(main, &r.folder))).collect()
    }

    #[cfg(test)]
    pub fn keep_for_test(&self, rule: Rule) {
        lock(&self.all).rules.push(rule);
    }

    pub fn offers(&self) -> Vec<Offer> {
        lock(&self.all).offers.clone()
    }

    /// Nothing more that was noticed would be kept, until the person has answered some.
    pub fn is_full(&self) -> bool {
        lock(&self.all).offers.iter().filter(|o| !o.key.is_empty()).count() >= MAX_OFFERS
    }

    /// Something was noticed. Returns whether that is news: nothing known, dropped or forgotten comes again. With the id of a rule, it would replace
    /// that one. Any other id is replaced by a new one.
    pub fn offer(&self, offer: Offer) -> bool {
        let folder = if offer.rule.folder.is_empty() { String::new() } else { project_of(&offer.rule.folder) };
        let mut all = lock(&self.all);
        let is_news = all.take(Offer { rule: Rule { folder, ..offer.rule }, ..offer });
        if is_news {
            let _ = self.save(&all); // Otherwise it holds until the helper ends.
        }
        is_news
    }

    /// The person wants this offer as a rule. It replaces the one with the same id.
    pub fn keep(&self, id: &str) -> Result<(), &'static str> {
        let mut all = lock(&self.all);
        let Some(at) = all.offers.iter().position(|o| o.rule.id == id) else { return Ok(()) };
        let old = all.rules.iter().position(|r| r.id == id);
        if old.is_none() && all.rules.len() >= MAX_RULES {
            return Err(FULL);
        }
        if let Some(old) = old {
            let old = all.rules.remove(old);
            all.is_gone(&old.words);
        }
        let rule = all.offers.remove(at).rule;
        all.rules.insert(0, Rule { at: time::now(), ..rule });
        self.save(&all)
    }

    pub fn drop(&self, id: &str) -> Result<(), &'static str> {
        let mut all = lock(&self.all);
        let Some(at) = all.offers.iter().position(|o| o.rule.id == id) else { return Ok(()) };
        let old = all.offers.remove(at);
        if old.key.is_empty() { all.is_gone(&old.rule.words) } else { all.refuse(old.rule) }
        self.save(&all)
    }

    /// The person writes a rule. It counts everywhere, also if they have dropped or forgotten it before.
    pub fn write(&self, words: &str) -> Result<(), &'static str> {
        let words = tidy(words).ok_or(TOO_LONG)?;
        let plain = plain(&words);
        if plain.is_empty() {
            return Ok(());
        }
        let mut all = lock(&self.all);
        let same = all.rules.iter().position(|r| self::plain(&r.words) == plain);
        if same.is_none() && all.rules.len() >= MAX_RULES {
            return Err(FULL);
        }
        let id = same.map_or_else(new_id, |at| all.rules.remove(at).id);
        all.offers.retain(|o| self::plain(&o.rule.words) != plain);
        let hash = hash(&plain);
        all.gone.retain(|gone| *gone != hash);
        all.never.retain(|r| !is_like(&r.words, &words));
        all.rules.insert(0, Rule { id, words, because: "You wrote this.".into(), at: time::now(), folder: String::new() });
        self.save(&all)
    }

    pub fn forget(&self, id: &str) -> Result<(), &'static str> {
        let mut all = lock(&self.all);
        let Some(at) = all.rules.iter().position(|r| r.id == id) else { return Ok(()) };
        let old = all.rules.remove(at);
        all.refuse(old);
        self.save(&all)
    }

    /// The newest first.
    pub fn never(&self) -> Vec<Rule> {
        lock(&self.all).never.clone()
    }

    /// The person does not want to be reminded of this, which is no rule.
    pub fn never_again(&self, rule: Rule) -> Result<(), &'static str> {
        let mut all = lock(&self.all);
        all.refuse(Rule { id: new_id(), ..rule });
        self.save(&all)
    }

    /// It is no rule, and can come again.
    pub fn may_again(&self, id: &str) -> Result<(), &'static str> {
        let mut all = lock(&self.all);
        all.never.retain(|r| r.id != id);
        self.save(&all)
    }

    /// The person wants it as a rule after all.
    pub fn back(&self, id: &str) -> Result<(), &'static str> {
        let mut all = lock(&self.all);
        let Some(at) = all.never.iter().position(|r| r.id == id) else { return Ok(()) };
        if all.rules.len() >= MAX_RULES {
            return Err(FULL);
        }
        let rule = all.never.remove(at);
        // Written again meanwhile, it is there already.
        if all.rules.iter().all(|r| plain(&r.words) != plain(&rule.words)) {
            all.rules.insert(0, Rule { at: time::now(), ..rule });
        }
        self.save(&all)
    }

    /// Offers the rules in the CLAUDE.md of this folder, and of the Git project around it. `folder`: of a session on this computer.
    pub fn gather(&self, folder: &str) -> Result<(), &'static str> {
        let docs = docs_of(folder);
        if docs.is_empty() {
            return Err(NO_DOC);
        }
        let mut all = lock(&self.all);
        let mut count = 0;
        for (place, doc) in docs {
            for words in rules_in(&doc) {
                let rule = Rule { words, because: format!("From {DOC}"), at: time::now(), folder: place.clone(), ..Rule::default() };
                count += usize::from(all.take(Offer { rule, key: String::new() }));
            }
        }
        match count {
            0 if all.offers.len() < MAX_OFFERS => Err(NOTHING_NEW),
            0 => Ok(()),
            _ => self.save(&all),
        }
    }

    /// While the lock is held, so that two never write at once.
    fn save(&self, all: &All) -> Result<(), &'static str> {
        if self.folder.as_os_str().is_empty() {
            return Ok(());
        }
        if self.is_locked {
            return Err(NOT_SAVED);
        }
        let json = serde_json::to_string(all).unwrap_or_default();
        write_file(&self.folder.join(FILE), &json, true).map_err(|e| {
            log(self.folder.parent().unwrap_or(&self.folder), &format!("plugin: the rules could not be saved: {e}"));
            NOT_SAVED
        })
    }
}

impl All {
    /// Whatever stands in the file: what is no rule is left out. None: it is damaged.
    fn load(bytes: &[u8]) -> Option<All> {
        #[derive(Default, Deserialize)]
        #[serde(default)]
        struct Saved {
            rules: Vec<serde_json::Value>,
            offers: Vec<serde_json::Value>,
            never: Vec<serde_json::Value>,
            gone: Vec<serde_json::Value>,
        }
        let saved: Saved = serde_json::from_slice(bytes).ok()?;
        let mut all = All::default();
        for rule in saved.rules.into_iter().filter_map(|r| checked(serde_json::from_value(r).ok()?)) {
            if all.rules.len() < MAX_RULES && !all.knows(&plain(&rule.words)) {
                let is_id = rule.id.len() == 16 && rule.id.bytes().all(|b| b.is_ascii_hexdigit()) && all.rules.iter().all(|r| r.id != rule.id);
                let id = if is_id { rule.id } else { new_id() };
                all.rules.push(Rule { id, ..rule });
            }
        }
        for rule in saved.never.into_iter().filter_map(|r| checked(serde_json::from_value(r).ok()?)).take(MAX_NEVER) {
            let is_id = rule.id.len() == 16 && rule.id.bytes().all(|b| b.is_ascii_hexdigit()) && all.rules.iter().chain(&all.never).all(|r| r.id != rule.id);
            let id = if is_id { rule.id } else { new_id() };
            all.never.push(Rule { id, ..rule });
        }
        let is_hash = |gone: &String| gone.len() == 32 && gone.bytes().all(|b| b.is_ascii_hexdigit());
        all.gone = saved.gone.iter().filter_map(|gone| gone.as_str().map(str::to_owned)).filter(is_hash).take(MAX_GONE).collect();
        for offer in saved.offers {
            if let Ok(offer) = serde_json::from_value(offer) {
                all.take(offer);
            }
        }
        Some(all)
    }

    /// Nothing like it is offered again, and nothing like it waits.
    fn refuse(&mut self, rule: Rule) {
        self.offers.retain(|o| !is_like(&o.rule.words, &rule.words));
        self.never.retain(|r| plain(&r.words) != plain(&rule.words));
        self.never.insert(0, rule);
        if self.never.len() > MAX_NEVER {
            if let Some(oldest) = self.never.pop() {
                self.is_gone(&oldest.words);
            }
        }
    }

    fn knows(&self, words: &str) -> bool {
        words.is_empty() || self.rules.iter().chain(self.offers.iter().map(|o| &o.rule)).any(|r| plain(&r.words) == words) || self.gone.contains(&hash(words))
    }

    fn is_gone(&mut self, words: &str) {
        self.gone.push(hash(&plain(words)));
        let more = self.gone.len().saturating_sub(MAX_GONE);
        self.gone.drain(..more);
    }

    fn take(&mut self, offer: Offer) -> bool {
        let Some(mut rule) = checked(offer.rule).filter(|r| !self.knows(&plain(&r.words)) && !self.never.iter().any(|old| is_like(&old.words, &r.words))) else { return false };
        let key = text::clean(&offer.key, MAX_KEY);
        if self.rules.iter().any(|r| r.id == rule.id) {
            self.offers.retain(|o| o.rule.id != rule.id); // The newer decision is the one that counts.
        } else {
            rule.id = new_id();
        }
        if self.offers.len() >= MAX_OFFERS {
            // What the person has just said matters more than a line of a file, which can be gathered again.
            let Some(at) = self.offers.iter().rposition(|o| o.key.is_empty()).filter(|_| !key.is_empty()) else { return false };
            self.offers.remove(at);
        }
        self.offers.push(Offer { rule, key });
        true
    }
}

fn new_id() -> String {
    envelope::hex(&envelope::random_bytes::<8>())
}

/// One line without anything that nobody sees. None: it is too long, and half a rule could say the opposite.
fn tidy(words: &str) -> Option<String> {
    if words.len() > 20 * MAX_WORDS {
        return None;
    }
    let seen: String = words.chars().filter(|c| !text::is_unseen(*c)).collect();
    let line = text::clean(&seen, usize::MAX - 1).split_whitespace().collect::<Vec<_>>().join(" ");
    (text::len(&line) <= MAX_WORDS).then_some(line)
}

/// A rule from elsewhere, if it can be one.
fn checked(rule: Rule) -> Option<Rule> {
    // Another folder than the one that was meant, or none at all, would be worse than no rule.
    let is_path = text::len(&rule.folder) <= MAX_FOLDER && !rule.folder.chars().any(|c| c.is_control() || text::is_unseen(c));
    let words = tidy(&rule.words).filter(|words| is_path && !plain(words).is_empty())?;
    let because: String = text::head(&rule.because, 4 * MAX_WORDS).chars().filter(|c| !text::is_unseen(*c)).collect();
    let now = time::now();
    Some(Rule { words, because: text::clean(&because, MAX_WORDS), at: if (1..=now).contains(&rule.at) { rule.at } else { now }, ..rule })
}

/// The same for two texts that differ only in capitals, spaces and punctuation.
fn plain(words: &str) -> String {
    words.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// Two sentences that want the same with other small words or in another order. The opposite is not like it: "Never use tabs" is a new wish after
/// "Use tabs" was forgotten. What only has the same meaning is for the model to see (`way_asks.rs`).
pub fn is_like(one: &str, other: &str) -> bool {
    const SMALL: [&str; 46] = ["a", "an", "the", "of", "to", "in", "on", "at", "for", "with", "by", "and", "or", "is", "are", "be", "it", "its", "this", "that", "i", "me", "my", "you", "your", "we", "please", "always", "every", "each", "all", "any",
        "should", "must", "want", "like", "from", "now", "das", "die", "der", "immer", "תמיד", "את", "של", "כל"];
    const NOT: [&str; 21] = ["no", "not", "never", "dont", "doesnt", "without", "avoid", "stop", "cannot", "cant", "nie", "nicht", "kein", "keine", "ohne", "לא", "בלי", "אל", "אף", "לעולם", "אסור"];
    let read = |words: &str| {
        let words = words.to_lowercase().replace(['\'', '\u{2019}'], "");
        let (not, mut rest): (Vec<&str>, Vec<&str>) = words.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty() && !SMALL.contains(w)).partition(|w| NOT.contains(w));
        rest.iter_mut().filter(|w| w.len() > 3).for_each(|w| *w = ["ing", "ed", "es", "s"].iter().find_map(|end| w.strip_suffix(end)).filter(|w| w.len() > 2).unwrap_or(w));
        rest.sort_unstable();
        rest.dedup();
        (!not.is_empty(), rest.into_iter().map(str::to_owned).collect::<Vec<_>>())
    };
    let ((is_not, a), (is_other_not, b)) = (read(one), read(other));
    let both = a.iter().filter(|w| b.contains(w)).count();
    // Most of all the words, so that one more condition makes it another rule.
    plain(one) == plain(other) || is_not == is_other_not && both > 0 && both * 3 >= (a.len() + b.len() - both) * 2
}

fn hash(plain: &str) -> String {
    fingerprint::of(plain, 16)
}

fn is_within(folder: &str, outer: &str) -> bool {
    if cfg!(windows) { Path::new(&folder.to_lowercase()).starts_with(outer.to_lowercase()) } else { Path::new(folder).starts_with(outer) }
}

/// The same folder in the project itself, if this one is in a worktree of it: T3 Code can give each chat its own.
fn in_main(folder: &str) -> Option<String> {
    let here = Path::new(folder);
    let root = here.ancestors().filter(|_| local_doc::is_plain_local(folder)).find(|dir| dir.join(".git").exists())?;
    let mut mark = String::new();
    std::fs::File::open(root.join(".git").canonicalize().ok().filter(|mark| mark.is_file())?).ok()?.take(4096).read_to_string(&mut mark).ok()?;
    // Git can also write it from here: "../main/.git/worktrees/a".
    let mut own = PathBuf::new();
    for part in root.join(mark.strip_prefix("gitdir:")?.trim()).components() {
        if part == Component::ParentDir { own.pop(); } else { own.push(part); }
    }
    let trees = own.parent().filter(|dir| dir.ends_with(".git/worktrees"))?;
    Some(trees.parent()?.parent()?.join(here.strip_prefix(root).ok()?).to_str()?.trim_end_matches(['/', '\\']).to_owned())
}

/// The whole project around this folder. Without Git, it is the folder itself.
pub fn project_of(folder: &str) -> String {
    let root = Path::new(folder).ancestors().filter(|_| local_doc::is_plain_local(folder)).find(|dir| dir.join(".git").exists());
    let root = root.and_then(Path::to_str).unwrap_or(folder);
    in_main(root).unwrap_or_else(|| root.to_owned())
}

/// The text of each CLAUDE.md that counts there, with its folder. Nothing outside of the project is read, also not through a link.
fn docs_of(folder: &str) -> Vec<(String, String)> {
    if !local_doc::is_plain_local(folder) {
        return Vec::new();
    }
    let here = Path::new(folder);
    let project = here.ancestors().find(|dir| dir.join(".git").exists()).unwrap_or(here);
    let Ok(inside) = project.canonicalize() else { return Vec::new() };
    let places = [Some(here), Some(project).filter(|project| *project != here)];
    places.into_iter().flatten().filter_map(|place| {
        let file = local_doc::find(place.join(DOC).to_str()?)?.canonicalize().ok().filter(|file| file.starts_with(&inside))?;
        let mut bytes = Vec::new();
        std::fs::File::open(file).ok()?.take(MAX_DOC + 1).read_to_end(&mut bytes).ok()?;
        let place = place.to_str()?;
        (bytes.len() as u64 <= MAX_DOC).then(|| (in_main(place).unwrap_or_else(|| place.to_owned()), local_doc::decode(&bytes)))
    }).collect()
}

/// The first sentence of each point below a heading that speaks of rules or decisions. Points below another point only explain it.
fn rules_in(doc: &str) -> Vec<String> {
    let mut points: Vec<String> = Vec::new();
    let (mut level, mut fence, mut is_comment, mut is_open) = (None, None, false, false);
    for line in doc.lines() {
        let words = line.trim();
        let mark = words.chars().next().unwrap_or(' ');
        let marks = words.chars().take_while(|c| *c == mark).count();
        if let Some((sign, count)) = fence {
            if mark == sign && marks >= count && words.len() == marks {
                fence = None;
            }
            continue;
        }
        // Whoever reads the page of this file does not see a comment.
        if is_comment || words.starts_with("<!--") {
            is_comment = !words.contains("-->");
            is_open = false;
        } else if matches!(mark, '`' | '~') && marks >= 3 {
            fence = Some((mark, marks));
            is_open = false;
        } else if mark == '#' && marks <= 6 && words[marks..].starts_with(' ') {
            if level.is_none_or(|outer| marks <= outer) {
                level = speaks_of_rules(words).then_some(marks);
            }
            is_open = false;
        } else if let Some(point) = point_of(words) {
            is_open = level.is_some() && line.len() - line.trim_start().len() < 2;
            if is_open {
                points.push(point.to_owned());
            }
        } else if words.is_empty() {
            is_open = false;
        } else if let Some(point) = points.last_mut().filter(|_| is_open) {
            point.push(' ');
            point.push_str(words);
        }
    }
    let mut rules: Vec<String> = points.iter().filter_map(|point| {
        let words = first_sentence(point).replace("**", "").replace('`', "");
        // With a colon at its end, the rule itself stands below.
        tidy(&words).filter(|words| !words.ends_with(':') && !looks_secret(words))
    }).collect();
    // Other points often only describe something.
    rules.sort_by_key(|words| !is_strict(words));
    rules
}

fn is_strict(words: &str) -> bool {
    const SIGNS: [&str; 12] = ["never", "always", "must", "no", "not", "don't", "only", "every", "each", "prefer", "instead", "without"];
    words.to_lowercase().split(|c: char| !c.is_alphanumeric() && c != '\'').any(|word| SIGNS.contains(&word))
}

fn speaks_of_rules(heading: &str) -> bool {
    const SIGNS: [&str; 6] = ["decision", "decided", "rule", "convention", "guideline", "preference"];
    heading.to_lowercase().split(|c: char| !c.is_alphanumeric()).any(|word| SIGNS.contains(&word.strip_suffix('s').unwrap_or(word)))
}

/// What stands behind "- " or "1. ".
fn point_of(line: &str) -> Option<&str> {
    let rest = line.trim_start_matches(|c: char| c.is_ascii_digit());
    let signs: &[char] = if rest.len() == line.len() { &['-', '*', '+'] } else { &['.', ')'] };
    rest.strip_prefix(signs)?.strip_prefix(' ')
}

fn first_sentence(words: &str) -> &str {
    let is_end = |(at, sign): &(usize, &str)| {
        let (before, rest) = (&words[..*at], &words[at + sign.len()..]);
        // "0.5" and "a.rs" go on, and so do "e.g. this" and a sentence with others in quotes or brackets.
        let count = |sign| before.matches(sign).count();
        rest.starts_with(' ') && count('"') % 2 == 0 && count('(') <= count(')') && !["e.g", "i.e", "etc", "vs"].iter().any(|short| before.ends_with(short))
    };
    words.match_indices(['.', '!', '?']).find(is_end).map_or(words, |(at, sign)| &words[..at + sign.len()])
}

/// Better one rule too few than a password on the page.
pub fn looks_secret(words: &str) -> bool {
    const NAMES: [&str; 10] = ["pin", "pass", "password", "passwd", "passphrase", "secret", "token", "api key", "api_key", "apikey"];
    let small = words.to_lowercase();
    let is_told = |name: &str| small.match_indices(name).any(|(at, _)| {
        let rest = &small[at + name.len()..];
        let next = rest.split_whitespace().next().unwrap_or_default();
        let is_code = rest.starts_with(' ') && next.len() >= 4 && next.bytes().any(|b| b.is_ascii_digit());
        !small[..at].ends_with(char::is_alphanumeric) && (rest.trim_start().starts_with([':', '=']) || rest.starts_with(" is ") || is_code)
    });
    // Long, and with digits among its letters: no word of any language.
    let is_key = |word: &str| word.len() >= 16 && word.bytes().any(|b| b.is_ascii_digit()) && word.bytes().any(|b| b.is_ascii_alphabetic());
    NAMES.into_iter().any(is_told)
        || words.contains("-----BEGIN")
        || ["sk-", "ghp_", "github_pat_", "xox", "AKIA"].iter().any(|start| words.split(|c: char| !c.is_ascii_alphanumeric() && !matches!(c, '-' | '_')).any(|word| word.len() > 12 && word.starts_with(start)))
        || words.split_whitespace().any(|word| word.split_once("://").is_some_and(|(_, rest)| rest.contains('@')))
        || words.split(|c: char| !c.is_ascii_alphanumeric() && !matches!(c, '-' | '_' | '+' | '=')).any(is_key)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TempDir;

    fn offer(words: &str) -> Offer {
        Offer { rule: Rule { words: words.into(), because: "You said so.".into(), ..Rule::default() }, key: "a".into() }
    }

    fn words(way: &Way) -> Vec<String> {
        way.rules().into_iter().map(|r| r.words).collect()
    }

    fn offered(way: &Way) -> Vec<String> {
        way.offers().into_iter().map(|o| o.rule.words).collect()
    }

    fn id_of(way: &Way, words: &str) -> String {
        way.rules().into_iter().chain(way.offers().into_iter().map(|o| o.rule)).find(|r| r.words == words).unwrap().id
    }

    #[test]
    fn what_is_kept_stays_and_a_newer_decision_replaces_it() {
        let temp = TempDir::new();
        let dir = PathBuf::from(temp.path(""));
        let way = Way::load(&dir);
        assert!(!way.is_on() && way.rules().is_empty() && !dir.join(FILE).exists());
        way.write(" Use  tabs.\n").unwrap();
        assert!(way.offer(offer("Ask before a push.")) && !way.offer(offer("ask BEFORE, a push")) && !way.offer(offer("use tabs")) && !way.offer(offer(" ?! ")));
        let (tabs, push) = (id_of(&way, "Use tabs."), id_of(&way, "Ask before a push."));
        // Until the person keeps it, it is no rule.
        assert_eq!(vec!["Use tabs."], words(&Way::load(&dir)));
        way.keep(&push).unwrap();
        way.keep("nobody").unwrap();
        // The second one comes before the first one was answered.
        let replace = |words: &str| way.offer(Offer { rule: Rule { id: tabs.clone(), ..offer(words).rule }, key: "a".into() });
        assert!(replace("Use two spaces.") && replace("Use four spaces.") && offered(&way) == ["Use four spaces."]);
        let again = Way::load(&dir);
        assert_eq!((vec!["Ask before a push.", "Use tabs."], vec!["Use four spaces."]), (words(&again).iter().map(|w| &**w).collect(), offered(&again).iter().map(|w| &**w).collect()));
        again.keep(&tabs).unwrap();
        for way in [&again, &Way::load(&dir)] {
            assert_eq!((vec!["Use four spaces.".to_owned(), "Ask before a push.".into()], 0), (words(way), way.offers().len()));
            assert_eq!(tabs, way.rules()[0].id);
            assert!(!way.offer(offer("Use tabs!")), "it was replaced");
        }
        #[cfg(unix)]
        assert_eq!(0o600, std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(dir.join(FILE)).unwrap().permissions()) & 0o777);
    }

    #[test]
    fn nothing_like_a_forgotten_rule_comes_back_by_itself() {
        let temp = TempDir::new();
        let dir = PathBuf::from(temp.path(""));
        let way = Way::load(&dir);
        way.write("Always send PNGs of each change.").unwrap();
        assert!(way.offer(offer("Lists stay closed until I click.")) && way.offer(offer("Lists should be closed until I click on them.")) && way.offer(offer("Use tabs.")));
        way.forget(&id_of(&way, "Always send PNGs of each change.")).unwrap();
        way.drop(&id_of(&way, "Lists stay closed until I click.")).unwrap();
        assert_eq!(vec!["Use tabs."], offered(&way), "what is like it goes too");
        for way in [&way, &Way::load(&dir)] {
            assert_eq!(2, way.never().len());
            for again in ["always send pngs of each change", "Please send me a PNG of every change", "Of each change, send PNGs", "The lists stay closed until I click"] {
                assert!(!way.offer(offer(again)), "{again}");
            }
        }
        for new in ["Never send PNGs of changes.", "Send a video of each release.", "Send PNGs of each change to the designer before the review."] {
            assert!(way.offer(offer(new)), "{new}");
        }
        // Only the person brings it back: with a click, or by writing it.
        let way = Way::load(&dir);
        let id = way.never()[1].id.clone();
        way.back(&id).unwrap();
        assert_eq!((vec!["Always send PNGs of each change.".to_owned()], 1), (words(&way), way.never().len()));
        way.write("Lists stay closed until I click").unwrap();
        assert!(way.never().is_empty() && Way::load(&dir).never().is_empty());
    }

    #[test]
    fn a_line_of_a_file_that_was_dropped_leaves_only_a_hash() {
        let temp = TempDir::new();
        let dir = PathBuf::from(temp.path(""));
        let way = Way::load(&dir);
        assert!(way.offer(Offer { key: String::new(), ..offer("No Giraffe.") }));
        way.drop(&id_of(&way, "No Giraffe.")).unwrap();
        assert!(!std::fs::read_to_string(dir.join(FILE)).unwrap().contains("iraffe") && way.never().is_empty() && !Way::load(&dir).offer(offer("no giraffe")));
    }

    #[test]
    fn old_forgotten_rules_are_still_known() {
        let way = Way::default();
        (0..MAX_NEVER + 5).for_each(|i| lock(&way.all).refuse(Rule { words: format!("Word{i} thing{i}"), ..Rule::default() }));
        assert!(way.never().len() == MAX_NEVER && !way.offer(offer("word0 thing0")) && !way.offer(offer("Thing104 word104")));
    }

    #[test]
    fn no_file_can_break_it() {
        let temp = TempDir::new();
        let dir = PathBuf::from(temp.path(""));
        let long = "x".repeat(MAX_WORDS + 1);
        for bad in ["", "{", "[]", "null", "{\"rules\":5}", "{\"rules\":[", &"[".repeat(5000), &" ".repeat(MAX_FILE as usize + 1)] {
            std::fs::write(dir.join(FILE), bad).unwrap();
            let way = Way::load(&dir);
            assert!(way.rules().is_empty() && way.offers().is_empty());
        }
        std::fs::write(dir.join(FILE), [0xFF, 0, 0xC3]).unwrap();
        assert!(Way::load(&dir).rules().is_empty());
        let same = "0123456789abcdef";
        let file = serde_json::json!({
            "rules": [5, null, {"words": 5}, {"words": long}, {"words": "Good\u{202E} one\u{200B}.\u{7}", "id": "../../x", "because": long.repeat(9), "at": "x"},
                {"id": "../x", "words": "Good\u{202E} one\u{200B}.\u{7}", "because": long.repeat(9)}, {"id": same, "words": "good one"}, {"id": same, "words": "Two"}, {"id": same, "words": "Three"},
                {"words": "Lost", "folder": "/a\n"}, {"words": "Lost too", "folder": "/a".repeat(MAX_FOLDER)}],
            "offers": [{"rule": {"words": "Two!"}}, {"rule": {"words": "Four"}, "key": "k".repeat(900)}, {}, 7],
            "gone": [5, "short", hash("five")],
        });
        std::fs::write(dir.join(FILE), file.to_string()).unwrap();
        let way = Way::load(&dir);
        assert_eq!((vec!["Good one.".to_owned(), "Two".into(), "Three".into()], vec!["Four".to_owned()]), (words(&way), offered(&way)));
        let rules = way.rules();
        assert!(rules[0].id.len() == 16 && rules[1].id == same && rules[2].id != same && rules[0].at > 0);
        assert!(text::len(&rules[0].because) <= MAX_WORDS && way.offers()[0].key.len() <= MAX_KEY + 2);
        assert!(!way.offer(offer("Five")));
    }

    #[test]
    fn a_damaged_file_is_put_aside() {
        let temp = TempDir::new();
        let dir = PathBuf::from(temp.path(""));
        Way::load(&dir).write("Never red.").unwrap();
        let text = std::fs::read_to_string(dir.join(FILE)).unwrap();
        std::fs::write(dir.join(FILE), &text[..text.len() - 1]).unwrap();
        let way = Way::load(&dir);
        way.write("New").unwrap();
        assert!(std::fs::read_to_string(dir.join(DAMAGED)).unwrap().contains("Never red.") && words(&Way::load(&dir)) == ["New"]);
    }

    #[test]
    fn there_is_a_limit_for_everything() {
        let temp = TempDir::new();
        let way = Way { folder: PathBuf::from(temp.path("")), ..Way::default() };
        assert_eq!([Err(TOO_LONG), Err(TOO_LONG), Ok(()), Ok(())], [way.write(&"x".repeat(MAX_WORDS + 1)), way.write(&"ü ".repeat(99_999)), way.write(""), way.write("\u{200B}\n")]);
        assert!(!way.offer(offer(&"x".repeat(MAX_WORDS + 1))) && way.rules().is_empty());
        // Gathered ones make room for what the person says.
        assert!((0..MAX_OFFERS).all(|i| way.offer(Offer { key: String::new(), ..offer(&format!("Line {i}")) })));
        assert!(!way.offer(Offer { key: String::new(), ..offer("One more") }) && way.offer(offer("Said")));
        assert!(way.offers().len() == MAX_OFFERS && !offered(&way).contains(&format!("Line {}", MAX_OFFERS - 1)));
        assert!((1..MAX_OFFERS).all(|i| way.offer(offer(&format!("Said {i}")))) && !way.offer(offer("Too much")));
        {
            let mut all = lock(&way.all);
            all.rules = (0..MAX_RULES).map(|i| Rule { id: new_id(), words: format!("Rule {i}"), ..Rule::default() }).collect();
            (0..MAX_GONE + 50).for_each(|i| all.is_gone(&i.to_string()));
            assert_eq!(MAX_GONE, all.gone.len());
        }
        assert_eq!([Err(FULL), Err(FULL), Ok(())], [way.write("New"), way.keep(&id_of(&way, "Said")), way.write("RULE 7")]);
        assert!(way.rules().len() == MAX_RULES && way.rules()[0].words == "RULE 7" && way.offers().len() == MAX_OFFERS);
        let again = Way::load(Path::new(&temp.path("")));
        assert_eq!((MAX_RULES, MAX_OFFERS), (again.rules().len(), again.offers().len()));
    }

    #[test]
    fn a_rule_counts_in_its_folder_and_below() {
        let way = Way::default();
        lock(&way.all).rules = ["", "/a/b"].map(|folder| Rule { words: folder.into(), folder: folder.into(), ..Rule::default() }).to_vec();
        assert_eq!([2, 2, 1, 1, 1], ["/a/b", "/a/b/c/", "/a/bc", "/a", ""].map(|folder| way.for_work(folder).len()));
    }

    #[test]
    fn only_points_about_rules_are_read_from_a_file() {
        let doc = "# Project\n- Not here.\n\n## Decisions the user made\n\n- **Never** use `unwrap`, e.g. in\n  tests. It crashes.\n  - A detail.\n* Keep version 0.5 of a.rs\n* Say \"No. Stop.\" (or less. Much less) then. More.\n\nJust text.\n1. Ask first! Then push.\n\
            - These hold:\n  - x\n```\n- Code.\n# Code\n```\n### Drawing\n- Blue only.\n<!--\n- Hidden.\n-->\n<!-- - Hidden too. -->\n- The password is hunter2\n- Use sk-ant-api03-abcdefghijkl here.\n- Deploy with Ab3dEf6hIj9lMn2pQr.\n\
            - See https://me:pw@host/x\n- API key: abc\n## Else\n- Not this.\n## House rules\r\n- Yes.\r\n## Rulers\n- No.\n~~~\n## Rules\n- Never closed.";
        assert_eq!(vec!["Never use unwrap, e.g. in tests.", "Say \"No. Stop.\" (or less. Much less) then.", "Blue only.", "Keep version 0.5 of a.rs", "Ask first!", "Yes."], rules_in(doc));
        let long = format!("## Rules\n- {}.\n- {} x. More.\n-\n- \n#\n", "ü".repeat(MAX_WORDS), "word ".repeat(30));
        assert_eq!(1, rules_in(&long).len());
    }

    #[test]
    fn a_project_gives_offers_and_never_rules() {
        let temp = TempDir::new();
        let (dir, project) = (PathBuf::from(temp.path("")), PathBuf::from(temp.path("project")));
        let (inner, here) = (project.join("a/b"), project.to_str().unwrap().to_owned());
        std::fs::create_dir_all(&inner).unwrap();
        let way = Way::load(&dir);
        let gather = |folder: &Path| way.gather(folder.to_str().unwrap());
        assert_eq!([Err(NO_DOC); 4], [gather(&project), gather(&dir.join("gone")), way.gather(""), way.gather("//server/share")]);
        let lines: String = (0..30).map(|i| format!("- Rule number {i}.\n")).collect();
        std::fs::write(project.join(DOC), format!("# Rules\n{lines}")).unwrap();
        assert_eq!(Err(NO_DOC), gather(&inner), "it is no project of Git, so nothing above counts");
        std::fs::create_dir(project.join(".git")).unwrap();
        std::fs::write(inner.join(DOC), "# Rules\n- Inner.\n").unwrap();
        gather(&inner).unwrap();
        let offers = way.offers();
        assert_eq!((MAX_OFFERS, "Inner.", "Rule number 0."), (offers.len(), &*offers[0].rule.words, &*offers[1].rule.words));
        assert_eq!((inner.to_str().unwrap(), &*here, "From CLAUDE.md", ""), (&*offers[0].rule.folder, &*offers[1].rule.folder, &*offers[1].rule.because, &*offers[1].key));
        assert!(way.rules().is_empty());
        assert_eq!(Ok(()), gather(&inner), "they are full, and that is no problem");
        for offer in offers {
            way.drop(&offer.rule.id).unwrap();
        }
        gather(&project).unwrap();
        assert_eq!((11, "Rule number 19."), (way.offers().len(), &*way.offers()[0].rule.words));
        assert_eq!(Err(NOTHING_NEW), gather(&project));
        std::fs::write(project.join(DOC), vec![b'x'; MAX_DOC as usize + 1]).unwrap();
        assert_eq!(Err(NO_DOC), gather(&project));
    }

    #[cfg(unix)]
    #[test]
    fn no_link_leads_out_of_the_project() {
        use std::os::unix::fs::symlink;
        let temp = TempDir::new();
        let (dir, project) = (PathBuf::from(temp.path("")), PathBuf::from(temp.path("project")));
        std::fs::create_dir(&project).unwrap();
        std::fs::write(dir.join("other.md"), "# Rules\n- Outside.").unwrap();
        std::fs::write(project.join("AGENTS.md"), "# Rules\n- Inside.").unwrap();
        let way = Way::load(&dir);
        let link = |to: &str| {
            let _ = std::fs::remove_file(project.join(DOC));
            symlink(to, project.join(DOC)).unwrap();
            way.gather(project.to_str().unwrap())
        };
        assert_eq!([Err(NO_DOC), Err(NO_DOC), Err(NO_DOC), Ok(())], [link("../other.md"), link("/dev/zero"), link(DOC), link("AGENTS.md")]);
        assert_eq!(vec!["Inside."], offered(&way));
    }

    #[test]
    fn a_worktree_belongs_to_its_project() {
        let temp = TempDir::new();
        let (main, tree) = (PathBuf::from(temp.path("main")), PathBuf::from(temp.path("tree")));
        std::fs::create_dir_all(main.join(".git/worktrees/tree")).unwrap();
        std::fs::create_dir_all(tree.join("src")).unwrap();
        std::fs::write(tree.join(DOC), "# Rules\n- It is blue.\n- Never red.").unwrap();
        let mark = |to: &str| std::fs::write(tree.join(".git"), to).unwrap();
        mark(&format!("gitdir: {}\n", main.join(".git/worktrees/tree").display()));
        let way = Way::default();
        way.gather(tree.to_str().unwrap()).unwrap();
        assert_eq!(vec!["Never red.", "It is blue."], offered(&way), "what sounds like a rule comes first");
        way.keep(&id_of(&way, "Never red.")).unwrap();
        assert_eq!(main.to_str().unwrap(), way.rules()[0].folder);
        assert_eq!([1, 1, 1, 0], [&tree, &tree.join("src"), &main, &PathBuf::from(temp.path("other"))].map(|dir| way.for_work(dir.to_str().unwrap()).len()));
        assert!(way.offer(Offer { rule: Rule { folder: tree.join("src").to_str().unwrap().into(), ..offer("Only here.").rule }, key: "a".into() }));
        assert_eq!(main.to_str().unwrap(), way.offers().last().unwrap().rule.folder);
        mark("gitdir: ../main/.git/worktrees/tree");
        assert_eq!(1, way.for_work(tree.to_str().unwrap()).len(), "Git can write it from there");
        for other in ["", "gitdir:", "gitdir: /", "gitdir: ../main/.git/modules/tree", "\u{0}"] {
            mark(other);
            assert_eq!(0, way.for_work(tree.to_str().unwrap()).len(), "{other}");
        }
    }

    /// The main real case: the notes of this very project. With --nocapture, it shows what comes out of them.
    #[test]
    fn our_own_notes_give_offers() {
        let rules = rules_in(include_str!("../../../../CLAUDE.md"));
        println!("{} points\n{}", rules.len(), rules.join("\n"));
        assert!(rules.len() > 20 && rules.iter().all(|r| text::len(r) <= MAX_WORDS && !r.contains("**")));
        assert!(rules.iter().any(|r| r == "Long tables turn corners instead of getting long and boring."));
    }
}
