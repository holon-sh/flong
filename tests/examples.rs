use std::collections::BTreeSet;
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
        let mut flong = Command::new(env!("CARGO_BIN_EXE_flong"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        flong
            .stdin
            .take()
            .unwrap()
            .write_all(read(&request).as_bytes())
            .unwrap();
        let output = flong.wait_with_output().unwrap();
        let outcome = match output.status.code() {
            Some(0) => "answer",
            Some(1) => "refusal",
            _ => panic!("{}: flong failed: {}", request.display(), output.status),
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
fn examples_use_every_member_the_reader_accepts() {
    let used = examples()
        .iter()
        .flat_map(|request| words_before(&read(request), "\":"))
        .collect::<BTreeSet<_>>();
    for name in read("src/wire.rs")
        .lines()
        .flat_map(|line| words_before(line, "\" =>"))
    {
        assert!(used.contains(&name), "no example uses {name:?}");
    }
}
