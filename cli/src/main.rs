mod project;
mod server;
mod shell;

use std::path::Path;
use std::process::ExitCode;

use server::Server;

const USAGE: &str = "usage: flong generate [DIR] -s [NAME=]SERVER [-s [NAME=]SERVER]...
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

fn parse(words: &[String]) -> Option<(Option<&Path>, Vec<&str>)> {
    let (mut dir, mut servers) = (None, Vec::new());
    let mut words = words.iter();
    while let Some(word) = words.next() {
        if word == "-s" {
            servers.push(words.next()?.as_str());
        } else if dir.is_none() && !word.starts_with('-') {
            dir = Some(Path::new(word));
        } else {
            return None;
        }
    }
    Some((dir, servers))
}

fn servers<'a>(words: &[&'a str]) -> Result<Vec<Server<'a>>, Failure> {
    rustls_graviola::default_provider()
        .install_default()
        .expect("flong installs one TLS provider");
    words.iter().map(|word| Server::parse(word)).collect()
}

fn command(words: &[String]) -> Option<Result<(), Failure>> {
    let (verb, rest) = words.split_first()?;
    let (dir, words) = parse(rest)?;
    let here = dir.unwrap_or(Path::new("."));
    match (verb.as_str(), dir, words.is_empty()) {
        ("generate", _, false) => Some(shell::session(|| {
            project::generate(here, &servers(&words)?)
        })),
        ("check", _, true) => Some(shell::session(|| project::check(here))),
        ("check", None, false) => {
            Some(shell::session(|| project::check_servers(&servers(&words)?)))
        }
        _ => None,
    }
}

fn main() -> ExitCode {
    let words: Vec<String> = std::env::args().skip(1).collect();
    if words == ["run"] {
        return flong::serve();
    }
    match command(&words) {
        Some(Ok(())) => ExitCode::SUCCESS,
        Some(Err(Failure { code, message })) => {
            shell::error(&message);
            ExitCode::from(code)
        }
        None => {
            eprint!("{USAGE}");
            ExitCode::from(2)
        }
    }
}
