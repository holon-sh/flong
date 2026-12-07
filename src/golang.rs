use std::fmt::Write;
use std::slice;

use crate::generate::Files;
use crate::hints::legend;
use crate::json::{Value, encode, quoted};
use crate::names::{
    Allocator, Map, method_identifier, server_identifier, type_identifier, unusable,
};
use crate::schema::{self, Kind as Schema, LiteralKind, Parsed};
use crate::share::{
    Catalog, Declaration, DeclarationId, Declarations, Field, Merged, Rest, Returns, Scope, Type,
};
use crate::tools::{Doc, Refusal, Tools, doc, hint_section, paragraphs, plain, section};

const RAW_MESSAGE: &str = "json.RawMessage";

const UNUSABLE_PACKAGES: [&str; 28] = [
    "break",
    "case",
    "chan",
    "const",
    "continue",
    "default",
    "defer",
    "documentation",
    "else",
    "fallthrough",
    "for",
    "func",
    "go",
    "goto",
    "if",
    "import",
    "init",
    "interface",
    "main",
    "map",
    "package",
    "range",
    "return",
    "select",
    "struct",
    "switch",
    "type",
    "var",
];

const OPTIONAL: &str = "
type Optional[T any] struct {
	Set   bool
	Value *T
}

func (o Optional[T]) IsZero() bool {
	return !o.Set
}

func (o Optional[T]) MarshalJSON() ([]byte, error) {
	return json.Marshal(o.Value)
}

func (o *Optional[T]) UnmarshalJSON(data []byte) error {
	o.Set = true
	return json.Unmarshal(data, &o.Value)
}
";

const CALLER: &str = "type Caller interface {
	CallTool(context.Context, *mcp.CallToolParams) (*mcp.CallToolResult, error)
}
";

const CLIENT: &str = r#"type Client struct {
	Caller Caller
}

type Error struct {
	Tool   string
	Result *mcp.CallToolResult
}

func (e *Error) Error() string {
	message := e.Tool + ": tool error"
	if e.Result.NeedsInput() {
		message = e.Tool + ": input required"
	}
	if text := Text(e.Result); text != "" {
		message += ": " + text
	}
	return message
}

// Text joins the text blocks of a tool's result with newlines. A tool without
// an output schema declares no format for its text, so parsing it is up to
// the program.
func Text(result *mcp.CallToolResult) string {
	var texts []string
	for _, content := range result.Content {
		if text, ok := content.(*mcp.TextContent); ok {
			texts = append(texts, text.Text)
		}
	}
	return strings.Join(texts, "\n")
}
"#;

const CALL: &str = "
func call(ctx context.Context, caller Caller, name string, input any) (*mcp.CallToolResult, error) {
	result, err := caller.CallTool(ctx, &mcp.CallToolParams{Name: name, Arguments: input})
	if err != nil {
		return nil, err
	}
	if result.IsError || result.NeedsInput() {
		return nil, &Error{Tool: name, Result: result}
	}
	return result, nil
}
";

const STRUCTURED_CONTENT: &str = r#"
func structuredContent(name string, result *mcp.CallToolResult) ([]byte, error) {
	data, err := json.Marshal(result.StructuredContent)
	if err == nil && string(data) == "null" {
		err = fmt.Errorf("%s: no structured content", name)
	}
	return data, err
}
"#;

const STRUCTURED: &str = r#"
func structured[Output any](ctx context.Context, caller Caller, name string, input any) (Output, error) {
	var output Output
	result, err := call(ctx, caller, name, input)
	if err != nil {
		return output, err
	}
	data, err := structuredContent(name, result)
	if err != nil {
		return output, err
	}
	return output, json.Unmarshal(data, &output)
}
"#;

const WHOLE: &str = r#"
func whole(ctx context.Context, caller Caller, name string, input any) (*mcp.CallToolResult, error) {
	result, err := call(ctx, caller, name, input)
	if err != nil {
		return nil, err
	}
	if _, err := structuredContent(name, result); err != nil {
		return nil, err
	}
	return result, nil
}
"#;

#[derive(Clone, Copy, PartialEq)]
enum Form {
    Value,
    Nilable,
    Raw,
}

