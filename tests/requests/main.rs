mod answers;
mod toolchains;

use std::collections::BTreeMap;

const TARGETS: [&str; 3] = ["typescript", "python", "go"];

fn run(request: &str) -> Result<String, String> {
    flong::run(request.into())
}

fn quoted(text: &str) -> String {
    let escaped = text.chars().map(|rune| match rune {
        '"' | '\\' => format!("\\{rune}"),
        '\0'..' ' => format!("\\u{:04x}", u32::from(rune)),
        _ => rune.to_string(),
    });
    format!("\"{}\"", escaped.collect::<String>())
}

fn strings(json: &str) -> Vec<String> {
    let (mut strings, mut runes) = (Vec::new(), json.chars());
    while runes.any(|rune| rune == '"') {
        let mut text = Vec::new();
        loop {
            let mut rune = runes.next().unwrap();
            if rune == '"' {
                break;
            }
            if rune == '\\' {
                rune = match runes.next().unwrap() {
                    'b' => '\u{8}',
                    'f' => '\u{c}',
                    'n' => '\n',
                    'r' => '\r',
                    't' => '\t',
                    'u' => {
                        let code: String = runes.by_ref().take(4).collect();
                        text.push(u16::from_str_radix(&code, 16).unwrap());
                        continue;
                    }
                    rune => rune,
                };
            }
            text.extend_from_slice(rune.encode_utf16(&mut [0; 2]));
        }
        strings.push(String::from_utf16(&text).unwrap());
    }
    strings
}

fn files(request: &str) -> BTreeMap<String, String> {
    let answer = run(request).unwrap_or_else(|refusal| panic!("refused: {refusal}"));
    let mut strings = strings(&answer).into_iter();
    let mut files = BTreeMap::new();
    while let Some(name) = strings.next() {
        files.insert(name, strings.next().unwrap());
    }
    files
}

fn generate(target: &str, name: &str, tools: &str) -> String {
    let name = quoted(name);
    format!(r#"{{"generate": {{"target": "{target}", "name": {name}, "tools": {tools}}}}}"#)
}

fn named<'n>(names: impl IntoIterator<Item = &'n str>) -> String {
    let tools = names.into_iter().map(|name| {
        let name = quoted(name);
        format!(r#"{{"name": {name}, "inputSchema": {{"type": "object"}}}}"#)
    });
    format!("[{}]", tools.collect::<Vec<_>>().join(","))
}
