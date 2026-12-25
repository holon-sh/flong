use std::env;
use std::error::Error;
use std::fmt::{self, Display, Formatter};
use std::io::{self, BufRead, BufReader, Write};
use std::os::unix::process::CommandExt;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::{Mutex, MutexGuard, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use reqwest::Method;
use reqwest::blocking::{Client, RequestBuilder, Response};
use reqwest::header::{ACCEPT, CONTENT_TYPE, HeaderValue};
use rustls::InvalidMessage;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::value::RawValue;
use serde_json::{Value, json};

use crate::{Failure, project, shell};

pub struct Server<'a> {
    given: Option<&'a str>,
    word: &'a str,
    /// None when `word` is a command.
    url: Option<String>,
}

pub struct Listed {
    pub name: String,
    pub tools: Tools,
}

pub struct Tools {
    listed: Vec<Box<RawValue>>,
}

impl Tools {
    pub fn count(&self) -> String {
        shell::count(self.listed.len(), "tool")
    }
}

impl Display for Tools {
    fn fmt(&self, formatter: &mut Formatter) -> fmt::Result {
        let json = serde_json::to_string(&self.listed).map_err(|_| fmt::Error)?;
        formatter.write_str(&json)
    }
}

/// See [scheme](https://www.rfc-editor.org/rfc/rfc3986#section-3.1).
fn url(source: &str) -> Option<String> {
    if has_port(source) {
        return Some(format!("http://{source}"));
    }
    let (scheme, rest) = source.split_once("://")?;
    let scheme = scheme.to_ascii_lowercase();
    ["http", "https"]
        .contains(&scheme.as_str())
        .then(|| format!("{scheme}://{rest}"))
}

fn has_port(source: &str) -> bool {
    let authority = source.split(['/', '?', '#']).next().unwrap_or("");
    let Some((host, port)) = authority.rsplit_once(':') else {
        return false;
    };
    !host.is_empty()
        && host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b':' | b'[' | b']'))
        && !port.is_empty()
        && port.bytes().all(|b| b.is_ascii_digit())
}

pub fn directory(name: &str) -> String {
    name.replace('-', "_")
}

/// Turns a server's [`serverInfo.name`](https://modelcontextprotocol.io/specification/2025-11-25/schema#implementation) into a NAME.
fn inferred(name: &str) -> String {
    let lowered = name.to_ascii_lowercase();
    let words: Vec<&str> = lowered
        .split(|rune: char| !rune.is_ascii_lowercase() && !rune.is_ascii_digit())
        .filter(|word| !word.is_empty())
        .collect();
    words.join("-")
}

fn named(name: &str) -> Result<(), Failure> {
    let spelled = name.starts_with(|first: char| first.is_ascii_lowercase())
        && !name.ends_with('-')
        && name
            .bytes()
            .all(|byte| matches!(byte, b'a'..=b'z' | b'0'..=b'9' | b'-'));
    if !spelled {
        return Err(format!(
            "name {name:?} needs lower-case letters, digits and hyphens, starting with a letter; choose another name"
        )
        .into());
    }
    project::usable(name)
}

