use std::collections::HashMap;
use std::hash::{BuildHasherDefault, DefaultHasher};

use crate::json::quoted;
use crate::tools::Refusal;

pub type Map<K, V> = HashMap<K, V, BuildHasherDefault<DefaultHasher>>;

#[derive(Default)]
pub struct Allocator(Map<String, i64>);

impl Allocator {
    pub fn reserving(reserved: &[&str]) -> Allocator {
        Allocator(reserved.iter().map(|name| (name.to_string(), 2)).collect())
    }

    pub fn taken(&self, name: &str) -> bool {
        self.0.contains_key(name)
    }

    pub fn unique(&mut self, preferred: &str) -> String {
        let mut name = preferred.to_string();
        if let Some(&next) = self.0.get(preferred) {
            let mut suffix = next;
            loop {
                name = format!("{preferred}{suffix}");
                suffix += 1;
                if !self.0.contains_key(&name) {
                    break;
                }
            }
            self.0.insert(preferred.to_string(), suffix);
        }
        self.0.insert(name.clone(), 2);
        name
    }
}

pub fn ascii_words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|rune: char| !rune.is_ascii_alphanumeric())
        .filter(|word| !word.is_empty())
}

pub fn ascii_escaped(text: &str) -> String {
    let escape = |rune: char| match u32::from(rune) {
        ..0x80 => rune.to_string(),
        code @ ..0x10000 => format!("u{code:04x}"),
        code => format!("U{code:08x}"),
    };
    text.chars().map(escape).collect()
}

const LONGEST_IDENTIFIER: usize = 128;

fn capitalized(value: &str, longest: usize) -> String {
    let mut name = String::new();
    for word in ascii_words(value) {
        name.push(word.as_bytes()[0].to_ascii_uppercase().into());
        name.push_str(&word[1..]);
    }
    name.truncate(longest);
    name
}

fn identifier(value: &str, longest: usize) -> String {
    let mut name = capitalized(value, longest);
    if name.starts_with(|rune: char| rune.is_ascii_digit()) {
        name.insert(0, 'X');
    }
    if name.is_empty() {
        "Value".into()
    } else {
        name
    }
}

pub fn type_identifier(value: &str) -> String {
    identifier(value, LONGEST_IDENTIFIER)
}

pub fn method_identifier(tool: &str) -> String {
    identifier(&ascii_escaped(tool), usize::MAX)
}

pub fn server_identifier(name: &str) -> Result<String, Refusal> {
    let identifier = capitalized(name, LONGEST_IDENTIFIER);
    if identifier.starts_with(|rune: char| rune.is_ascii_alphabetic()) {
        Ok(identifier)
    } else {
        Err(unusable(name, "needs an ASCII letter before any digit"))
    }
}

pub fn unusable(name: &str, reason: &str) -> Refusal {
    Refusal(format!(
        "name {} {reason}; choose another name",
        quoted(name)
    ))
}
