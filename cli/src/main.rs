mod list;

use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::process::ExitCode;

use serde_json::json;
use serde_json::value::RawValue;

const USAGE: &str = "usage: flong generate <language> <directory> url <url> [<name>: <value>]...
       flong generate <language> <directory> command <program> [<argument>]...
       flong generate <language> <directory> stdin
       flong run
";

enum Source<'a> {
    Url {
        url: &'a str,
        headers: Vec<(&'a str, &'a str)>,
    },
    Command {
        program: &'a str,
        arguments: &'a [&'a str],
    },
    Stdin,
}

impl<'a> Source<'a> {
    fn parse(words: &'a [&'a str]) -> Option<Source<'a>> {
        Some(match words {
            ["url", url, headers @ ..] => Source::Url {
                url,
                headers: headers
                    .iter()
                    .map(|header| header.split_once(':'))
                    .collect::<Option<_>>()?,
            },
            ["command", program, arguments @ ..] => Source::Command { program, arguments },
            ["stdin"] => Source::Stdin,
            _ => return None,
        })
    }

    fn tools(self) -> Result<String, String> {
        match self {
            Source::Url { url, headers } => list::from_url(url, headers),
            Source::Command { program, arguments } => list::from_command(program, arguments),
            Source::Stdin => {
                let listed = std::io::read_to_string(std::io::stdin());
                saved(&listed.map_err(|error| format!("stdin: {error}"))?)
            }
        }
    }
}

fn saved(listed: &str) -> Result<String, String> {
    let members: HashMap<String, &RawValue> =
        serde_json::from_str(listed).map_err(|error| format!("stdin: {error}"))?;
    match members.get("tools").map(|tools| tools.get()) {
        Some(tools) if tools.starts_with('[') => Ok(tools.to_string()),
        _ => Err("stdin: not a tools/list result".into()),
    }
}

fn generated(language: &str, name: &str, tools: &str) -> Result<BTreeMap<String, String>, String> {
    let (language, name) = (json!(language), json!(name));
    let request =
        format!(r#"{{"generate":{{"target":{language},"name":{name},"tools":{tools}}}}}"#);
    let answer = flong::run(request.into_bytes())?;
    serde_json::from_str(&answer).map_err(|error| error.to_string())
}

fn write(directory: &Path, files: BTreeMap<String, String>) -> Result<(), String> {
    std::fs::create_dir_all(directory)
        .map_err(|error| format!("{}: {error}", directory.display()))?;
    for (name, text) in files {
        let path = directory.join(name);
        std::fs::write(&path, text).map_err(|error| format!("{}: {error}", path.display()))?;
    }
    Ok(())
}

fn generate(
    language: &str,
    directory: &Path,
    name: &str,
    source: Source,
) -> Result<(), (u8, String)> {
    let refused = |message| (1, format!("{}: {message}", directory.display()));
    let failed = |message| (2, message);
    generated(language, name, "[]").map_err(refused)?;
    let tools = source.tools().map_err(failed)?;
    let files = generated(language, name, &tools).map_err(refused)?;
    write(directory, files).map_err(failed)
}

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let words: Vec<&str> = arguments.iter().map(String::as_str).collect();
    match words.as_slice() {
        ["run"] => return flong::serve(),
        ["generate", language, directory, source @ ..] => {
            let directory = Path::new(directory);
            let name = directory.file_name().and_then(|name| name.to_str());
            if let (Some(name), Some(source)) = (name, Source::parse(source)) {
                return match generate(language, directory, name, source) {
                    Ok(()) => ExitCode::SUCCESS,
                    Err((code, message)) => {
                        eprintln!("flong: {message}");
                        ExitCode::from(code)
                    }
                };
            }
        }
        _ => {}
    }
    eprint!("{USAGE}");
    ExitCode::from(2)
}