impl<'a> Server<'a> {
    pub fn parse(word: &'a str) -> Result<Server<'a>, Failure> {
        let word_before_equals = |name: &str| {
            name.bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
        };
        let (given, source) = match word.split_once('=') {
            Some((name, source)) if word_before_equals(name) => (Some(name), source),
            _ => (None, word),
        };
        if let Some(name) = given {
            named(name).map_err(|failure| failure.within(format_args!("-s {word}")))?;
        }
        if source.is_empty() {
            return Err(format!("-s {word}: names no SERVER").into());
        }
        Ok(Server {
            given,
            word: source,
            url: url(source),
        })
    }

    pub fn list(&self) -> Result<Listed, Failure> {
        let shown = self.given.unwrap_or(self.word);
        let (tools, calls_itself) =
            shell::spin("Listing", format_args!("tools from {shown}"), || {
                self.tools()
            })?;
        let name = match self.given {
            Some(name) => name.to_owned(),
            None => {
                let name = inferred(&calls_itself);
                let word = self.word;
                named(&name).map_err(|failure| Failure {
                    message: format!(
                        "{word} calls itself {calls_itself:?}: {} with -s NAME={word}",
                        failure.message
                    ),
                    ..failure
                })?;
                name
            }
        };
        Ok(Listed { name, tools })
    }

    fn tools(&self) -> Result<(Tools, String), String> {
        let Some(url) = &self.url else {
            let command = self.word;
            return within_limit(command, list_command)
                .map_err(|reason| format!("{command}: {reason}"));
        };
        let variable = self
            .given
            .map(|name| format!("{}_MCP_TOKEN", directory(name).to_uppercase()));
        let token = variable
            .as_ref()
            .and_then(|variable| env::var(variable).ok());
        let hint = match token {
            Some(_) => "the token came from",
            None => "if it needs a token, set",
        };
        within_limit(url, |url| list_url(url, token)).map_err(|reason| {
            let unauthorized = reason.starts_with("HTTP 401") || reason.starts_with("HTTP 403");
            match variable {
                _ if !unauthorized => format!("{url}: {reason}"),
                Some(variable) => format!("{url}: {reason}; {hint} {variable}"),
                None => format!("{url}: {reason}; if it needs a token, write -s NAME={url} and set NAME_MCP_TOKEN"),
            }
        })
    }
}

/// See [version negotiation](https://modelcontextprotocol.io/specification/2025-11-25/basic/lifecycle#version-negotiation).
const PROTOCOL_VERSION: &str = "2025-11-25";

const PAGES: u64 = 64;

/// See [shutdown](https://modelcontextprotocol.io/specification/2025-11-25/basic/lifecycle#stdio).
const GRACE: Duration = Duration::from_secs(3);

/// See [timeouts](https://modelcontextprotocol.io/specification/2025-11-25/basic/lifecycle#timeouts).
/// A first run may fetch the server with `npx` or `uvx`, or compile it with `go run` or `cargo run`.
const LIMIT: Duration = Duration::from_secs(5 * 60);

#[derive(Deserialize)]
struct Message {
    method: Option<String>,
    id: Option<Value>,
    result: Option<Box<RawValue>>,
    error: Option<Box<RawValue>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Initialized {
    protocol_version: String,
    server_info: ServerInfo,
}

#[derive(Deserialize)]
struct ServerInfo {
    name: String,
}

/// See [listing tools](https://modelcontextprotocol.io/specification/2025-11-25/server/tools#listing-tools).
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Page {
    tools: Vec<Box<RawValue>>,
    next_cursor: Option<String>,
}

/// The most a server can send over a pipe or in one HTTP response, and the most that its
/// pages of tools can come to, so that it cannot fill flong's memory.
const MEBIBYTES: usize = 64;

struct Limited<R> {
    from: R,
    read: usize,
}

impl<R: io::Read> io::Read for Limited<R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let read = self.from.read(buffer)?;
        self.read += read;
        if self.read > MEBIBYTES << 20 {
            return Err(io::Error::other(format!("sent more than {MEBIBYTES} MiB")));
        }
        Ok(read)
    }
}

fn limited<R>(from: R) -> Limited<R> {
    Limited { from, read: 0 }
}

enum Transport<'a, 'b> {
    /// See [stdio](https://modelcontextprotocol.io/specification/2025-11-25/basic/transports#stdio).
    Process {
        stdin: ChildStdin,
        stdout: BufReader<Limited<ChildStdout>>,
    },
    /// See [Streamable HTTP](https://modelcontextprotocol.io/specification/2025-11-25/basic/transports#streamable-http).
    Http(&'b mut Http<'a>),
}

