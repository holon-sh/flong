use std::env;
use std::error::Error;

use rmcp::service::{ClientInitializeError, RunningService};
use rmcp::transport::streamable_http_client::{
    StreamableHttpClientTransportConfig, StreamableHttpError,
};
use rmcp::transport::{StreamableHttpClientTransport, TokioChildProcess};
use rmcp::{RoleClient, ServiceExt};
use rustls::{CertificateError, InvalidMessage};
use serde_json::Value;

pub struct Server<'a> {
    pub name: &'a str,
    source: &'a str,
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
            Some((name, source)) if named(name) && !source.is_empty() => {
                Ok(Server { name, source })
            }
            _ => Err(format!(
                "-s {word}: write NAME=URL or NAME=COMMAND, with NAME in lower-case letters, digits and hyphens"
            )),
        }
    }

    pub fn directory(&self) -> String {
        self.name.replace('-', "_")
    }

    pub fn tools(&self) -> Result<Value, String> {
        let source = self.source;
        if !source.starts_with("http://") && !source.starts_with("https://") {
            return list_command(source).map_err(|cause| format!("{source}: {}", cause.message()));
        }
        let variable = format!("{}_MCP_TOKEN", self.directory().to_uppercase());
        let token = env::var(&variable).ok();
        let had_token = token.is_some();
        list_url(source, token).map_err(|cause| {
            let reason = cause.message();
            let hint = match cause {
                Cause::Unauthorized(_) if had_token => format!("; the token came from {variable}"),
                Cause::Unauthorized(_) => format!("; if it needs a token, set {variable}"),
                Cause::NotTls => source
                    .strip_prefix("https://")
                    .map(|rest| format!("; if it speaks HTTP, use http://{rest}"))
                    .unwrap_or_default(),
                Cause::Other(_) => String::new(),
            };
            format!("{source}: {reason}{hint}")
        })
    }
}

fn list_url(url: &str, token: Option<String>) -> Result<Value, Cause> {
    let mut config = StreamableHttpClientTransportConfig::with_uri(url);
    config.auth_header = token;
    list(async {
        let transport = StreamableHttpClientTransport::from_config(config);
        Ok(().serve(transport).await?)
    })
}

fn list_command(command: &str) -> Result<Value, Cause> {
    let mut shell = tokio::process::Command::new("sh");
    shell.args(["-c", command]);
    list(async {
        let transport = TokioChildProcess::new(shell)?;
        Ok(().serve(transport).await?)
    })
}

fn list(
    connection: impl Future<Output = Result<RunningService<RoleClient, ()>, Box<dyn Error>>>,
) -> Result<Value, Cause> {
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
        .map_err(|error: Box<dyn Error>| cause(error.as_ref()))
}

enum Cause {
    Unauthorized(String),
    NotTls,
    Other(String),
}

impl Cause {
    fn message(&self) -> &str {
        match self {
            Cause::Unauthorized(reason) | Cause::Other(reason) => reason,
            Cause::NotTls => "did not speak TLS",
        }
    }
}

fn next<'a>(error: &'a (dyn Error + 'static)) -> Option<&'a (dyn Error + 'static)> {
    if let Some(io) = error.downcast_ref::<std::io::Error>()
        && let Some(inner) = io.get_ref()
    {
        return Some(inner);
    }
    if let Some(ClientInitializeError::TransportError { error, .. }) = error.downcast_ref() {
        return Some(error);
    }
    if let Some(StreamableHttpError::<reqwest::Error>::Client(client)) = error.downcast_ref() {
        return Some(client);
    }
    error.source()
}

fn cause(mut error: &(dyn Error + 'static)) -> Cause {
    loop {
        if let Some(ClientInitializeError::ConnectionClosed(_)) = error.downcast_ref() {
            return Cause::Other("closed the connection before answering initialize".into());
        }
        if let Some(http) = error.downcast_ref::<StreamableHttpError<reqwest::Error>>() {
            match http {
                StreamableHttpError::AuthRequired(_) => {
                    return Cause::Unauthorized("HTTP 401 Unauthorized".into());
                }
                StreamableHttpError::InsufficientScope(_) => {
                    return Cause::Unauthorized("HTTP 403 Forbidden".into());
                }
                StreamableHttpError::UnexpectedServerResponse(response) => {
                    let message = response.trim_end_matches([':', ' ']).to_owned();
                    return if message.starts_with("HTTP 401") || message.starts_with("HTTP 403") {
                        Cause::Unauthorized(message)
                    } else {
                        Cause::Other(message)
                    };
                }
                StreamableHttpError::UnexpectedContentType(kind) => {
                    let kind = kind.as_deref().unwrap_or("no content type");
                    return Cause::Other(format!("answered with {kind}, not with an MCP response"));
                }
                _ => {}
            }
        }
        if let Some(tls) = error.downcast_ref::<rustls::Error>() {
            return match tls {
                rustls::Error::InvalidMessage(
                    InvalidMessage::InvalidContentType | InvalidMessage::UnknownProtocolVersion,
                ) => Cause::NotTls,
                rustls::Error::InvalidCertificate(CertificateError::Other(other)) => {
                    Cause::Other(format!("TLS certificate error: {other}"))
                }
                rustls::Error::InvalidCertificate(other) => {
                    Cause::Other(format!("TLS certificate error: {other}"))
                }
                other => Cause::Other(format!("TLS error: {other}")),
            };
        }
        match next(error) {
            Some(inner) => error = inner,
            None => return Cause::Other(error.to_string()),
        }
    }
}
