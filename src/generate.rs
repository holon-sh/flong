use std::collections::BTreeMap;

use crate::contract::{
    EVENTS, RESOURCES, Refusal, TOOLS, check_identity, decode_contract, refuse, write_contract,
};
use crate::json::write_string;
use crate::quote::quote;
use crate::share::{Declares, parse_catalog};
use crate::typescript::Runtime;
use crate::{golang, python, typescript, wire};

const MARKER: &str = "holon-generated-apps-v1";

fn write_members<T>(
    out: &mut String,
    members: BTreeMap<String, T>,
    write: impl Fn(&mut String, T),
) {
    out.push('{');
    for (i, (key, member)) in members.into_iter().enumerate() {
        out.push_str(if i > 0 { "," } else { "" });
        write_string(out, &key);
        out.push(':');
        write(out, member);
    }
    out.push('}');
}

pub fn generate(request: wire::Generate) -> Result<String, Refusal> {
    let target = request.target.as_str();
    let declares: Declares = match target {
        "node" | "browser" => |_| true,
        "python" => python::typed_dict,
        "go" => golang::go_struct,
        _ => refuse!("unknown target {}", quote(target)),
    };
    let wire::Generate {
        own,
        app,
        endpoint,
        own_tools,
        ..
    } = request;
    if own_tools.is_some() && (own.is_empty() || !matches!(target, "node" | "python")) {
        refuse!("own_tools needs own, for a node or python client");
    }
    if own_tools.is_some() && request.contracts.contains_key(&own) {
        refuse!("own app {own} is also a dependency");
    }
    check_identity(&request.identity)?;
    request.requires.values().try_for_each(check_identity)?;
    let breaks = |rune: char| rune.is_control() || matches!(rune, '\u{2028}' | '\u{2029}');
    if app.trim().is_empty() || app.contains(breaks) {
        refuse!("app must be nonempty and contain no line breaks or control characters");
    }
    if request.contracts.contains_key("") {
        refuse!("binding names must be nonempty");
    }
    let mut contracts = BTreeMap::new();
    for (alias, source) in request.contracts {
        let Some(source) = source else {
            refuse!("contract {alias} must be an object");
        };
        contracts.insert(alias, decode_contract(source)?);
    }
    let mut all = Vec::new();
    let mut own_app = None;
    if let Some(source) = own_tools {
        let tools = parse_catalog(&decode_contract(source)?[TOOLS], true, declares, &mut all)?;
        own_app = Some((own.clone(), tools));
    }
    let mut compile = |section: usize, files, targets: &[&str]| {
        let mut catalogs = Vec::new();
        for (alias, contract) in contracts.iter().filter(|_| targets.contains(&target)) {
            let catalog = parse_catalog(&contract[section], files, declares, &mut all)?;
            catalogs.push((alias.clone(), catalog));
        }
        Ok::<_, Refusal>(catalogs)
    };
    let tools = compile(TOOLS, target != "go", &[target])?;
    let resources = compile(RESOURCES, false, &["node", "browser"])?;
    let events = compile(EVENTS, false, &["node", "browser", "python"])?;
    let comment = if target == "python" { "#" } else { "//" };
    let marker = format!("{comment} {MARKER} app={app}\n");
    let files = if target == "go" {
        golang::package(&marker, &tools, contracts, &all)
    } else {
        let mut payload = String::from("[{\"name\":");
        write_string(&mut payload, &request.identity.name);
        payload.push_str(",\"requires\":");
        write_members(&mut payload, request.requires, |out, identity| {
            out.push_str("{\"name\":");
            write_string(out, &identity.name);
            out.push_str(",\"version\":");
            write_string(out, &identity.version);
            out.push('}');
        });
        payload.push_str(",\"version\":");
        write_string(&mut payload, &request.identity.version);
        payload.push_str("},");
        write_members(&mut payload, contracts, write_contract);
        let runtime = match target {
            "node" => Runtime::Node {
                own: own_app.as_ref(),
            },
            _ => Runtime::Browser {
                own: (!own.is_empty()).then_some(&own),
                endpoint: &endpoint,
            },
        };
        let catalogs: [&[_]; 3] = [&tools, &resources, &events];
        match target {
            "python" => python::package(&marker, &tools, &events, own_app.as_ref(), payload, &all),
            _ => typescript::package(&marker, runtime, catalogs, payload, &all),
        }
    };
    drop((own_app, tools, resources, events, all));
    let len = files
        .iter()
        .map(|(path, text)| path.len() + text.len() + 6)
        .sum::<usize>();
    let mut answer = String::with_capacity(len + len / if len < 4000 { 4 } else { 2 });
    for (path, text) in files {
        answer.push(if answer.is_empty() { '{' } else { ',' });
        write_string(&mut answer, path);
        answer.push(':');
        write_string(&mut answer, &text);
    }
    answer.push('}');
    Ok(answer)
}
