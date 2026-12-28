//! A small JSON reader and writer that keeps everything as it was written: the order, repeated names, numbers and escapes.
//! serde_json reads and writes our own files, but cannot take its place here: it sorts the names, drops repeated ones and
//! writes numbers anew, and the user's settings.json must survive a change. Every hook reads its input with this too. That
//! can be megabytes, so texts are borrowed from it and only resolved when somebody asks for them.

use std::borrow::Cow;

#[derive(Clone, Debug, PartialEq)]
pub enum Json<'a> {
    Null,
    Bool(bool),
    /// As it was written.
    Number(Cow<'a, str>),
    /// What stands between the quotes, still with its escapes.
    Text(Cow<'a, str>),
    List(Vec<Json<'a>>),
    Object(Vec<(Cow<'a, str>, Json<'a>)>),
}

/// Deeper input is refused, or it could use up the stack.
const MAX_DEPTH: usize = 64;

impl<'a> Json<'a> {
    /// The problem names the place only, because the input can hold secrets.
    pub fn parse(input: &'a str) -> Result<Json<'a>, String> {
        Self::read(Reader { input, at: 0, only: None, skips: false })
    }

    /// Checks all of it as well, but keeps only this member of the outermost object. For large files of which one part is needed.
    pub fn parse_only(input: &'a str, name: &str) -> Result<Json<'a>, String> {
        Self::read(Reader { input, at: 0, only: Some(name), skips: false })
    }

    fn read(mut reader: Reader<'a, '_>) -> Result<Json<'a>, String> {
        let input = reader.input;
        let value = reader.value(0).and_then(|v| {
            reader.space();
            if reader.at == input.len() { Some(v) } else { None }
        });
        value.ok_or_else(|| {
            let before = input.as_bytes().get(..reader.at).unwrap_or_default();
            let line = before.iter().filter(|b| **b == b'\n').count() + 1;
            let column = before.iter().rev().take_while(|b| **b != b'\n').count() + 1;
            format!("The problem is at line {line}, column {column}.")
        })
    }

    pub fn string(text: &str) -> Json<'static> {
        let mut raw = String::with_capacity(text.len());
        for c in text.chars() {
            match c {
                '"' => raw.push_str("\\\""),
                '\\' => raw.push_str("\\\\"),
                '\n' => raw.push_str("\\n"),
                '\r' => raw.push_str("\\r"),
                '\t' => raw.push_str("\\t"),
                c if c < ' ' => push_hex(&mut raw, c as u16),
                c => raw.push(c),
            }
        }
        Json::Text(raw.into())
    }

    pub fn get(&self, name: &str) -> Option<&Json<'a>> {
        match self {
            Json::Object(members) => members.iter().rev().find(|m| is_name(&m.0, name)).map(|m| &m.1),
            _ => None,
        }
    }

    /// The text of a member. None if it is something else, or holds half an emoji.
    pub fn text(&self, name: &str) -> Option<Cow<'_, str>> {
        match self.get(name) {
            Some(Json::Text(raw)) => decode(raw),
            _ => None,
        }
    }

    pub fn integer(&self, name: &str) -> Option<i64> {
        match self.get(name) {
            Some(Json::Number(n)) => n.parse().ok(),
            _ => None,
        }
    }

    pub fn is_true(&self, name: &str) -> bool {
        self.get(name) == Some(&Json::Bool(true))
    }

    pub fn is_object(&self) -> bool {
        matches!(self, Json::Object(_))
    }

    pub fn list(&self, name: &str) -> Option<&[Json<'a>]> {
        match self.get(name) {
            Some(Json::List(items)) => Some(items),
            _ => None,
        }
    }

    /// Two spaces for each level, like Claude Code writes it.
    pub fn pretty(&self, line_end: &str) -> String {
        let mut out = String::new();
        self.write(&mut out, &as_written, Some(line_end), 0);
        out
    }

    /// On one line, as it was written.
    pub fn compact(&self) -> String {
        let mut out = String::new();
        self.write(&mut out, &as_written, None, 0);
        out
    }

    /// On one line and always with the same escapes, so that equal input gives equal text. The fingerprints of calls are made
    /// from it, and also those of the old C# reporter: with other escapes, an update would lose track of open questions.
    /// None if there is half an emoji in it.
    pub fn canonical(&self) -> Option<String> {
        let mut out = String::new();
        self.write(&mut out, &escaped_anew, None, 0)?;
        Some(out)
    }

    /// `text` writes what stands between quotes, and None from it ends everything. Without `line_end`, all is on one line.
    fn write(&self, out: &mut String, text: &dyn Fn(&mut String, &str) -> Option<()>, line_end: Option<&str>, depth: usize) -> Option<()> {
        let quoted = |out: &mut String, raw: &str| {
            out.push('"');
            text(out, raw)?;
            out.push('"');
            Some(())
        };
        let line = |out: &mut String, depth: usize| {
            if let Some(end) = line_end {
                out.push_str(end);
                (0..depth).for_each(|_| out.push_str("  "));
            }
        };
        match self {
            Json::Null => out.push_str("null"),
            Json::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
            Json::Number(n) => out.push_str(n),
            Json::Text(raw) => quoted(out, raw)?,
            Json::List(items) => {
                out.push('[');
                for (i, item) in items.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    line(out, depth + 1);
                    item.write(out, text, line_end, depth + 1)?;
                }
                if !items.is_empty() {
                    line(out, depth);
                }
                out.push(']');
            }
            Json::Object(members) => {
                out.push('{');
                for (i, (name, value)) in members.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    line(out, depth + 1);
                    quoted(out, name)?;
                    out.push_str(if line_end.is_some() { ": " } else { ":" });
                    value.write(out, text, line_end, depth + 1)?;
                }
                if !members.is_empty() {
                    line(out, depth);
                }
                out.push('}');
            }
        }
        Some(())
    }
}

