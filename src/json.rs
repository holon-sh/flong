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

    fn take(&mut self) -> Vec<Value> {
        match self {
            Value::Array(items) => std::mem::take(items),
            Value::Object(object) => std::mem::take(object).into_values().collect(),
            _ => Vec::new(),
        }
    }
}

impl PartialEq for Value {
    fn eq(&self, other: &Value) -> bool {
        encode(self) == encode(other)
    }
}

impl Drop for Value {
    fn drop(&mut self) {
        let mut pending = self.take();
        while let Some(mut value) = pending.pop() {
            pending.append(&mut value.take());
        }
    }
}

#[derive(Debug)]
pub struct Malformed(pub usize);

pub type Read<T> = Result<T, Malformed>;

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

    pub fn peek(&mut self) -> Option<u8> {
        while let Some(b' ' | b'\t' | b'\n' | b'\r') = self.bytes.get(self.at) {
            self.at += 1;
        }
        self.bytes.get(self.at).copied()
    }

    pub fn eat(&mut self, text: &str) -> bool {
        self.peek();
        let found = self.bytes[self.at..].starts_with(text.as_bytes());
        if found {
            self.at += text.len();
        }
        found
    }

    fn expect(&mut self, text: &str) -> Read<()> {
        if self.eat(text) {
            Ok(())
        } else {
            self.malformed()
        }
    }

    pub fn end(&mut self) -> Read<()> {
        match self.peek() {
            None => Ok(()),
            Some(_) => self.malformed(),
        }
    }

    pub fn list(
        &mut self,
        [open, close]: [&str; 2],
        mut item: impl FnMut(&mut Self) -> Read<()>,
    ) -> Read<()> {
        self.expect(open)?;
        if self.eat(close) {
            return Ok(());
        }
        loop {
            item(self)?;
            if self.eat(close) {
                return Ok(());
            }
            self.expect(",")?;
        }
    }

    pub fn object(&mut self, mut member: impl FnMut(&mut Self, String) -> Read<()>) -> Read<()> {
        self.list(["{", "}"], |reader| {
            let key = reader.key()?;
            member(reader, key)
        })
    }

    fn key(&mut self) -> Read<String> {
        let key = self.string()?;
        self.expect(":")?;
        Ok(key)
    }

    pub fn value(&mut self) -> Read<Value> {
        let mut open = Vec::new();
        loop {
            let mut value = match self.peek() {
                Some(b'"') => Value::String(self.string()?),
                Some(b'{') => {
                    self.at += 1;
                    if !self.eat("}") {
                        open.push((Value::Object(Object::new()), self.key()?));
                        continue;
                    }
                    Value::Object(Object::new())
                }
                Some(b'[') => {
                    self.at += 1;
                    if !self.eat("]") {
                        open.push((Value::Array(Vec::new()), String::new()));
                        continue;
                    }
                    Value::Array(Vec::new())
                }
                _ if self.eat("true") => Value::Bool(true),
                _ if self.eat("false") => Value::Bool(false),
                _ if self.eat("null") => Value::Null,
                _ => self.number()?,
            };
            loop {
                let Some((parent, key)) = open.last_mut() else {
                    return Ok(value);
                };
                let close = match parent {
                    Value::Object(object) => {
                        object.insert(std::mem::take(key), value);
                        "}"
                    }
                    Value::Array(items) => {
                        items.push(value);
                        "]"
                    }
                    _ => unreachable!(),
                };
                if self.eat(",") {
                    if close == "}" {
                        *key = self.key()?;
                    }
                    break;
                }
                self.expect(close)?;
                value = open.pop().map_or(Value::Null, |(value, _)| value);
            }
        }
    }

    pub fn skip(&mut self) -> Read<()> {
        let mut depth = 0;
        loop {
            let byte = self.peek();
            self.at += 1;
            match byte {
                Some(b'{' | b'[') => depth += 1,
                Some(b'}' | b']') if depth > 0 => depth -= 1,
                Some(b',' | b':') if depth > 0 => {}
                Some(b'"') => self.skip_string()?,
                _ => {
                    self.at -= 1;
                    if !(self.eat("true") || self.eat("false") || self.eat("null")) {
                        self.number()?;
                    }
                }
            }
            if depth == 0 {
                return Ok(());
            }
        }
    }

    fn skip_string(&mut self) -> Read<()> {
        while let Some(&byte) = self.bytes.get(self.at) {
            self.at += if byte == b'\\' { 2 } else { 1 };
            if byte == b'"' {
                return Ok(());
            }
        }
        self.malformed()
    }

    fn number(&mut self) -> Read<Value> {
        let start = self.at;
        let mut end = start;
        let mut any = |accepted: &[u8], limit: usize| {
            let rest = self.bytes[end..].iter().take(limit);
            let taken = rest.take_while(|byte| accepted.contains(byte)).count();
            end += taken;
            taken > 0
        };
        const DIGITS: &[u8] = b"0123456789";
        any(b"-", 1);
        let mut valid = any(DIGITS, usize::MAX);
        if any(b".", 1) {
            valid &= any(DIGITS, usize::MAX);
        }
        if any(b"eE", 1) {
            any(b"+-", 1);
            valid &= any(DIGITS, usize::MAX);
        }
        match std::str::from_utf8(&self.bytes[start..end]) {
            Ok(text) if valid => {
                self.at = end;
                Ok(Value::Number(text.to_string()))
            }
            _ => self.malformed(),
        }
    }

    pub fn string(&mut self) -> Read<String> {
        self.expect("\"")?;
        let mut out = String::new();
        loop {
            let rest = &self.bytes[self.at..];
            let ends = |&byte: &u8| byte < 0x20 || byte == b'"' || byte == b'\\';
            let Some(run) = rest.iter().position(ends) else {
                let last = rest.iter().rposition(|byte| !byte.is_ascii());
                self.at += last.map_or(0, |last| last + 1);
                return self.malformed();
            };
            match std::str::from_utf8(&rest[..run]) {
                Ok(text) => out.push_str(text),
                Err(_) => rest[..run].utf8_chunks().for_each(|chunk| {
                    out.push_str(chunk.valid());
                    out.extend(chunk.invalid().iter().map(|_| char::REPLACEMENT_CHARACTER));
                }),
            }
            self.at += run;
            match rest[run] {
                b'"' => {
                    self.at += 1;
                    return Ok(out);
                }
                b'\\' => out.push(self.escape()?),
                _ => return self.malformed(),
            }
        }
    }

    fn escape(&mut self) -> Read<char> {
        let Some(&escaped) = self.bytes.get(self.at + 1) else {
            return self.malformed();
        };
        self.at += 2;
        Ok(match escaped {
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
                let escape = self.bytes[self.at..].starts_with(b"\\u");
                let next = escape.then(|| self.unit(self.at + 2)).flatten();
                let rune = char::decode_utf16([unit].into_iter().chain(next)).next();
                let rune = rune
                    .and_then(Result::ok)
                    .unwrap_or(char::REPLACEMENT_CHARACTER);
                self.at += 6 * (rune.len_utf16() - 1);
                rune
            }
            _ => return self.malformed(),
        })
    }

    fn unit(&self, at: usize) -> Option<u16> {
        let digits = self.bytes.get(at..at + 4)?;
        digits.iter().try_fold(0, |unit, &digit| {
            Some(unit << 4 | char::from(digit).to_digit(16)? as u16)
        })
    }
}

