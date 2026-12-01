use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

fn read(path: impl AsRef<Path>) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(path);
    std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

#[test]
fn examples_get_their_recorded_answers() {
    let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples");
    let mut answered = 0;
    for entry in std::fs::read_dir(examples).unwrap() {
        let request = entry.unwrap().path();
        if request
            .extension()
            .is_none_or(|extension| extension != "json")
        {
            continue;
        }
        answered += 1;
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
    assert!(answered > 0);
}
