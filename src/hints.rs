use crate::tools::Tools;

/// The hints of [ToolAnnotations](https://modelcontextprotocol.io/specification/2025-11-25/schema#toolannotations), in the spec's order.
const HINTS: [&str; 4] = [
    "readOnlyHint",
    "destructiveHint",
    "idempotentHint",
    "openWorldHint",
];

/// The hints a tool gives, each in the place of its name in `HINTS`.
#[derive(Clone, Copy, Default)]
pub struct Hints([Option<bool>; 4]);

impl Hints {
    /// Gives the hint `name`, if it is one.
    pub fn give(&mut self, name: &str, value: bool) {
        if let Some(at) = HINTS.iter().position(|hint| *hint == name) {
            self.0[at] = Some(value);
        }
    }

    /// The names of the hints the tool declares true. A hint it leaves out is
    /// not named: the spec's defaults would tag every tool of a server that
    /// declares none as destructive and open-world, read-only tools included.
    /// Destructive and idempotent mean nothing of a read-only tool, so they
    /// never hold for one.
    pub fn held(self) -> Vec<&'static str> {
        let [read_only, destructive, idempotent, open_world] =
            self.0.map(|hint| hint == Some(true));
        let held = [
            read_only,
            destructive && !read_only,
            idempotent && !read_only,
            open_world,
        ];
        HINTS
            .into_iter()
            .zip(held)
            .filter_map(|(name, holds)| holds.then_some(name))
            .collect()
    }

    /// Findings for missing or contradictory
    /// [ToolAnnotations](https://modelcontextprotocol.io/specification/2025-11-25/schema#toolannotations).
    pub fn findings(self) -> Vec<String> {
        let [read_only, destructive, idempotent, open_world] = HINTS;
        match self.0 {
            [None, None, None, None] => {
                vec![format!(
                    "declares no {read_only}, {destructive}, {idempotent} or {open_world}"
                )]
            }
            [Some(true), dest, idem, _] => [
                (dest == Some(true))
                    .then(|| format!("declares {read_only} true and {destructive} true")),
                (idem == Some(false))
                    .then(|| format!("declares {read_only} true and {idempotent} false")),
            ]
            .into_iter()
            .flatten()
            .collect(),
            _ => Vec::new(),
        }
    }
}

/// What a client says once of the hints it names on each tool: `lead`, then
/// the hints, each written after `mark`. A client that names no hint on any
/// tool says nothing.
pub fn legend(tools: &Tools, lead: &str, mark: &str) -> Option<String> {
    let [read_only, destructive, idempotent, open_world] =
        HINTS.map(|name| format!("{mark}{name}"));
    let named = tools.values().any(|tool| !tool.hints.held().is_empty());
    named.then(|| format!(
        "{lead} which of the MCP behavior hints {read_only}, {destructive}, {idempotent} and {open_world} the server declares; a hint it leaves out is not named. Servers give them as hints, not guarantees."
    ))
}
