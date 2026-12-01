use std::fmt::Write;

use crate::json::{quoted, write_string};
use crate::names::Allocator;
use crate::schema::{Basic, Kind, Rest};
use crate::share::{Catalog, Declaration, Scope, Type};

const BINDING_TYPES: &str = "export type { EndpointBinding, CreateOptions };
export declare function createApps<K extends keyof Inputs>(bindings: { [A in K]: EndpointBinding }, options?: CreateOptions): Pick<Apps,K>;
";

const APP_TYPES: &str = "export type Events = { readonly [A in keyof EventArguments]: { [K in keyof EventArguments[A]]: { arguments: EventArguments[A][K]; data: K extends keyof EventData[A] ? EventData[A][K] : unknown } } };

export type Apps = { readonly [A in keyof Inputs]: ToolClient<Inputs[A], Outputs[A], Resources[A], Events[A]> }";

const CREATE_APPS: &str = "]\");
export function createApps(bindings,options){return bindApps(identity,contracts,bindings,options)}
";

#[derive(Clone, Copy)]
pub enum Runtime<'r> {
    Node {
        own: Option<&'r (String, Catalog)>,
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
                out.push_str(if i as i64 >= **min { "?" } else { "" });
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

fn interfaces(
    out: &mut String,
    catalogs: &[(String, Catalog)],
    scope: &mut Scope,
    names: [&str; 4],
) {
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
                    write_type(out, &scope.declarations[id].value, scope);
                    out.push_str(";\n");
                }
                let name = quoted(name);
                if !names[index].is_empty() {
                    let _ = write!(exports[index], "    {name}: ");
                    write_type(&mut exports[index], &shape.value, scope);
                    exports[index].push_str(";\n");
                }
                if !names[index + 2].is_empty() {
                    let named = shape.named.iter().map(|(name, value)| (name, true, value));
                    let _ = write!(exports[index + 2], "    {name}: {{ ");
                    write_fields(&mut exports[index + 2], named, scope);
                    exports[index + 2].push_str(" };\n");
                }
            }
        }
        for export in &mut exports {
            export.push_str("  };\n");
        }
    }
    for (export, name) in exports.into_iter().zip(names) {
        if !name.is_empty() {
            out.push_str(&export);
            out.push_str("}\n");
        }
    }
}

pub fn package(
    marker: &str,
    runtime: Runtime,
    [tools, resources, events]: [&[(String, Catalog)]; 3],
    payload: String,
    declarations: &[Declaration],
) -> Vec<(&'static str, String)> {
    let path = match runtime {
        Runtime::Node { .. } => "\"holon-sh/runtime\"",
        Runtime::Browser { .. } => "\"holon-ui/runtime\"",
    };
    let (mut types, mut imports) = ("", "bindApps");
    let (mut apps, mut created, mut declared) = (String::new(), String::new(), String::new());
    match runtime {
        Runtime::Node { own } => {
            types = ", ToolCall";
            imports = "createApps as create, bindApps";
            created.push_str("export const apps = create(identity, contracts);\n");
            declared.push_str("export type { ToolCall };\nexport declare const apps: Apps;\n");
            if let Some((alias, _)) = own {
                let own = quoted(alias);
                types = ", ToolCall, OwnClient";
                imports = "createApps as create, bindApps, ownClient";
                apps = format!(" & {{ readonly {own}: OwnClient<OwnInputs[{own}]> }}");
                created = format!(
                    "export const apps = Object.freeze({{ __proto__: null, ...create(identity, contracts), {own}: ownClient({own}) }});\n"
                );
            }
        }
        Runtime::Browser {
            own: Some(alias),
            endpoint,
        } => {
            let (own, endpoint) = (quoted(alias), quoted(endpoint));
            imports = "bindApps, connect as open";
            created = format!(
                "export const connect = options => open({{ identity, contracts, own: {own}, endpoint: {endpoint} }}, options);\n"
            );
            declared =
                format!("export declare const connect: import({path}).Connect<Apps[{own}]>;\n");
        }
        Runtime::Browser { own: None, .. } => {}
    }
    let mut module = format!(
        "{marker}import {{ {imports} }} from {path};
export {{ ToolCallError }} from {path};
const [identity, contracts] = JSON.parse("
    );
    module.reserve_exact(payload.len() * 3 / 2 + CREATE_APPS.len() + created.len());
    write_string(&mut module, &payload);
    drop(payload);
    module.pop();
    module.push_str(CREATE_APPS);
    module.push_str(&created);
    let scope = &mut Scope::new(declarations, Allocator::default());
    let mut out = format!(
        "{marker}import type {{ ToolClient, EndpointBinding, CreateOptions{types} }} from {path};
export {{ ToolCallError }} from {path};
"
    );
    interfaces(
        &mut out,
        tools,
        scope,
        ["Inputs", "Outputs", "InputTypes", "OutputTypes"],
    );
    if let Runtime::Node { own: Some(own) } = runtime {
        interfaces(
            &mut out,
            std::slice::from_ref(own),
            scope,
            ["OwnInputs", "", "", ""],
        );
    }
    interfaces(&mut out, resources, scope, ["", "Resources", "", ""]);
    interfaces(
        &mut out,
        events,
        scope,
        ["EventArguments", "EventData", "", ""],
    );
    for text in [APP_TYPES, &apps, ";\n", &declared, BINDING_TYPES] {
        out.push_str(text);
    }
    vec![("index.d.mts", out), ("index.mjs", module)]
}