impl Transport<'_, '_> {
    fn call(
        &mut self,
        id: u64,
        method: &str,
        params: Value,
    ) -> Result<Box<RawValue>, Box<dyn Error>> {
        let message =
            json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}).to_string();
        match self {
            Transport::Process { stdin, stdout } => {
                send(stdin, method, message)?;
                answer(
                    id,
                    method,
                    || {
                        let mut line = Vec::new();
                        Ok((stdout.read_until(b'\n', &mut line)? > 0).then_some(line))
                    },
                    |message| send(stdin, method, message),
                )
            }
            Transport::Http(http) => {
                let response = limited(http.post(message)?);
                let kind = response
                    .from
                    .headers()
                    .get(CONTENT_TYPE)
                    .and_then(|value| value.to_str().ok())
                    .unwrap_or("no content type")
                    .to_owned();
                // See [media type](https://www.rfc-editor.org/rfc/rfc9110#section-8.3.1).
                match kind.to_ascii_lowercase().split(';').next().map(str::trim) {
                    Some("application/json") => {
                        let mut body = Some(io::read_to_string(response)?.into_bytes());
                        answer(id, method, || Ok(body.take()), |_| Ok(()))
                    }
                    Some("text/event-stream") => {
                        let mut events = Events {
                            stream: BufReader::new(response),
                            last: None,
                            stalled: 0,
                            // As long as the official SDKs wait when the server names no time.
                            retry: Duration::from_secs(1),
                        };
                        answer(
                            id,
                            method,
                            || event(&mut events, http),
                            |message| {
                                let _ = http.posting(message).timeout(GRACE).send();
                                Ok(())
                            },
                        )
                    }
                    _ => Err(format!("answered with {kind}, not with an MCP response").into()),
                }
            }
        }
    }

    fn initialized(&mut self, version: String) -> Result<(), Box<dyn Error>> {
        const INITIALIZED: &str = "notifications/initialized";
        let message = json!({"jsonrpc": "2.0", "method": INITIALIZED}).to_string();
        match self {
            Transport::Process { stdin, .. } => send(stdin, INITIALIZED, message),
            Transport::Http(http) => {
                http.version = Some(version);
                http.post(message).map(drop)
            }
        }
    }
}

/// Leaves behind the thread that lists: it may be blocked for good.
fn within_limit(
    source: &str,
    list: impl FnOnce(&str) -> Result<(Tools, String), Box<dyn Error>> + Send + 'static,
) -> Result<(Tools, String), String> {
    let source = source.to_owned();
    let (sender, listed) = mpsc::channel();
    thread::spawn(move || {
        sender.send(list(&source).map_err(|error| reason(error.as_ref(), &source)))
    });
    listed.recv_timeout(LIMIT).unwrap_or_else(|_| {
        drop(stop(&["TERM", "KILL"]));
        // A server that listed its tools in time may still have been ending.
        if let Ok(Ok(tools)) = listed.recv_timeout(GRACE) {
            return Ok(tools);
        }
        let minutes = LIMIT.as_secs() / 60;
        Err(format!("did not list its tools within {minutes} minutes"))
    })
}

fn list(transport: &mut Transport) -> Result<(Tools, String), Box<dyn Error>> {
    let client = json!({"name": "flong", "version": env!("CARGO_PKG_VERSION")});
    let initialize =
        json!({"protocolVersion": PROTOCOL_VERSION, "capabilities": {}, "clientInfo": client});
    let initialized: Initialized =
        parse("initialize", &transport.call(0, "initialize", initialize)?)?;
    transport.initialized(initialized.protocol_version)?;
    let (mut tools, mut params, mut size) = (Vec::new(), json!({}), 0);
    for id in 1..=PAGES {
        let result = transport.call(id, "tools/list", params)?;
        size += result.get().len();
        if size > MEBIBYTES << 20 {
            return Err(format!("listed more than {MEBIBYTES} MiB of tools").into());
        }
        let page: Page = parse("tools/list", &result)?;
        tools.extend(page.tools);
        let Some(cursor) = page.next_cursor else {
            return Ok((Tools { listed: tools }, initialized.server_info.name));
        };
        params = json!({"cursor": cursor});
    }
    Err(format!("listed {PAGES} pages of tools without reaching the last").into())
}

fn parse<T: DeserializeOwned>(method: &str, result: &RawValue) -> Result<T, Box<dyn Error>> {
    serde_json::from_str(result.get())
        .map_err(|error| format!("answered {method} with {error}").into())
}

fn closed(method: &str) -> Box<dyn Error> {
    format!("closed the connection during {method}").into()
}

fn answer(
    id: u64,
    method: &str,
    mut next: impl FnMut() -> io::Result<Option<Vec<u8>>>,
    mut reply: impl FnMut(String) -> Result<(), Box<dyn Error>>,
) -> Result<Box<RawValue>, Box<dyn Error>> {
    while let Some(text) = next()? {
        let Ok(message) = serde_json::from_slice::<Message>(&text) else {
            continue;
        };
        // See [ping](https://modelcontextprotocol.io/specification/2025-11-25/basic/utilities/ping#behavior-requirements).
        if let (Some("ping"), Some(ping)) = (message.method.as_deref(), &message.id) {
            reply(json!({"jsonrpc": "2.0", "id": ping, "result": {}}).to_string())?;
            continue;
        }
        match (message.id == Some(id.into()), message.result, message.error) {
            (true, _, Some(error)) => {
                return Err(format!("answered {method} with error {error}").into());
            }
            (true, Some(result), None) => return Ok(result),
            _ => {}
        }
    }
    Err(closed(method))
}

