use std::collections::BTreeMap;

use crate::json::{Value, encode, quoted};
use crate::wire;

pub struct Refusal(pub String);

macro_rules! refuse {
    ($($argument:tt)*) => {
        return Err(crate::tools::Refusal(format!($($argument)*)))
    };
}
pub(crate) use refuse;

pub struct Tool {
    pub input: Value,
    pub output: Option<Value>,
}

pub type Tools = BTreeMap<String, Tool>;

fn valid_mcp_name(name: &str) -> bool {
    !name.is_empty() && name.len() <= 1024 && !name.contains(['\0', '\r', '\n'])
}

fn decode_tool(listed: wire::Tool) -> Result<(String, Tool), Refusal> {
    let name = listed.name;
    if !valid_mcp_name(&name) {
        refuse!("tool name {} is not a valid MCP name", quoted(&name));
    }
    let Some(input @ Value::Object(_)) = listed.input else {
        refuse!("{name}: inputSchema must be an object");
    };
    let (None | Some(Value::Object(_))) = listed.output else {
        refuse!("{name}: outputSchema must be an object");
    };
    let typed = matches!(&input, Value::Object(input)
        if matches!(input.get("type"), Some(Value::String(name)) if name == "object"));
    if !typed {
        refuse!("{name}: inputSchema must have type object");
    }
    let output = listed.output;
    Ok((name, Tool { input, output }))
}

pub fn check_tools(listed: Vec<wire::Tool>) -> Result<(), Refusal> {
    for tool in listed {
        decode_tool(tool)?;
    }
    Ok(())
}

pub fn decode_tools(listed: Vec<wire::Tool>) -> Result<Tools, Refusal> {
    let mut tools = Tools::new();
    for tool in listed {
        let (name, tool) = decode_tool(tool)?;
        if tools.contains_key(&name) {
            refuse!("tool {name} is listed twice");
        }
        tools.insert(name, tool);
    }
    Ok(tools)
}

pub fn encode_tools(tools: &Tools) -> String {
    let tools: Vec<String> = tools
        .iter()
        .map(|(name, Tool { input, output })| {
            let output = output.iter().map(encode);
            let output = output.map(|output| format!(",\"outputSchema\":{output}"));
            format!(
                "{{\"inputSchema\":{},\"name\":{}{}}}",
                encode(input),
                quoted(name),
                output.collect::<String>()
            )
        })
        .collect();
    format!("[{}]", tools.join(","))
}
