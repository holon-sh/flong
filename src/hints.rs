/// The hints of [ToolAnnotations](https://modelcontextprotocol.io/specification/2025-11-25/schema#toolannotations), in the spec's order, each with the value the spec gives it when a tool leaves it out.
const HINTS: [(&str, bool); 4] = [
    ("readOnlyHint", false),
    ("destructiveHint", true),
    ("idempotentHint", false),
    ("openWorldHint", true),
];

/// The hints a tool gives, each in the place of its name in `HINTS`.
#[derive(Clone, Copy, Default)]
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

    /// What the hints say the tool does, with the spec's default for each one
    /// it leaves out. Destructive and idempotent mean nothing of a read-only
    /// tool.
    pub fn behavior(self) -> String {
        let [read_only, destructive, idempotent, open_world] =
            std::array::from_fn(|at| self.0[at].unwrap_or(HINTS[at].1));
        let effect = match (read_only, destructive) {
            (true, _) => "read-only",
            (false, true) => "destructive",
            (false, false) => "additive",
        };
        let idempotent = (!read_only && idempotent).then_some("idempotent");
        let world = if open_world {
            "open-world"
        } else {
            "closed-world"
        };
        let words: Vec<&str> = [Some(effect), idempotent, Some(world)]
            .into_iter()
            .flatten()
            .collect();
        words.join(", ")
    }
}
