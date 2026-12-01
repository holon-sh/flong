use std::io::{BufRead, BufReader};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

const SERVER: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/server.py");

const PACKAGE_JSON: &str = include_str!("../../tooling/package.json");
const PYPROJECT_TOML: &str = "[project]\ndependencies = [\"mcp[cli]>=2.3\"]\n";
const GO_MOD: &str = include_str!("../../tooling/go.mod");

struct Project(PathBuf);

impl Project {
    fn new(name: &str, files: &[(&str, &str)]) -> Project {
        let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let project = Project(root);
        for (file, text) in files {
            project.write(file, text.as_bytes());
        }
        project
    }

    fn write(&self, file: &str, text: &[u8]) -> PathBuf {
        let path = self.0.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
        path
    }

    fn program(&self, file: &str, text: &str) {
        let path = self.write(file, format!("#!/bin/sh\n{text}\n").as_bytes());
        std::fs::set_permissions(path, PermissionsExt::from_mode(0o755)).unwrap();
    }

    fn read(&self, file: &str) -> Option<String> {
        std::fs::read_to_string(self.0.join(file)).ok()
    }

    fn generate(&self, servers: &[&str]) -> Outcome {
        self.generate_with(servers, &[])
    }

    fn generate_with(&self, servers: &[&str], variables: &[(&str, &str)]) -> Outcome {
        let mut words = vec!["generate", self.0.to_str().unwrap()];
        words.extend(servers.iter().flat_map(|server| ["-s", server]));
        flong(&words, variables)
    }

    fn refuses(&self, code: i32, servers: &[&str], expected: &str) {
        self.generate(servers).says(code, expected);
        let written = self.0.join("clients").exists();
        assert!(!written, "{servers:?} wrote a client");
    }
}

struct Outcome {
    code: Option<i32>,
    message: String,
}

impl Outcome {
    fn says(&self, code: i32, expected: &str) {
        assert_eq!(self.code, Some(code), "{}", self.message);
        assert!(self.message.contains(expected), "{}", self.message);
    }
}

fn flong(words: &[&str], variables: &[(&str, &str)]) -> Outcome {
    let output = Command::new(env!("CARGO_BIN_EXE_flong"))
        .args(words)
        .envs(variables.iter().copied())
        .output()
        .unwrap();
    Outcome {
        code: output.status.code(),
        message: String::from_utf8(output.stderr).unwrap(),
    }
}

struct HttpServer(Child, String);

impl HttpServer {
    fn start(mode: &str) -> HttpServer {
        let mut server = Command::new("python3")
            .args([SERVER, mode])
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut port = String::new();
        let mut lines = BufReader::new(server.stdout.take().unwrap());
        lines.read_line(&mut port).unwrap();
        HttpServer(server, format!("http://127.0.0.1:{}/mcp", port.trim()))
    }
}