#[derive(Clone, Copy)]
struct Kind {
    form: Form,
    nullable: bool,
    cyclic: bool,
}

impl Kind {
    fn pointer(&self) -> &'static str {
        match self.form {
            Form::Value => "*",
            Form::Nilable | Form::Raw => "",
        }
    }
}

pub fn declares(value: &Parsed) -> bool {
    matches!(value.kind(), Schema::Object { fields, rest } if go_struct(
        fields.iter().map(|field| field.name.as_str()),
        matches!(rest, schema::Rest::Open(_)),
    ))
}

fn go_struct<'n>(mut names: impl ExactSizeIterator<Item = &'n str>, open: bool) -> bool {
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

fn null(value: &Type) -> bool {
    matches!(value, Type::Null)
        || matches!(value, Type::Literal(literal) if literal.kind == LiteralKind::Null)
}

fn fixed(value: &Type) -> Option<&'static str> {
    match value {
        Type::String => Some("string"),
        Type::Integer | Type::Number => Some("json.Number"),
        Type::Boolean => Some("bool"),
        Type::Literal(literal) => match literal.kind {
            LiteralKind::String => Some("string"),
            LiteralKind::Number => Some("json.Number"),
            LiteralKind::Bool(_) => Some("bool"),
            LiteralKind::Null | LiteralKind::Composite => None,
        },
        Type::Object { fields, rest } => {
            let open = matches!(rest, Rest::Open { .. });
            let typed = go_struct(fields.iter().map(|field| field.name.as_str()), open)
                || value.map_value().is_some();
            (!typed).then_some("map[string]json.RawMessage")
        }
        _ => None,
    }
}

fn alternative(value: &Type) -> (Option<&Type>, bool) {
    let items = match value.unwrapped() {
        Type::Union(items) => items,
        value => return (Some(value), false),
    };
    let (mut chosen, mut nullable) = (None, false);
    for item in items {
        if null(item) {
            nullable = true;
        } else if *item != Type::Never {
            let (Some(value), item_nullable) = alternative(item) else {
                return (None, false);
            };
            let same = |chosen: &Type| {
                chosen == value || fixed(chosen).is_some() && fixed(chosen) == fixed(value)
            };
            if !chosen.is_none_or(same) {
                return (None, false);
            }
            chosen = Some(value);
            nullable |= item_nullable;
        }
    }
    (chosen, nullable)
}

fn struct_fields<'t>(
    value: &'t Type,
    declarations: &'t Declarations,
    expand: bool,
) -> Option<Vec<&'t Field>> {
    let items = match value {
        Type::Object { .. } => slice::from_ref(value),
        Type::Intersection(items) => items,
        _ => return None,
    };
    let Merged { fields, open } = declarations.merged(items, |base| expand && !base.cyclic)?;
    go_struct(fields.iter().map(|field| field.name.as_str()), open).then_some(fields)
}

struct Writer<'s> {
    scope: &'s Scope<'s>,
    declared: Map<DeclarationId, Kind>,
    json: bool,
    optional: bool,
}