pub fn object<K: Into<String>>(members: impl IntoIterator<Item = (K, Value)>) -> Value {
    let mut object = Object::new();
    for (key, value) in members {
        object.insert(key.into(), value);
    }
    Value::Object(object)
}

pub fn quoted(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    write_string(&mut out, text);
    out
}

fn write_string(out: &mut String, text: &str) {
    out.push('"');
    for rune in text.chars() {
        match rune {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '<' | '>' | '&' | '\u{2028}' | '\u{2029}' | '\0'..='\u{1f}' => {
                let _ = write!(out, "\\u{:04x}", u32::from(rune));
            }
            _ => out.push(rune),
        }
    }
    out.push('"');
}

pub fn encode(value: &Value) -> String {
    let mut out = String::new();
    let mut pending = vec![("", None::<&String>, Some(value))];
    let comma = |i: usize| if i > 0 { "," } else { "" };
    while let Some((text, key, value)) = pending.pop() {
        out.push_str(text);
        if let Some(key) = key {
            write_string(&mut out, key);
            out.push(':');
        }
        match value {
            None => {}
            Some(Value::Null) => out.push_str("null"),
            Some(Value::Bool(true)) => out.push_str("true"),
            Some(Value::Bool(false)) => out.push_str("false"),
            Some(Value::Number(text)) => out.push_str(text),
            Some(Value::String(text)) => write_string(&mut out, text),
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
    }
    out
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
