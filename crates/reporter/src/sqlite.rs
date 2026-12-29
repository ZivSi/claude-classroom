//! Reads single rows from the database of another program, without SQLite itself: the reporter for Linux cannot load
//! libraries. Never writes and takes no locks, so it cannot hold up whoever owns the file. Whatever it does not
//! understand, or what changes while it reads, is simply not found.
//! The format: https://www.sqlite.org/fileformat2.html

use std::cmp::Ordering;
use std::collections::HashMap;
use std::fs::File;
use std::path::Path;

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Null,
    Int(i64),
    Text(String),
    /// A number with a fraction, or bytes.
    Other,
}

pub struct Database {
    file: File,
    page_size: usize,
    /// What of a page can be used.
    usable: usize,
    log: Option<Log>,
}

/// The write-ahead log: the newest pages, until SQLite moves them into the file.
struct Log {
    file: File,
    header: [u8; 32],
    /// Where the newest copy of a page is.
    pages: HashMap<u32, u64>,
}

/// Larger rows than this are not ours.
const MAX_ROW: usize = 32 << 20;
const MAX_DEPTH: usize = 40;

const INDEX_INNER: u8 = 2;
const TABLE_INNER: u8 = 5;
const INDEX_LEAF: u8 = 10;
const TABLE_LEAF: u8 = 13;

/// In one step. The log has a thousand places to read.
#[cfg(unix)]
fn read_at(file: &File, at: u64, into: &mut [u8]) -> Option<()> {
    std::os::unix::fs::FileExt::read_exact_at(file, into, at).ok()
}

#[cfg(windows)]
fn read_at(file: &File, mut at: u64, mut into: &mut [u8]) -> Option<()> {
    while !into.is_empty() {
        let count = std::os::windows::fs::FileExt::seek_read(file, into, at).ok().filter(|count| *count > 0)?;
        into = into.get_mut(count..)?;
        at += count as u64;
    }
    Some(())
}

fn number(bytes: &[u8], at: usize, size: usize) -> Option<usize> {
    Some(bytes.get(at..at.checked_add(size)?)?.iter().fold(0, |n, b| n << 8 | usize::from(*b)))
}

fn varint(bytes: &[u8], at: &mut usize) -> Option<i64> {
    let mut result: u64 = 0;
    for i in 0..9 {
        let byte = *bytes.get(*at)?;
        *at += 1;
        if i == 8 {
            return Some((result << 8 | u64::from(byte)) as i64);
        }
        result = result << 7 | u64::from(byte & 0x7F);
        if byte < 0x80 {
            break;
        }
    }
    Some(result as i64)
}

impl Database {
    pub fn open(path: &Path) -> Option<Database> {
        let file = File::open(path).ok()?;
        let mut header = [0; 100];
        read_at(&file, 0, &mut header)?;
        let page_size = match number(&header, 16, 2)? {
            1 => 65536,
            size => size,
        };
        if !header.starts_with(b"SQLite format 3\0") || !page_size.is_power_of_two() || page_size < 512 {
            return None;
        }
        let mut log_path = path.as_os_str().to_owned();
        log_path.push("-wal");
        let log = File::open(log_path).ok().and_then(|log| Log::read(log, page_size));
        Some(Database { file, page_size, usable: page_size - usize::from(header[20]), log })
    }

    /// The row with this text as its primary key, as pairs of column and value.
    pub fn row(&self, table: &str, key: &str) -> Option<Vec<(String, Value)>> {
        let (mut root, mut index, mut columns) = (None, None, Vec::new());
        let index_name = format!("sqlite_autoindex_{table}_1");
        self.each_row(1, 0, &mut |row| {
            let [_, Value::Text(name), _, Value::Int(page), sql] = &row[..] else { return };
            if name == table {
                root = u32::try_from(*page).ok();
                if let Value::Text(sql) = sql {
                    columns = columns_of(sql);
                }
            } else if *name == index_name {
                index = u32::try_from(*page).ok();
            }
        })?;
        let row = self.row_at(root?, self.find(index?, key.as_bytes())?)?;
        // SQLite starts its log again from time to time. Then what was read can be a mix.
        if self.log.as_ref().is_some_and(|log| !log.is_same()) {
            return None;
        }
        Some(columns.into_iter().zip(row).collect())
    }

