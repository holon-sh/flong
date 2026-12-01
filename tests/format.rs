use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn read(path: impl AsRef<Path>) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(path);
    std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

fn examples() -> Vec<PathBuf> {
    let mut requests = std::fs::read_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("examples"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            path.extension()
                .is_some_and(|extension| extension == "json")
        })
        .collect::<Vec<_>>();
    requests.sort();
    assert!(!requests.is_empty());
    requests
}

#[test]
fn examples_get_their_recorded_answers() {
    for request in examples() {
        let mut typ = Command::new(env!("CARGO_BIN_EXE_typ"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        typ.stdin
            .take()
            .unwrap()
            .write_all(read(&request).as_bytes())
            .unwrap();
        let output = typ.wait_with_output().unwrap();
        let outcome = match output.status.code() {
            Some(0) => "answer",
            Some(1) => "refusal",
            _ => panic!("{}: typ failed: {}", request.display(), output.status),
        };
        assert_eq!(
            String::from_utf8(output.stdout).unwrap(),
            read(request.with_extension(outcome)),
            "{}",
            request.display()
        );
    }
}

fn words_before(text: &str, end: &str) -> Vec<String> {
    text.match_indices(end)
        .filter_map(|(at, _)| {
            let word = text[..at].rsplit_once('"')?.1;
            (!word.is_empty() && word.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'))
                .then(|| word.to_string())
        })
        .collect()
}

#[test]
fn format_documents_every_member_the_reader_accepts() {
    let mut reader = BTreeMap::<String, BTreeSet<String>>::new();
    let mut object = String::new();
    for line in read("src/wire.rs").lines() {
        if let Some(function) = line.strip_prefix("pub fn ").or(line.strip_prefix("fn ")) {
            let name = function
                .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                .next()
                .unwrap();
            object = match name {
                "request" => "Function".to_string(),
                _ => format!("{}{} member", name[..1].to_uppercase(), &name[1..]),
            };
        }
        for member in words_before(line, "\" =>") {
            reader.entry(object.clone()).or_default().insert(member);
        }
    }
    let mut documented = BTreeMap::<String, BTreeSet<String>>::new();
    let mut heading = String::new();
    for line in read("FORMAT.md").lines() {
        if let Some(cell) = line
            .strip_prefix("| ")
            .and_then(|row| row.split(" |").next())
        {
            if cell == "Function" || cell.ends_with(" member") && !cell.contains('`') {
                heading = cell.to_string();
            } else if let Some(name) = cell
                .strip_prefix('`')
                .and_then(|name| name.strip_suffix('`'))
            {
                documented
                    .entry(heading.clone())
                    .or_default()
                    .insert(name.to_string());
            }
        }
    }
    assert_eq!(
        documented, reader,
        "FORMAT.md documents the left, src/wire.rs reads the right"
    );
    let used = examples()
        .iter()
        .flat_map(|request| words_before(&read(request), "\":"))
        .collect::<BTreeSet<_>>();
    for name in reader.values().flatten() {
        assert!(used.contains(name), "no example uses {name:?}");
    }
}
