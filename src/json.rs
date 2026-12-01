use std::collections::BTreeMap;
use std::fmt::Write;

#[derive(Debug)]
pub enum Value {
    Null,
    Bool(bool),
    Number(String),
    String(String),
    Array(Vec<Value>),
    Object(Object),
}

pub type Object = BTreeMap<String, Value>;

impl Value {
    pub fn text(&self) -> Option<&str> {
        match self {
            Value::String(text) => Some(text),
            _ => None,
        }
    }

    #[inline(always)]
    fn release(&mut self, pending: &mut Vec<Value>) {
        match self {
            Value::Array(items) => pending.append(items),
            Value::Object(object) => pending.extend(std::mem::take(object).into_values()),
            _ => {}
        }
    }
}

impl PartialEq for Value {
    fn eq(&self, other: &Value) -> bool {
        let mut pending = vec![(self, other)];
        while let Some(pair) = pending.pop() {
            match pair {
                (Value::Null, Value::Null) => {}
                (Value::Bool(a), Value::Bool(b)) if a == b => {}
                (Value::Number(a), Value::Number(b)) if a == b => {}
                (Value::String(a), Value::String(b)) if a == b => {}
                (Value::Array(a), Value::Array(b)) if a.len() == b.len() => {
                    pending.extend(a.iter().zip(b));
                }
                (Value::Object(a), Value::Object(b)) if a.keys().eq(b.keys()) => {
                    pending.extend(a.values().zip(b.values()));
                }
                _ => return false,
            }
        }
        true
    }
}

impl Drop for Value {
    fn drop(&mut self) {
        if let Value::Array(_) | Value::Object(_) = self {
            let mut pending = Vec::new();
            self.release(&mut pending);
            while let Some(mut value) = pending.pop() {
                value.release(&mut pending);
            }
        }
    }
}

#[derive(Debug)]
pub struct Malformed(pub usize);

pub type Read<T> = Result<T, Malformed>;

enum Open {
    Array(Vec<Value>),
    Object(Object, String),
}

