use std::collections::BTreeMap;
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

    fn refuses(&self, code: i32, servers: &[&str]) {
        self.generate(servers).exits(code);
        let written = self.0.join("clients").exists();
        assert!(!written, "{servers:?} wrote a client");
    }
}

struct Outcome {
    code: Option<i32>,
    output: String,
    message: String,
}

impl Outcome {
    fn exits(&self, code: i32) -> &Outcome {
        assert_eq!(self.code, Some(code), "{}", self.message);
        self
    }

    fn names(&self, expected: &str) {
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
        output: String::from_utf8(output.stdout).unwrap(),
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
        "check . -s orders=server",
        "run request.json",
    ] {
        let words: Vec<&str> = words.split_whitespace().collect();
        flong(&words, &[]).exits(2).names("usage:");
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
        project.generate(&[&command("orders", "")]).exits(0);
        for file in [TYPESCRIPT, PYTHON, PACKAGE, GO] {
            let written = project.read(file).is_some();
            assert_eq!(written, expected.contains(&file), "{files:?} {file}");
        }
    }
    let go_mod = "module app\n\nrequire example.com/other v1.0.0\n";
    let files = [("package.json", "{}"), ("go.mod", go_mod)];
    Project::new("no-language", &files).refuses(2, &[&command("orders", "")]);
}

#[test]
fn a_command_is_run_by_the_shell_and_every_page_of_its_tools_is_listed() {
    let project = Project::new("command", &[("go.mod", GO_MOD)]);
    let server = command("my-orders", "'two words' \"$NAMED\"");
    let variables = [("NAMED", "from-environment")];
    project.generate_with(&[&server], &variables).exits(0);
    let client = project.read("clients/my_orders/client.go").unwrap();
    for expected in ["\npackage myorders\n", ") TwoWords(", ") FromEnvironment("] {
        assert!(client.contains(expected), "{expected} is not in {client}");
    }
}

#[test]
fn check_prints_what_each_servers_tools_leave_out_and_generate_does_not() {
    let servers = [
        command("orders", "get_order list_orders"),
        command("users", "get_user"),
    ];
    let spec = "https://modelcontextprotocol.io/specification/2025-11-25/schema";
    let hints = "readOnlyHint, destructiveHint, idempotentHint or openWorldHint";
    let mut expected = String::new();
    for (server, tool) in [
        ("orders", "get_order"),
        ("orders", "list_orders"),
        ("users", "get_user"),
    ] {
        expected +=
            &format!("{server}: {tool}: has no outputSchema; see {spec}#tool-outputschema\n");
        expected += &format!("{server}: {tool}: declares no {hints}; see {spec}#toolannotations\n");
    }
    let checked = flong(&["check", "-s", &servers[0], "-s", &servers[1]], &[]);
    checked.exits(0);
    assert_eq!(
        (checked.output.as_str(), checked.message.as_str()),
        (expected.as_str(), "")
    );
    let project = Project::new("quiet", &[("go.mod", GO_MOD)]);
    let generated = project.generate(&[&servers[0], &servers[1]]);
    generated.exits(0);
    assert_eq!(
        (generated.output.as_str(), generated.message.as_str()),
        ("", "")
    );
}

#[test]
fn check_names_a_server_it_refuses_or_cannot_list() {
    for (server, code, named) in [
        (command("broken", "get_order ''"), 1, "broken: tool name"),
        (
            "down=http://127.0.0.1:1/mcp".into(),
            2,
            "http://127.0.0.1:1/mcp",
        ),
    ] {
        flong(&["check", "-s", &server], &[])
            .exits(code)
            .names(named);
    }
}

