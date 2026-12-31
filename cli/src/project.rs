use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Display;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::server::{Listed, Server, directory};
use crate::{Failure, shell};

struct Language {
    target: &'static str,
    manifest: &'static str,
    depends_on_sdk: fn(&str) -> Result<bool, String>,
    unusable: &'static [&'static str],
    checker: &'static str,
    shown: &'static str,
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
        shown: "tsc",
        checker_directory: Some("node_modules/.bin"),
        checker_arguments: &["--noEmit"],
    },
    Language {
        target: "python",
        manifest: "pyproject.toml",
        depends_on_sdk: pyproject_toml,
        unusable: &flong::PYTHON_KEYWORDS,
        checker: "python3",
        shown: "mypy",
        checker_directory: Some(".venv/bin"),
        checker_arguments: &["-m", "mypy", "."],
    },
    Language {
        target: "go",
        manifest: "go.mod",
        depends_on_sdk: go_mod,
        unusable: &["internal", "testdata", "vendor"],
        checker: "go",
        shown: "go vet",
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
    // See [Packages](https://github.com/modelcontextprotocol/typescript-sdk#packages); `sdk` is version 1.
    let sdk = [
        "@modelcontextprotocol/client",
        "@modelcontextprotocol/server",
        "@modelcontextprotocol/sdk",
    ];
    let listed = |kind| sdk.iter().any(|name| !manifest[kind][name].is_null());
    Ok(kinds.into_iter().any(listed))
}

fn pyproject_toml(text: &str) -> Result<bool, String> {
    let manifest: Value = toml::from_str(text).map_err(|error| error.to_string())?;
    let project = &manifest["project"];
    let groups = [
        &project["optional-dependencies"],
        &manifest["dependency-groups"],
    ];
    let requirements = groups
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
    let poetry = &manifest["tool"]["poetry"];
    let groups = poetry["group"].as_object().into_iter().flatten();
    let mut packages = groups
        .map(|(_, group)| &group["dependencies"])
        .chain([&poetry["dependencies"]])
        .filter_map(Value::as_object)
        .flat_map(|dependencies| dependencies.keys())
        .map(String::as_str)
        .chain(requirements);
    // See [name normalization](https://packaging.python.org/en/latest/specifications/name-normalization/).
    Ok(packages.any(|package| package.eq_ignore_ascii_case("mcp")))
}

