use std::collections::BTreeMap;
use std::fmt::Write;

use crate::json::quoted;
use crate::names::Allocator;
use crate::schema::{Basic, Kind, Rest};
use crate::share::{Catalog, Declaration, Scope, Type};

const BINDING_TYPES: &str = "export type { EndpointBinding, CreateOptions };
export declare function createApps<K extends keyof Inputs>(bindings: { [A in K]: EndpointBinding }, options?: CreateOptions): Pick<Apps,K>;
";

const EVENT_TYPES: &str = "export type Events = { readonly [A in keyof EventArguments]: { [K in keyof EventArguments[A]]: { arguments: EventArguments[A][K]; data: K extends keyof EventData[A] ? EventData[A][K] : unknown } } };\n";

pub enum Runtime<'r> {
    Node {
        own: Option<(&'r String, &'r Catalog)>,
    },
    Browser {
        own: Option<&'r String>,
        endpoint: &'r str,
    },
}

fn write_type(out: &mut String, value: &Type, scope: &Scope) {
    match &value.kind {
        Kind::Declared(id) => out.push_str(scope.name(*id)),
        Kind::Basic(basic) => out.push_str(match basic {
            Basic::Unknown => "unknown",
            Basic::Never => "never",
            Basic::String => "string",
            Basic::Integer | Basic::Number => "number",
            Basic::Boolean => "boolean",
            Basic::File => "Blob",
            Basic::Null => "null",
        }),
        Kind::Literal(json) if json.starts_with(['[', '{']) => out.push_str("unknown"),
        Kind::Literal(json) => out.push_str(json),
        Kind::Array(item) => {
            out.push_str("Array<");
            write_type(out, item, scope);
            out.push('>');
        }
        Kind::Union(items) if items.is_empty() => out.push_str("never"),
        Kind::Intersection(items) if items.is_empty() => out.push_str("unknown"),
        Kind::Union(items) | Kind::Intersection(items) => {
            let union = matches!(&value.kind, Kind::Union(_));
            for (i, item) in items.iter().enumerate() {
                out.push_str(if i == 0 {
                    "("
                } else if union {
                    " | "
                } else {
                    " & "
                });
                write_type(out, item, scope);
            }
            out.push(')');
        }
        Kind::Tuple { prefix, min, rest } => {
            out.push('[');
            for (i, item) in prefix.iter().enumerate() {
                out.push_str(if i > 0 { ", " } else { "" });
                write_type(out, item, scope);
                out.push_str(if i as i64 >= *min { "?" } else { "" });
            }
            if !matches!(rest, Rest::Closed) {
                out.push_str(if prefix.is_empty() { "..." } else { ", ..." });
            }
            match rest {
                Rest::Closed => {}
                Rest::Implicit => out.push_str("unknown[]"),
                Rest::Open(value) => {
                    out.push_str(if value.recursive { "" } else { "Array<" });
                    write_type(out, value, scope);
                    out.push_str(if value.recursive { "[]" } else { ">" });
                }
            }
            out.push(']');
        }
        Kind::Object { fields, rest } => {
            out.push_str("{ ");
            let fields = fields
                .iter()
                .map(|field| (&field.name, field.required, &field.value));
            write_fields(out, fields.clone(), scope);
            if !matches!(rest, Rest::Closed) {
                out.push_str(if fields.len() > 0 { " " } else { "" });
                out.push_str("[key: string]: ");
                match rest {
                    Rest::Open(value) if fields.len() == 0 => write_type(out, value, scope),
                    _ => out.push_str("unknown"),
                }
                out.push(';');
            }
            out.push_str(" }");
        }
    }
}

fn write_fields<'t>(
    out: &mut String,
    fields: impl Iterator<Item = (&'t String, bool, &'t Type)>,
    scope: &Scope,
) {
    for (i, (name, required, value)) in fields.enumerate() {
        out.push_str(if i > 0 { " " } else { "" });
        out.push_str(&quoted(name));
        out.push_str(if required { ": " } else { "?: " });
        write_type(out, value, scope);
        out.push(';');
    }
}

