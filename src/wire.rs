use crate::json::{Malformed, Reader, Value};
use crate::tools::Refusal;

type Read<T> = Result<T, Malformed>;

#[derive(Default)]
pub struct Tool {
    pub name: String,
    pub input: Option<Value>,
    pub output: Option<Value>,
}

pub struct Generate {
    pub target: String,
    pub name: String,
    pub tools: Vec<Tool>,
}

pub enum Request {
    CheckTools(Vec<Tool>),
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
            "check_tools" => Request::CheckTools(tools(reader)?),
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

fn tool(reader: &mut Reader) -> Read<Tool> {
    let mut tool = Tool::default();
    reader.object(|reader, key| {
        match key.as_str() {
            "name" => tool.name = reader.string()?,
            "inputSchema" => tool.input = Some(reader.value()?),
            "outputSchema" => tool.output = Some(reader.value()?),
            _ => drop(reader.value()?),
        }
        Ok(())
    })?;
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
