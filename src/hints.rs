/// The hints of [ToolAnnotations](https://modelcontextprotocol.io/specification/2025-11-25/schema#toolannotations), in the spec's order, each with the value the spec gives it when a tool leaves it out.
const HINTS: [(&str, bool); 4] = [
    ("readOnlyHint", false),
    ("destructiveHint", true),
    ("idempotentHint", false),
    ("openWorldHint", true),
];

/// The hints a tool gives, each in the place of its name in `HINTS`.
#[derive(Clone, Copy, Default, PartialEq)]
pub struct Hints([Option<bool>; 4]);

pub fn names() -> [&'static str; 4] {
    HINTS.map(|(name, _)| name)
}

impl Hints {
    /// Gives the hint `name`, if it is one; `None` takes it back.
    pub fn give(&mut self, name: &str, value: Option<bool>) {
        if let Some(at) = HINTS.iter().position(|(hint, _)| *hint == name) {
            self.0[at] = value;
        }
    }

    pub fn any(self) -> bool {
        self.0.iter().any(Option::is_some)
    }

    /// The names of the hints that hold, once the spec's default fills in each
    /// one the tool leaves out. Destructive and idempotent mean nothing of a
    /// read-only tool, so they never hold for one.
    pub fn held(self) -> Vec<&'static str> {
        let [read_only, destructive, idempotent, open_world] =
            std::array::from_fn(|at| self.0[at].unwrap_or(HINTS[at].1));
        let held = [
            read_only,
            destructive && !read_only,
            idempotent && !read_only,
            open_world,
        ];
        let names = names().into_iter().zip(held);
        names
            .filter_map(|(name, holds)| holds.then_some(name))
            .collect()
    }
}

/// What a client says once of the hints it names on each tool, written after
/// `mark`.
pub fn legend(mark: &str) -> String {
    let [read_only, destructive, idempotent, open_world] =
        names().map(|name| format!("{mark}{name}"));
    format!(
        "which of the MCP behavior hints {read_only}, {destructive}, {idempotent} and {open_world} hold, taking the spec's default for any the server leaves out. Servers give them as hints, not guarantees."
    )
}
