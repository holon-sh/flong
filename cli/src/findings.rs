use std::collections::BTreeMap;
use std::fmt::Display;
use std::io::Write;

use crate::server::Server;
use crate::{Failure, shell};

/// The findings of a server's tools, each a rule, tool, message and spec.
pub fn found(name: &str, tools: impl Display) -> Result<Vec<BTreeMap<String, String>>, Failure> {
    let request = format!(r#"{{"check":{tools}}}"#);
    let refused = |refusal| Failure::refused(format!("{name}: {refusal}"));
    let answer = flong::run(request.into_bytes()).map_err(refused)?;
    Ok(serde_json::from_str(&answer).expect("check answers with findings"))
}

pub fn check(servers: &[Server]) -> Result<String, Failure> {
    let mut count = 0;
    for server in servers {
        let tools = server.tools()?;
        let found = found(server.name, &tools)?;
        for finding in &found {
            let (message, spec) = (&finding["message"], &finding["spec"]);
            let mut stdout = std::io::stdout().lock();
            stdout
                .write_all(shell::finding(server.name, message, spec).as_bytes())
                .and_then(|()| stdout.flush())
                .map_err(|error| format!("writing the findings: {error}"))?;
        }
        let findings = shell::count(found.len(), "finding");
        shell::status(
            "Checked",
            format_args!("{}: {}, {findings}", server.name, tools.count()),
        );
        count += found.len();
    }
    Ok(format!("Found {}", shell::count(count, "finding")))
}
