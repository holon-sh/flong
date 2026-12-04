use std::borrow::Cow;
use std::env;
use std::error::Error;

use rmcp::service::{ClientInitializeError, RunningService};
use rmcp::transport::streamable_http_client::{
    StreamableHttpClientTransportConfig, StreamableHttpError,
};
use rmcp::transport::{StreamableHttpClientTransport, TokioChildProcess};
use rmcp::{RoleClient, ServiceExt};
use serde_json::Value;

pub struct Server<'a> {
    pub name: &'a str,
    source: Source<'a>,
}

enum Source<'a> {
    Url(Cow<'a, str>),
    Command(&'a str),
}

impl<'a> Source<'a> {
    fn parse(source: &'a str) -> Source<'a> {
        if source.starts_with("http://") || source.starts_with("https://") {
            Source::Url(Cow::Borrowed(source))
        } else if has_port(source) {
            Source::Url(Cow::Owned(format!("http://{source}")))
        } else {
            Source::Command(source)
        }
    }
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

fn named(name: &str) -> bool {
    name.starts_with(|first: char| first.is_ascii_lowercase())
        && !name.ends_with('-')
        && name
            .bytes()
            .all(|byte| matches!(byte, b'a'..=b'z' | b'0'..=b'9' | b'-'))
}

impl<'a> Server<'a> {
    pub fn parse(word: &'a str) -> Result<Server<'a>, String> {
        match word.split_once('=') {
            Some((name, source)) if named(name) && !source.is_empty() => Ok(Server {
                name,
                source: Source::parse(source),
            }),
            _ => Err(format!(
                "-s {word}: write NAME=URL or NAME=COMMAND, with NAME in lower-case letters, digits and hyphens"
            )),
        }
    }

    pub fn directory(&self) -> String {
        self.name.replace('-', "_")
    }

    pub fn tools(&self) -> Result<Value, String> {
        let url = match &self.source {
            Source::Command(command) => {
                return list_command(command).map_err(|reason| format!("{command}: {reason}"));
            }
            Source::Url(url) => url.as_ref(),
        };
        let variable = format!("{}_MCP_TOKEN", self.directory().to_uppercase());
        let token = env::var(&variable).ok();
        let hint = match token {
            Some(_) => format!("; the token came from {variable}"),
            None => format!("; if it needs a token, set {variable}"),
        };
        list_url(url, token).map_err(|reason| {
            let unauthorized = reason.starts_with("HTTP 401") || reason.starts_with("HTTP 403");
            let hint = if unauthorized { hint.as_str() } else { "" };
            format!("{url}: {reason}{hint}")
        })
    }
}

fn list_url(url: &str, token: Option<String>) -> Result<Value, String> {
    let mut config = StreamableHttpClientTransportConfig::with_uri(url);
    config.auth_header = token;
    list(async {
        let transport = StreamableHttpClientTransport::from_config(config);
        Ok(().serve(transport).await?)
    })
}

fn list_command(command: &str) -> Result<Value, String> {
    let mut shell = tokio::process::Command::new("sh");
    shell.args(["-c", command]);
    list(async {
        let transport = TokioChildProcess::new(shell)?;
        Ok(().serve(transport).await?)
    })
}

fn list(
    connection: impl Future<Output = Result<RunningService<RoleClient, ()>, Box<dyn Error>>>,
) -> Result<Value, String> {
    let listed = async {
        let client = connection.await?;
        let tools = client.list_all_tools().await?;
        client.cancel().await?;
        Ok(serde_json::to_value(tools)?)
    };
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(Box::from)
        .and_then(|runtime| runtime.block_on(listed))
        .map_err(|error: Box<dyn Error>| reason(error.as_ref()))
}

fn reason(error: &(dyn Error + 'static)) -> String {
    let mut cause = error;
    loop {
        cause = match (cause.downcast_ref(), cause.downcast_ref()) {
            (Some(ClientInitializeError::TransportError { error, .. }), _) => error,
            (Some(ClientInitializeError::ConnectionClosed(_)), _) => {
                return "closed the connection before answering initialize".into();
            }
            (_, Some(StreamableHttpError::<reqwest::Error>::Client(client))) => client,
            (_, Some(StreamableHttpError::AuthRequired(_))) => {
                return "HTTP 401 Unauthorized".into();
            }
            (_, Some(StreamableHttpError::InsufficientScope(_))) => {
                return "HTTP 403 Forbidden".into();
            }
            (_, Some(StreamableHttpError::UnexpectedServerResponse(response))) => {
                return response.trim_end_matches([':', ' ']).into();
            }
            (_, Some(StreamableHttpError::UnexpectedContentType(kind))) => {
                let kind = kind.as_deref().unwrap_or("no content type");
                return format!("answered with {kind}, not with an MCP response");
            }
            _ => match cause.source() {
                Some(source) => source,
                None => return cause.to_string(),
            },
        };
    }
}
