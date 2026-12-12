use std::collections::BTreeMap;
use std::io::Write;

use crate::server::{Listed, Server};
use crate::{Failure, shell};

pub fn check(servers: &[Server]) -> Result<String, Failure> {
    let mut count = 0;
    for server in servers {
        let Listed { name, tools } = server.list()?;
        let request = format!(r#"{{"check":{tools}}}"#);
        let refused = |refusal| Failure::refused(format!("{}: {refusal}", name));
        let answer = flong::run(request.into_bytes()).map_err(refused)?;
        let found: Vec<BTreeMap<String, String>> =
            serde_json::from_str(&answer).expect("check answers with findings");
        for finding in &found {
            let (message, spec) = (&finding["message"], &finding["spec"]);
            let mut stdout = std::io::stdout().lock();
            stdout
                .write_all(shell::finding(&name, message, spec).as_bytes())
                .and_then(|()| stdout.flush())
                .map_err(|error| format!("writing the findings: {error}"))?;
        }
        let findings = shell::count(found.len(), "finding");
        shell::status(
            "Checked",
            format_args!("{}: {}, {findings}", name, tools.count()),
        );
        count += found.len();
    }
    Ok(format!("Found {}", shell::count(count, "finding")))
}