pub struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    pub fn new(bytes: &'a [u8]) -> Self {
        Reader { bytes, at: 0 }
    }

    pub fn malformed<T>(&self) -> Read<T> {
        Err(Malformed(self.at))
    }

    #[inline(always)]
    pub fn peek(&mut self) -> Option<u8> {
        while let Some(b' ' | b'\t' | b'\n' | b'\r') = self.bytes.get(self.at) {
            self.at += 1;
        }
        self.bytes.get(self.at).copied()
    }

    fn eat(&mut self, byte: u8) -> bool {
        let found = self.peek() == Some(byte);
        self.at += usize::from(found);
        found
    }

    fn expect(&mut self, byte: u8) -> Read<()> {
        if self.eat(byte) {
            Ok(())
        } else {
            self.malformed()
        }
    }

    fn literal(&mut self, text: &str) -> bool {
        let found = self.bytes[self.at..].starts_with(text.as_bytes());
        self.at += if found { text.len() } else { 0 };
        found
    }

    pub fn null(&mut self) -> bool {
        self.peek() == Some(b'n') && self.literal("null")
    }

    pub fn end(&mut self) -> Read<()> {
        if self.peek().is_none() {
            Ok(())
        } else {
            self.malformed()
        }
    }

    pub fn list(
        &mut self,
        [open, close]: [u8; 2],
        mut item: impl FnMut(&mut Self) -> Read<()>,
    ) -> Read<()> {
        self.expect(open)?;
        if self.eat(close) {
            return Ok(());
        }
        loop {
            item(self)?;
            match self.peek() {
                Some(b',') => self.at += 1,
                _ => return self.expect(close),
            }
        }
    }

    pub fn object(&mut self, mut member: impl FnMut(&mut Self, String) -> Read<()>) -> Read<()> {
        self.list(*b"{}", |reader| {
            let key = reader.key()?;
            member(reader, key)
        })
    }

    fn key(&mut self) -> Read<String> {
        let key = self.string()?;
        self.expect(b':')?;
        Ok(key)
    }

    pub fn value(&mut self) -> Read<Value> {
        let mut open = Vec::new();
        loop {
            let mut value = match self.peek() {
                Some(b'"') => Value::String(self.string()?),
                Some(b'-' | b'0'..=b'9') => Value::Number(self.number()?.to_string()),
                Some(b'{') => {
                    self.at += 1;
                    if !self.eat(b'}') {
                        open.push(Open::Object(Object::new(), self.key()?));
                        continue;
                    }
                    Value::Object(Object::new())
                }
                Some(b'[') => {
                    self.at += 1;
                    if !self.eat(b']') {
                        open.push(Open::Array(Vec::new()));
                        continue;
                    }
                    Value::Array(Vec::new())
                }
                Some(b't') if self.literal("true") => Value::Bool(true),
                Some(b'f') if self.literal("false") => Value::Bool(false),
                Some(b'n') if self.literal("null") => Value::Null,
                _ => return self.malformed(),
            };
            loop {
                let close = match open.last_mut() {
                    None => return Ok(value),
                    Some(Open::Object(object, key)) => {
                        object.insert(std::mem::take(key), value);
                        b'}'
                    }
                    Some(Open::Array(items)) => {
                        items.push(value);
                        b']'
                    }
                };
                match self.peek() {
                    Some(b',') => self.at += 1,
                    Some(byte) if byte == close => {
                        self.at += 1;
                        value = match open.pop() {
                            Some(Open::Object(object, _)) => Value::Object(object),
                            Some(Open::Array(items)) => Value::Array(items),
                            None => Value::Null,
                        };
                        continue;
                    }
                    _ => return self.malformed(),
                }
                if let Some(Open::Object(_, key)) = open.last_mut() {
                    *key = self.key()?;
                }
                break;
            }
        }
    }

    pub fn skip(&mut self) -> Read<()> {
        let mut depth = 0usize;
        loop {
            match self.peek() {
                Some(b'{' | b'[') => {
                    self.at += 1;
                    depth += 1;
                    continue;
                }
                Some(b'}' | b']') if depth > 0 => {
                    self.at += 1;
                    depth -= 1;
                }
                Some(b',' | b':') if depth > 0 => {
                    self.at += 1;
                    continue;
                }
                Some(b'"') => self.skip_string()?,
                Some(b'-' | b'0'..=b'9') => drop(self.number()?),
                _ if self.literal("true") || self.literal("false") || self.literal("null") => {}
                _ => return self.malformed(),
            }
            if depth == 0 {
                return Ok(());
            }
        }
    }

    fn skip_string(&mut self) -> Read<()> {
        self.at += 1;
        loop {
            match self.bytes.get(self.at) {
                Some(b'"') => break,
                Some(b'\\') => self.at += 2,
                Some(_) => self.at += 1,
                None => return self.malformed(),
            }
        }
        self.at += 1;
        Ok(())
    }

    fn digits(&self, mut at: usize) -> usize {
        while self.bytes.get(at).is_some_and(u8::is_ascii_digit) {
            at += 1;
        }
        at
    }

    #[inline(always)]
    fn number(&mut self) -> Read<&'a str> {
        let byte = |at: usize| self.bytes.get(at);
        let mut start = self.at + usize::from(byte(self.at) == Some(&b'-'));
        let mut end = self.digits(start);
        let mut valid = end > start;
        if byte(end) == Some(&b'.') {
            start = end + 1;
            end = self.digits(start);
            valid &= end > start;
        }
        if let Some(b'e' | b'E') = byte(end) {
            start = end + 1 + usize::from(matches!(byte(end + 1), Some(b'+' | b'-')));
            end = self.digits(start);
            valid &= end > start;
        }
        match std::str::from_utf8(&self.bytes[self.at..end]) {
            Ok(text) if valid => {
                self.at = end;
                Ok(text)
            }
            _ => self.malformed(),
        }
    }

    pub fn string(&mut self) -> Read<String> {
        self.expect(b'"')?;
        let mut out = String::new();
        loop {
            let rest = &self.bytes[self.at..];
            let ends = |&byte: &u8| byte < 0x20 || byte == b'"' || byte == b'\\';
            let Some(run) = rest.iter().position(ends) else {
                if !rest.is_ascii() {
                    let ascii = rest.iter().rev().take_while(|byte| byte.is_ascii());
                    self.at += rest.len() - ascii.count();
                }
                return self.malformed();
            };
            if run > 0 {
                match std::str::from_utf8(&rest[..run]) {
                    Ok(text) if out.is_empty() && rest[run] == b'"' => out = text.to_string(),
                    Ok(text) => out.push_str(text),
                    Err(_) => {
                        for chunk in rest[..run].utf8_chunks() {
                            out.push_str(chunk.valid());
                            for _ in chunk.invalid() {
                                out.push(char::REPLACEMENT_CHARACTER);
                            }
                        }
                    }
                }
            }
            self.at += run;
            match rest[run] {
                b'"' => {
                    self.at += 1;
                    return Ok(out);
                }
                b'\\' => self.escape(&mut out)?,
                _ => return self.malformed(),
            }
        }
    }

    fn escape(&mut self, out: &mut String) -> Read<()> {
        let Some(&escaped) = self.bytes.get(self.at + 1) else {
            return self.malformed();
        };
        self.at += 2;
        let rune = match escaped {
            b'"' | b'\\' | b'/' => escaped.into(),
            b'b' => '\u{8}',
            b'f' => '\u{c}',
            b'n' => '\n',
            b'r' => '\r',
            b't' => '\t',
            b'u' => {
                let Some(unit) = self.unit(self.at) else {
                    return self.malformed();
                };
                self.at += 4;
                if let Some(rune) = char::from_u32(unit.into()) {
                    out.push(rune);
                    return Ok(());
                }
                let escape = self.bytes[self.at..].starts_with(b"\\u");
                let low = escape.then(|| self.unit(self.at + 2)).flatten();
                match char::decode_utf16([unit, low.unwrap_or_default()]).next() {
                    Some(Ok(rune)) => {
                        self.at += 6;
                        rune
                    }
                    _ => char::REPLACEMENT_CHARACTER,
                }
            }
            _ => return self.malformed(),
        };
        out.push(rune);
        Ok(())
    }

    fn unit(&self, at: usize) -> Option<u16> {
        let digits = self.bytes.get(at..at + 4)?;
        digits.iter().try_fold(0, |unit, &digit| {
            Some(unit << 4 | char::from(digit).to_digit(16)? as u16)
        })
    }
}

