#![forbid(unsafe_code)]

#[cfg(test)]
mod answers;
mod compare;
mod contract;
mod generate;
mod golang;
mod json;
mod names;
mod python;
mod quote;
mod schema;
mod sha256;
mod share;
#[cfg(test)]
mod toolchains;
mod typescript;
mod wire;

use std::io::{Read, Write};
use std::process::ExitCode;

use contract::{Refusal, check_tool, decode_metadata};
use json::{Reader, encode};
use wire::{Request, Wire};

fn answer(input: Vec<u8>) -> Result<String, Refusal> {
    let request = Request::read(&mut Reader::new(&input))?;
    drop(input);
    Ok(match request {
        Request::ParseMetadata(document) => decode_metadata(document).map(|_| String::new())?,
        Request::CheckTools(tools) => {
            tools
                .into_iter()
                .try_for_each(|tool| check_tool(tool).map(drop))?;
            String::new()
        }
        Request::SameContract(a, b) => compare::same_contract(a, b)?.to_string(),
        Request::Changes(expected, published) => encode(&compare::changes(expected, published)?),
        Request::Generate(request) => encode(&generate::generate(request)?),
    })
}

fn failed(step: &str, error: std::io::Error) -> ExitCode {
    eprintln!("flong: {step}: {error}");
    ExitCode::from(2)
}

fn main() -> ExitCode {
    let mut request = Vec::new();
    if let Err(error) = std::io::stdin().read_to_end(&mut request) {
        return failed("reading the request", error);
    }
    let (output, code) = match answer(request) {
        Ok(answer) => (answer, ExitCode::SUCCESS),
        Err(Refusal(message)) => (message, ExitCode::from(1)),
    };
    let mut stdout = std::io::stdout().lock();
    match stdout
        .write_all(output.as_bytes())
        .and_then(|()| stdout.flush())
    {
        Ok(()) => code,
        Err(error) => failed("writing the answer", error),
    }
}
