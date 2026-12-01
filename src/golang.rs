use std::collections::BTreeMap;
use std::fmt::{self, Write};

use crate::contract::{Contract, Schema};
use crate::json::{encode, quoted};
use crate::names::{Allocator, type_identifier};
use crate::quote::quote;
use crate::schema::LiteralKind;
use crate::share::{Catalog, Declarations, Field, Rest, Scope, Type};
use crate::text::Text;

const RAW_MESSAGE: &str = "json.RawMessage";

fn composite(value: &Type) -> bool {
    matches!(value, Type::Array(_) | Type::Object { .. })
}

pub fn go_struct<'n>(mut names: impl ExactSizeIterator<Item = &'n str>, open: bool) -> bool {
    names.len() > 0
        && !open
        && names.all(|name| {
            name != "-"
                && !name.is_empty()
                && name.bytes().all(|b| {
                    b.is_ascii_alphanumeric() || b" !#$%&()*+./:;<=>?@[]^_{|}~-".contains(&b)
                })
        })
}

fn unwrap(mut value: &Type) -> &Type {
    while let Type::Union(items) | Type::Intersection(items) = value
        && let [only] = items.as_slice()
    {
        value = only;
    }
    value
}

fn type_name<'s>(value: &Type, scope: &'s Scope) -> &'s str {
    match value {
        Type::Declared(id) => {
            let declaration = &scope.declarations[*id];
            if declaration.cyclic && !composite(&declaration.value) {
                RAW_MESSAGE
            } else {
                scope.name(*id)
            }
        }
        Type::String => "string",
        Type::Integer | Type::Number => "json.Number",
        Type::Boolean => "bool",
        Type::Literal { literal, .. } => match literal.kind {
            LiteralKind::String => "string",
            LiteralKind::Number => "json.Number",
            LiteralKind::Bool(_) => "bool",
            LiteralKind::Null | LiteralKind::Composite => RAW_MESSAGE,
        },
        Type::Unknown
        | Type::Never
        | Type::Null
        | Type::File
        | Type::Array(_)
        | Type::Tuple { .. }
        | Type::Object { .. }
        | Type::Union(_)
        | Type::Intersection(_) => RAW_MESSAGE,
    }
}

fn raw_json(value: &Type, scope: &Scope) -> bool {
    let declarations = scope.declarations;
    let mut value = value;
    while let Type::Declared(id) = value
        && !declarations[*id].cyclic
    {
        value = &declarations[*id].value;
    }
    let value = unwrap(value);
    !composite(value) && type_name(value, scope) == RAW_MESSAGE
}

fn write_type(out: &mut Text, value: &Type, scope: &Scope) -> fmt::Result {
    let value = unwrap(value);
    match value {
        Type::Array(item) => {
            out.push_str("[]")?;
            write_type(out, item, scope)
        }
        Type::Object { fields, rest }
            if go_struct(
                fields.iter().map(|field| field.name.as_str()),
                matches!(rest, Rest::Open { .. }),
            ) =>
        {
            write_struct(out, fields, scope)
        }
        Type::Object { fields, rest } => {
            out.push_str("map[string]")?;
            match rest {
                Rest::Open { value, .. } if fields.is_empty() => write_type(out, value, scope),
                Rest::Open { .. } | Rest::Implicit | Rest::Closed => out.push_str(RAW_MESSAGE),
            }
        }
        Type::Unknown
        | Type::Never
        | Type::String
        | Type::Integer
        | Type::Number
        | Type::Boolean
        | Type::Null
        | Type::Literal { .. }
        | Type::Tuple { .. }
        | Type::Union(_)
        | Type::Intersection(_)
        | Type::Declared(_)
        | Type::File => out.push_str(type_name(value, scope)),
    }
}

fn write_struct(out: &mut Text, fields: &[Field], scope: &Scope) -> fmt::Result {
    let mut names = Allocator::default();
    out.push_str("struct {\n")?;
    for field in fields {
        let mut tag = field.name.clone();
        if !field.required {
            tag.push_str(",omitempty");
        }
        out.push('\t')?;
        out.push_str(&names.unique(&type_identifier(&field.name)))?;
        out.push(' ')?;
        let pointer = !field.required
            || matches!(field.value, Type::Declared(id) if scope.declarations[id].cyclic);
        if pointer && !raw_json(&field.value, scope) {
            out.push('*')?;
        }
        write_type(out, &field.value, scope)?;
        out.push(' ')?;
        out.push_str(&quoted(&format!("json:{}", quoted(&tag))))?;
        out.push('\n')?;
    }
    out.push('}')
}