impl Drop for HttpServer {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn command(name: &str, arguments: &str) -> String {
    format!("{name}=python3 '{SERVER}' stdio {arguments}")
}

#[test]
fn words_outside_the_usage_get_the_usage() {
    for words in [
        "",
        "types",
        "generate",
        "generate . -s",
        "generate . .. -s orders=server",
        "generate --all -s orders=server",
        "check -s orders=server",
        "run request.json",
    ] {
        let words: Vec<&str> = words.split_whitespace().collect();
        flong(&words, &[]).says(2, "usage: flong generate [DIR] -s NAME=SERVER");
    }
}

#[test]
fn each_language_whose_manifest_depends_on_the_official_sdk_gets_a_client() {
    const TYPESCRIPT: &str = "clients/orders/index.mjs";
    const PYTHON: &str = "clients/orders/__init__.py";
    const PACKAGE: &str = "clients/__init__.py";
    const GO: &str = "clients/orders/client.go";
    let keywords = "[project]\nkeywords = [\"mcp\"]\ndependencies = [\"mcp-run\"]\n";
    for (i, (files, expected)) in [
        (
            vec![("pyproject.toml", "[dependency-groups]\ndev = [\"mcp\"]\n")],
            vec![PYTHON, PACKAGE],
        ),
        (
            vec![(
                "pyproject.toml",
                "[project.optional-dependencies]\nall = [\"mcp>=2\"]\n",
            )],
            vec![PYTHON, PACKAGE],
        ),
        (
            vec![(
                "pyproject.toml",
                "[tool.poetry.dependencies]\nmcp = \"^2\"\n",
            )],
            vec![PYTHON, PACKAGE],
        ),
        (
            vec![
                ("package.json", r#"{"devDependencies": {"prettier": "3"}}"#),
                ("pyproject.toml", keywords),
                ("go.mod", GO_MOD),
            ],
            vec![GO],
        ),
        (
            vec![
                ("package.json", PACKAGE_JSON),
                ("pyproject.toml", PYPROJECT_TOML),
                ("go.mod", GO_MOD),
            ],
            vec![TYPESCRIPT, PYTHON, PACKAGE, GO],
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let project = Project::new(&format!("languages-{i}"), &files);
        project.generate(&[&command("orders", "")]).says(0, "");
        for file in [TYPESCRIPT, PYTHON, PACKAGE, GO] {
            let written = project.read(file).is_some();
            assert_eq!(written, expected.contains(&file), "{files:?} {file}");
        }
    }
    let go_mod = "module app\n\nrequire example.com/other v1.0.0\n";
    let files = [("package.json", "{}"), ("go.mod", go_mod)];
    Project::new("no-language", &files).refuses(
        2,
        &["orders=true"],
        "no package.json, pyproject.toml or go.mod here depends on an official MCP SDK",
    );
}

#[test]
fn a_command_is_run_by_the_shell_and_every_page_of_its_tools_is_listed() {
    let project = Project::new("command", &[("go.mod", GO_MOD)]);
    let server = command("my-orders", "'two words' a=b \"$FLAG\" && true");
    project
        .generate_with(&[&server], &[("FLAG", "--flag")])
        .says(0, "");
    let client = project.read("clients/my_orders/client.go").unwrap();
    for expected in [
        "\npackage myorders\n",
        ") GetOrder(",
        r#"\"enum\":[\"two words\",\"a=b\",\"--flag\"]"#,
    ] {
        assert!(client.contains(expected), "{expected} is not in {client}");
    }
}

#[test]
fn a_url_gets_its_servers_token_from_the_environment() {
    let project = Project::new("token", &[("go.mod", GO_MOD)]);
    for mode in ["unauthorized", "forbidden"] {
        let server = HttpServer::start(mode);
        let named = format!("my-orders={}", server.1);
        let token = |value| project.generate_with(&[&named], &[("MY_ORDERS_MCP_TOKEN", value)]);
        let hint = "; if it needs a token, set MY_ORDERS_MCP_TOKEN";
        project.generate(&[&named]).says(2, hint);
        token("wrong").says(2, "; the token came from MY_ORDERS_MCP_TOKEN");
        token("right").says(0, "");
    }
}

#[test]
fn a_server_that_cannot_be_listed_is_named_and_nothing_is_written() {
    let project = Project::new("failures", &[("go.mod", GO_MOD)]);
    let html = HttpServer::start("html");
    for (server, expected) in [
        (
            "down=http://127.0.0.1:1/mcp",
            "http://127.0.0.1:1/mcp: Connection refused",
        ),
        (
            "port=https://127.0.0.1:99999/mcp",
            "https://127.0.0.1:99999/mcp: invalid port number\n",
        ),
        (
            &format!("page={}", html.1),
            "answered with text/html, not with an MCP response",
        ),
    ] {
        project.refuses(2, &[server], expected);
    }
    let closed = "true: closed the connection before answering initialize";
    project.refuses(2, &[&command("orders", ""), "quiet=true"], closed);
}

#[test]
fn a_name_that_cannot_be_used_is_refused_before_the_server_is_asked() {
    let files = [("pyproject.toml", PYPROJECT_TOML), ("go.mod", GO_MOD)];
    let project = Project::new("names", &files);
    for (name, code, expected) in [
        (
            "main",
            1,
            "main: name \"main\" gives the Go package name main, which nothing can import; choose another name",
        ),
        (
            "import",
            1,
            "import: python cannot import clients/import; choose another name",
        ),
        (
            "internal",
            1,
            "internal: go cannot import clients/internal; choose another name",
        ),
        ("Orders", 2, "write NAME=URL or NAME=COMMAND"),
        ("my_orders", 2, "write NAME=URL or NAME=COMMAND"),
        ("orders-", 2, "write NAME=URL or NAME=COMMAND"),
    ] {
        project.refuses(code, &[&format!("{name}=no-such-program")], expected);
    }
    let unnamed = "https://example.com/mcp";
    project.refuses(2, &[unnamed], "write NAME=URL or NAME=COMMAND");
    project.refuses(2, &["a=true", "a=true"], "a: named twice");
}

#[test]
fn a_file_flong_did_not_write_is_kept() {
    let files = [
        ("pyproject.toml", PYPROJECT_TOML),
        ("clients/__init__.py", "mine\n"),
    ];
    let project = Project::new("kept", &files);
    let kept = "clients/orders/__init__.py";
    for mine in [b"mine\n", b"\xff\xfe\xfd\xfc\n"] {
        let path = project.write(kept, mine);
        project.generate(&[&command("orders", "")]).says(2, kept);
        assert_eq!(std::fs::read(path).unwrap(), mine);
    }
    for _ in 0..2 {
        project.generate(&[&command("other", "")]).says(0, "");
    }
    assert_eq!(project.read("clients/__init__.py").unwrap(), "mine\n");
}

#[test]
fn check_runs_the_projects_own_checker_of_each_language() {
    let files = [
        ("app/package.json", PACKAGE_JSON),
        ("app/pyproject.toml", PYPROJECT_TOML),
        ("app/go.mod", GO_MOD),
    ];
    let project = Project::new("check", &files);
    let log = project.0.join("log");
    for program in ["node_modules/.bin/tsc", "app/.venv/bin/python3", "path/go"] {
        let name = Path::new(program).file_name().unwrap().to_str().unwrap();
        let record = format!("echo {name} $* in ${{PWD##*/}} >> '{}'", log.display());
        project.program(program, &format!("{record}\ntest ! -e fail-{name}"));
    }
    let app = project.0.join("app");
    let check = |path: &str| flong(&["check", app.to_str().unwrap()], &[("PATH", path)]);
    let path = format!("{}:/bin:/usr/bin", project.0.join("path").display());
    check(&path).says(0, "");
    let ran = "tsc --noEmit in app\npython3 -m mypy . in app\ngo vet ./... in app\n";
    assert_eq!(project.read("log").unwrap(), ran);
    project.write("app/fail-tsc", b"");
    check(&path).says(1, "does not type-check");
    assert_eq!(project.read("log").unwrap(), ran.repeat(2));
    check("").says(2, "go: No such file or directory");
}