#[test]
fn generate_and_check_answer_as_the_library_does_for_the_tools_a_server_lists() {
    const ORDER: &str = r#""name":"get_order","inputSchema":{"type":"object","properties":{"id":{"type":"string"}}}"#;
    let tool = |members: &str| format!("{{{ORDER}{members}}}");
    let property = |schema: &str| {
        format!(
            r#"{{"name":"get_order","inputSchema":{{"type":"object","properties":{{"id":{schema}}}}}}}"#
        )
    };
    let cases = [
        (true, vec![vec![tool("")]]),
        (
            true,
            vec![vec![tool(r#","annotations":{"readOnlyHint":"yes"}"#)]],
        ),
        (true, vec![vec![tool(r#","annotations":"x""#)]]),
        (true, vec![vec![tool(r#","annotations":{"title":5}"#)]]),
        (true, vec![vec![tool(r#","annotations":null"#)]]),
        (true, vec![vec![tool(r#","description":5"#)]]),
        (true, vec![vec![tool(r#","description":null"#)]]),
        (true, vec![vec![tool(r#","description":"\ud800""#)]]),
        (true, vec![vec![tool(r#","title":5"#)]]),
        (true, vec![vec![tool(r#","icons":"x""#)]]),
        (true, vec![vec![tool(r#","icons":[{}]"#)]]),
        (true, vec![vec![tool(r#","_meta":"x""#)]]),
        (
            true,
            vec![vec![tool(r#","execution":{"taskSupport":"optional"}"#)]],
        ),
        (false, vec![vec![tool(r#","outputSchema":null"#)]]),
        (false, vec![vec![tool(r#","outputSchema":true"#)]]),
        (false, vec![vec![r#"{"name":"get_order"}"#.into()]]),
        (
            false,
            vec![vec![r#"{"name":"get_order","inputSchema":null}"#.into()]],
        ),
        (
            false,
            vec![vec![r#"{"name":"get_order","inputSchema":true}"#.into()]],
        ),
        (
            true,
            vec![vec![
                r#"{"name":"get_order","inputSchema":{"properties":{}}}"#.into(),
            ]],
        ),
        (
            false,
            vec![vec![r#"{"inputSchema":{"type":"object"}}"#.into()]],
        ),
        (
            false,
            vec![vec![r#"{"name":5,"inputSchema":{"type":"object"}}"#.into()]],
        ),
        (
            true,
            vec![vec![
                r#"{"name":"first","name":"get_order","inputSchema":{"type":"object"}}"#.into(),
            ]],
        ),
        (
            true,
            vec![vec![property(
                r#"{"type":"string"},"id":{"type":"integer"}"#,
            )]],
        ),
        (
            true,
            vec![vec![property(r#"{"type":"number","maximum":1e3}"#)]],
        ),
        (
            true,
            vec![vec![property(
                r#"{"type":"number","maximum":0.1000000000000000055511151231257827}"#,
            )]],
        ),
        (
            true,
            vec![vec![property(r#"{"type":"number","maximum":1e400}"#)]],
        ),
        (
            true,
            vec![vec![property(r#"{"const":18446744073709551616}"#)]],
        ),
        (true, vec![vec![property(r#"{"const":-0}"#)]]),
        (false, vec![vec!["5".into()]]),
        (
            true,
            vec![
                vec![tool("")],
                vec![r#"{"name":"list_orders","inputSchema":{"type":"object"}}"#.into()],
            ],
        ),
    ];
    for (i, (accepted, pages)) in cases.into_iter().enumerate() {
        let manifests = [
            ("package.json", PACKAGE_JSON),
            ("pyproject.toml", PYPROJECT_TOML),
            ("go.mod", GO_MOD),
        ];
        let project = Project::new(&format!("listed-{i}"), &manifests);
        let files: Vec<String> = pages
            .iter()
            .enumerate()
            .map(|(page, tools)| {
                let text = format!("[{}]", tools.join(","));
                let path = project.write(&format!("page-{page}.json"), text.as_bytes());
                format!("'{}'", path.display())
            })
            .collect();
        let listed = format!("[{}]", pages.concat().join(","));
        let answers = ["typescript", "python", "go"].map(|target| {
            let request =
                format!(r#"{{"generate":{{"target":"{target}","name":"stub","tools":{listed}}}}}"#);
            flong::run(request.into_bytes())
        });
        let found = flong::run(format!(r#"{{"check":{listed}}}"#).into_bytes());
        let server = format!("stub=python3 '{SERVER}' listed {}", files.join(" "));
        let outcome = project.generate(&[&server]);
        let checked = flong(&["check", "-s", &server], &[]);
        if accepted {
            outcome.exits(0);
            let found: Vec<BTreeMap<String, String>> =
                serde_json::from_str(&found.unwrap()).unwrap();
            let printed = found.iter().map(|finding| {
                let (message, spec) = (&finding["message"], &finding["spec"]);
                format!("stub: {message}; see {spec}\n")
            });
            checked.exits(0);
            assert_eq!(checked.output, printed.collect::<String>(), "{listed}");
            for answer in answers {
                let files: BTreeMap<String, String> =
                    serde_json::from_str(&answer.unwrap()).unwrap();
                for (file, text) in files {
                    let written = project.read(&format!("clients/stub/{file}"));
                    assert_eq!(
                        written.as_deref(),
                        Some(text.as_str()),
                        "{file} for {listed}"
                    );
                }
            }
        } else {
            outcome.exits(1);
            let refusals = answers.map(Result::unwrap_err);
            let named = refusals
                .iter()
                .any(|refusal| outcome.message.contains(refusal));
            assert!(named, "{} is none of {refusals:?}", outcome.message);
            checked.exits(1).names(&found.unwrap_err());
            assert!(
                !project.0.join("clients").exists(),
                "{listed} wrote a client"
            );
        }
    }
}

#[test]
fn a_url_that_answers_in_a_session_with_events_is_listed() {
    let project = Project::new("events", &[("go.mod", GO_MOD)]);
    let server = HttpServer::start("events");
    let named = format!("orders={}", server.1);
    project
        .generate_with(&[&named], &[("ORDERS_MCP_TOKEN", "right")])
        .exits(0);
    let client = project.read("clients/orders/client.go").unwrap();
    assert!(client.contains(") GetOrder("), "{client}");
}

#[test]
fn a_url_gets_its_servers_token_from_the_environment() {
    let project = Project::new("token", &[("go.mod", GO_MOD)]);
    for mode in ["unauthorized", "forbidden"] {
        const TOKEN: &str = "MY_ORDERS_MCP_TOKEN";
        let server = HttpServer::start(mode);
        let named = format!("my-orders={}", server.1);
        let token = |value| project.generate_with(&[&named], &[(TOKEN, value)]);
        project.generate(&[&named]).exits(2).names(TOKEN);
        token("wrong").exits(2).names(TOKEN);
        token("right").exits(0);
    }
}

#[test]
fn a_host_and_port_without_a_scheme_uses_http() {
    let project = Project::new("host-port", &[("go.mod", GO_MOD)]);
    let server = HttpServer::start("unauthorized");
    let bare = server.1.strip_prefix("http://").unwrap();
    let localhost = bare.replacen("127.0.0.1:", "localhost:", 1);
    for address in [bare, localhost.as_str()] {
        let named = format!("orders={address}");
        project
            .generate_with(&[&named], &[("ORDERS_MCP_TOKEN", "right")])
            .exits(0);
    }
}

#[test]
fn an_https_url_to_an_http_server_names_the_http_url() {
    let project = Project::new("https-to-http", &[("go.mod", GO_MOD)]);
    let http = HttpServer::start("unauthorized");
    let https = http.1.replacen("http://", "https://", 1);
    let outcome = project.generate(&[&format!("orders={https}")]);
    outcome.exits(2).names(&https);
    outcome.names(&http.1);
    assert!(!project.0.join("clients").exists());
}

#[test]
fn a_server_that_cannot_be_listed_is_named_and_nothing_is_written() {
    let project = Project::new("failures", &[("go.mod", GO_MOD)]);
    let run = project.0.join("run");
    let url = format!("https://127.0.0.1:1/;touch '{}'", run.display());
    let host_port = format!("127.0.0.1:1/;touch '{}'", run.display());
    let pages: Vec<String> = (0..65).map(|page| format!("page_{page}")).collect();
    let endless = format!("python3 '{SERVER}' stdio {}", pages.join(" "));
    for source in [
        "http://127.0.0.1:1/mcp",
        &url,
        &host_port,
        "exit 0",
        &endless,
    ] {
        let servers = [command("orders", ""), format!("down={source}")];
        let outcome = project.generate(&[&servers[0], &servers[1]]);
        outcome.exits(2).names(source);
        assert!(!outcome.message.contains("MCP_TOKEN"), "{source}");
        if source.starts_with("https://") {
            assert!(!outcome.message.contains("http://"), "{source}");
        }
        assert!(!run.exists(), "a URL was run by the shell");
        assert!(!project.0.join("clients").exists(), "{source}");
    }
}

#[test]
fn a_command_has_time_to_finish_once_its_tools_are_listed() {
    let project = Project::new("finish", &[("go.mod", GO_MOD)]);
    let finished = project.0.join("finished");
    let cleanup = format!("; sleep 0.5; touch '{}'", finished.display());
    project.generate(&[&command("orders", &cleanup)]).exits(0);
    assert!(
        finished.exists(),
        "the command was stopped before it finished"
    );
}

#[test]
fn a_command_that_pings_while_its_tools_are_listed_is_answered() {
    let project = Project::new("ping", &[("go.mod", GO_MOD)]);
    let server = format!("orders=python3 '{SERVER}' pinging");
    project.generate(&[&server]).exits(0);
    let client = project.read("clients/orders/client.go").unwrap();
    assert!(client.contains(") GetOrder("), "{client}");
}

#[test]
fn a_name_that_cannot_be_used_is_refused_before_the_server_is_asked() {
    let files = [("pyproject.toml", PYPROJECT_TOML), ("go.mod", GO_MOD)];
    let project = Project::new("names", &files);
    let asked = project.0.join("asked");
    let server = format!("touch '{}'", asked.display());
    let named = |name: &str| format!("{name}={server}");
    for (code, servers) in [
        (1, vec![named("main")]),
        (1, vec![named("import")]),
        (1, vec![named("internal")]),
        (2, vec![named("Orders")]),
        (2, vec![named("my_orders")]),
        (2, vec![named("orders-")]),
        (2, vec![named("")]),
        (2, vec![server.clone()]),
        (2, vec![named("orders"), named("orders")]),
    ] {
        let servers: Vec<&str> = servers.iter().map(String::as_str).collect();
        project.refuses(code, &servers);
        assert!(!asked.exists(), "{servers:?} were asked");
    }
    project.refuses(2, &[&named("orders")]);
    assert!(asked.exists());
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
        let outcome = project.generate(&[&command("orders", "")]);
        outcome.exits(2).names(kept);
        assert_eq!(std::fs::read(path).unwrap(), mine);
    }
    for _ in 0..2 {
        project.generate(&[&command("other", "")]).exits(0);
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
    let checks = |code| {
        check(&path).exits(code);
        let log = project.read("log").unwrap();
        let mut ran: Vec<&str> = log.lines().collect();
        ran.sort();
        let all = [
            "go vet ./... in app",
            "python3 -m mypy . in app",
            "tsc --noEmit in app",
        ];
        assert_eq!(ran, all);
        std::fs::remove_file(project.0.join("log")).unwrap();
    };
    checks(0);
    project.write("app/fail-tsc", b"");
    checks(1);
    check("").exits(2);
}
