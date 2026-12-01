use std::collections::BTreeMap;
use std::fmt;

use crate::contract::{
    Contract, Entry, Refusal, check_identity, decode_contract, refuse, write_contract,
};
use crate::json::{quoted_len, write_members, write_string};
use crate::quote::quote;
use crate::share::{Catalog, Declarations, Declares, entries, parse_catalog};
use crate::text::ANSWER_LIMIT;
use crate::typescript::Runtime;
use crate::{golang, python, typescript, wire};

const MARKER: &str = "holon-generated-apps-v1";

#[derive(Clone, Copy, PartialEq)]
enum Target {
    Node,
    Browser,
    Python,
    Go,
}

fn compile(
    contracts: &BTreeMap<String, Contract>,
    part: fn(&Contract) -> Vec<(&String, &dyn Entry)>,
    files: bool,
    declares: Declares,
    declarations: &mut Declarations,
) -> Result<BTreeMap<String, Catalog>, Refusal> {
    contracts
        .iter()
        .map(|(alias, contract)| {
            Ok((
                alias.clone(),
                parse_catalog(&part(contract), files, declares, declarations)?,
            ))
        })
        .collect()
}

fn caller(request: &wire::Generate) -> String {
    let mut out = String::from("{\"name\":");
    write_string(&mut out, &request.identity.name);
    out.push_str(",\"requires\":");
    write_members(&mut out, &request.requires, |out, identity| {
        out.push_str("{\"name\":");
        write_string(out, &identity.name);
        out.push_str(",\"version\":");
        write_string(out, &identity.version);
        out.push('}');
    });
    out.push_str(",\"version\":");
    write_string(&mut out, &request.identity.version);
    out.push('}');
    out
}

fn encoded(contracts: BTreeMap<String, Contract>) -> String {
    let mut out = String::new();
    write_members(&mut out, &contracts, write_contract);
    out
}

fn too_large() -> Refusal {
    Refusal(format!(
        "generated files take more than {ANSWER_LIMIT} bytes"
    ))
}

pub fn generate(mut request: wire::Generate) -> Result<BTreeMap<String, String>, Refusal> {
    let target = match request.target.as_str() {
        "node" => Target::Node,
        "browser" => Target::Browser,
        "python" => Target::Python,
        "go" => Target::Go,
        _ => refuse!("unknown target {}", quote(&request.target)),
    };
    let owns = request.own_tools.is_some();
    if owns && (request.own.is_empty() || !matches!(target, Target::Node | Target::Python)) {
        refuse!("own_tools needs own, for a node or python client");
    }
    if owns && request.contracts.contains_key(&request.own) {
        refuse!("own app {} is also a dependency", request.own);
    }
    check_identity(&request.identity)?;
    request.requires.values().try_for_each(check_identity)?;
    if request.app.trim().is_empty()
        || request
            .app
            .contains(|rune: char| rune.is_control() || rune == '\u{2028}' || rune == '\u{2029}')
    {
        refuse!("app must be nonempty and contain no line breaks or control characters");
    }
    if request.contracts.contains_key("") {
        refuse!("binding names must be nonempty");
    }
    let mut contracts = BTreeMap::new();
    for (alias, source) in std::mem::take(&mut request.contracts) {
        let Some(source) = source else {
            refuse!("contract {alias} must be an object");
        };
        let contract = decode_contract(source)?;
        contracts.insert(alias, contract);
    }
    let declares = match target {
        Target::Node | Target::Browser => Declares::Candidate,
        Target::Python => Declares::TypedDict,
        Target::Go => Declares::Struct,
    };
    let mut declarations = Declarations::default();
    let own = match request.own_tools.take() {
        Some(source) => Some(parse_catalog(
            &entries(&decode_contract(source)?.tools),
            true,
            declares,
            &mut declarations,
        )?),
        None => None,
    };
    let tools = compile(
        &contracts,
        |contract| entries(&contract.tools),
        target != Target::Go,
        declares,
        &mut declarations,
    )?;
    let own = own.as_ref().map(|catalog| (&request.own, catalog));
    let generated = match target {
        Target::Go => golang::package(&tools, &contracts, &declarations),
        Target::Node | Target::Browser => {
            let resources = compile(
                &contracts,
                |contract| entries(&contract.resources),
                false,
                declares,
                &mut declarations,
            )?;
            let events = compile(
                &contracts,
                |contract| entries(&contract.events),
                false,
                declares,
                &mut declarations,
            )?;
            let (caller, contracts_json) = (caller(&request), encoded(contracts));
            let runtime = if target == Target::Node {
                Runtime::Node { own }
            } else {
                Runtime::Browser {
                    own: (!request.own.is_empty()).then_some(&request.own),
                    endpoint: &request.endpoint,
                }
            };
            typescript::package(
                runtime,
                &tools,
                &resources,
                &events,
                &caller,
                &contracts_json,
                &declarations,
            )
        }
        Target::Python => {
            let events = compile(
                &contracts,
                |contract| entries(&contract.events),
                false,
                declares,
                &mut declarations,
            )?;
            let (caller, contracts_json) = (caller(&request), encoded(contracts));
            python::package(
                &tools,
                &events,
                own,
                &caller,
                &contracts_json,
                &declarations,
            )
        }
    }
    .map_err(|fmt::Error| too_large())?;
    let files: BTreeMap<String, String> = generated
        .into_iter()
        .map(|(path, text)| {
            let comment = if path.ends_with(".py") { "#" } else { "//" };
            (
                path.to_string(),
                format!("{comment} {MARKER} app={}\n{text}", request.app),
            )
        })
        .collect();
    let answer = files
        .iter()
        .map(|(path, text)| quoted_len(path) + quoted_len(text) + 2)
        .sum::<usize>()
        + 1;
    if answer > ANSWER_LIMIT {
        return Err(too_large());
    }
    Ok(files)
}