fn as_written(out: &mut String, raw: &str) -> Option<()> {
    out.push_str(raw);
    Some(())
}

fn escaped_anew(out: &mut String, raw: &str) -> Option<()> {
    for c in decode(raw)?.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            '"' | '&' | '\'' | '+' | '<' | '>' | '`' => push_hex(out, c as u16),
            ' '..='~' => out.push(c),
            _ => c.encode_utf16(&mut [0; 2]).iter().for_each(|unit| push_hex(out, *unit)),
        }
    }
    Some(())
}

pub fn is_name(raw: &str, name: &str) -> bool {
    raw == name || (raw.contains('\\') && decode(raw).is_some_and(|n| n == name))
}

fn push_hex(out: &mut String, unit: u16) {
    out.push_str(&format!("\\u{unit:04X}"));
}

/// Resolves the escapes. None if there is half an emoji.
pub fn decode(raw: &str) -> Option<Cow<'_, str>> {
    if !raw.contains('\\') {
        return Some(Cow::Borrowed(raw));
    }
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(at) = rest.find('\\') {
        out.push_str(&rest[..at]);
        let kind = rest.as_bytes().get(at + 1)?;
        rest = rest.get(at + 2..)?;
        match kind {
            b'n' => out.push('\n'),
            b'r' => out.push('\r'),
            b't' => out.push('\t'),
            b'b' => out.push('\u{8}'),
            b'f' => out.push('\u{c}'),
            b'u' => {
                let high = hex(rest)?;
                rest = rest.get(4..)?;
                if (0xD800..0xDC00).contains(&high) {
                    let low = rest.strip_prefix("\\u").and_then(hex).filter(|l| (0xDC00..0xE000).contains(l))?;
                    rest = rest.get(6..)?;
                    out.push(char::from_u32(0x10000 + ((high - 0xD800) << 10) + (low - 0xDC00))?);
                } else {
                    out.push(char::from_u32(high)?);
                }
            }
            other => out.push(*other as char),
        }
    }
    out.push_str(rest);
    Some(Cow::Owned(out))
}

fn hex(text: &str) -> Option<u32> {
    let digits = text.get(..4)?;
    if digits.bytes().all(|b| b.is_ascii_hexdigit()) { u32::from_str_radix(digits, 16).ok() } else { None }
}

struct Reader<'a, 'n> {
    input: &'a str,
    at: usize,
    /// The only member of the outermost object that is kept.
    only: Option<&'n str>,
    /// Right now, nothing is kept.
    skips: bool,
}

