use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::io::{BufRead, BufReader};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::Instant;

const SERVER: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/server.py");

const PACKAGE_JSON: &str = include_str!("../../tooling/package.json");
const PYPROJECT_TOML: &str = "[project]\ndependencies = [\"mcp[cli]>=2.3\"]\n";
const GO_MOD: &str = include_str!("../../tooling/go.mod");
const MANIFESTS: [(&str, &str); 3] = [
    ("package.json", PACKAGE_JSON),
    ("pyproject.toml", PYPROJECT_TOML),
    ("go.mod", GO_MOD),
];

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

    fn listing(&self, tools: &str) -> String {
        let page = self.write("page.json", tools.as_bytes());
        format!("stub=python3 '{SERVER}' listed '{}'", page.display())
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
fn a_failure_that_cannot_be_printed_keeps_its_exit_code() {
    let closed = || std::io::pipe().unwrap().1;
    let failures: [&[&[u8]]; 3] = [&[b"check", b"dir\xff"], &[b"types"], &[b"run"]];
    for words in failures {
        let status = Command::new(env!("CARGO_BIN_EXE_flong"))
            .args(words.iter().map(|word| OsStr::from_bytes(word)))
            .stdin(Stdio::null())
            .stdout(closed())
            .stderr(closed())
            .status()
            .unwrap();
        assert_eq!(status.code(), Some(2), "{words:?}");
    }
}

#[test]
fn each_language_whose_manifest_depends_on_the_official_sdk_gets_a_client() {
    const TYPESCRIPT: &str = "clients/orders/index.mjs";
    const PYTHON: &str = "clients/orders/__init__.py";
    const PACKAGE: &str = "clients/__init__.py";
    const GO: &str = "clients/orders/client.go";
    let written = |name: &str, manifests: &[(&str, &str)]| {
        let project = Project::new(name, manifests);
        project.generate(&[&command("orders", "")]).exits(0);
        let mut files = vec![TYPESCRIPT, PYTHON, PACKAGE, GO];
        files.retain(|file| project.read(file).is_some());
        files
    };
    for (i, pyproject) in [
        "[dependency-groups]\ndev = [\"MCP\"]\n",
        "[project.optional-dependencies]\nall = [\"mcp>=2\"]\n",
        "[tool.poetry.dependencies]\nmcp = \"^2\"\n",
        "[tool.poetry.group.dev.dependencies]\nMCP = \"^2\"\n",
    ]
    .into_iter()
    .enumerate()
    {
        let files = written(&format!("python-{i}"), &[("pyproject.toml", pyproject)]);
        assert_eq!(files, [PYTHON, PACKAGE], "{pyproject}");
    }
    let keywords = "[project]\nkeywords = [\"mcp\"]\ndependencies = [\"mcp-run\"]\n";
    let only_go = [("pyproject.toml", keywords), ("go.mod", GO_MOD)];
    assert_eq!(written("only-go", &only_go), [GO]);
    let go_mod = "module app\n\n// github.com/modelcontextprotocol/go-sdk is not used\n";
    let files = [("package.json", "{}"), ("go.mod", go_mod)];
    Project::new("no-language", &files).refuses(2, &[&command("orders", "")]);
}

#[test]
fn only_the_sdks_own_packages_get_a_typescript_client() {
    for (package, code) in [("server", 0), ("sdk", 0), ("inspector", 2)] {
        let manifest =
            format!(r#"{{"devDependencies": {{"@modelcontextprotocol/{package}": "1"}}}}"#);
        let project = Project::new(&format!("npm-{package}"), &[("package.json", &manifest)]);
        project.generate(&[&command("orders", "")]).exits(code);
    }
}

#[test]
fn a_command_is_run_by_the_shell_and_every_page_of_its_tools_is_listed() {
    let project = Project::new("command", &[("go.mod", GO_MOD)]);
    let server = command("my-orders", "'two words' \"$NAMED\"");
    let variables = [("NAMED", "from-environment")];
    project.generate_with(&[&server], &variables).exits(0);
    let client = project.read("clients/my_orders/client.go").unwrap();
    for expected in [") TwoWords(", ") FromEnvironment("] {
        assert!(client.contains(expected), "{expected} is not in {client}");
    }
}

#[test]
fn generate_and_check_answer_as_the_library_does_for_the_tools_a_server_lists() {
    const TOOLS: &str = r#"[{"name":"get_order","annotations":{"readOnlyHint":"yes"},"inputSchema":{"type":"object","properties":{"id":{"type":"number","maximum":1e3}}}}]"#;
    let project = Project::new("listed", &MANIFESTS);
    let server = project.listing(TOOLS);
    let generated = project.generate(&[&server]);
    let checked = flong(&["check", "-s", &server], &[]);
    generated.exits(0);
    checked.exits(0);
    assert_eq!(generated.output + &generated.message, "");
    for target in ["typescript", "python", "go"] {
        let request =
            format!(r#"{{"generate":{{"target":"{target}","name":"stub","tools":{TOOLS}}}}}"#);
        let files = flong::run(request.into_bytes()).unwrap();
        for (file, text) in serde_json::from_str::<BTreeMap<String, String>>(&files).unwrap() {
            let written = project.read(&format!("clients/stub/{file}"));
            assert_eq!(written, Some(text), "{file}");
        }
    }
    let found = flong::run(format!(r#"{{"check":{TOOLS}}}"#).into_bytes()).unwrap();
    let found: Vec<BTreeMap<String, String>> = serde_json::from_str(&found).unwrap();
    let printed = found.iter().map(|finding| {
        let (message, spec) = (&finding["message"], &finding["spec"]);
        format!("stub: {message}; see {spec}\n")
    });
    let printed = (printed.collect::<String>(), String::new());
    assert_eq!((checked.output, checked.message), printed);
}

#[test]
fn a_tool_flong_refuses_is_refused_in_its_servers_name() {
    let project = Project::new("refused", &MANIFESTS);
    let server = project
        .listing(r#"[{"name":"get_order","inputSchema":{"type":"object"},"outputSchema":null}]"#);
    project.generate(&[&server]).exits(1).names("stub");
    flong(&["check", "-s", &server], &[]).exits(1).names("stub");
}

#[test]
fn an_event_stream_that_the_server_closes_is_resumed_from_its_last_event() {
    let check = |server: HttpServer| {
        let named = format!("orders={}", server.1);
        flong(&["check", "-s", &named], &[("ORDERS_MCP_TOKEN", "right")])
    };
    check(HttpServer::start("resumable")).exits(0);
    for mode in ["stalling", "closing"] {
        check(HttpServer::start(mode))
            .exits(2)
            .names("closed the connection during tools/list");
    }
}

#[test]
fn a_url_that_answers_in_a_session_with_events_is_listed() {
    let project = Project::new("events", &[("go.mod", GO_MOD)]);
    for mode in ["events", "events+\r", "events+\r\n"] {
        let server = HttpServer::start(mode);
        let named = format!("orders={}", server.1);
        let started = Instant::now();
        project
            .generate_with(&[&named], &[("ORDERS_MCP_TOKEN", "right")])
            .exits(0);
        let ended = started.elapsed();
        assert!(ended.as_secs() < 30, "waited {ended:?} to end the session");
    }
}

#[test]
fn http_servers_authenticate_default_to_http_for_host_port_and_hint_on_tls_mismatch() {
    let project = Project::new("http", &[("go.mod", GO_MOD)]);
    let server = HttpServer::start("unauthorized");
    let https = server.1.replacen("http://", "https://", 1);
    let outcome = project.generate(&[&format!("orders={https}")]);
    outcome.exits(2).names(&https);
    outcome.names(&server.1);
    assert!(!project.0.join("clients").exists());

    let forbidden = HttpServer::start("forbidden");
    for url in [server.1.as_str(), forbidden.1.as_str()] {
        const TOKEN: &str = "MY_ORDERS_MCP_TOKEN";
        let named = format!("my-orders={url}");
        let token = |value| project.generate_with(&[&named], &[(TOKEN, value)]);
        project.generate(&[&named]).exits(2).names(TOKEN);
        token("wrong").exits(2).names(TOKEN);
        token("right").exits(0);
        project.generate(&[url]).exits(2).names("NAME_MCP_TOKEN");
    }

    let bare = server.1.strip_prefix("http://").unwrap();
    let localhost = bare.replacen("127.0.0.1:", "localhost:", 1);
    let upper_case = format!("HTTP://{bare}");
    for address in [bare, &localhost, &upper_case] {
        project
            .generate_with(
                &[&format!("orders={address}")],
                &[("ORDERS_MCP_TOKEN", "right")],
            )
            .exits(0);
    }
}

#[test]
fn a_server_that_sends_more_than_fits_in_memory_is_refused() {
    let (server, paging) = (HttpServer::start("oversized"), HttpServer::start("pages"));
    for source in ["head -c 70000000 /dev/zero", &server.1, &paging.1] {
        let named = format!("orders={source}");
        flong(&["check", "-s", &named], &[("ORDERS_MCP_TOKEN", "right")])
            .exits(2)
            .names("64 MiB");
    }
}

#[test]
fn a_server_that_cannot_be_listed_is_named_and_nothing_is_written() {
    let project = Project::new("failures", &[("go.mod", GO_MOD)]);
    let run = project.0.join("run");
    let url = format!("https://127.0.0.1:1/;touch '{}'", run.display());
    let host_port = format!("127.0.0.1:1/;touch '{}'", run.display());
    let pages: Vec<String> = (0..65).map(|page| format!("page_{page}")).collect();
    let endless = format!("python3 '{SERVER}' stdio {}", pages.join(" "));
    for source in [&url, &host_port, "exit 0", &endless] {
        let servers = [command("orders", ""), format!("down={source}")];
        let outcome = project.generate(&[&servers[0], &servers[1]]);
        outcome.exits(2).names(source);
        let checked = flong(&["check", "-s", &servers[1]], &[]);
        checked.exits(2).names(source);
        assert!(!outcome.message.contains("MCP_TOKEN"), "{source}");
        if source.starts_with("https://") {
            assert!(!outcome.message.contains("http://"), "{source}");
        }
        assert!(!run.exists(), "a URL was run by the shell");
        assert!(!project.0.join("clients").exists(), "{source}");
    }
}

#[test]
fn what_a_command_started_is_asked_to_stop_and_then_killed_before_flong_exits() {
    const LINGERS: &str = "trap 'sleep 0.5; touch cleaned-up' TERM
        echo $$ > pid
        for tick in $(seq 200); do sleep 0.1; done";
    const RUN: &str = r#"
        "$0" check -s "orders=$2" > /dev/null 2>&1 &
        until test -s pid; do sleep 0.1; done
        kill -"$1" $!
        wait $!
        test -e cleaned-up && ! kill -0 "$(cat pid)""#;
    // `setsid`, which forks when it leads a group, is not on every system.
    const LEAVES: &str = r#"exec python3 -c '
import os
if os.getpid() == os.getpgrp() and os.fork(): os._exit(0)
os.setsid()
os.execl("./lingers", "lingers")'"#;
    let lists = format!("./lingers & until test -s pid; do :; done; python3 '{SERVER}' stdio");
    let runs = [
        ("0", lists.as_str()),
        ("HUP", "./lingers"),
        ("INT", "./lingers"),
        ("QUIT", "./lingers"),
        ("TERM", LEAVES),
    ]
    .map(|(signal, server)| {
        let project = Project::new(&format!("stopped-{signal}"), &[]);
        project.program("lingers", LINGERS);
        Command::new("sh")
            .args(["-c", RUN, env!("CARGO_BIN_EXE_flong"), signal, server])
            .current_dir(&project.0)
            .stderr(Stdio::null())
            .spawn()
            .unwrap()
    });
    for mut run in runs {
        assert!(run.wait().unwrap().success(), "{run:?}");
    }
}

#[test]
fn a_command_that_reads_from_the_terminal_ends_when_ctrl_c_ends_flong() {
    // The terminal suspends such a command, and with it all of its process group.
    const PRESSES_CTRL_C: &str = r#"import os, pty, signal, sys
flong, terminal = pty.fork()
if not flong:
    os.execv(sys.argv[1], sys.argv[1:])
try:
    while os.read(terminal, 1024):
        if "T" in os.popen("ps -o stat= -p $(cat pid)").read():
            os.write(terminal, b"\x03")
except OSError:
    pass
ended = os.waitpid(flong, 0)[1]
sys.exit(os.WTERMSIG(ended) != signal.SIGINT or os.system("kill -0 $(cat pid)") == 0)"#;
    let project = Project::new("suspended", &[]);
    let server = "orders=echo $$ > pid; read answer < /dev/tty";
    let pressed = Command::new("python3")
        .args(["-c", PRESSES_CTRL_C, env!("CARGO_BIN_EXE_flong")])
        .args(["check", "-s", server])
        .current_dir(&project.0)
        .env("TERM", "xterm")
        .output()
        .unwrap();
    assert!(pressed.status.success(), "{pressed:?}");
}

#[test]
#[ignore = "waits as long as flong does"]
fn a_server_that_never_answers_is_named_and_stopped() {
    let project = Project::new("silent", &[]);
    let pid = project.0.join("pid");
    let command = format!("sleep 1000 & echo $! > '{}'; exit 1", pid.display());
    let server = HttpServer::start("silent");
    // Lists its tools before the limit, and ends after it.
    let ends_late = format!("trap '' TERM; sleep 296; python3 '{SERVER}' stdio; sleep 60");
    std::thread::scope(|scope| {
        scope.spawn(|| {
            flong(&["check", "-s", &format!("orders={ends_late}")], &[]).exits(0);
        });
        for source in [&command, &server.1] {
            scope.spawn(move || {
                let named = format!("orders={source}");
                flong(&["check", "-s", &named], &[("ORDERS_MCP_TOKEN", "right")])
                    .exits(2)
                    .names(source);
            });
        }
    });
    let left = Command::new("sh")
        .args(["-c", "kill -0 $(cat pid)"])
        .current_dir(&project.0)
        .stderr(Stdio::null())
        .status()
        .unwrap();
    assert!(!left.success(), "{command} was left running");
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
fn a_server_that_ended_is_not_waited_for_where_sigchld_is_ignored() {
    const IGNORES: &str = "import os, signal, sys
signal.signal(signal.SIGCHLD, signal.SIG_IGN)
os.execv(sys.argv[1], sys.argv[1:])";
    let started = Instant::now();
    let listed = Command::new("python3")
        .args(["-c", IGNORES, env!("CARGO_BIN_EXE_flong"), "check", "-s"])
        .arg(command("orders", ""))
        .output()
        .unwrap();
    let ended = started.elapsed();
    // Three steps end a server, and each waits 3 seconds for one that it cannot see end.
    assert!(
        listed.status.success() && ended.as_secs() < 9,
        "{listed:?} after {ended:?}"
    );
}

#[test]
fn a_name_that_any_language_cannot_use_is_refused() {
    let project = Project::new("names", &[("pyproject.toml", PYPROJECT_TOML)]);
    for name in ["Orders", "my_orders"] {
        project.refuses(2, &[&format!("{name}=1 python3 '{SERVER}' stdio")]);
    }
    project.refuses(1, &[&command("main", "")]);
    project.refuses(2, &[&command("orders", ""), &command("orders", "")]);
}

#[test]
fn a_terminal_shows_all_that_a_failing_server_wrote_to_stderr() {
    let server = "orders=seq 3000 >&2; echo its reason >&2; exit 1";
    let on_a_terminal = "import os, pty, sys
pty.spawn(sys.argv[1:], lambda terminal: os.read(terminal, 1024) or sys.exit())";
    let shown = Command::new("python3")
        .args(["-c", on_a_terminal, env!("CARGO_BIN_EXE_flong")])
        .args(["check", "-s", server])
        .env("TERM", "xterm")
        .output()
        .unwrap();
    let shown = String::from_utf8(shown.stdout).unwrap();
    assert!(shown.contains("its reason\r\n"), "{shown}");
}

#[test]
fn a_server_without_a_name_is_named_by_what_it_calls_itself() {
    let project = Project::new("inferred", &[("go.mod", GO_MOD)]);
    let server = format!("python3 '{SERVER}' stdio");
    let calling = [("SERVER_NAME", "co.example/My Orders")];
    project.generate_with(&[&server], &calling).exits(0);
    assert!(
        project
            .read("clients/co_example_my_orders/client.go")
            .is_some()
    );
    let checked = flong(&["check", "-s", &server], &calling);
    assert!(
        checked.output.starts_with("co-example-my-orders: "),
        "{}",
        checked.output
    );
    project
        .generate_with(&[&server], &[("SERVER_NAME", "2024")])
        .exits(2)
        .names(&format!("NAME={server}"));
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
fn a_run_that_cannot_write_a_file_changes_none() {
    let project = Project::new("read-only", &[("go.mod", GO_MOD)]);
    let (client, types) = ("clients/orders/client.go", "clients/orders/types.go");
    project.generate(&[&command("orders", "")]).exits(0);
    let before = project.read(client);
    std::fs::set_permissions(project.0.join(types), PermissionsExt::from_mode(0o444)).unwrap();
    let failed = project.generate(&[&command("orders", "cancel_order")]);
    failed.exits(2).names(types);
    assert_eq!(project.read(client), before);
}

#[test]
fn check_runs_the_projects_own_checker_of_each_language() {
    let files = [
        ("tsconfig.json", "{}"),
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
    std::fs::remove_file(project.0.join("tsconfig.json")).unwrap();
    check(&path).exits(2).names("tsconfig.json");
}
