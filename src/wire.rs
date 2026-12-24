use crate::hints::Hints;
use crate::json::{Malformed, Reader, Value};
use crate::tools::Refusal;

type Read<T> = Result<T, Malformed>;

#[derive(Default)]
pub struct Tool {
    pub name: String,
    pub description: Option<String>,
    pub input: Option<Value>,
    pub output: Option<Value>,
    pub embeds: bool,
    pub hints: Hints,
    /// Whether the server requires a client to call the tool as an MCP task.
    pub task: bool,
}

pub struct Generate {
    pub target: String,
    pub name: String,
    pub tools: Vec<Tool>,
}

pub enum Request {
    Check(Vec<Tool>),
    Generate(Generate),
}

impl From<Malformed> for Refusal {
    fn from(Malformed(at): Malformed) -> Self {
        Refusal(format!("malformed request at byte {at}"))
    }
}

pub fn request(bytes: &[u8]) -> Result<Request, Refusal> {
    let mut reader = Reader::new(bytes);
    let mut request = None;
    reader.object(|reader, function| {
        if request.is_some() {
            return Err(reader.malformed());
        }
        request = Some(match function.as_str() {
            "check" => Request::Check(tools(reader)?),
            "generate" => Request::Generate(generate(reader)?),
            _ => return Err(reader.malformed()),
        });
        Ok(())
    })?;
    reader.end()?;
    Ok(request.ok_or(reader.malformed())?)
}

fn tools(reader: &mut Reader) -> Read<Vec<Tool>> {
    let mut tools = Vec::new();
    reader.array(|reader| {
        tools.push(tool(reader)?);
        Ok(())
    })?;
    Ok(tools)
}

/// Reads a [Tool](https://modelcontextprotocol.io/specification/2025-11-25/schema#tool) as `tools/list` returns it.
fn tool(reader: &mut Reader) -> Read<Tool> {
    let mut tool = Tool::default();
    reader.object(|reader, key| {
        match key.as_str() {
            "name" => tool.name = reader.string()?,
            "description" => {
                if let Value::String(text) = &mut reader.value()? {
                    tool.description = Some(std::mem::take(text));
                }
            }
            "inputSchema" => tool.input = Some(reader.value()?),
            "outputSchema" => tool.output = Some(reader.value()?),
            // Reads the hints of [ToolAnnotations](https://modelcontextprotocol.io/specification/2025-11-25/schema#toolannotations), each a boolean. A hint of another type is not given.
            "annotations" => {
                tool.hints = Hints::default();
                if let Value::Object(object) = &reader.value()? {
                    for (key, value) in object {
                        if let Value::Bool(value) = value {
                            tool.hints.give(key, *value);
                        }
                    }
                }
            }
            // Under [tool-level negotiation](https://modelcontextprotocol.io/specification/2025-11-25/basic/utilities/tasks#tool-level-negotiation) a client must call a "required" tool as a task, and may call the others plainly. Any other value asks nothing of a client.
            "execution" => {
                let execution = reader.value()?;
                let support = match &execution {
                    Value::Object(execution) => execution.get("taskSupport"),
                    _ => None,
                };
                tool.task =
                    matches!(support, Some(Value::String(support)) if support == "required");
            }
            _ => {
                reader.value()?;
            }
        }
        Ok(())
    })?;
    tool.embeds = std::mem::take(&mut reader.embeds);
    Ok(tool)
}

fn generate(reader: &mut Reader) -> Read<Generate> {
    let (mut target, mut name, mut listed) = (None, None, None);
    reader.object(|reader, key| {
        match key.as_str() {
            "target" => target = Some(reader.string()?),
            "name" => name = Some(reader.string()?),
            "tools" => listed = Some(tools(reader)?),
            _ => return Err(reader.malformed()),
        }
        Ok(())
    })?;
    match (target, name, listed) {
        (Some(target), Some(name), Some(tools)) => Ok(Generate {
            target,
            name,
            tools,
        }),
        _ => Err(reader.malformed()),
    }
}
