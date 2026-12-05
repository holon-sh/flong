use std::collections::{BTreeMap, BTreeSet};
use std::fmt::{self, Display, Formatter};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::Deserialize;
use serde_json::{Value, json};

use crate::Failure;
use crate::server::Server;

struct Language {
    target: &'static str,
    manifest: &'static str,
    depends_on_sdk: fn(&str) -> Result<bool, String>,
    unusable: &'static [&'static str],
    checker: &'static str,
    checker_directory: Option<&'static str>,
    checker_arguments: &'static [&'static str],
}

static LANGUAGES: [Language; 3] = [
    Language {
        target: "typescript",
        manifest: "package.json",
        depends_on_sdk: package_json,
        unusable: &["node_modules"],
        checker: "tsc",
        checker_directory: Some("node_modules/.bin"),
        checker_arguments: &["--noEmit"],
    },
    Language {
        target: "python",
        manifest: "pyproject.toml",
        depends_on_sdk: pyproject_toml,
        unusable: &flong::PYTHON_KEYWORDS,
        checker: "python3",
        checker_directory: Some(".venv/bin"),
        checker_arguments: &["-m", "mypy", "."],
    },
    Language {
        target: "go",
        manifest: "go.mod",
        depends_on_sdk: go_mod,
        unusable: &["internal", "testdata", "vendor"],
        checker: "go",
        checker_directory: None,
        checker_arguments: &["vet", "./..."],
    },
];

fn package_json(text: &str) -> Result<bool, String> {
    let manifest: Value = serde_json::from_str(text).map_err(|error| error.to_string())?;
    let kinds = [
        "dependencies",
        "devDependencies",
        "peerDependencies",
        "optionalDependencies",
    ];
    let mut packages = kinds
        .iter()
        .filter_map(|kind| manifest[kind].as_object())
        .flat_map(|packages| packages.keys());
    Ok(packages.any(|name| name.starts_with("@modelcontextprotocol/")))
}

fn pyproject_toml(text: &str) -> Result<bool, String> {
    let manifest: Value = toml::from_str(text).map_err(|error| error.to_string())?;
    let project = &manifest["project"];
    let groups = [
        &project["optional-dependencies"],
        &manifest["dependency-groups"],
    ];
    let mut requirements = groups
        .into_iter()
        .filter_map(Value::as_object)
        .flat_map(|groups| groups.values())
        .chain([&project["dependencies"]])
        .filter_map(Value::as_array)
        .flatten()
        .filter_map(Value::as_str)
        .filter_map(|requirement| {
            let named = |rune: char| rune.is_ascii_alphanumeric() || "-_.".contains(rune);
            requirement.split(|rune| !named(rune)).next()
        });
    let poetry = &manifest["tool"]["poetry"]["dependencies"];
    Ok(requirements.any(|package| package == "mcp") || !poetry["mcp"].is_null())
}

fn go_mod(text: &str) -> Result<bool, String> {
    Ok(text
        .split_whitespace()
        .any(|word| word == "github.com/modelcontextprotocol/go-sdk"))
}

fn described(path: &Path, error: impl Display) -> String {
    format!("{}: {error}", path.display())
}

fn read(path: &Path) -> Result<Option<String>, String> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(described(path, error)),
    }
}

fn languages(dir: &Path) -> Result<Vec<&'static Language>, String> {
    let mut used = Vec::new();
    for language in &LANGUAGES {
        let manifest = dir.join(language.manifest);
        if let Some(text) = read(&manifest)?
            && (language.depends_on_sdk)(&text).map_err(|error| described(&manifest, error))?
        {
            used.push(language);
        }
    }
    if used.is_empty() {
        let missing =
            "no package.json, pyproject.toml or go.mod here depends on an official MCP SDK";
        return Err(described(dir, missing));
    }
    Ok(used)
}

fn client(
    language: &Language,
    name: &str,
    tools: &Value,
) -> Result<BTreeMap<String, String>, Failure> {
    let request = json!({"generate": {"target": language.target, "name": name, "tools": tools}});
    let refused = |message| Failure::refused(format!("{name}: {message}"));
    let answer = flong::run(request.to_string().into_bytes()).map_err(refused)?;
    Ok(serde_json::from_str(&answer).expect("generate answers with files"))
}

