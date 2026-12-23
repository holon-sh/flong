mod project;
mod server;
mod shell;

use std::ffi::OsString;
use std::io::{Read, Write};
use std::path::Path;
use std::process::ExitCode;

use server::Server;

const USAGE: &str = "usage: flong generate [DIR] [--strict] -s [NAME=]SERVER [-s [NAME=]SERVER]...
       flong check [DIR]
       flong check -s [NAME=]SERVER [-s [NAME=]SERVER]...
       flong run
";

struct Failure {
    code: u8,
    message: String,
}

impl Failure {
    fn refused(message: String) -> Failure {
        Failure { code: 1, message }
    }

    fn within(self, context: impl std::fmt::Display) -> Failure {
        let message = format!("{context}: {}", self.message);
        Failure { message, ..self }
    }
}

impl From<String> for Failure {
    fn from(message: String) -> Failure {
        Failure { code: 2, message }
    }
}

fn parse(words: &[OsString]) -> Option<(Option<&Path>, Vec<&str>, bool)> {
    let (mut dir, mut servers, mut strict) = (None, Vec::new(), false);
    let mut words = words.iter();
    while let Some(word) = words.next() {
        if word == "-s" {
            servers.push(words.next()?.to_str()?);
        } else if word == "--strict" {
            strict = true;
        } else if dir.is_none() && !word.as_encoded_bytes().starts_with(b"-") {
            dir = Some(Path::new(word));
        } else {
            return None;
        }
    }
    Some((dir, servers, strict))
}

fn servers<'a>(words: &[&'a str]) -> Result<Vec<Server<'a>>, Failure> {
    rustls_graviola::default_provider()
        .install_default()
        .expect("flong installs one TLS provider");
    words.iter().map(|word| Server::parse(word)).collect()
}

fn serve() -> Result<ExitCode, Failure> {
    let mut input = Vec::new();
    std::io::stdin()
        .read_to_end(&mut input)
        .map_err(|error| format!("reading the request: {error}"))?;
    let (output, code) = match flong::run(input) {
        Ok(answer) => (answer, ExitCode::SUCCESS),
        Err(message) => (message, ExitCode::from(1)),
    };
    let mut stdout = std::io::stdout().lock();
    stdout
        .write_all(output.as_bytes())
        .and_then(|()| stdout.flush())
        .map_err(|error| format!("writing the answer: {error}"))?;
    Ok(code)
}

fn command(words: &[OsString]) -> Option<Result<ExitCode, Failure>> {
    let (verb, rest) = words.split_first()?;
    let (dir, words, strict) = parse(rest)?;
    let here = dir.unwrap_or(Path::new("."));
    let ended = match (verb.to_str()?, dir, words.is_empty(), strict) {
        ("run", None, true, false) => return Some(serve()),
        ("generate", _, false, _) => {
            shell::session(|| project::generate(here, &servers(&words)?, strict))
        }
        ("check", _, true, false) => shell::session(|| project::check(here)),
        ("check", None, false, false) => {
            shell::session(|| project::check_servers(&servers(&words)?))
        }
        _ => return None,
    };
    Some(ended.map(|()| ExitCode::SUCCESS))
}

fn main() -> ExitCode {
    let words: Vec<OsString> = std::env::args_os().skip(1).collect();
    match command(&words) {
        Some(Ok(code)) => code,
        Some(Err(Failure { code, message })) => {
            shell::error(&message);
            ExitCode::from(code)
        }
        None => {
            let _ = std::io::stderr().write_all(USAGE.as_bytes());
            ExitCode::from(2)
        }
    }
}
