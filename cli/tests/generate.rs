use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

const SERVER: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/server.py");

struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Scratch {
        let root = std::env::temp_dir().join(format!("flong-cli-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        Scratch(root)
    }

    fn generate(&self, name: &str, source: &[&str]) -> Outcome {
        self.generate_from(name, source, "")
    }

    fn generate_from(&self, name: &str, source: &[&str], input: &str) -> Outcome {
        let directory = self.0.join(name);
        let arguments = ["generate", "go", directory.to_str().unwrap()];
        Outcome {
            exit: flong(&[&arguments, source].concat(), input),
            client: std::fs::read_to_string(directory.join("client.go")).ok(),
        }
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

struct Outcome {
    exit: (Option<i32>, String),
    client: Option<String>,
}

impl Outcome {
    fn lists(&self, expected: &[&str]) {
        let (code, message) = &self.exit;
        assert_eq!(*code, Some(0), "{message}");
        let client = self.client.as_ref().unwrap();
        for text in expected {
            assert!(client.contains(text), "{text} is not in {client}");
        }
    }

    fn fails(&self, code: i32, expected: &str) {
        assert_eq!(self.exit.0, Some(code), "{}", self.exit.1);
        assert!(self.exit.1.contains(expected), "{}", self.exit.1);
        assert_eq!(self.client, None);
    }
}

fn flong(arguments: &[&str], input: &str) -> (Option<i32>, String) {
    let mut flong = Command::new(env!("CARGO_BIN_EXE_flong"))
        .args(arguments)
        .stdin(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let _ = flong.stdin.take().unwrap().write_all(input.as_bytes());
    let output = flong.wait_with_output().unwrap();
    (
        output.status.code(),
        String::from_utf8(output.stderr).unwrap(),
    )
}

struct Server(Child, String);

impl Server {
    fn start(mode: &str) -> Server {
        let mut server = Command::new("python3")
            .args([SERVER, mode])
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut port = String::new();
        let mut lines = BufReader::new(server.stdout.take().unwrap());
        lines.read_line(&mut port).unwrap();
        Server(server, format!("http://127.0.0.1:{}/mcp", port.trim()))
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn words_outside_the_usage_get_the_usage() {
    for words in [
        "",
        "generate",
        "generate go",
        "generate go orders",
        "generate go orders file",
        "generate go orders stdin tools.json",
        "generate go orders url",
        "generate go orders command",
        "generate go orders url https://example.com/mcp Authorization",
        "generate go / stdin",
        "run request.json",
    ] {
        let arguments: Vec<&str> = words.split_whitespace().collect();
        let (code, message) = flong(&arguments, "");
        assert_eq!(code, Some(2), "{words}");
        assert!(
            message.starts_with("usage: flong generate <language>"),
            "{words}: {message}"
        );
    }
}

#[test]
fn a_command_lists_the_tools_and_gets_its_arguments_unchanged() {
    let scratch = Scratch::new("command");
    let arguments = ["two words", "a=b", "--flag", "", "url"];
    let source = [
        &["command", "python3", SERVER, "stdio"],
        arguments.as_slice(),
    ]
    .concat();
    scratch.generate("orders", &source).lists(&[
        "\npackage orders\n",
        ") GetOrder(",
        r#"\"enum\":[\"two words\",\"a=b\",\"--flag\",\"\",\"url\"]"#,
    ]);
}

#[test]
fn a_url_lists_the_tools_with_the_headers_it_is_given() {
    let scratch = Scratch::new("url");
    for mode in ["json", "sse"] {
        let server = Server::start(mode);
        let authorized = ["url", &server.1, "Authorization: Bearer a:b"];
        scratch
            .generate(mode, &authorized)
            .lists(&[") GetOrder(", ") Argv("]);
    }
}

#[test]
fn a_saved_list_generates_from_stdin() {
    let scratch = Scratch::new("stdin");
    let listed = r#"{"tools": [{"name": "t", "inputSchema": {"type": "object", "const": 12345678901234567890123}}], "nextCursor": null}"#;
    let generated = scratch.generate_from("orders", &["stdin"], listed);
    generated.lists(&[") T(", "12345678901234567890123"]);
}

#[test]
fn a_failure_says_what_failed_and_writes_nothing() {
    let scratch = Scratch::new("failures");
    let html = Server::start("html");
    let json = Server::start("json");
    let nowhere = json.1.replace("127.0.0.1", "localhost.invalid");
    for (code, source, expected) in [
        (
            2,
            ["url", "localhost:8931/mcp"].as_slice(),
            "localhost:8931/mcp: not an http:// or https:// URL",
        ),
        (2, &["url", &nowhere], "failed to lookup address"),
        (2, &["url", "http://127.0.0.1:1/mcp"], "Connection refused"),
        (2, &["url", &json.1], "HTTP 401 Unauthorized"),
        (
            2,
            &["url", &json.1, "a b: c"],
            "header a b: invalid HTTP header name",
        ),
        (
            2,
            &["url", &html.1, "Authorization: Bearer a:b"],
            "answered with text/html, not with an MCP response",
        ),
        (
            2,
            &["command", "no-such-program"],
            "no-such-program: No such file or directory",
        ),
        (
            2,
            &["command", "true"],
            "true: closed the connection before answering initialize",
        ),
    ] {
        scratch.generate("orders", source).fails(code, expected);
    }
    for (code, listed, expected) in [
        (2, "", "stdin: EOF while parsing"),
        (
            2,
            r#"{"result": {"tools": []}}"#,
            "stdin: not a tools/list result",
        ),
        (2, r#"{"tools": {}}"#, "stdin: not a tools/list result"),
        (
            1,
            r#"{"tools": [{"name": "t"}]}"#,
            "orders: t: inputSchema must be an object",
        ),
    ] {
        scratch
            .generate_from("orders", &["stdin"], listed)
            .fails(code, expected);
    }
}

#[test]
fn a_language_or_name_that_cannot_be_used_is_refused_before_the_server_is_asked() {
    let scratch = Scratch::new("names");
    let refused = scratch.generate("main", &["command", "no-such-program"]);
    refused.fails(1, "main: name \"main\" gives the Go package name main, which nothing can import; choose another name");
    let directory = Path::new(&scratch.0).join("orders");
    let arguments = [
        "generate",
        "rust",
        directory.to_str().unwrap(),
        "command",
        "no-such-program",
    ];
    let (code, message) = flong(&arguments, "");
    assert_eq!(code, Some(1));
    assert!(
        message.contains("choose typescript, python or go"),
        "{message}"
    );
}