pub fn quoted(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    write_string(&mut out, text);
    out
}

pub fn escaped_len(text: &str) -> usize {
    let len = |byte| match byte {
        b'"' | b'\\' => 2,
        0x80.. => 3,
        _ => 1,
    };
    text.bytes().map(len).sum()
}

static SPECIAL: [bool; 256] = {
    let (mut special, mut byte) = ([false; 256], 0);
    while byte < 256 {
        special[byte] = matches!(
            byte as u8,
            0..0x20 | b'"' | b'\\' | b'<' | b'>' | b'&' | 0xe2
        );
        byte += 1;
    }
    special
};

pub fn write_string(out: &mut String, text: &str) {
    let special = |byte: &u8| SPECIAL[usize::from(*byte)];
    let (bytes, mut at, mut start) = (text.as_bytes(), 0, 0);
    out.push('"');
    while let Some(run) = bytes[at..].iter().position(special) {
        at += run;
        let escape = match bytes[at] {
            b'"' => "\\\"",
            b'\\' => "\\\\",
            0x8 => "\\b",
            0xc => "\\f",
            b'\n' => "\\n",
            b'\r' => "\\r",
            b'\t' => "\\t",
            b'<' => "\\u003c",
            b'>' => "\\u003e",
            b'&' => "\\u0026",
            0xe2 if text[at..].starts_with('\u{2028}') => "\\u2028",
            0xe2 if text[at..].starts_with('\u{2029}') => "\\u2029",
            0xe2 => {
                at += 1;
                continue;
            }
            byte => {
                let _ = write!(out, "{}\\u{byte:04x}", &text[start..at]);
                at += 1;
                start = at;
                continue;
            }
        };
        out.push_str(&text[start..at]);
        out.push_str(escape);
        at += if bytes[at] == 0xe2 { 3 } else { 1 };
        start = at;
    }
    out.push_str(&text[start..]);
    out.push('"');
}