impl Writer<'_> {
    fn declared(&mut self, id: DeclarationId) -> Kind {
        if let Some(kind) = self.declared.get(&id) {
            return *kind;
        }
        let Declaration { value, cyclic, .. } = &self.scope.declarations[id];
        let mut kind = self.kind(value, true);
        kind.cyclic |= cyclic;
        self.declared.insert(id, kind);
        kind
    }

    fn kind(&mut self, value: &Type, expand: bool) -> Kind {
        let (chosen, nullable) = alternative(value);
        let form = match chosen {
            Some(Type::Declared(id)) => {
                let mut kind = self.declared(*id);
                kind.nullable |= nullable;
                return kind;
            }
            Some(value) if struct_fields(value, self.scope.declarations, expand).is_some() => {
                Form::Value
            }
            Some(Type::Array(_) | Type::Object { .. }) => Form::Nilable,
            Some(value) if fixed(value).is_some() => Form::Value,
            Some(_) | None => Form::Raw,
        };
        Kind {
            form,
            nullable,
            cyclic: false,
        }
    }

    fn write_type(&mut self, value: &Type, expand: bool, indent: &str) -> String {
        match alternative(value).0 {
            Some(Type::Declared(id)) => self.scope.name(*id).into(),
            Some(Type::Array(item)) => format!("[]{}", self.write_element(item, expand, indent)),
            Some(value) if let Some(item) = value.map_value() => {
                format!("map[string]{}", self.write_element(item, expand, indent))
            }
            Some(value)
                if let Some(fields) = struct_fields(value, self.scope.declarations, expand) =>
            {
                let merged = matches!(value, Type::Intersection(_));
                self.write_struct(&fields, expand && !merged, indent)
            }
            value => {
                let text = value.and_then(fixed).unwrap_or(RAW_MESSAGE);
                self.json |= text.contains("json.");
                text.into()
            }
        }
    }

    fn write_element(&mut self, value: &Type, expand: bool, indent: &str) -> String {
        let kind = self.kind(value, expand);
        let pointer = if kind.nullable { kind.pointer() } else { "" };
        format!("{pointer}{}", self.write_type(value, expand, indent))
    }

    fn write_struct(&mut self, fields: &[&Field], expand: bool, indent: &str) -> String {
        let mut names = Allocator::default();
        let mut rows = Vec::with_capacity(fields.len());
        for field in fields {
            let kind = self.kind(&field.value, expand);
            let text = self.write_type(&field.value, expand, &format!("{indent}\t"));
            let (text, omitted) = match (kind.form, field.required, kind.nullable) {
                (Form::Raw, _, _) => (text, "omitempty"),
                (_, false, true) => {
                    self.optional = true;
                    (format!("Optional[{text}]"), "omitzero")
                }
                (_, false, false) => (format!("*{text}"), "omitempty"),
                (_, true, true) => (format!("{}{text}", kind.pointer()), ""),
                (_, true, false) if kind.cyclic => (format!("*{text}"), ""),
                (_, true, false) => (text, ""),
            };
            let tag = if field.required {
                field.name.clone()
            } else {
                format!("{},{omitted}", field.name)
            };
            rows.push([
                names.unique(&type_identifier(&field.name)),
                text,
                quoted(&format!("json:{}", quoted(&tag))),
            ]);
        }
        let mut out = String::from("struct {\n");
        for section in rows.split_inclusive(|[_, text, _]| text.contains('\n')) {
            let aligned = |column: usize| {
                let rows = section
                    .iter()
                    .filter(|row| column == 0 || !row[1].contains('\n'));
                rows.map(|row| row[column].len()).max().unwrap_or(0)
            };
            let (names, types) = (aligned(0), aligned(1));
            for [name, text, tag] in section {
                let types = if text.contains('\n') { 0 } else { types };
                let _ = writeln!(out, "{indent}\t{name:names$} {text:types$} {tag}");
            }
        }
        out + indent + "}"
    }

    fn write_types(&mut self, catalog: &Catalog, symbols: &[[String; 3]]) -> String {
        let mut types = String::new();
        for (tool, [_, input, output]) in catalog.tools.values().zip(symbols) {
            let typed = match catalog.returns(tool) {
                Returns::Structured(shape) => Some(shape),
                Returns::Result | Returns::Content => None,
            };
            let shapes = std::iter::once(&tool.input).chain(typed);
            for (shape, symbol) in shapes.zip([input, output]) {
                for &id in &shape.declared {
                    let Declaration { value, cyclic, .. } = &catalog.declarations[id];
                    let recursive = *cyclic && self.declared(id).form != Form::Raw;
                    let assign = if recursive { "" } else { "= " };
                    let text = self.write_type(value, true, "");
                    let _ = write!(types, "\ntype {} {assign}{text}\n", self.scope.name(id));
                }
                let text = self.write_type(&shape.value, true, "");
                let _ = write!(types, "\ntype {symbol} = {text}\n");
            }
        }
        let optional = if self.optional { OPTIONAL } else { "" };
        let import = if self.json || self.optional {
            "\nimport \"encoding/json\"\n"
        } else {
            ""
        };
        format!("{import}{optional}{types}")
    }
}

