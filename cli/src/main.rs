mod findings;
mod osc;
mod project;
mod server;
mod shell;

use std::path::Path;
use std::process::ExitCode;

use server::Server;

const USAGE: &str = "usage: flong generate [DIR] [--strict] -s NAME=SERVER [-s NAME=SERVER]...
       flong check [DIR]
       flong check -s NAME=SERVER [-s NAME=SERVER]...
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

struct Words<'w> {
    dir: Option<&'w Path>,
    servers: Vec<&'w str>,
    strict: bool,
}

fn parse(words: &[String]) -> Option<Words<'_>> {
    let (mut dir, mut servers, mut strict) = (None, Vec::new(), false);
    let mut words = words.iter();
    while let Some(word) = words.next() {
        if word == "-s" {
            servers.push(words.next()?.as_str());
        } else if word == "--strict" && !strict {
            strict = true;
        } else if dir.is_none() && !word.starts_with('-') {
            dir = Some(Path::new(word));
        } else {
            return None;
        }
    }
    Some(Words {
        dir,
        servers,
        strict,
    })
}

fn servers<'a>(words: &[&'a str]) -> Result<Vec<Server<'a>>, Failure> {
    let servers: Result<Vec<_>, _> = words.iter().map(|word| Server::parse(word)).collect();
    rustls_graviola::default_provider()
        .install_default()
        .expect("flong installs one TLS provider");
    Ok(servers?)
}

type Work<'a> = Box<dyn FnOnce() -> Result<String, Failure> + 'a>;

fn command(words: &[String]) -> Option<Result<(), Failure>> {
    let (verb, rest) = words.split_first()?;
    let Words {
        dir,
        servers: words,
        strict,
    } = parse(rest)?;
    let here = dir.unwrap_or(Path::new("."));
    let work: Work = match (verb.as_str(), dir, words.is_empty(), strict) {
        ("generate", _, false, _) => Box::new(move || {
            servers(&words).and_then(|servers| project::generate(here, &servers, strict))
        }),
        ("check", _, true, false) => Box::new(|| project::check(here)),
        ("check", None, false, false) => {
            Box::new(|| servers(&words).and_then(|servers| findings::check(&servers)))
        }
        _ => return None,
    };
    Some(shell::session(work))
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
