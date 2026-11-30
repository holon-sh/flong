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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes_as_go_does() {
        let text = "a\"\\\u{7}\u{8}\u{c}\n\r\t\u{b}\u{0}\u{7f}\u{a0}\u{ad}\u{e9}\u{2028}\u{fffd}\u{1f600}\u{e0001}";
        assert_eq!(
            quote(text),
            "\"a\\\"\\\\\\a\\b\\f\\n\\r\\t\\v\\x00\\x7f\\u00a0\\u00ad\u{e9}\\u2028\u{fffd}\u{1f600}\\U000e0001\""
        );
        assert_eq!(
            quote_to_ascii(text),
            "\"a\\\"\\\\\\a\\b\\f\\n\\r\\t\\v\\x00\\x7f\\u00a0\\u00ad\\u00e9\\u2028\\ufffd\\U0001f600\\U000e0001\""
        );
    }
}
