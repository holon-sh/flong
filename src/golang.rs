use std::collections::BTreeMap;
use std::fmt::Write;

use crate::contract::Contract;
use crate::json::{Value, encode, quoted};
use crate::names::{Allocator, type_identifier};
use crate::quote::{quote, write_quoted};
use crate::schema::{Basic, Field, Kind, Rest};
use crate::share::{Catalog, Declaration, Scope, Type};

const RAW_MESSAGE: &str = "json.RawMessage";

fn composite(value: &Type) -> bool {
    matches!(&value.kind, Kind::Array(_) | Kind::Object { .. })
}

pub fn go_struct<T>(kind: &Kind<T>) -> bool {
    let tag = |b: u8| b.is_ascii_alphanumeric() || b" !#$%&()*+./:;<=>?@[]^_{|}~-".contains(&b);
    let tagged = |name: &String| name != "-" && !name.is_empty() && name.bytes().all(tag);
    match kind {
        Kind::Object {
            rest: Rest::Open(_),
            ..
        } => false,
        Kind::Object { fields, .. } => {
            !fields.is_empty() && fields.iter().all(|field| tagged(&field.name))
        }
        _ => false,
    }
}

fn unwrap(mut value: &Type) -> &Type {
    while let Kind::Union(items) | Kind::Intersection(items) = &value.kind
        && let [only] = items.as_slice()
    {
        value = only;
    }
    value
}

fn type_name<'s>(value: &Type, scope: &'s Scope) -> &'s str {
    match &value.kind {
        Kind::Declared(id) => {
            let declaration = &scope.declarations[*id];
            let raw = declaration.cyclic && !composite(&declaration.value);
            if raw { RAW_MESSAGE } else { scope.name(*id) }
        }
        Kind::Basic(Basic::String) => "string",
        Kind::Basic(Basic::Integer | Basic::Number) => "json.Number",
        Kind::Basic(Basic::Boolean) => "bool",
        Kind::Literal(json) => match json.as_bytes()[0] {
            b'"' => "string",
            b't' | b'f' => "bool",
            b'n' | b'[' | b'{' => RAW_MESSAGE,
            _ => "json.Number",
        },
        _ => RAW_MESSAGE,
    }
}

fn raw_json<'d>(mut value: &'d Type, scope: &Scope<'d>) -> bool {
    while let Kind::Declared(id) = &value.kind
        && !scope.declarations[*id].cyclic
    {
        value = &scope.declarations[*id].value;
    }
    let value = unwrap(value);
    !composite(value) && type_name(value, scope) == RAW_MESSAGE
}

fn write_type(out: &mut String, value: &Type, scope: &Scope) {
    let value = unwrap(value);
    match &value.kind {
        Kind::Array(item) => {
            out.push_str("[]");
            write_type(out, item, scope);
        }
        Kind::Object { fields, .. } if go_struct(&value.kind) => write_struct(out, fields, scope),
        Kind::Object { fields, rest } => {
            out.push_str("map[string]");
            match rest {
                Rest::Open(value) if fields.is_empty() => write_type(out, value, scope),
                _ => out.push_str(RAW_MESSAGE),
            }
        }
        _ => out.push_str(type_name(value, scope)),
    }
}

fn write_struct(out: &mut String, fields: &[Field<Type>], scope: &Scope) {
    let mut names = Allocator::default();
    out.push_str("struct {\n");
    for Field {
        name,
        value,
        required,
    } in fields
    {
        let cyclic = matches!(&value.kind, Kind::Declared(id) if scope.declarations[*id].cyclic);
        let pointer = (cyclic || !required) && !raw_json(value, scope);
        let identifier = names.unique(&type_identifier(name));
        let _ = write!(out, "\t{identifier} {}", if pointer { "*" } else { "" });
        write_type(out, value, scope);
        let tag = quoted(&format!(
            "{name}{}",
            if *required { "" } else { ",omitempty" }
        ));
        let _ = writeln!(out, " {}", quoted(&format!("json:{tag}")));
    }
    out.push('}');
}

fn write_declaration(out: &mut String, name: &str, alias: &str, value: &Type, scope: &Scope) {
    let _ = write!(out, "type {name} {alias}");
    write_type(out, value, scope);
    out.push_str("\n\n");
}

fn write_schema(out: &mut String, schema: Option<Value>) {
    match schema {
        Some(schema) => write_quoted(out, &encode(&schema), false),
        None => out.push_str("\"\""),
    }
}

pub fn package(
    marker: &str,
    catalogs: &[(String, Catalog)],
    contracts: BTreeMap<String, Contract>,
    declarations: &[Declaration],
) -> Vec<(&'static str, String)> {
    let mut scope = Scope::new(declarations, Allocator::default());
    let called = catalogs.iter().any(|(_, tools)| !tools.is_empty());
    let mut types = format!("{marker}package holon\n\n");
    let prefix = types.len();
    let mut source = format!("{marker}package holon\n");
    if !catalogs.is_empty() {
        let _ = write!(
            source,
            "\nimport (\n{}\tholon \"github.com/holon-sh/sdk-go\"\n)\n\ntype _dependency = holon.Dependency\n",
            if called { "\t\"context\"\n\n" } else { "" }
        );
    }
    for ((binding, tools), (_, [schemas, ..])) in catalogs.iter().zip(contracts) {
        let client = scope.names.unique(&type_identifier(binding));
        let mut method_names = Allocator::reserving(&["CallTool", "Prepare"]);
        scope.name_declarations(binding, tools);
        let mut methods = String::new();
        let app = quote(binding);
        let _ = write!(
            source,
            "\nvar {client} = _{client}{{_dependency: &holon.Dependency{{Name: {app}, Tools: map[string]holon.ToolSchema{{{}",
            if tools.is_empty() { "" } else { "\n" }
        );
        for ((name, tool), (_, [schema, result])) in tools.iter().zip(schemas) {
            let method = method_names.unique(&type_identifier(name));
            let input = scope.names.unique(&format!("{client}{method}Input"));
            let output = scope.names.unique(&format!("{client}{method}Output"));
            for (shape, symbol) in [(&tool.input, &input), (&tool.output, &output)] {
                for &id in &shape.declared {
                    let Declaration { cyclic, value, .. } = &declarations[id];
                    let alias = if *cyclic && composite(value) {
                        ""
                    } else {
                        "= "
                    };
                    write_declaration(&mut types, scope.name(id), alias, value, &scope);
                }
                write_declaration(&mut types, symbol, "= ", &shape.value, &scope);
            }
            let name = quote(name);
            let _ = write!(source, "\t{name}: {{\n\t\tInput:  ");
            write_schema(&mut source, schema);
            source.push_str(",\n\t\tOutput: ");
            write_schema(&mut source, result);
            source.push_str(",\n\t},\n");
            let _ = write!(
                methods,
                "
func (client _{client}) {method}(ctx context.Context, input {input}) ({output}, error) {{
\treturn holon.Call[{output}](ctx, client._dependency, {name}, input)
}}

func (_prepare{client}) {method}(input {input}) holon.ToolCall {{
\treturn holon.ToolCall{{App: {app}, Name: {name}, Arguments: input}}
}}
"
            );
        }
        let _ = write!(
            source,
            "}}}}}}\n\ntype _{client} struct {{\n\t*_dependency\n\tPrepare _prepare{client}\n}}\n\ntype _prepare{client} struct{{}}\n{methods}"
        );
    }
    if types[prefix..].contains("json.") {
        types.insert_str(prefix, "import \"encoding/json\"\n\n");
    }
    vec![("clients.go", source), ("types.go", types)]
}