    /// These columns of all rows of a table. None if it is not there, has no such column, or changed meanwhile.
    pub fn each<const N: usize>(&self, table: &str, names: [&str; N], visit: &mut dyn FnMut([Value; N])) -> Option<()> {
        let (mut root, mut columns) = (None, Vec::new());
        self.each_row(1, 0, &mut |row| {
            if let [Value::Text(kind), Value::Text(name), _, Value::Int(page), Value::Text(sql)] = &row[..] {
                if kind == "table" && name == table {
                    (root, columns) = (u32::try_from(*page).ok(), columns_of(sql));
                }
            }
        })?;
        let places = names.map(|name| columns.iter().position(|column| column == name));
        if places.contains(&None) {
            return None;
        }
        // A row from before a column was added ends without it.
        let mut take = |mut row: Vec<Value>| visit(places.map(|at| at.and_then(|at| row.get_mut(at)).map_or(Value::Null, |v| std::mem::replace(v, Value::Null))));
        self.each_row(root?, 0, &mut take)?;
        self.log.as_ref().is_none_or(Log::is_same).then_some(())
    }

    /// These parts of all entries of an index. Each part goes by some words that only its column has.
    pub fn entries<const N: usize>(&self, index: &str, parts: [&str; N]) -> Option<Vec<[Value; N]>> {
        let (mut root, mut columns) = (None, Vec::new());
        self.each_row(1, 0, &mut |row| {
            if let [_, Value::Text(name), _, Value::Int(page), Value::Text(sql)] = &row[..] {
                if name == index {
                    (root, columns) = (u32::try_from(*page).ok(), parts_of(sql));
                }
            }
        })?;
        let places = parts.map(|part| columns.iter().position(|column| column.contains(part)));
        if places.contains(&None) {
            return None;
        }
        let mut result = Vec::new();
        self.each_entry(root?, 0, &mut |entry| result.push(places.map(|at| at.and_then(|at| entry.get(at).cloned()).unwrap_or(Value::Null))))?;
        self.log.as_ref().is_none_or(Log::is_same).then_some(result)
    }

    fn page(&self, number: u32) -> Option<Page> {
        let mut bytes = vec![0; self.page_size];
        match self.log.as_ref().and_then(|log| Some((&log.file, *log.pages.get(&number)?))) {
            Some((log, at)) => read_at(log, at, &mut bytes)?,
            None => read_at(&self.file, u64::from(number.checked_sub(1)?) * self.page_size as u64, &mut bytes)?,
        }
        let start = if number == 1 { 100 } else { 0 };
        let kind = *bytes.get(start)?;
        let count = self::number(&bytes, start + 3, 2)?;
        let is_inner = matches!(kind, INDEX_INNER | TABLE_INNER);
        let last = if is_inner { self::number(&bytes, start + 8, 4)? as u32 } else { 0 };
        let first = start + if is_inner { 12 } else { 8 };
        let cells = (0..count).map(|i| self::number(&bytes, first + i * 2, 2)).collect::<Option<Vec<_>>>()?;
        Some(Page { kind, bytes, cells, last })
    }

    /// The content of a cell, which can go on in other pages.
    fn payload(&self, page: &Page, mut at: usize, size: i64) -> Option<Vec<u8>> {
        let size = usize::try_from(size).ok().filter(|s| *s <= MAX_ROW)?;
        let part = |of: usize| ((self.usable - 12) * of / 255).checked_sub(23);
        let most = if page.kind == TABLE_LEAF { self.usable - 35 } else { part(64)? };
        let here = if size <= most {
            size
        } else {
            let least = part(32)?;
            let fits = least + (size - least) % (self.usable - 4);
            if fits <= most { fits } else { least }
        };
        let mut result = page.bytes.get(at..at + here)?.to_vec();
        at += here;
        let mut next = if here < size { number(&page.bytes, at, 4)? as u32 } else { 0 };
        while result.len() < size {
            let mut bytes = vec![0; self.page_size];
            match self.log.as_ref().and_then(|log| Some((&log.file, *log.pages.get(&next)?))) {
                Some((log, at)) => read_at(log, at, &mut bytes)?,
                None => read_at(&self.file, u64::from(next.checked_sub(1)?) * self.page_size as u64, &mut bytes)?,
            }
            next = number(&bytes, 0, 4)? as u32;
            let more = (size - result.len()).min(self.usable - 4);
            result.extend_from_slice(bytes.get(4..4 + more)?);
        }
        Some(result)
    }

    fn each_row(&self, root: u32, depth: usize, visit: &mut dyn FnMut(Vec<Value>)) -> Option<()> {
        let page = self.page(root).filter(|_| depth < MAX_DEPTH)?;
        for cell in &page.cells {
            let mut at = *cell;
            if page.kind == TABLE_INNER {
                self.each_row(number(&page.bytes, at, 4)? as u32, depth + 1, visit)?;
            } else if page.kind == TABLE_LEAF {
                let size = varint(&page.bytes, &mut at)?;
                varint(&page.bytes, &mut at)?;
                visit(values(&self.payload(&page, at, size)?)?);
            } else {
                return None;
            }
        }
        if page.kind == TABLE_INNER { self.each_row(page.last, depth + 1, visit) } else { Some(()) }
    }