fn write_client(catalog: &Catalog, tools: &Tools, symbols: &[[String; 3]]) -> String {
    let modes: Vec<Returns<_>> = catalog
        .tools
        .values()
        .map(|tool| catalog.returns(tool))
        .collect();
    let structured = modes
        .iter()
        .any(|mode| matches!(mode, Returns::Structured(_)));
    let whole = modes.iter().any(|mode| matches!(mode, Returns::Result));
    let mut imports = vec!["\"context\""];
    if !tools.is_empty() {
        imports.push("\"encoding/json\"");
    }
    if structured || whole {
        imports.push("\"fmt\"");
    }
    imports.push("\"strings\"");
    let mut client = format!(
        "\nimport (\n\t{}\n\n\t\"github.com/modelcontextprotocol/go-sdk/mcp\"\n)\n\n{CALLER}\n// Client calls the server's tools. Each method's doc lists under Hints {}\n{CLIENT}",
        imports.join("\n\t"),
        legend("")
    );
    if !tools.is_empty() {
        client.push_str(CALL);
    }
    if structured || whole {
        client.push_str(STRUCTURED_CONTENT);
    }
    if structured {
        client.push_str(STRUCTURED);
    }
    if whole {
        client.push_str(WHOLE);
    }
    let mut listed = String::new();
    for (((name, tool), [method, input, output]), mode) in tools.iter().zip(symbols).zip(&modes) {
        let (returned, call, within) = match mode {
            Returns::Structured(_) => (output.as_str(), format!("structured[{output}]"), ""),
            Returns::Result => ("*mcp.CallToolResult", "whole".into(), "StructuredContent."),
            Returns::Content => ("*mcp.CallToolResult", "call".into(), ""),
        };
        let Doc {
            description,
            hints,
            arguments,
            returns,
        } = doc(tool);
        let item = |path: &str, note: &str| format!("  - {path}: {note}");
        let lines = paragraphs([
            description,
            section(&["Arguments:"], &arguments, item),
            section(&["Returns:"], &returns, |path, note| {
                item(&format!("{within}{path}"), note)
            }),
            hint_section(&hints, |hint| format!("  - {hint}")),
        ]);
        let lead = vec![format!("{method} calls the {} tool.", plain(name))];
        let lines = if lines.is_empty() {
            lines
        } else {
            paragraphs([lead, lines])
        };
        client.push('\n');
        for line in lines {
            let line = format!("// {line}");
            let _ = writeln!(client, "{}", line.trim_end());
        }
        let name = quoted(name);
        let _ = write!(
            client,
            "func (c Client) {method}(ctx context.Context, input {input}) ({returned}, error) {{\n\treturn {call}(ctx, c.Caller, {name}, input)\n}}\n"
        );
        let schema = |schema: &Value| format!("json.RawMessage({})", quoted(&encode(schema)));
        let input = schema(&tool.input);
        let _ = write!(listed, "\t{{Name: {name}, InputSchema: {input}");
        if let Some(output) = &tool.output {
            let _ = write!(listed, ", OutputSchema: {}", schema(output));
        }
        listed.push_str("},\n");
    }
    if !listed.is_empty() {
        listed.insert(0, '\n');
    }
    format!("{client}\nvar Tools = []*mcp.Tool{{{listed}}}\n")
}

pub fn package(name: &str, catalog: &Catalog, tools: &Tools) -> Result<Files, Refusal> {
    let package = server_identifier(name)?.to_ascii_lowercase();
    if UNUSABLE_PACKAGES.contains(&package.as_str()) {
        let reason = format!("gives the Go package name {package}, which nothing can import");
        return Err(unusable(name, &reason));
    }
    let mut scope = Scope::new(catalog, Allocator::default());
    let symbols: Vec<[String; 3]> = catalog
        .methods(method_identifier)
        .into_iter()
        .map(|method| {
            let input = scope.names.unique(&format!("{method}Input"));
            let output = scope.names.unique(&format!("{method}Output"));
            [method, input, output]
        })
        .collect();
    let mut writer = Writer {
        scope: &scope,
        declared: Map::default(),
        json: false,
        optional: false,
    };
    let client = write_client(catalog, tools, &symbols);
    let types = writer.write_types(catalog, &symbols);
    Ok(vec![
        ("client.go", format!("package {package}\n{client}")),
        ("types.go", format!("package {package}\n{types}")),
    ])
}
