use std::fmt::Write;

pub fn quote(text: &str) -> String {
    quote_where(text, |_| true)
}

pub fn quote_to_ascii(text: &str) -> String {
    quote_where(text, |rune| rune.is_ascii())
}

fn printable(rune: char) -> bool {
    match rune {
        '\0'..='\u{7f}' => matches!(rune, ' '..='~'),
        '\u{34f}' | '\u{115f}'..='\u{1160}' | '\u{17b4}'..='\u{17b5}' => true,
        '\u{180b}'..='\u{180d}' | '\u{180f}' | '\u{3164}' => true,
        '\u{fe00}'..='\u{fe0f}' | '\u{ffa0}' | '\u{e0100}'..='\u{e01ef}' => true,
        _ => format!("a{rune}").escape_debug().count() == 2,
    }
}

fn quote_where(text: &str, verbatim: fn(char) -> bool) -> String {
    let mut out = String::from("\"");
    for rune in text.chars() {
        let _ = match rune {
            '"' => out.write_str("\\\""),
            '\\' => out.write_str("\\\\"),
            _ if verbatim(rune) && printable(rune) => out.write_char(rune),
            '\u{7}'..='\r' => write!(out, "\\{}", &"abtnvfr"[rune as usize - 7..][..1]),
            '\0'..='\u{7f}' => write!(out, "\\x{:02x}", u32::from(rune)),
            '\u{80}'..='\u{ffff}' => write!(out, "\\u{:04x}", u32::from(rune)),
            _ => write!(out, "\\U{:08x}", u32::from(rune)),
        };
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::printable;
    use crate::sha256::sum;

    #[test]
    fn the_printable_characters_are_those_of_unicode_17() {
        let printed: String = ('\0'..=char::MAX).filter(|&rune| printable(rune)).collect();
        let digest = sum(printed.as_bytes()).map(|byte| format!("{byte:02x}"));
        let want = "ce4cfd743500037af76a40450aef98e46d0269b84175794e396c3be7ba1e2ca8";
        assert_eq!(digest.concat(), want);
    }
}