fn interfaces<'c>(
    catalogs: impl IntoIterator<Item = (&'c String, &'c Catalog)>,
    scope: &mut Scope,
    names: [&str; 4],
) -> String {
    let mut out = String::new();
    let mut exports = names.map(|name| format!("export interface {name} {{\n"));
    for (binding, tools) in catalogs {
        for export in &mut exports {
            let _ = writeln!(export, "  {}: {{", quoted(binding));
        }
        scope.name_declarations(binding, tools);
        for (name, tool) in tools {
            let shapes = [Some(&tool.input), tool.structured.then_some(&tool.output)];
            for (index, shape) in shapes.into_iter().flatten().enumerate() {
                for &id in &shape.declared {
                    let _ = write!(out, "export type {} = ", scope.name(id));
                    write_type(&mut out, &scope.declarations[id].value, scope);
                    out.push_str(";\n");
                }
                let _ = write!(exports[index], "    {}: ", quoted(name));
                write_type(&mut exports[index], &shape.value, scope);
                let named = shape.named.iter().map(|(name, value)| (name, true, value));
                let _ = write!(exports[index + 2], "    {}: {{ ", quoted(name));
                write_fields(&mut exports[index + 2], named, scope);
                exports[index].push_str(";\n");
                exports[index + 2].push_str(" };\n");
            }
        }
        for export in &mut exports {
            export.push_str("  };\n");
        }
    }
    let exports = exports
        .iter()
        .zip(names)
        .filter(|(_, name)| !name.is_empty());
    exports.fold(out, |out, (export, _)| out + export + "}\n")
}

pub fn package(
    runtime: Runtime,
    [tools, resources, events]: [&BTreeMap<String, Catalog>; 3],
    caller: &str,
    contracts: &str,
    declarations: &[Declaration],
) -> Vec<(&'static str, String)> {
    let scope = &mut Scope::new(declarations, Allocator::default());
    let mut interfaces_of = interfaces(
        tools,
        scope,
        ["Inputs", "Outputs", "InputTypes", "OutputTypes"],
    );
    if let Runtime::Node {
        own: Some((alias, own)),
    } = &runtime
    {
        interfaces_of += &interfaces([(*alias, *own)], scope, ["OwnInputs", "", "", ""]);
    }
    interfaces_of += &interfaces(resources, scope, ["", "Resources", "", ""]);
    interfaces_of += &interfaces(events, scope, ["EventArguments", "EventData", "", ""]);
    let path = quoted(match runtime {
        Runtime::Node { .. } => "holon-sh/runtime",
        Runtime::Browser { .. } => "holon-ui/runtime",
    });
    let (mut types, mut imports) = (String::new(), "bindApps".to_string());
    let (mut apps, mut created, mut declared) = (String::new(), String::new(), String::new());
    match runtime {
        Runtime::Node { own } => {
            types.push_str(", ToolCall");
            imports = "createApps as create, bindApps".to_string();
            created = "export const apps = create(identity, contracts);\n".to_string();
            if let Some((alias, _)) = own {
                let own = quoted(alias);
                types.push_str(", OwnClient");
                imports.push_str(", ownClient");
                apps = format!(" & {{ readonly {own}: OwnClient<OwnInputs[{own}]> }}");
                created = format!(
                    "export const apps = Object.freeze({{ __proto__: null, ...create(identity, contracts), {own}: ownClient({own}) }});\n"
                );
            }
            declared = "export type { ToolCall };\nexport declare const apps: Apps;\n".to_string();
        }
        Runtime::Browser {
            own: Some(alias),
            endpoint,
        } => {
            let (own, endpoint) = (quoted(alias), quoted(endpoint));
            imports.push_str(", connect as open");
            created = format!(
                "export const connect = options => open({{ identity, contracts, own: {own}, endpoint: {endpoint} }}, options);\n"
            );
            declared =
                format!("export declare const connect: import({path}).Connect<Apps[{own}]>;\n");
        }
        Runtime::Browser { own: None, .. } => {}
    }
    let module = format!(
        "import {{ {imports} }} from {path};
export {{ ToolCallError }} from {path};
const [identity, contracts] = JSON.parse({});
export function createApps(bindings,options){{return bindApps(identity,contracts,bindings,options)}}
{created}",
        quoted(&format!("[{caller},{contracts}]"))
    );
    let declarations = format!(
        "import type {{ ToolClient, EndpointBinding, CreateOptions{types} }} from {path};
export {{ ToolCallError }} from {path};
{interfaces_of}{EVENT_TYPES}
export type Apps = {{ readonly [A in keyof Inputs]: ToolClient<Inputs[A], Outputs[A], Resources[A], Events[A]> }}{apps};
{declared}{BINDING_TYPES}"
    );
    vec![("index.mjs", module), ("index.d.mts", declarations)]
}
