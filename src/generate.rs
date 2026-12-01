use std::collections::BTreeMap;

use crate::contract::{
    Contract, EVENTS, RESOURCES, Refusal, TOOLS, check_identity, decode_contract, encodable, refuse,
};
use crate::json::{Value, encode, object};
use crate::quote::quote;
use crate::share::{Declares, parse_catalog};
use crate::typescript::Runtime;
use crate::{golang, python, typescript, wire};

const MARKER: &str = "holon-generated-apps-v1";

fn members(identity: wire::Identity) -> [(&'static str, Value); 2] {
    let wire::Identity { name, version } = identity;
    [
        ("name", Value::String(name)),
        ("version", Value::String(version)),
    ]
}

pub fn generate(request: wire::Generate) -> Result<Value, Refusal> {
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
    let parse_own =
        |source| parse_catalog(&decode_contract(source)?[TOOLS], true, declares, &mut all);
    let own_tools = own_tools.map(parse_own).transpose()?;
    let own_tools = own_tools.as_ref().map(|tools| (&own, tools));
    let mut compile = |section: usize, files, targets: &[&str]| {
        let contracts = contracts.iter().filter(|_| targets.contains(&target));
        let catalogs = contracts.map(|(alias, contract): (&String, &Contract)| {
            let catalog = parse_catalog(&contract[section], files, declares, &mut all)?;
            Ok((alias.clone(), catalog))
        });
        catalogs.collect::<Result<BTreeMap<_, _>, Refusal>>()
    };
    let tools = compile(TOOLS, target != "go", &[target])?;
    let resources = compile(RESOURCES, false, &["node", "browser"])?;
    let events = compile(EVENTS, false, &["node", "browser", "python"])?;
    let generated = if target == "go" {
        golang::package(&tools, &contracts, &all)
    } else {
        let requires = request.requires.into_iter();
        let requires = object(requires.map(|(alias, identity)| (alias, object(members(identity)))));
        let [name, version] = members(request.identity);
        let caller = encode(&object([name, version, ("requires", requires)]));
        let contracts = contracts
            .into_iter()
            .map(|(alias, it)| (alias, encodable(it)));
        let contracts = encode(&object(contracts));
        let own_app = (!own.is_empty()).then_some(&own);
        let catalogs = [&tools, &resources, &events];
        let runtime = match target {
            "node" => Runtime::Node { own: own_tools },
            _ => Runtime::Browser {
                own: own_app,
                endpoint: &endpoint,
            },
        };
        match target {
            "python" => python::package(&tools, &events, own_tools, &caller, &contracts, &all),
            _ => typescript::package(runtime, catalogs, &caller, &contracts, &all),
        }
    };
    Ok(object(generated.into_iter().map(|(path, text)| {
        let comment = if path.ends_with(".py") { "#" } else { "//" };
        (
            path,
            Value::String(format!("{comment} {MARKER} app={app}\n{text}")),
        )
    })))
}
