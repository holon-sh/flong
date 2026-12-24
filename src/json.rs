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

impl Drop for Value {
    fn drop(&mut self) {
        let mut pending = match self {
            Value::Array(items) => std::mem::take(items),
            Value::Object(object) => std::mem::take(object).into_values().collect(),
            Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => return,
        };
        while let Some(mut value) = pending.pop() {
            match &mut value {
                Value::Array(items) => pending.append(items),
                Value::Object(object) => pending.extend(std::mem::take(object).into_values()),
                Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => {}
            }
        }
    }
}

#[derive(Debug)]
pub struct Malformed(pub usize);

enum Open {
    Array(Vec<Value>),
    Object(Object, String),
}

pub struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
    /// Whether an object inside a value read so far has an `$id`, noted here because every other place would have to walk the value.
    pub embeds: bool,
}

impl<'a> Reader<'a> {
    pub fn new(bytes: &'a [u8]) -> Self {
        Reader {
            bytes,
            at: 0,
            embeds: false,
        }
    }

    pub fn malformed(&self) -> Malformed {
        Malformed(self.at)
    }

    fn peek(&mut self) -> Option<u8> {
        while let Some(b' ' | b'\t' | b'\n' | b'\r') = self.bytes.get(self.at) {
            self.at += 1;
        }
        self.bytes.get(self.at).copied()
    }

    fn eat(&mut self, byte: u8) -> bool {
        let found = self.peek() == Some(byte);
        if found {
            self.at += 1;
        }
        found
    }

    fn expect(&mut self, byte: u8) -> Result<(), Malformed> {
        if self.eat(byte) {
            Ok(())
        } else {
            Err(self.malformed())
        }
    }

    fn literal(&mut self, text: &[u8]) -> bool {
        let found = self.peek().is_some() && self.bytes[self.at..].starts_with(text);
        if found {
            self.at += text.len();
        }
        found
    }

    pub fn end(&mut self) -> Result<(), Malformed> {
        match self.peek() {
            None => Ok(()),
            Some(_) => Err(self.malformed()),
        }
    }

    pub fn object(
        &mut self,
        mut member: impl FnMut(&mut Self, String) -> Result<(), Malformed>,
    ) -> Result<(), Malformed> {
        self.expect(b'{')?;
        if self.eat(b'}') {
            return Ok(());
        }
        loop {
            let key = self.key()?;
            member(self, key)?;
            if self.eat(b'}') {
                return Ok(());
            }
            self.expect(b',')?;
        }
    }

    pub fn array(
        &mut self,
        mut element: impl FnMut(&mut Self) -> Result<(), Malformed>,
    ) -> Result<(), Malformed> {
        self.expect(b'[')?;
        if self.eat(b']') {
            return Ok(());
        }
        loop {
            element(self)?;
            if self.eat(b']') {
                return Ok(());
            }
            self.expect(b',')?;
        }
    }

    fn key(&mut self) -> Result<String, Malformed> {
        let key = self.string()?;
        self.expect(b':')?;
        Ok(key)
    }

    pub fn value(&mut self) -> Result<Value, Malformed> {
        let mut open = Vec::new();
        loop {
            let mut value = match self.peek() {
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
                Some(b'"') => Value::String(self.string()?),
                Some(b'-' | b'0'..=b'9') => Value::Number(self.number()?.to_string()),
                _ if self.literal(b"true") => Value::Bool(true),
                _ if self.literal(b"false") => Value::Bool(false),
                _ if self.literal(b"null") => Value::Null,
                _ => return Err(self.malformed()),
            };
            loop {
                match open.pop() {
                    None => return Ok(value),
                    Some(Open::Array(mut items)) => {
                        items.push(value);
                        if self.eat(b',') {
                            open.push(Open::Array(items));
                            break;
                        }
                        self.expect(b']')?;
                        value = Value::Array(items);
                    }
                    Some(Open::Object(mut object, key)) => {
                        if key == "$id" && !open.is_empty() {
                            self.embeds = true;
                        }
                        object.insert(key, value);
                        if self.eat(b',') {
                            let key = self.key()?;
                            open.push(Open::Object(object, key));
                            break;
                        }
                        self.expect(b'}')?;
                        value = Value::Object(object);
                    }
                }
            }
        }
    }