    fn each_entry(&self, root: u32, depth: usize, visit: &mut dyn FnMut(Vec<Value>)) -> Option<()> {
        let page = self.page(root).filter(|p| depth < MAX_DEPTH && matches!(p.kind, INDEX_INNER | INDEX_LEAF))?;
        let is_inner = page.kind == INDEX_INNER;
        for cell in &page.cells {
            let mut at = *cell;
            if is_inner {
                self.each_entry(number(&page.bytes, at, 4)? as u32, depth + 1, visit)?;
                at += 4;
            }
            let size = varint(&page.bytes, &mut at)?;
            visit(values(&self.payload(&page, at, size)?)?);
        }
        if is_inner { self.each_entry(page.last, depth + 1, visit) } else { Some(()) }
    }

    /// Looks up a text in an index. Returns the number of its row.
    fn find(&self, mut root: u32, key: &[u8]) -> Option<i64> {
        for _ in 0..MAX_DEPTH {
            let page = self.page(root).filter(|p| matches!(p.kind, INDEX_INNER | INDEX_LEAF))?;
            let mut next = page.last;
            for cell in &page.cells {
                let is_inner = page.kind == INDEX_INNER;
                let mut at = cell + if is_inner { 4 } else { 0 };
                let size = varint(&page.bytes, &mut at)?;
                let entry = values(&self.payload(&page, at, size)?)?;
                let [Value::Text(text), Value::Int(row)] = &entry[..] else { return None };
                match key.cmp(text.as_bytes()) {
                    Ordering::Equal => return Some(*row),
                    Ordering::Less if is_inner => {
                        next = number(&page.bytes, *cell, 4)? as u32;
                        break;
                    }
                    Ordering::Less => return None,
                    Ordering::Greater => {}
                }
            }
            if page.kind == INDEX_LEAF {
                return None;
            }
            root = next;
        }
        None
    }

    fn row_at(&self, mut root: u32, wanted: i64) -> Option<Vec<Value>> {
        for _ in 0..MAX_DEPTH {
            let page = self.page(root).filter(|p| matches!(p.kind, TABLE_INNER | TABLE_LEAF))?;
            let mut next = page.last;
            for cell in &page.cells {
                let mut at = *cell;
                if page.kind == TABLE_INNER {
                    at += 4;
                    if wanted <= varint(&page.bytes, &mut at)? {
                        next = number(&page.bytes, *cell, 4)? as u32;
                        break;
                    }
                } else {
                    let size = varint(&page.bytes, &mut at)?;
                    if varint(&page.bytes, &mut at)? == wanted {
                        return values(&self.payload(&page, at, size)?);
                    }
                }
            }
            if page.kind == TABLE_LEAF {
                return None;
            }
            root = next;
        }
        None
    }
}

struct Page {
    kind: u8,
    bytes: Vec<u8>,
    /// Where they start.
    cells: Vec<usize>,
    /// The page after the last cell.
    last: u32,
}

impl Log {
    fn read(file: File, page_size: usize) -> Option<Log> {
        let mut header = [0; 32];
        read_at(&file, 0, &mut header)?;
        if number(&header, 0, 4)? & !1 != 0x377F_0682 || number(&header, 8, 4)? != page_size {
            return None;
        }
        let (mut pages, mut waiting) = (HashMap::new(), Vec::new());
        let mut at = 32;
        let mut frame = [0; 24];
        while read_at(&file, at, &mut frame).is_some() {
            // Left over from before the log started again.
            if frame[8..16] != header[16..24] {
                break;
            }
            waiting.push((number(&frame, 0, 4)? as u32, at + 24));
            // Only whole transactions count.
            if frame[4..8] != [0; 4] {
                pages.extend(waiting.drain(..));
            }
            at += 24 + page_size as u64;
        }
        Some(Log { file, header, pages })
    }

    fn is_same(&self) -> bool {
        let mut now = [0; 32];
        read_at(&self.file, 0, &mut now).is_some() && now == self.header
    }
}

