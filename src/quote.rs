use std::fmt::Write;

use crate::printable::PRINTABLE;

pub fn quote(text: &str) -> String {
    quote_with(text, false)
}

pub fn quote_to_ascii(text: &str) -> String {
    quote_with(text, true)
}

fn printable(rune: char) -> bool {
    let code = u32::from(rune);
    PRINTABLE
        .binary_search_by(|&(low, high)| {
            if high < code {
                std::cmp::Ordering::Less
            } else if low > code {
                std::cmp::Ordering::Greater
            } else {
                std::cmp::Ordering::Equal
            }
        })
        .is_ok()
}

fn verbatim(rune: char, ascii: bool) -> bool {
    (rune.is_ascii() || !ascii) && printable(rune)
}

fn quote_with(text: &str, ascii: bool) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for rune in text.chars() {
        match rune {
            '"' | '\\' => {
                out.push('\\');
                out.push(rune);
            }
            _ if verbatim(rune, ascii) => out.push(rune),
            '\u{7}' => out.push_str("\\a"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{b}' => out.push_str("\\v"),
            '\0'..='\u{1f}' | '\u{7f}' => {
                let _ = write!(out, "\\x{:02x}", u32::from(rune));
            }
            '\u{80}'..='\u{ffff}' => {
                let _ = write!(out, "\\u{:04x}", u32::from(rune));
            }
            _ => {
                let _ = write!(out, "\\U{:08x}", u32::from(rune));
            }
        }
    }
    out.push('"');
    out
}
