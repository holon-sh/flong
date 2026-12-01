use std::collections::BTreeMap;
use std::fmt::{self, Write};

use crate::json::quoted;
use crate::names::Allocator;
use crate::schema::LiteralKind;
use crate::share::{Catalog, Declarations, Field, Rest, Scope, Type};
use crate::text::Text;

pub const MODULE: &str = "index.mjs";
pub const DECLARATIONS: &str = "index.d.mts";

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

fn write_type(out: &mut Text, value: &Type, scope: &Scope) -> fmt::Result {
    match value {
        Type::Declared(id) => out.push_str(scope.name(*id)),
        Type::Unknown => out.push_str("unknown"),
        Type::Never => out.push_str("never"),
        Type::String => out.push_str("string"),
        Type::Integer | Type::Number => out.push_str("number"),
        Type::Boolean => out.push_str("boolean"),
        Type::File => out.push_str("Blob"),
        Type::Null => out.push_str("null"),
        Type::Literal { literal, .. } if literal.kind == LiteralKind::Composite => {
            out.push_str("unknown")
        }
        Type::Literal { literal, .. } => out.push_str(&literal.json),
        Type::Array(item) => {
            out.push_str("Array<")?;
            write_type(out, item, scope)?;
            out.push('>')
        }
        Type::Union(items) if items.is_empty() => out.push_str("never"),
        Type::Union(items) => write_list(out, items, " | ", scope),
        Type::Intersection(items) if items.is_empty() => out.push_str("unknown"),
        Type::Intersection(items) => write_list(out, items, " & ", scope),
        Type::Tuple { prefix, min, rest } => {
            out.push('[')?;
            for (i, item) in prefix.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ")?;
                }
                write_type(out, item, scope)?;
                if i as i64 >= *min {
                    out.push('?')?;
                }
            }
            let separator = if prefix.is_empty() { "..." } else { ", ..." };
            match rest {
                Rest::Closed => {}
                Rest::Implicit => {
                    out.push_str(separator)?;
                    out.push_str("unknown[]")?;
                }
                Rest::Open {
                    value,
                    recursive: true,
                } => {
                    out.push_str(separator)?;
                    write_type(out, value, scope)?;
                    out.push_str("[]")?;
                }
                Rest::Open {
                    value,
                    recursive: false,
                } => {
                    out.push_str(separator)?;
                    out.push_str("Array<")?;
                    write_type(out, value, scope)?;
                    out.push('>')?;
                }
            }
            out.push(']')
        }
        Type::Object { fields, rest } => {
            out.push_str("{ ")?;
            for (i, field) in fields.iter().enumerate() {
                if i > 0 {
                    out.push(' ')?;
                }
                out.push_str(&quoted(&field.name))?;
                if !field.required {
                    out.push('?')?;
                }
                out.push_str(": ")?;
                write_type(out, &field.value, scope)?;
                out.push(';')?;
            }
            if !matches!(rest, Rest::Closed) {
                if !fields.is_empty() {
                    out.push(' ')?;
                }
                out.push_str("[key: string]: ")?;
                match rest {
                    Rest::Open { value, .. } if fields.is_empty() => write_type(out, value, scope)?,
                    Rest::Open { .. } | Rest::Implicit | Rest::Closed => out.push_str("unknown")?,
                }
                out.push(';')?;
            }
            out.push_str(" }")
        }
    }
}

fn write_list(out: &mut Text, items: &[Type], separator: &str, scope: &Scope) -> fmt::Result {
    out.push('(')?;
    for (i, item) in items.iter().enumerate() {
        if i > 0 {
            out.push_str(separator)?;
        }
        write_type(out, item, scope)?;
    }
    out.push(')')
}