fn write_declaration(
    out: &mut Text,
    name: &str,
    value: &Type,
    defined: bool,
    scope: &Scope,
) -> fmt::Result {
    out.push_str("type ")?;
    out.push_str(name)?;
    out.push(' ')?;
    if !defined {
        out.push_str("= ")?;
    }
    write_type(out, value, scope)?;
    out.push_str("\n\n")
}

fn schema_literal(schema: &Schema) -> String {
    quote(&encode(schema.value()))
}

pub fn package(
    catalogs: &BTreeMap<String, Catalog>,
    contracts: &BTreeMap<String, Contract>,
    declarations: &Declarations,
) -> Result<Vec<(&'static str, String)>, fmt::Error> {
    let mut scope = Scope::new(declarations, Allocator::default());
    let (mut types, mut source) = (scope.room.text(), String::new());
    for (binding, tools) in catalogs {
        let client = scope.names.unique(&type_identifier(binding));
        let mut method_names = Allocator::reserving(&["CallTool", "Prepare"]);
        scope.name_declarations(binding, tools);
        let mut methods = String::new();
        let _ = write!(
            source,
            "\nvar {client} = _{client}{{_dependency: &holon.Dependency{{Name: {}, Tools: map[string]holon.ToolSchema{{",
            quote(binding)
        );
        if !tools.is_empty() {
            source.push('\n');
        }
        for (name, tool) in tools {
            let schema = &contracts[binding].tools[name];
            let method = method_names.unique(&type_identifier(name));
            let symbols = [
                scope.names.unique(&format!("{client}{method}Input")),
                scope.names.unique(&format!("{client}{method}Output")),
            ];
            for (shape, symbol) in [&tool.input, &tool.output].into_iter().zip(&symbols) {
                for &id in &shape.declared {
                    let declaration = &declarations[id];
                    write_declaration(
                        &mut types,
                        scope.name(id),
                        &declaration.value,
                        declaration.cyclic && composite(&declaration.value),
                        &scope,
                    )?;
                }
                write_declaration(&mut types, symbol, &shape.value, false, &scope)?;
            }
            let output = schema
                .output
                .as_ref()
                .map_or_else(|| "\"\"".to_string(), schema_literal);
            let _ = write!(
                source,
                "\t{}: {{\n\t\tInput:  {},\n\t\tOutput: {output},\n\t}},\n",
                quote(name),
                schema_literal(&schema.input)
            );
            let [input, output] = &symbols;
            let _ = write!(
                methods,
                "\nfunc (client _{client}) {method}(ctx context.Context, input {input}) ({output}, error) {{\n\treturn holon.Call[{output}](ctx, client._dependency, {}, input)\n}}\n",
                quote(name)
            );
            let _ = write!(
                methods,
                "\nfunc (_prepare{client}) {method}(input {input}) holon.ToolCall {{\n\treturn holon.ToolCall{{App: {}, Name: {}, Arguments: input}}\n}}\n",
                quote(binding),
                quote(name)
            );
        }
        let _ = write!(
            source,
            "}}}}}}\n\ntype _{client} struct {{\n\t*_dependency\n\tPrepare _prepare{client}\n}}\n\ntype _prepare{client} struct{{}}\n{methods}"
        );
    }
    let mut imports = Vec::new();
    if catalogs.values().any(|tools| !tools.is_empty()) {
        imports.push("\t\"context\"\n".to_string());
    }
    if !catalogs.is_empty() {
        imports.push("\tholon \"github.com/holon-sh/sdk-go\"\n".to_string());
        source = format!("\ntype _dependency = holon.Dependency\n{source}");
    }
    let header = if imports.is_empty() {
        String::new()
    } else {
        format!("\nimport (\n{})\n", imports.join("\n"))
    };
    let mut types = types.keep();
    if types.contains("json.") {
        types = format!("import \"encoding/json\"\n\n{types}");
    }
    Ok(vec![
        ("types.go", format!("package holon\n\n{types}")),
        ("clients.go", format!("package holon\n{header}{source}")),
    ])
}