fn values(record: &[u8]) -> Option<Vec<Value>> {
    let mut at = 0;
    let mut body = usize::try_from(varint(record, &mut at)?).ok()?;
    let end = body;
    let mut result = Vec::new();
    while at < end {
        let kind = usize::try_from(varint(record, &mut at)?).ok()?;
        let size = match kind {
            0 | 8 | 9 => 0,
            1..=4 => kind,
            5 => 6,
            6 | 7 => 8,
            _ => kind.checked_sub(12)? / 2,
        };
        let bytes = record.get(body..body.checked_add(size)?)?;
        body += size;
        result.push(match kind {
            0 => Value::Null,
            8 | 9 => Value::Int(kind as i64 - 8),
            1..=6 => {
                let start = if bytes.first().is_some_and(|b| *b >= 0x80) { -1 } else { 0 };
                Value::Int(bytes.iter().fold(start, |n, b| n << 8 | i64::from(*b)))
            }
            _ if kind >= 13 && kind % 2 == 1 => Value::Text(String::from_utf8_lossy(bytes).into_owned()),
            _ => Value::Other,
        });
    }
    Some(result)
}

/// What the command that made a table or an index says about each column.
fn parts_of(sql: &str) -> Vec<String> {
    let Some((_, inside)) = sql.split_once('(') else { return Vec::new() };
    let (mut depth, mut parts) = (0, vec![String::new()]);
    for c in inside.chars() {
        match c {
            '(' => depth += 1,
            ')' if depth == 0 => break,
            ')' => depth -= 1,
            ',' if depth == 0 => {
                parts.push(String::new());
                continue;
            }
            _ => {}
        }
        if let Some(part) = parts.last_mut() {
            part.push(c);
        }
    }
    parts
}

/// The names of the columns of a table.
fn columns_of(sql: &str) -> Vec<String> {
    let name = |part: &String| Some(part.split_whitespace().next()?.trim_matches(['"', '`', '[', ']']).to_owned());
    parts_of(sql).iter().filter_map(name).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TempDir;

    /// Made by SQLite 3.55 (see `docs/ARCHITECTURE.md`, "T3 Code"): small pages, 60 threads in the file, and changes that are only in the log.
    pub fn example(dir: &TempDir) -> std::path::PathBuf {
        let path = std::path::PathBuf::from(dir.path("statev2.sqlite"));
        std::fs::write(&path, include_bytes!("../testdata/threads.sqlite")).unwrap();
        std::fs::write(dir.path("statev2.sqlite-wal"), include_bytes!("../testdata/threads.sqlite-wal")).unwrap();
        path
    }

    #[test]
    fn finds_rows_in_the_file_and_in_the_log() {
        let dir = TempDir::new();
        let database = Database::open(&example(&dir)).unwrap();
        let get = |key: &str, column: &str| database.row("orchestration_v2_projection_threads", key).map(|r| r.into_iter().find(|c| c.0 == column).unwrap().1);
        for i in 0..60 {
            let Some(Value::Text(json)) = get(&format!("thread:{i}"), "payload_json") else { panic!("{i}") };
            assert!(json.starts_with('{') && json.ends_with('}') && json.len() > i * 40, "{i}");
        }
        assert_eq!(Some(Value::Null), get("thread:1", "archived_at"));
        assert_eq!(Some(Value::Text("2026-12-26".into())), get("thread:7", "archived_at"), "it is only in the log");
        assert_eq!(None, get("thread:60", "title"));
        assert_eq!(None, database.row("other", "thread:1"));
    }

    #[test]
    fn a_broken_file_is_no_problem() {
        let dir = TempDir::new();
        let path = example(&dir);
        survives(&path, &std::fs::read(&path).unwrap());
        std::fs::remove_file(dir.path("statev2.sqlite-wal")).unwrap();
        survives(&path, include_bytes!("../testdata/pins.sqlite"));
    }

    fn survives(path: &Path, whole: &[u8]) {
        let mut seed: usize = 7;
        for round in 0..400 {
            let mut bytes = whole.to_vec();
            for _ in 0..1 + round % 20 {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                let at = (seed >> 20) % bytes.len();
                bytes[at] = (seed >> 8) as u8;
            }
            bytes.truncate(whole.len() - (round % 7) * 100);
            std::fs::write(path, bytes).unwrap();
            if let Some(database) = Database::open(path) {
                database.entries("orchestration_v2_projection_threads_active_shell_idx", ["thread_id", "pinnedAt"]);
                for i in [0, 7, 33, 59] {
                    database.row("orchestration_v2_projection_threads", &format!("thread:{i}"));
                }
            }
        }
    }

    /// Compares with a real database: T3_DATABASE=file T3_KEYS=file with one id per line, then prints what was found.
    #[test]
    #[ignore = "needs a database"]
    fn reads_a_real_database() {
        let database = Database::open(Path::new(&std::env::var("T3_DATABASE").unwrap())).unwrap();
        for key in std::fs::read_to_string(std::env::var("T3_KEYS").unwrap()).unwrap().lines() {
            println!("ROW {key} {:?}", database.row("orchestration_v2_projection_threads", key));
        }
    }
}
