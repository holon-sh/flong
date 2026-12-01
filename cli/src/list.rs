use std::collections::HashMap;
use std::error::Error;

use http::{HeaderName, HeaderValue, Uri};
use rmcp::service::{ClientInitializeError, RunningService};
use rmcp::transport::streamable_http_client::{
    StreamableHttpClientTransportConfig, StreamableHttpError,
};
use rmcp::transport::{StreamableHttpClientTransport, TokioChildProcess};
use rmcp::{RoleClient, ServiceExt};

pub fn from_url(url: &str, headers: Vec<(&str, &str)>) -> Result<String, String> {
    let uri = Uri::try_from(url);
    if !matches!(
        uri.as_ref().map(Uri::scheme_str),
        Ok(Some("http" | "https"))
    ) {
        return Err(format!("{url}: not an http:// or https:// URL"));
    }
    let mut sent = HashMap::new();
    for (name, value) in headers {
        let header =
            HeaderName::try_from(name).map_err(|error| format!("header {name}: {error}"))?;
        let value = HeaderValue::try_from(value.trim_start())
            .map_err(|error| format!("header {name}: {error}"))?;
        sent.insert(header, value);
    }
    rustls_graviola::default_provider()
        .install_default()
        .expect("flong installs one TLS provider");
    let config = StreamableHttpClientTransportConfig::with_uri(url).custom_headers(sent);
    run(url, async {
        let transport = StreamableHttpClientTransport::from_config(config);
        Ok(().serve(transport).await?)
    })
}

pub fn from_command(program: &str, arguments: &[&str]) -> Result<String, String> {
    let mut command = tokio::process::Command::new(program);
    command.args(arguments);
    run(program, async {
        let transport = TokioChildProcess::new(command)?;
        Ok(().serve(transport).await?)
    })
}

fn run(
    server: &str,
    connection: impl Future<Output = Result<RunningService<RoleClient, ()>, Box<dyn Error>>>,
) -> Result<String, String> {
    let listed = async {
        let client = connection.await?;
        let tools = client.list_all_tools().await?;
        client.cancel().await?;
        Ok(serde_json::to_string(&tools)?)
    };
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(Box::from)
        .and_then(|runtime| runtime.block_on(listed))
        .map_err(|error: Box<dyn Error>| format!("{server}: {}", reason(error.as_ref())))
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