/// Ends at a CR, an LF or [a CR and an LF](https://html.spec.whatwg.org/multipage/server-sent-events.html#parsing-an-event-stream).
/// The next call skips the end: after a CR, to look for an LF is to wait for what the server sends next.
fn line(reader: &mut impl BufRead) -> io::Result<Option<Vec<u8>>> {
    for end in [b"\r", b"\n"] {
        if reader.fill_buf()?.starts_with(end) {
            reader.consume(1);
        }
    }
    let mut line = Vec::new();
    while let Some(&byte) = reader.fill_buf()?.first() {
        if matches!(byte, b'\r' | b'\n') {
            return Ok(Some(line));
        }
        line.push(byte);
        reader.consume(1);
    }
    Ok((!line.is_empty()).then_some(line))
}

/// An event stream, which can go on after the server closes the connection.
/// See [resumability](https://modelcontextprotocol.io/specification/2025-11-25/basic/transports#resumability-and-redelivery).
struct Events {
    stream: BufReader<Limited<Response>>,
    last: Option<HeaderValue>,
    retry: Duration,
    /// How many times in a row the stream was resumed and brought no event with an `id`.
    stalled: u8,
}

impl Events {
    fn resumed(&self, http: &Http) -> Option<Response> {
        let last = self.last.as_ref()?;
        thread::sleep(self.retry);
        let request = http.request(Method::GET).header("last-event-id", last);
        let response = request.header(ACCEPT, "text/event-stream").send();
        let response = response.and_then(Response::error_for_status).ok()?;
        let kind = response.headers().get(CONTENT_TYPE)?.as_bytes();
        let events = kind.to_ascii_lowercase().starts_with(b"text/event-stream");
        events.then_some(response)
    }
}

/// See [event stream interpretation](https://html.spec.whatwg.org/multipage/server-sent-events.html#event-stream-interpretation).
fn event(events: &mut Events, http: &Http) -> io::Result<Option<Vec<u8>>> {
    loop {
        let (mut data, mut id) = (Vec::new(), None);
        while let Some(line) = line(&mut events.stream)? {
            let field = line.trim_ascii_end();
            if field.is_empty() {
                if let Some(id) = id.take() {
                    (events.last, events.stalled) = (Some(id), 0);
                }
                if !data.is_empty() {
                    return Ok(Some(data));
                }
            } else if let Some(value) = field.strip_prefix(b"data:") {
                data.extend_from_slice(value);
                data.push(b'\n');
            } else if let Some(value) = field.strip_prefix(b"id:") {
                id = HeaderValue::from_bytes(value.trim_ascii_start()).ok();
            } else if let Some(Ok(wait)) = field.strip_prefix(b"retry:").map(serde_json::from_slice)
            {
                events.retry = Duration::from_millis(wait);
            }
        }
        // The official Go SDK also gives up after 5 resumptions that brought nothing new.
        events.stalled += 1;
        let Some(response) = (events.stalled <= 5)
            .then(|| events.resumed(http))
            .flatten()
        else {
            return Ok(None);
        };
        events.stream = BufReader::new(limited(response));
    }
}

fn send(stdin: &mut ChildStdin, method: &str, message: String) -> Result<(), Box<dyn Error>> {
    stdin
        .write_all(format!("{message}\n").as_bytes())
        .map_err(|_| closed(method))
}

fn within_grace(mut done: impl FnMut() -> bool) -> bool {
    let end = Instant::now() + GRACE;
    while Instant::now() < end {
        if done() {
            return true;
        }
        thread::sleep(Duration::from_millis(10));
    }
    false
}

/// The leader of a process group, and the stdio server that is running in it.
static SERVER: Mutex<Option<[Child; 2]>> = Mutex::new(None);

