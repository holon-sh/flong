use crate::json::Value;

/// How a client calls a tool, from its [execution.taskSupport](https://modelcontextprotocol.io/specification/2025-11-25/schema#toolexecution). Under [tool-level negotiation](https://modelcontextprotocol.io/specification/2025-11-25/basic/utilities/tasks#tool-level-negotiation) a client MUST call a "required" tool as a task and MAY call an "optional" one plainly, so only "required" changes the call.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Execution {
    #[default]
    Plain,
    Task,
}

impl Execution {
    /// The execution a listed tool gives, the spec's default when it gives
    /// none. A value the spec does not define is an error: reading it as the
    /// default would guess whether a plain call is allowed.
    pub fn listed(execution: Option<&Value>) -> Result<Execution, &'static str> {
        let task_support = match execution {
            None => None,
            Some(Value::Object(execution)) => execution.get("taskSupport"),
            Some(_) => return Err("execution must be an object"),
        };
        match task_support {
            None => Ok(Execution::Plain),
            Some(Value::String(value)) if value == "forbidden" || value == "optional" => {
                Ok(Execution::Plain)
            }
            Some(Value::String(value)) if value == "required" => Ok(Execution::Task),
            Some(_) => Err("execution.taskSupport must be forbidden, optional or required"),
        }
    }
}

/// What a target's client does with a tool that must run as a task, which
/// follows from what the target's official SDK can do.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TaskCalls {
    /// The SDK makes task calls (TypeScript, through
    /// `experimental.tasks.callToolStream`), so the tool's method makes one.
    Made,
    /// The SDK cannot (Python, Go), so the tool gets no method. Its types stay.
    Withheld,
}

/// Why a tool is called as a task, in every target's words.
pub const REQUIRED: &str =
    "the server requires it to run as an MCP task (execution.taskSupport \"required\")";

/// The TSDoc tag on a tool that must run as a task.
pub const TAG: &str = "@taskSupport required";

/// What a TypeScript index says once of the tag.
pub const LEGEND: &str = "A tool tagged @taskSupport required runs as an MCP task: its method calls it through caller.experimental.tasks.callToolStream and resolves when the task completes. It throws ToolError, sending nothing, if the caller has no such method or the server declares no tasks.requests.tools.call.";

/// What a client without a method for a tool says in its place.
pub fn withheld(tool: &str, types: &[&str]) -> Vec<String> {
    let types = match types {
        [] => String::new(),
        [only] => format!(" {only} types it."),
        [input, output] => format!(" {input} and {output} type it."),
        _ => unreachable!("a tool has an input and at most one output"),
    };
    vec![format!(
        "{tool} has no method: {REQUIRED}, and this client cannot make task calls.{types}"
    )]
}

/// The end of a client's no-such-tool message when it has no method for some
/// tools.
pub fn left_out(tools: &[&str]) -> String {
    let task = match tools {
        [] => return String::new(),
        [_] => "an MCP task",
        _ => "MCP tasks",
    };
    format!(
        "; this client cannot call {}, which the server requires to run as {task} (execution.taskSupport \"required\")",
        tools.join(", ")
    )
}