fn go_mod(text: &str) -> Result<bool, String> {
    Ok(text
        .lines()
        .filter_map(|line| line.split("//").next())
        .flat_map(str::split_whitespace)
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

fn run_flong<T: DeserializeOwned>(request: String) -> Result<T, Failure> {
    let answer = flong::run(request.into_bytes()).map_err(Failure::refused)?;
    Ok(serde_json::from_str(&answer).expect("flong answers with JSON"))
}

fn client(
    language: &Language,
    name: &str,
    tools: impl Display,
) -> Result<BTreeMap<String, String>, Failure> {
    let (target, quoted) = (json!(language.target), json!(name));
    run_flong(format!(
        r#"{{"generate":{{"target":{target},"name":{quoted},"tools":{tools}}}}}"#
    ))
}

#[derive(Deserialize)]
struct Finding {
    rule: String,
    message: String,
    spec: String,
}

fn findings(name: &str, tools: impl Display) -> Result<Vec<Finding>, Failure> {
    run_flong(format!(r#"{{"check":{tools}}}"#)).map_err(|failure| failure.within(name))
}

pub fn check_servers(servers: &[Server]) -> Result<String, Failure> {
    let mut total = 0;
    for server in servers {
        let Listed { name, tools, count } = server.list()?;
        let found = findings(&name, &tools)?;
        let mut stdout = std::io::stdout().lock();
        for finding in &found {
            let line = shell::finding(&name, &finding.message, &finding.spec);
            stdout
                .write_all(line.as_bytes())
                .and_then(|()| stdout.flush())
                .map_err(|error| format!("writing the findings: {error}"))?;
        }
        let findings = shell::count(found.len(), "finding");
        shell::status("Checked", format_args!("{name}: {count}, {findings}"));
        total += found.len();
    }
    Ok(format!("Found {}", shell::count(total, "finding")))
}

pub fn usable(name: &str) -> Result<(), Failure> {
    let directory = directory(name);
    for language in &LANGUAGES {
        client(language, name, "[]")?;
        if language.unusable.contains(&directory.as_str()) {
            return Err(Failure::refused(format!(
                "name {name:?} gives clients/{directory}, which {} cannot import; choose another name",
                language.target
            )));
        }
    }
    Ok(())
}

pub fn generate(dir: &Path, servers: &[Server], strict: bool) -> Result<String, Failure> {
    let languages = languages(dir)?;
    let listed = servers
        .iter()
        .map(Server::list)
        .collect::<Result<Vec<Listed>, Failure>>()?;
    let clients = dir.join("clients");
    let (mut files, mut generated, mut directories) = (Vec::new(), Vec::new(), BTreeSet::new());
    let mut read_past = Vec::new();
    for Listed { name, tools, count } in &listed {
        if !directories.insert(directory(name)) {
            return Err(format!("{name}: named twice").into());
        }
        for finding in findings(name, tools)? {
            if flong::DEGRADING.contains(&finding.rule.as_str()) {
                if strict {
                    return Err(Failure::refused(finding.message).within(name));
                }
                read_past.push((name, finding));
            }
        }
        let directory = clients.join(directory(name));
        let shown = directory.strip_prefix(".").unwrap_or(&directory);
        generated.push(format!("{} from {count}", shown.display()));
        for language in &languages {
            for (file, text) in
                client(language, name, tools).map_err(|failure| failure.within(name))?
            {
                files.push((directory.join(file), text));
            }
        }
    }
    let package = clients.join("__init__.py");
    if languages.iter().any(|language| language.target == "python") && !package.exists() {
        files.push((package, String::new()));
    }
    write(&files)?;
    for (name, finding) in &read_past {
        shell::warning(name, &finding.message, &finding.spec);
    }
    let targets: Vec<&str> = languages.iter().map(|language| language.target).collect();
    for clients in generated {
        shell::status(
            "Generated",
            format_args!("{clients} for {}", targets.join(", ")),
        );
    }
    let names: Vec<&str> = listed.iter().map(|listed| listed.name.as_str()).collect();
    Ok(format!("Generated clients for {}", names.join(", ")))
}

fn write(files: &[(PathBuf, String)]) -> Result<(), String> {
    for (path, text) in files {
        if let Some(written) = read(path)? {
            if written.lines().next() != text.lines().next() {
                let kept = "flong did not write this file; move it, or choose another name";
                return Err(described(path, kept));
            }
            let writable = std::fs::File::options().write(true).open(path);
            writable.map_err(|error| described(path, error))?;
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

pub fn check(dir: &Path) -> Result<String, Failure> {
    let languages = languages(dir)?;
    let root = dir.canonicalize().map_err(|error| described(dir, error))?;
    let mut passed = true;
    for language in languages {
        // tsc looks [up the parent directories](https://www.typescriptlang.org/docs/handbook/tsconfig-json.html#using-tsconfigjson-or-jsconfigjson).
        let configured = |above: &Path| above.join("tsconfig.json").is_file();
        if language.checker == "tsc" && !root.ancestors().any(configured) {
            let missing = "has no tsconfig.json for tsc to check";
            return Err(described(dir, missing).into());
        }
        let installed = language.checker_directory.and_then(|directory| {
            let mut paths = root
                .ancestors()
                .map(|above| above.join(directory).join(language.checker));
            paths.find(|path| path.is_file())
        });
        let checker = installed.unwrap_or(language.checker.into());
        let mut command = Command::new(&checker);
        command.args(language.checker_arguments).current_dir(&root);
        let checking = format!("{} with {}", language.target, language.shown);
        let status = shell::run("Checking", &checking, &mut command)
            .map_err(|error| described(&checker, error))?;
        if status.success() {
            shell::status("Checked", checking);
        }
        passed &= status.success();
    }
    if passed {
        Ok(format!("{} type-checks", dir.display()))
    } else {
        Err(Failure::refused(described(dir, "does not type-check")))
    }
}
