#![forbid(unsafe_code)]

mod compare;
mod contract;
mod generate;
mod golang;
mod json;
mod names;
mod printable;
mod python;
mod quote;
mod schema;
mod sha256;
mod share;
mod typescript;
mod wire;

use std::io::{Read, Write};
use std::process::ExitCode;

use contract::Refusal;
use json::{Malformed, write_items, write_members, write_string};
use wire::Request;

fn answer(request: Request) -> Result<String, Refusal> {
    let mut out = String::new();
    match request {
        Request::ParseMetadata(document) => drop(contract::decode_metadata(document)?),
        Request::CheckTools(tools) => {
            for tool in tools {
                contract::check_tool(tool)?;
            }
        }
        Request::SameContract(a, b) => out.push_str(&compare::same_contract(a, b)?.to_string()),
        Request::Changes(expected, published) => write_items(
            &mut out,
            &compare::changes(expected, published)?,
            |out, line| write_string(out, line),
        ),
        Request::Generate(request) => {
            write_members(&mut out, &generate::generate(request)?, |out, text| {
                write_string(out, text)
            })
        }
    }
    Ok(out)
}

fn main() -> ExitCode {
    let request = {
        let mut input = Vec::new();
        if let Err(error) = std::io::stdin().read_to_end(&mut input) {
            eprintln!("typ: reading the request: {error}");
            return ExitCode::from(2);
        }
        wire::request(&input)
    };
    let request = match request {
        Ok(request) => request,
        Err(Malformed(at)) => {
            eprintln!("typ: malformed request at byte {at}");
            return ExitCode::from(2);
        }
    };
    let (output, code) = match answer(request) {
        Ok(answer) => (answer, ExitCode::SUCCESS),
        Err(Refusal(message)) => (message, ExitCode::from(1)),
    };
    let mut stdout = std::io::stdout().lock();
    if let Err(error) = stdout
        .write_all(output.as_bytes())
        .and_then(|()| stdout.flush())
    {
        eprintln!("typ: writing the answer: {error}");
        return ExitCode::from(2);
    }
    code
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_listed_tool_takes_the_last_type_member_in_any_case() {
        for (input, refusal) in [
            (r#"{"Type":"object"}"#, None),
            (r#"{"TYPE":"string","type":"object"}"#, None),
            (
                r#"{"type":"object","TYPE":"string"}"#,
                Some("t: inputSchema must have type object"),
            ),
            (
                r#"{"type":"object","tYpE":null}"#,
                Some("t: inputSchema must have type object"),
            ),
            (
                r#"{"types":"object"}"#,
                Some("t: inputSchema must have type object"),
            ),
            (
                r#"[{"type":"object"}]"#,
                Some("t: inputSchema must be an object"),
            ),
        ] {
            let request = format!(r#"{{"check_tools":[{{"name":"t","inputSchema":{input}}}]}}"#);
            let checked = answer(wire::request(request.as_bytes()).unwrap());
            assert_eq!(
                checked.err().map(|Refusal(message)| message).as_deref(),
                refusal,
                "{input}"
            );
        }
    }
}