/// Sends each of `signals` to the server and everything it started, until all
/// have exited; `0` only waits. No server starts while the guard is held.
pub fn stop(signals: &[&str]) -> MutexGuard<'static, Option<[Child; 2]>> {
    let mut running = SERVER.lock().expect("the server is not poisoned");
    let Some([mut leader, mut server]) = running.take() else {
        return running;
    };
    // A signal that suspends the group suspends its leader, which would not see its stdin close.
    let _ = leader.kill();
    let _ = leader.wait();
    // The server leads its own group once it has called `setsid`.
    let (group, own) = (leader.id(), server.id());
    let kill = |signal: &str| {
        Command::new("sh")
            .args([
                "-c",
                &format!("kill -{signal} -{group}; kill -{signal} -{own} || kill -0 -{group}"),
            ])
            // Ctrl-C goes to every process in flong's own group.
            .process_group(0)
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|status| status.success())
    };
    for signal in signals {
        kill(signal);
        if within_grace(|| matches!(server.try_wait(), Ok(Some(_))) && !kill("0")) {
            break;
        }
    }
    running
}

fn list_command(command: &str) -> Result<(Tools, String), Box<dyn Error>> {
    let mut running = SERVER.lock().expect("the server is not poisoned");
    // `setsid` fails in a process that leads a group, so the server does not lead its own.
    // `cat` leads it instead, and ends with flong, which holds its stdin.
    let leader = Command::new("cat")
        .stdin(Stdio::piped())
        .process_group(0)
        .spawn()?;
    let mut child = Command::new("sh")
        .args(["-c", command])
        .process_group(leader.id().try_into()?)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(if shell::live() {
            Stdio::piped()
        } else {
            Stdio::inherit()
        })
        .spawn()?;
    let stderr = child.stderr.take();
    let forwarding = stderr.map(|stderr| shell::forward(stderr, false));
    let mut transport = Transport::Process {
        stdin: child.stdin.take().expect("stdin is piped"),
        stdout: BufReader::new(limited(child.stdout.take().expect("stdout is piped"))),
    };
    *running = Some([leader, child]);
    drop(running);
    let listed = list(&mut transport);
    drop(transport);
    drop(stop(&["0", "TERM", "KILL"]));
    if let Some(forwarding) = forwarding {
        within_grace(|| forwarding.is_finished());
    }
    listed
}

struct Http<'a> {
    client: Client,
    url: &'a str,
    token: Option<String>,
    session: Option<HeaderValue>,
    version: Option<String>,
}

impl Http<'_> {
    fn request(&self, method: Method) -> RequestBuilder {
        let mut request = self.client.request(method, self.url);
        if let Some(token) = &self.token {
            request = request.bearer_auth(token);
        }
        if let Some(session) = &self.session {
            request = request.header("mcp-session-id", session);
        }
        if let Some(version) = &self.version {
            request = request.header("mcp-protocol-version", version);
        }
        request
    }

    fn posting(&self, message: String) -> RequestBuilder {
        self.request(Method::POST)
            .header(ACCEPT, "application/json, text/event-stream")
            .header(CONTENT_TYPE, "application/json")
            .body(message)
    }

    fn post(&mut self, message: String) -> Result<Response, Box<dyn Error>> {
        let response = self.posting(message).send()?;
        let status = response.status();
        if !status.is_success() {
            return Err(format!("HTTP {status}").into());
        }
        if let Some(session) = response.headers().get("mcp-session-id") {
            self.session = Some(session.clone());
        }
        Ok(response)
    }
}

fn list_url(url: &str, token: Option<String>) -> Result<(Tools, String), Box<dyn Error>> {
    let client = Client::builder().timeout(None).build()?;
    let mut http = Http {
        client,
        url,
        token,
        session: None,
        version: None,
    };
    let listed = list(&mut Transport::Http(&mut http));
    if http.session.is_some() {
        let _ = http.request(Method::DELETE).timeout(GRACE).send();
    }
    listed
}

fn reason(mut error: &(dyn Error + 'static), source: &str) -> String {
    loop {
        if let Some(rustls::Error::InvalidMessage(
            InvalidMessage::InvalidContentType | InvalidMessage::UnknownProtocolVersion,
        )) = error.downcast_ref()
        {
            return match source.strip_prefix("https://") {
                Some(rest) => format!("did not speak TLS; if it speaks HTTP, use http://{rest}"),
                None => "did not speak TLS".into(),
            };
        }
        let wrapped = error
            .downcast_ref::<io::Error>()
            .and_then(io::Error::get_ref);
        error = match wrapped.map(|inner| inner as &(dyn Error + 'static)) {
            Some(inner) => inner,
            None => match error.source() {
                Some(source) => source,
                None => return error.to_string(),
            },
        };
    }
}