fn interfaces<'c>(
    catalogs: impl IntoIterator<Item = (&'c String, &'c Catalog)>,
    scope: &mut Scope,
    names: [&str; 4],
) -> Result<String, fmt::Error> {
    let mut out = scope.room.text();
    let mut exports = names.map(|name| (!name.is_empty()).then(|| scope.room.text()));
    for (binding, tools) in catalogs {
        for export in exports.iter_mut().flatten() {
            writeln!(export, "  {}: {{", quoted(binding))?;
        }
        scope.name_declarations(binding, tools);
        for (name, tool) in tools {
            for (index, shape) in [&tool.input, &tool.output].into_iter().enumerate() {
                if index == 1 && !tool.structured {
                    continue;
                }
                for &id in &shape.declared {
                    write!(out, "export type {} = ", scope.name(id))?;
                    write_type(&mut out, &scope.declarations[id].value, scope)?;
                    out.push_str(";\n")?;
                }
                let named = shape.named.iter().map(|(name, value)| Field {
                    name: name.clone(),
                    value: value.clone(),
                    required: true,
                });
                let definitions = Type::object(named.collect(), Rest::Closed);
                for (i, value) in [&shape.value, &definitions].into_iter().enumerate() {
                    let Some(export) = &mut exports[index + 2 * i] else {
                        continue;
                    };
                    write!(export, "    {}: ", quoted(name))?;
                    write_type(export, value, scope)?;
                    export.push_str(";\n")?;
                }
            }
        }
        for export in exports.iter_mut().flatten() {
            export.push_str("  };\n")?;
        }
    }
    let mut out = out.keep();
    for (export, name) in exports.into_iter().zip(names) {
        if let Some(export) = export {
            let _ = writeln!(out, "export interface {name} {{\n{}}}", export.keep());
        }
    }
    Ok(out)
}

pub fn package(
    runtime: Runtime,
    tools: &BTreeMap<String, Catalog>,
    resources: &BTreeMap<String, Catalog>,
    events: &BTreeMap<String, Catalog>,
    caller: &str,
    contracts: &str,
    declarations: &Declarations,
) -> Result<Vec<(&'static str, String)>, fmt::Error> {
    let mut scope = Scope::new(declarations, Allocator::default());
    let mut tools = interfaces(
        tools,
        &mut scope,
        ["Inputs", "Outputs", "InputTypes", "OutputTypes"],
    )?;
    if let Runtime::Node {
        own: Some((alias, own)),
    } = &runtime
    {
        tools += &interfaces([(*alias, *own)], &mut scope, ["OwnInputs", "", "", ""])?;
    }
    let resources = interfaces(resources, &mut scope, ["", "Resources", "", ""])?;
    let events =
        interfaces(events, &mut scope, ["EventArguments", "EventData", "", ""])? + EVENT_TYPES;
    let path = quoted(match runtime {
        Runtime::Node { .. } => "holon-sh/runtime",
        Runtime::Browser { .. } => "holon-ui/runtime",
    });
    let mut types = "ToolClient, EndpointBinding, CreateOptions".to_string();
    let mut apps = "export type Apps = { readonly [A in keyof Inputs]: ToolClient<Inputs[A], Outputs[A], Resources[A], Events[A]> }".to_string();
    let mut module = format!(
        "const [identity, contracts] = JSON.parse({});\nexport function createApps(bindings,options){{return bindApps(identity,contracts,bindings,options)}}\n",
        quoted(&format!("[{caller},{contracts}]"))
    );
    let mut imports = "bindApps".to_string();
    let mut declared = String::new();
    match runtime {
        Runtime::Node { own } => {
            types.push_str(", ToolCall");
            imports = "createApps as create, bindApps".to_string();
            let mut created = "create(identity, contracts)".to_string();
            if let Some((alias, _)) = own {
                let own = quoted(alias);
                types.push_str(", OwnClient");
                let _ = write!(apps, " & {{ readonly {own}: OwnClient<OwnInputs[{own}]> }}");
                created = format!(
                    "Object.freeze({{ __proto__: null, ...create(identity, contracts), {own}: ownClient({own}) }})"
                );
                imports.push_str(", ownClient");
            }
            let _ = writeln!(module, "export const apps = {created};");
            declared = "export type { ToolCall };\nexport declare const apps: Apps;\n".to_string();
        }
        Runtime::Browser {
            own: Some(alias),
            endpoint,
        } => {
            let own = quoted(alias);
            imports.push_str(", connect as open");
            let _ = writeln!(
                module,
                "export const connect = options => open({{ identity, contracts, own: {own}, endpoint: {} }}, options);",
                quoted(endpoint)
            );
            declared =
                format!("export declare const connect: import({path}).Connect<Apps[{own}]>;\n");
        }
        Runtime::Browser { own: None, .. } => {}
    }
    let header = format!(
        "import type {{ {types} }} from {path};\nexport {{ ToolCallError }} from {path};\n{tools}{resources}{events}\n{apps};\n"
    );
    Ok(vec![
        (
            MODULE,
            format!(
                "import {{ {imports} }} from {path};\nexport {{ ToolCallError }} from {path};\n{module}"
            ),
        ),
        (DECLARATIONS, header + &declared + BINDING_TYPES),
    ])
}
