use std::collections::BTreeMap;
use std::io::Write;

use crate::Failure;
use crate::server::Server;

pub fn check(servers: &[Server]) -> Result<(), Failure> {
    let mut stdout = std::io::stdout().lock();
    for server in servers {
        let request = format!(r#"{{"check":{}}}"#, server.tools()?);
        let refused = |refusal| Failure::refused(format!("{}: {refusal}", server.name));
        let answer = flong::run(request.into_bytes()).map_err(refused)?;
        let found: Vec<BTreeMap<String, String>> =
            serde_json::from_str(&answer).expect("check answers with findings");
        for finding in found {
            let (message, spec) = (&finding["message"], &finding["spec"]);
            writeln!(stdout, "{}: {message}; see {spec}", server.name)
                .map_err(|error| format!("writing the findings: {error}"))?;
        }
    }
    Ok(())
}