    fn number(&mut self) -> Result<&'a str, Malformed> {
        let start = self.at;
        let digits = |reader: &mut Self| {
            let from = reader.at;
            while reader.bytes.get(reader.at).is_some_and(u8::is_ascii_digit) {
                reader.at += 1;
            }
            reader.at > from
        };
        if self.bytes[self.at] == b'-' {
            self.at += 1;
        }
        // [An integer part of more than one digit does not start with 0](https://www.rfc-editor.org/rfc/rfc8259#section-6).
        let zero = self.bytes.get(self.at) == Some(&b'0');
        self.at += usize::from(zero);
        let mut valid = zero || digits(self);
        if self.bytes.get(self.at) == Some(&b'.') {
            self.at += 1;
            valid &= digits(self);
        }
        if let Some(b'e' | b'E') = self.bytes.get(self.at) {
            self.at += 1;
            if let Some(b'+' | b'-') = self.bytes.get(self.at) {
                self.at += 1;
            }
            valid &= digits(self);
        }
        match std::str::from_utf8(&self.bytes[start..self.at]) {
            Ok(text) if valid => Ok(text),
            _ => Err(Malformed(start)),
        }
    }

    pub fn string(&mut self) -> Result<String, Malformed> {
        self.expect(b'"')?;
        let mut out = String::new();
        loop {
            let rest = &self.bytes[self.at..];
            let run = rest
                .iter()
                .position(|&b| b == b'"' || b == b'\\' || b < 0x20)
                .ok_or(self.malformed())?;
            let text = std::str::from_utf8(&rest[..run])
                .map_err(|error| Malformed(self.at + error.valid_up_to()))?;
            out.push_str(text);
            self.at += run;
            match self.bytes[self.at] {
                b'"' => {
                    self.at += 1;
                    return Ok(out);
                }
                b'\\' => self.escape(&mut out)?,
                _ => return Err(self.malformed()),
            }
        }
    }

    fn escape(&mut self, out: &mut String) -> Result<(), Malformed> {
        let escaped = *self.bytes.get(self.at + 1).ok_or(self.malformed())?;
        self.at += 2;
        let rune = match escaped {
            b'"' | b'\\' | b'/' => char::from(escaped),
            b'b' => '\u{8}',
            b'f' => '\u{c}',
            b'n' => '\n',
            b'r' => '\r',
            b't' => '\t',
            b'u' => {
                let first = self.hex4(self.at).ok_or(self.malformed())?;
                self.at += 4;
                if !(0xD800..0xE000).contains(&first) {
                    char::from_u32(first).ok_or(self.malformed())?
                } else {
                    match self.low_surrogate(first) {
                        Some(rune) => {
                            self.at += 6;
                            rune
                        }
                        None => char::REPLACEMENT_CHARACTER,
                    }
                }
            }
            _ => return Err(self.malformed()),
        };
        out.push(rune);
        Ok(())
    }

    fn low_surrogate(&self, high: u32) -> Option<char> {
        if !(0xD800..0xDC00).contains(&high)
            || self.bytes.get(self.at..self.at + 2) != Some(&b"\\u"[..])
        {
            return None;
        }
        let low = self.hex4(self.at + 2)?;
        if !(0xDC00..0xE000).contains(&low) {
            return None;
        }
        char::from_u32(0x10000 + ((high - 0xD800) << 10) + (low - 0xDC00))
    }

    fn hex4(&self, at: usize) -> Option<u32> {
        self.bytes
            .get(at..at + 4)?
            .iter()
            .try_fold(0, |value, &byte| {
                Some((value << 4) | char::from(byte).to_digit(16)?)
            })
    }
}

fn write_string(out: &mut String, text: &str) {
    out.push('"');
    let mut start = 0;
    for (at, rune) in text.char_indices() {
        let escaped = match rune {
            '"' => r#"\""#,
            '\\' => r#"\\"#,
            '\u{8}' => r#"\b"#,
            '\u{c}' => r#"\f"#,
            '\n' => r#"\n"#,
            '\r' => r#"\r"#,
            '\t' => r#"\t"#,
            '\0'..'\x20' | '<' | '>' | '&' | '\u{2028}' | '\u{2029}' | '\u{feff}' => {
                out.push_str(&text[start..at]);
                let _ = write!(out, "\\u{:04x}", u32::from(rune));
                start = at + rune.len_utf8();
                continue;
            }
            _ => continue,
        };
        out.push_str(&text[start..at]);
        out.push_str(escaped);
        start = at + 1;
    }
    out.push_str(&text[start..]);
    out.push('"');
}

pub fn quoted(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    write_string(&mut out, text);
    out
}

enum Pending<'a> {
    Value(&'a Value),
    Key(&'a str),
    Text(&'static str),
}

fn write_value(out: &mut String, value: &Value) {
    let mut pending = Vec::new();
    let mut next = Pending::Value(value);
    loop {
        match next {
            Pending::Key(key) => {
                write_string(out, key);
                out.push(':');
            }
            Pending::Text(text) => out.push_str(text),
            Pending::Value(Value::Null) => out.push_str("null"),
            Pending::Value(Value::Bool(true)) => out.push_str("true"),
            Pending::Value(Value::Bool(false)) => out.push_str("false"),
            Pending::Value(Value::Number(text)) => out.push_str(text),
            Pending::Value(Value::String(text)) => write_string(out, text),
            Pending::Value(Value::Array(items)) => {
                out.push('[');
                pending.push(Pending::Text("]"));
                for (i, item) in items.iter().enumerate().rev() {
                    pending.push(Pending::Value(item));
                    if i > 0 {
                        pending.push(Pending::Text(","));
                    }
                }
            }
            Pending::Value(Value::Object(object)) => {
                out.push('{');
                pending.push(Pending::Text("}"));
                for (i, (key, item)) in object.iter().enumerate().rev() {
                    pending.push(Pending::Value(item));
                    pending.push(Pending::Key(key));
                    if i > 0 {
                        pending.push(Pending::Text(","));
                    }
                }
            }
        }
        match pending.pop() {
            Some(token) => next = token,
            None => return,
        }
    }
}

pub fn encode(value: &Value) -> String {
    let mut out = String::new();
    write_value(&mut out, value);
    out
}
