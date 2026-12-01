mod project;
mod server;

use std::path::Path;
use std::process::ExitCode;

use server::Server;

const USAGE: &str = "usage: flong generate [DIR] -s NAME=SERVER [-s NAME=SERVER]...
       flong check [DIR]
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
}

impl From<String> for Failure {
    fn from(message: String) -> Failure {
        Failure { code: 2, message }
    }
}

fn parse(words: &[String]) -> Option<(&Path, Vec<&str>)> {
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
    Some((dir.unwrap_or(Path::new(".")), servers))
}

fn generate(dir: &Path, servers: &[&str]) -> Result<(), Failure> {
    let servers: Result<Vec<_>, _> = servers.iter().map(|word| Server::parse(word)).collect();
    rustls_graviola::default_provider()
        .install_default()
        .expect("flong installs one TLS provider");
    project::generate(dir, &servers?)
}

fn command(words: &[String]) -> Option<Result<(), Failure>> {
    let (verb, rest) = words.split_first()?;
    let (dir, servers) = parse(rest)?;
    match (verb.as_str(), servers.is_empty()) {
        ("generate", false) => Some(generate(dir, &servers)),
        ("check", true) => Some(project::check(dir)),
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
            eprintln!("flong: {message}");
            ExitCode::from(code)
        }
        None => {
            eprint!("{USAGE}");
            ExitCode::from(2)
        }
    }
}
