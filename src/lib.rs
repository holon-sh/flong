#![forbid(unsafe_code)]

#[cfg(test)]
mod answers;
mod generate;
mod golang;
mod json;
mod names;
mod python;
mod schema;
mod sha256;
mod share;
#[cfg(test)]
mod toolchains;
mod tools;
mod typescript;
mod wire;

use std::io::{Read, Write};
use std::process::ExitCode;

use tools::Refusal;
use wire::Request;

fn answer(request: Request) -> Result<String, Refusal> {
    match request {
        Request::CheckTools(listed) => tools::check_tools(listed).map(|()| String::new()),
        Request::Generate(request) => generate::generate(request),
    }
}

pub fn run(request: &[u8]) -> Result<String, String> {
    wire::request(request)
        .and_then(answer)
        .map_err(|Refusal(message)| message)
}

pub fn serve() -> ExitCode {
    let mut input = Vec::new();
    if let Err(error) = std::io::stdin().read_to_end(&mut input) {
        eprintln!("flong: reading the request: {error}");
        return ExitCode::from(2);
    }
    let (output, code) = match run(&input) {
        Ok(answer) => (answer, ExitCode::SUCCESS),
        Err(message) => (message, ExitCode::from(1)),
    };
    let mut stdout = std::io::stdout().lock();
    if let Err(error) = stdout
        .write_all(output.as_bytes())
        .and_then(|()| stdout.flush())
    {
        eprintln!("flong: writing the answer: {error}");
        return ExitCode::from(2);
    }
    code
}
