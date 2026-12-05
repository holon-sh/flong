use std::fmt::{self, Display, Formatter};
use std::io::Write;

use serde::Deserialize;
use serde_json::json;

use crate::Failure;
use crate::server::Server;

#[derive(Deserialize)]
struct Finding {
    tool: String,
    spec: String,
    #[serde(flatten)]
    rule: Rule,
}

#[derive(Deserialize)]
#[serde(tag = "rule", rename_all = "kebab-case")]
enum Rule {
    ParameterDescription {
        parameter: String,
    },
    /// The hints of [ToolAnnotations](https://modelcontextprotocol.io/specification/2025-11-25/schema#toolannotations).
    BehaviorHints,
    /// See [outputSchema](https://modelcontextprotocol.io/specification/2025-11-25/schema#tool-outputschema).
    OutputSchema,
    DistinctDescription {
        earlier: String,
    },
}

impl Display for Finding {
    fn fmt(&self, formatter: &mut Formatter) -> fmt::Result {
        let Finding { tool, spec, rule } = self;
        write!(formatter, "{tool}: ")?;
        match rule {
            Rule::ParameterDescription { parameter } => {
                write!(formatter, "parameter {parameter} has no description")
            }
            Rule::BehaviorHints => write!(
                formatter,
                "declares no readOnlyHint, destructiveHint, idempotentHint or openWorldHint"
            ),
            Rule::OutputSchema => write!(formatter, "has no outputSchema"),
            Rule::DistinctDescription { earlier } => {
                write!(formatter, "has the same description as {earlier}")
            }
        }?;
        write!(formatter, "; see {spec}")
    }
}

pub fn check(servers: &[Server]) -> Result<(), Failure> {
    let mut stdout = std::io::stdout().lock();
    for server in servers {
        let request = json!({"check": server.tools()?});
        let refused = |refusal| Failure::refused(format!("{}: {refusal}", server.name));
        let answer = flong::run(request.to_string().into_bytes()).map_err(refused)?;
        let found: Vec<Finding> =
            serde_json::from_str(&answer).expect("check answers with findings");
        for finding in found {
            writeln!(stdout, "{}: {finding}", server.name)
                .map_err(|error| format!("writing the findings: {error}"))?;
        }
    }
    Ok(())
}
