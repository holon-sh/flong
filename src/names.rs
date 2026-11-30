use std::collections::HashMap;
use std::hash::{BuildHasherDefault, DefaultHasher};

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

    pub fn release(&mut self, name: &str) {
        self.0.remove(name);
        let bytes = name.as_bytes();
        let first = bytes.len().saturating_sub(19);
        for i in (first..bytes.len()).rev() {
            if !bytes[i].is_ascii_digit() {
                break;
            }
            if bytes[i] == b'0' {
                continue;
            }
            let preferred = &name[..i];
            if let (Ok(suffix), Some(&next)) = (name[i..].parse::<i64>(), self.0.get(preferred))
                && suffix >= 2
                && suffix < next
            {
                self.0.insert(preferred.to_string(), suffix);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifiers_join_capitalized_ascii_words() {
        for (value, want) in [
            ("get-order", "GetOrder"),
            ("émoji🎉x", "MojiX"),
            ("123", "X123"),
            ("-", "Value"),
            ("a.b_c", "ABC"),
        ] {
            assert_eq!(type_identifier(value), want);
        }
    }

    #[test]
    fn released_names_reopen_their_suffixes() {
        let mut names = Allocator::reserving(&["Item"]);
        assert_eq!(names.unique("Item"), "Item2");
        assert_eq!(names.unique("Item"), "Item3");
        assert_eq!(names.unique("Item2"), "Item22");
        names.release("Item2");
        assert_eq!(names.unique("Item"), "Item2");
        names.release("Item22");
        assert_eq!(names.unique("Item2"), "Item22");
        assert_eq!(names.unique("Item"), "Item4");
    }
}
