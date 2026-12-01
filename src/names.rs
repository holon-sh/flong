use std::cmp::Ordering;
use std::collections::HashMap;
use std::hash::{BuildHasherDefault, DefaultHasher};

pub type Map<K, V> = HashMap<K, V, BuildHasherDefault<DefaultHasher>>;

pub fn sort(ids: &mut [usize], order: &dyn Fn(usize, usize) -> Ordering) {
    ids.sort_by(|a, b| order(*a, *b));
}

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
            while self.taken(&name) {
                name = format!("{preferred}{suffix}");
                suffix += 1;
            }
            self.0.insert(preferred.to_string(), suffix);
        }
        self.0.insert(name.clone(), 2);
        name
    }

    pub fn release(&mut self, name: &str) {
        self.0.remove(name);
        let stem = name.trim_end_matches(|rune: char| rune.is_ascii_digit());
        for (i, _) in name.char_indices().skip(stem.len()) {
            if let Ok(suffix) = name[i..].parse::<i64>()
                && let Some(next) = self.0.get_mut(&name[..i])
            {
                *next = suffix.clamp(2, *next);
            }
        }
    }
}

pub fn ascii_words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|rune: char| !rune.is_ascii_alphanumeric())
        .filter(|word| !word.is_empty())
}

pub fn type_identifier(value: &str) -> String {
    let mut name = String::new();
    for word in ascii_words(value) {
        name.push(word.as_bytes()[0].to_ascii_uppercase().into());
        name.push_str(&word[1..]);
    }
    if name.starts_with(|rune: char| rune.is_ascii_digit()) {
        name.insert(0, 'X');
    }
    if name.is_empty() {
        "Value".into()
    } else {
        name
    }
}