#[derive(Deserialize)]
struct Finding {
    tool: String,
    spec: String,
    #[serde(flatten)]
    rule: Rule,
}

#[derive(Deserialize)]
#[serde(tag = "rule", rename_all = "kebab-case")]
enum Rule {
    ParameterDescription {
        parameter: String,
    },
    /// The hints of [ToolAnnotations](https://modelcontextprotocol.io/specification/2025-11-25/schema#toolannotations).
    BehaviorHints,
    /// See [outputSchema](https://modelcontextprotocol.io/specification/2025-11-25/schema#tool-outputschema).
    OutputSchema,
    DistinctDescription {
        earlier: String,
    },
}

impl Display for Finding {
    fn fmt(&self, formatter: &mut Formatter) -> fmt::Result {
        let Finding { tool, spec, rule } = self;
        write!(formatter, "{tool}: ")?;
        match rule {
            Rule::ParameterDescription { parameter } => {
                write!(formatter, "parameter {parameter} has no description")
            }
            Rule::BehaviorHints => write!(
                formatter,
                "declares no readOnlyHint, destructiveHint, idempotentHint or openWorldHint"
            ),
            Rule::OutputSchema => write!(formatter, "has no outputSchema"),
            Rule::DistinctDescription { earlier } => {
                write!(formatter, "has the same description as {earlier}")
            }
        }?;
        write!(formatter, "; see {spec}")
    }
}

fn findings(tools: &Value) -> Vec<Finding> {
    let request = json!({"check": tools});
    let answer = flong::run(request.to_string().into_bytes())
        .expect("check accepts the tools generate accepted");
    serde_json::from_str(&answer).expect("check answers with findings")
}

pub fn generate(dir: &Path, servers: &[Server]) -> Result<(), Failure> {
    let languages = languages(dir)?;
    let mut directories = BTreeSet::new();
    for server in servers {
        let directory = server.directory();
        for language in &languages {
            client(language, server.name, &json!([]))?;
            if language.unusable.contains(&directory.as_str()) {
                return Err(Failure::refused(format!(
                    "{}: {} cannot import clients/{directory}; choose another name",
                    server.name, language.target
                )));
            }
        }
        if !directories.insert(directory) {
            return Err(format!("{}: named twice", server.name).into());
        }
    }
    let clients = dir.join("clients");
    let (mut files, mut found) = (Vec::new(), Vec::new());
    for server in servers {
        let tools = server.tools()?;
        let directory = clients.join(server.directory());
        for language in &languages {
            for (file, text) in client(language, server.name, &tools)? {
                files.push((directory.join(file), text));
            }
        }
        let named = findings(&tools)
            .into_iter()
            .map(|finding| (server.name, finding));
        found.extend(named);
    }
    let package = clients.join("__init__.py");
    if languages.iter().any(|language| language.target == "python") && !package.exists() {
        files.push((package, String::new()));
    }
    write(&files)?;
    for (server, finding) in found {
        eprintln!("flong: {server}: {finding}");
    }
    Ok(())
}

fn write(files: &[(PathBuf, String)]) -> Result<(), String> {
    for (path, text) in files {
        if let Some(written) = read(path)?
            && written.lines().next() != text.lines().next()
        {
            let kept = "flong did not write this file; move it, or choose another name";
            return Err(described(path, kept));
        }
    }
    for (path, text) in files {
        let directory = path.parent().expect("a client's file is in a directory");
        std::fs::create_dir_all(directory)
            .and_then(|()| std::fs::write(path, text))
            .map_err(|error| described(path, error))?;
    }
    Ok(())
}

pub fn check(dir: &Path) -> Result<(), Failure> {
    let languages = languages(dir)?;
    let root = dir.canonicalize().map_err(|error| described(dir, error))?;
    let mut passed = true;
    for language in languages {
        let installed = language.checker_directory.and_then(|directory| {
            let mut paths = root
                .ancestors()
                .map(|above| above.join(directory).join(language.checker));
            paths.find(|path| path.is_file())
        });
        let checker = installed.unwrap_or(language.checker.into());
        let status = Command::new(&checker)
            .args(language.checker_arguments)
            .current_dir(&root)
            .status()
            .map_err(|error| described(&checker, error))?;
        passed &= status.success();
    }
    if passed {
        Ok(())
    } else {
        Err(Failure::refused(described(dir, "does not type-check")))
    }
}
