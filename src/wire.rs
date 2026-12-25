use crate::hints::Hints;
use crate::json::{Malformed, Reader, Value};
use crate::tools::{Listed, Refusal};

type Read<T> = Result<T, Malformed>;

pub struct Generate {
    pub target: String,
    pub name: String,
    pub tools: Vec<Listed>,
    /// Method names the caller's own client class uses. A tool whose Python or Go method would have one of them has
    /// no method.
    pub reserved: Vec<String>,
    /// Whether a tool whose output is a single string field also resolves to its structured content.
    pub structured: bool,
}

pub enum Request {
    Check(Vec<Listed>),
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
            "check" => Request::Check(list(reader, tool)?),
            "generate" => Request::Generate(generate(reader)?),
            _ => return Err(reader.malformed()),
        });
        Ok(())
    })?;
    reader.end()?;
    Ok(request.ok_or(reader.malformed())?)
}

fn list<'a, T>(reader: &mut Reader<'a>, item: fn(&mut Reader<'a>) -> Read<T>) -> Read<Vec<T>> {
    let mut items = Vec::new();
    reader.array(|reader| {
        items.push(item(reader)?);
        Ok(())
    })?;
    Ok(items)
}

/// Reads a [Tool](https://modelcontextprotocol.io/specification/2025-11-25/schema#tool) as `tools/list` returns it.
fn tool(reader: &mut Reader) -> Read<Listed> {
    let (mut name, mut tool) = Listed::default();
    reader.object(|reader, key| {
        match key.as_str() {
            "name" => name = reader.string()?,
            "description" => {
                if let Value::String(text) = &mut reader.value()? {
                    tool.description = Some(std::mem::take(text));
                }
            }
            "inputSchema" => tool.input = reader.value()?,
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
    Ok((name, tool))
}

fn generate(reader: &mut Reader) -> Read<Generate> {
    let (mut target, mut name, mut listed, mut file_module) = (None, None, None, None);
    let (mut reserved, mut structured) = (Vec::new(), false);
    reader.object(|reader, key| {
        match key.as_str() {
            "target" => target = Some(reader.string()?),
            "name" => name = Some(reader.string()?),
            "tools" => listed = Some(list(reader, tool)?),
            "fileModule" => file_module = Some(reader.string()?),
            "reserved" => reserved = list(reader, Reader::string)?,
            "structured" => {
                structured = match reader.value()? {
                    Value::Bool(structured) => structured,
                    _ => return Err(reader.malformed()),
                }
            }
            _ => return Err(reader.malformed()),
        }
        Ok(())
    })?;
    match (target, name, listed) {
        (Some(target), Some(name), Some(mut tools)) => {
            for (_, tool) in &mut tools {
                tool.file_module = file_module.clone();
            }
            Ok(Generate {
                target,
                name,
                tools,
                reserved,
                structured,
            })
        }
        _ => Err(reader.malformed()),
    }
}