pub fn encode(value: &Value) -> String {
    let mut out = String::new();
    write_value(&mut out, value);
    out
}

pub fn write_value(out: &mut String, value: &Value) {
    let (mut pending, mut next) = (Vec::new(), Some(("", None::<&String>, Some(value))));
    let comma = |i: usize| if i > 0 { "," } else { "" };
    while let Some((text, key, value)) = next {
        out.push_str(text);
        if let Some(key) = key {
            write_string(out, key);
            out.push(':');
        }
        match value {
            None => {}
            Some(Value::Null) => out.push_str("null"),
            Some(Value::Bool(true)) => out.push_str("true"),
            Some(Value::Bool(false)) => out.push_str("false"),
            Some(Value::Number(text)) => out.push_str(text),
            Some(Value::String(text)) => write_string(out, text),
            Some(Value::Array(items)) => {
                out.push('[');
                pending.push(("]", None, None));
                let items = items.iter().enumerate().rev();
                pending.extend(items.map(|(i, item)| (comma(i), None, Some(item))));
            }
            Some(Value::Object(object)) => {
                out.push('{');
                pending.push(("}", None, None));
                let members = object.iter().enumerate().rev();
                pending.extend(members.map(|(i, (key, item))| (comma(i), Some(key), Some(item))));
            }
        }
        next = pending.pop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &[u8]) -> Value {
        let mut reader = Reader::new(text);
        let value = reader.value().unwrap();
        reader.end().unwrap();
        value
    }

    #[test]
    fn numbers_keep_their_text() {
        for text in [
            "1e21",
            "1E5",
            "-0",
            "1.0",
            "2.50",
            "12345678901234567890123",
        ] {
            assert_eq!(encode(&read(text.as_bytes())), text);
        }
    }

    #[test]
    fn strings_decode_as_go_decodes_them() {
        for (input, want) in [
            (&b"\"a\\u00e9\\/\""[..], "a\u{e9}/"),
            (b"\"\\ud83d\\ude00\"", "\u{1f600}"),
            (b"\"\\ud800x\"", "\u{fffd}x"),
            (b"\"\\udc00\\ud800\\u0041\"", "\u{fffd}\u{fffd}A"),
            (b"\"\\ud800\\ud800\\udc00\"", "\u{fffd}\u{10000}"),
            (b"\"a\xffb\"", "a\u{fffd}b"),
            (b"\"\xe2\x82x\"", "\u{fffd}\u{fffd}x"),
            (b"\"\xed\xa0\x80\"", "\u{fffd}\u{fffd}\u{fffd}"),
            (b"\"\xef\xbf\xbd\"", "\u{fffd}"),
        ] {
            assert_eq!(read(input), Value::String(want.to_string()), "{input:?}");
        }
    }

    #[test]
    fn later_members_replace_earlier_ones() {
        let value = read(br#"{"a":{"x":1},"b":2,"a":{"y":2}}"#);
        assert_eq!(encode(&value), r#"{"a":{"y":2},"b":2}"#);
    }
}