impl<'a> Reader<'a, '_> {
    fn peek(&self) -> Option<u8> {
        self.input.as_bytes().get(self.at).copied()
    }

    fn take(&mut self, wanted: u8) -> Option<()> {
        if self.peek()? != wanted {
            return None;
        }
        self.at += 1;
        Some(())
    }

    fn space(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\r' | b'\n')) {
            self.at += 1;
        }
    }

    fn word(&mut self, word: &str, value: Json<'a>) -> Option<Json<'a>> {
        if !self.input.as_bytes().get(self.at..)?.starts_with(word.as_bytes()) {
            return None;
        }
        self.at += word.len();
        Some(value)
    }

    fn value(&mut self, depth: usize) -> Option<Json<'a>> {
        self.space();
        match self.peek()? {
            b'{' if depth < MAX_DEPTH => {
                self.at += 1;
                let mut members = Vec::new();
                self.space();
                if self.take(b'}').is_some() {
                    return Some(Json::Object(members));
                }
                loop {
                    self.space();
                    let name = self.string()?;
                    self.space();
                    self.take(b':')?;
                    if depth == 0 {
                        self.skips = self.only.is_some_and(|only| !is_name(name, only));
                    }
                    let value = self.value(depth + 1)?;
                    if !self.skips {
                        members.push((Cow::Borrowed(name), value));
                    }
                    self.space();
                    if self.take(b',').is_none() {
                        self.take(b'}')?;
                        return Some(Json::Object(members));
                    }
                }
            }
            b'[' if depth < MAX_DEPTH => {
                self.at += 1;
                let mut items = Vec::new();
                self.space();
                if self.take(b']').is_some() {
                    return Some(Json::List(items));
                }
                loop {
                    let item = self.value(depth + 1)?;
                    if !self.skips {
                        items.push(item);
                    }
                    self.space();
                    if self.take(b',').is_none() {
                        self.take(b']')?;
                        return Some(Json::List(items));
                    }
                }
            }
            b'"' => Some(Json::Text(Cow::Borrowed(self.string()?))),
            b't' => self.word("true", Json::Bool(true)),
            b'f' => self.word("false", Json::Bool(false)),
            b'n' => self.word("null", Json::Null),
            _ => self.number(),
        }
    }

    fn string(&mut self) -> Option<&'a str> {
        self.take(b'"')?;
        let start = self.at;
        loop {
            // Texts can be long, so this goes to the next byte that matters.
            let rest = self.input.as_bytes().get(self.at..)?;
            let plain = memchr::memchr2(b'"', b'\\', rest).unwrap_or(rest.len());
            // All of them without a stop, which is many at a time.
            if rest[..plain].iter().fold(false, |any, b| any | (*b < b' ')) {
                self.at += rest.iter().position(|b| *b < b' ')?;
                return None;
            }
            self.at += plain;
            match self.peek()? {
                b'"' => {
                    self.at += 1;
                    return self.input.get(start..self.at - 1);
                }
                _ => {
                    self.at += 1;
                    match self.peek()? {
                        b'u' => {
                            hex(self.input.get(self.at + 1..)?)?;
                            self.at += 5;
                        }
                        b'"' | b'\\' | b'/' | b'b' | b'f' | b'n' | b'r' | b't' => self.at += 1,
                        _ => return None,
                    }
                }
            }
        }
    }

    fn digits(&mut self) -> Option<()> {
        let start = self.at;
        while matches!(self.peek(), Some(b'0'..=b'9')) {
            self.at += 1;
        }
        (self.at > start).then_some(())
    }

    fn number(&mut self) -> Option<Json<'a>> {
        let start = self.at;
        let _ = self.take(b'-');
        if self.take(b'0').is_none() {
            self.digits()?;
        }
        if self.take(b'.').is_some() {
            self.digits()?;
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.at += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.at += 1;
            }
            self.digits()?;
        }
        Some(Json::Number(Cow::Borrowed(self.input.get(start..self.at)?)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_what_it_does_not_need_to_know() {
        let text = r#"{"b":1.50,"a":[1e3,-0,{"x":"\u00e9\/é😀"}],"b":{},"c":[],"d":[null,true,false]}"#;
        assert_eq!(text, Json::parse(text).unwrap().compact());
        assert_eq!("{\n  \"a\": [\n    1\n  ],\n  \"b\": {}\n}", Json::parse(r#" {"a":[1],"b":{}} "#).unwrap().pretty("\n"));
    }

    #[test]
    fn refuses_what_is_not_json() {
        for bad in ["", "{", "{a:1}", "[1,]", "{\"a\":1,}", "01", "1.", "\"\\x\"", "\"\\u12g4\"", "\"a\nb\"", "tru", "1 2", "// x\n1", "\"\\u12", "\"\\", "-"] {
            assert!(Json::parse(bad).is_err(), "{bad}");
        }
        assert!(Json::parse(&"[".repeat(100_000)).is_err());
        assert!(Json::parse(&("[".repeat(64) + &"]".repeat(64))).is_ok());
        assert_eq!("The problem is at line 2, column 3.", Json::parse("{\n  x").unwrap_err());
    }

    #[test]
    fn one_member_can_be_enough() {
        let text = r#"{"a":[1,{"b":"x"}],"b":{"b":[2,{"c":3}]},"\u0062":{"d":[]},"e":"f"}"#;
        assert_eq!(r#"{"b":{"b":[2,{"c":3}]},"\u0062":{"d":[]}}"#, Json::parse_only(text, "b").unwrap().compact());
        assert_eq!("{}", Json::parse_only(text, "x").unwrap().compact());
        for end in 0..text.len() {
            assert!(Json::parse_only(&text[..end], "b").is_err(), "the rest is checked too");
        }
        assert_eq!(Json::parse("[1]"), Json::parse_only("[1]", "b"));
    }

    #[test]
    fn escapes_are_understood() {
        let value = Json::parse(r#"{"\u0061":"\"\\\/\b\f\n\r\t\ud83d\ude00é","half":"x\ud83d","low":"\ude00"}"#).unwrap();
        assert_eq!("\"\\/\u{8}\u{c}\n\r\t😀é", value.text("a").unwrap());
        assert_eq!((None, None), (value.text("half"), value.text("low")));
        assert_eq!(None, value.canonical());
        // The same text as the old C# reporter made.
        assert_eq!(r#"{"a":"\u003Ca\u003E\u0026\u0027\u0022\u002B\u0060/\\\u00E9\uD83D\uDE00\u007F"}"#, Json::parse("{\"a\":\"<a>&'\\\"+`/\\\\é😀\u{7f}\"}").unwrap().canonical().unwrap());
        assert_eq!(Json::string("a\"\\\n\u{1}é"), Json::parse(r#""a\"\\\n\u0001é""#).unwrap());
    }
}
