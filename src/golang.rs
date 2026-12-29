use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;
use std::slice;

use crate::generate::{Files, documentation};
use crate::hints::legend;
use crate::json::{Value, encode, quoted};
use crate::names::{
    Allocator, Map, method_identifier, server_identifier, type_identifier, unusable,
};
use crate::schema::{self, Kind as Schema, LiteralKind, Parsed};
use crate::share::{
    Catalog, Declaration, DeclarationId, Declarations, Field, Merged, Rest, Returns, Scope, Type,
};
use crate::tools::{Refusal, Tools, paragraphs, plain};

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

const CLIENT_NAMES: [&str; 5] = ["Caller", "Client", "Error", "Text", "Tools"];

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

const CALL: &str = r#"
func call(ctx context.Context, caller Caller, name string, input any) (*mcp.CallToolResult, error) {
	if _, err := json.Marshal(input); err != nil {
		return nil, err
	}
	value := reflect.ValueOf(input)
	// A nil json.RawMessage would go out as null, which is not an object.
	if input == nil || value.Kind() != reflect.Struct && value.IsZero() {
		value = reflect.ValueOf(struct{}{})
	}
	result, err := caller.CallTool(ctx, &mcp.CallToolParams{Name: name, Arguments: filled(value).Interface()})
	if err != nil {
		return nil, err
	}
	if result.IsError || result.NeedsInput() {
		return nil, &Error{Tool: name, Result: result}
	}
	return result, nil
}

func filled(value reflect.Value) reflect.Value {
	copied := reflect.New(value.Type()).Elem()
	switch value.Kind() {
	case reflect.Struct:
		for i := range value.NumField() {
			member := value.Type().Field(i)
			if !member.IsExported() {
				return value
			}
			if field := value.Field(i); !field.IsZero() || member.Tag.Get("nil") == "" {
				copied.Field(i).Set(filled(field))
			}
		}
	case reflect.Pointer:
		if !value.IsNil() {
			copied.Set(reflect.New(value.Type().Elem()))
			copied.Elem().Set(filled(value.Elem()))
		}
	case reflect.Slice:
		if value.Type() == reflect.TypeFor[json.RawMessage]() {
			return value
		}
		copied.Set(reflect.MakeSlice(value.Type(), value.Len(), value.Len()))
		for i := range value.Len() {
			copied.Index(i).Set(filled(value.Index(i)))
		}
	case reflect.Map:
		copied.Set(reflect.MakeMap(value.Type()))
		for key, item := range value.Seq2() {
			copied.SetMapIndex(key, filled(item))
		}
	default:
		return value
	}
	return copied
}
"#;

const STRUCTURED: &str = r#"
func structured[Output any](ctx context.Context, caller Caller, name string, input any) (*mcp.CallToolResult, Output, error) {
	var output Output
	result, err := call(ctx, caller, name, input)
	if err != nil {
		return nil, output, err
	}
	data, err := json.Marshal(result.StructuredContent)
	if err != nil {
		return nil, output, err
	}
	if string(data) == "null" {
		return nil, output, fmt.Errorf("%s: no structured content", name)
	}
	if json.Unmarshal(data, &output) != nil {
		err = json.Unmarshal(integers(data), &output)
	}
	return result, output, err
}

var tokens = regexp.MustCompile(`"(?:[^"\\]|\\.)*"|-?[0-9][0-9.eE+-]*`)

// integers writes 3.0 and 3e0 as 3. JSON Schema counts them as integers, but
// encoding/json does not read them into an int64.
func integers(data []byte) []byte {
	return tokens.ReplaceAllFunc(data, func(token []byte) []byte {
		if whole, fraction, ok := bytes.Cut(token, []byte(".")); ok && len(bytes.Trim(fraction, "0")) == 0 {
			return whole
		}
		if value, err := strconv.ParseFloat(string(token), 64); err == nil && value == math.Trunc(value) && bytes.ContainsAny(token, "eE") {
			return strconv.AppendFloat(nil, value, 'f', -1, 64)
		}
		return token
	})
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

fn fixed(value: &Type) -> Option<&'static str> {
    match value {
        Type::String => Some("string"),
        Type::Integer => Some("int64"),
        Type::Number => Some("float64"),
        Type::Boolean => Some("bool"),
        Type::File(_) => Some("files.File"),
        Type::Literal(literal) => match literal.kind {
            LiteralKind::String => Some("string"),
            LiteralKind::Number if literal.json.parse::<i64>().is_ok() => Some("int64"),
            LiteralKind::Number if literal.json.contains(['.', 'e', 'E']) => Some("float64"),
            // Go writes a float64 of 2^63 as 9223372036854776000.
            LiteralKind::Number => None,
            LiteralKind::Bool(_) => Some("bool"),
            LiteralKind::Null | LiteralKind::Composite => None,
        },
        Type::Object { fields, rest } => {
            let open = matches!(rest, Rest::Open(_));
            let typed = go_struct(fields.iter().map(|field| field.name.as_str()), open)
                || value.map_value().is_some();
            (!typed).then_some("map[string]json.RawMessage")
        }
        _ => None,
    }
}

fn alternative<'t>(value: &'t Type, declarations: &Declarations) -> (Option<&'t Type>, bool) {
    let items = match value.unwrapped() {
        Type::Union(items) => items,
        Type::Intersection(items) => {
            let part = items.iter().find(|item| allowed(item).is_some());
            return match part.or_else(|| declarations.part(items)) {
                Some(part) => alternative(part, declarations),
                None => (Some(value.unwrapped()), false),
            };
        }
        value => return (Some(value), false),
    };
    let (mut chosen, mut nullable) = (None, false);
    for item in items {
        if is_null(item) {
            nullable = true;
        } else if *item != Type::Never {
            let (Some(value), item_nullable) = alternative(item, declarations) else {
                return (None, false);
            };
            chosen = Some(match chosen {
                None => value,
                Some(chosen) if chosen == value => chosen,
                Some(chosen) => match (fixed(chosen), fixed(value)) {
                    (Some(a), Some(b)) if a == b => chosen,
                    (Some("float64"), Some("int64")) => chosen,
                    (Some("int64"), Some("float64")) => value,
                    _ => return (None, false),
                },
            });
            nullable |= item_nullable;
        }
    }
    (chosen, nullable)
}

fn is_null(value: &Type) -> bool {
    matches!(value, Type::Null)
        || matches!(value, Type::Literal(literal) if literal.kind == LiteralKind::Null)
}

fn allowed(value: &Type) -> Option<BTreeSet<&str>> {
    match value.unwrapped() {
        Type::Literal(literal) if literal.kind == LiteralKind::String => {
            Some(BTreeSet::from([&*literal.json]))
        }
        Type::Union(items) => {
            let items = items.iter();
            let items = items.filter(|item| !is_null(item) && **item != Type::Never);
            let values = items.map(allowed);
            let values = values.collect::<Option<Vec<_>>>()?;
            (!values.is_empty()).then(|| values.into_iter().flatten().collect())
        }
        Type::Intersection(items) => {
            let values = items.iter().filter_map(allowed);
            values.reduce(|one, other| &one & &other)
        }
        _ => None,
    }
}

fn struct_fields<'t>(
    value: &'t Type,
    declarations: &'t Declarations,
    expand: bool,
) -> Option<Vec<(&'t Field, bool)>> {
    let items = match value {
        Type::Object { .. } => slice::from_ref(value),
        Type::Intersection(items) => items,
        _ => return None,
    };
    let Merged { fields, open } = declarations.merged(items, |base| expand && !base.cyclic)?;
    go_struct(fields.iter().map(|(field, _)| field.name.as_str()), open).then_some(fields)
}

struct Writer<'s> {
    scope: Scope<'s>,
    allowed: BTreeMap<String, (String, BTreeSet<&'s str>)>,
    declared: Map<DeclarationId, Kind>,
    fileless: BTreeSet<DeclarationId>,
    input: bool,
    json: bool,
    file_module: Option<String>,
}

impl<'s> Writer<'s> {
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
        let (chosen, nullable) = alternative(value, self.scope.declarations);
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

    fn takes_file(&mut self, value: &Type) -> bool {
        let (mut pending, mut seen) = (vec![value], BTreeSet::new());
        while let Some(value) = pending.pop() {
            match value {
                Type::File(_) => return true,
                Type::Declared(id) if !self.fileless.contains(id) && seen.insert(*id) => {
                    pending.push(&self.scope.declarations[*id].value);
                }
                Type::Array(item) => pending.push(item),
                Type::Union(items) | Type::Intersection(items) => pending.extend(items),
                Type::Tuple { prefix, .. } => pending.extend(prefix),
                Type::Object { fields, .. } => {
                    pending.extend(fields.iter().map(|field| &field.value));
                }
                _ => {}
            }
            if let Type::Tuple { rest, .. } | Type::Object { rest, .. } = value
                && let Rest::Open(item) = rest
            {
                pending.push(item);
            }
        }
        self.fileless.extend(seen);
        false
    }

    fn write_type(&mut self, value: &'s Type, label: &str, expand: bool, indent: &str) -> String {
        let declarations = self.scope.declarations;
        let chosen = alternative(value, declarations).0;
        let (named, label) = match chosen {
            Some(Type::Declared(id)) => (&declarations[*id].value, &*declarations[*id].label),
            _ => (value, label),
        };
        if let Some(values) = allowed(named) {
            let names = &mut self.scope.names;
            let entry = self.allowed.entry(type_identifier(label));
            let (name, known) =
                entry.or_insert_with_key(|label| (names.unique(label), BTreeSet::new()));
            known.extend(values);
            return name.clone();
        }
        match chosen {
            Some(Type::Declared(id)) => self.scope.name(*id).into(),
            Some(Type::Array(item)) => {
                format!("[]{}", self.write_element(item, label, expand, indent))
            }
            Some(value) if let Some(item) = value.map_value() => {
                let item = self.write_element(item, label, expand, indent);
                format!("map[string]{item}")
            }
            Some(value) if let Some(fields) = struct_fields(value, declarations, expand) => {
                let merged = matches!(value, Type::Intersection(_));
                self.write_struct(&fields, expand && !merged, indent)
            }
            chosen => {
                if let Some(Type::File(module)) = chosen {
                    self.file_module = Some(module.clone());
                }
                let text = chosen.and_then(fixed).unwrap_or(RAW_MESSAGE);
                let raw = text.contains(RAW_MESSAGE);
                if raw && self.takes_file(value) {
                    return text.replace(RAW_MESSAGE, "any");
                }
                self.json |= raw;
                text.into()
            }
        }
    }

    fn write_element(
        &mut self,
        value: &'s Type,
        label: &str,
        expand: bool,
        indent: &str,
    ) -> String {
        let kind = self.kind(value, expand);
        let pointed = kind.form == Form::Value || kind.form == Form::Nilable && self.input;
        let pointer = if kind.nullable && pointed { "*" } else { "" };
        let text = self.write_type(value, label, expand, indent);
        format!("{pointer}{text}")
    }

    fn write_struct(&mut self, fields: &[(&'s Field, bool)], expand: bool, indent: &str) -> String {
        let mut names = Allocator::default();
        let mut rows = Vec::with_capacity(fields.len());
        for &(field, required) in fields {
            let kind = self.kind(&field.value, expand);
            let text = self.write_type(&field.value, &field.name, expand, &format!("{indent}\t"));
            let (text, omitted, nil) = match (kind.form, required, kind.nullable) {
                (Form::Raw, false, _) => (text, ",omitempty", ""),
                (_, false, _) => (format!("*{text}"), ",omitempty", ""),
                (Form::Value, true, nullable) if nullable || kind.cyclic => {
                    (format!("*{text}"), "", "")
                }
                (Form::Nilable, true, true) if self.input => (text, "", " nil:\"null\""),
                (_, true, _) => (text, "", ""),
            };
            let tag = quoted(&format!("{}{omitted}", field.name));
            rows.push([
                names.unique(&type_identifier(&field.name)),
                text,
                quoted(&format!("json:{tag}{nil}")),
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

    fn write_constants(&self) -> String {
        let constant = |name: &str, value: &str| type_identifier(&format!("{name} {value}"));
        let mut taken: Map<String, usize> = Map::default();
        for (name, values) in self.allowed.values() {
            for value in values {
                *taken.entry(constant(name, value)).or_default() += 1;
            }
        }
        let mut out = String::new();
        for (name, values) in self.allowed.values() {
            let _ = write!(out, "\ntype {name} string\n");
            let constants = values
                .iter()
                .map(|value| (constant(name, value), value))
                .filter(|(constant, _)| taken[constant] == 1 && !self.scope.names.holds(constant));
            let constants = Vec::from_iter(constants);
            let width = constants.iter().map(|(constant, _)| constant.len()).max();
            let Some(width) = width else { continue };
            out.push_str("\nconst (\n");
            for (constant, value) in constants {
                let _ = writeln!(out, "\t{constant:width$} {name} = {value}");
            }
            out.push_str(")\n");
        }
        out
    }

    fn write_types(&mut self, catalog: &'s Catalog, symbols: &[Option<[String; 3]>]) -> String {
        let mut types = String::new();
        for (tool, symbols) in catalog.tools.values().zip(symbols) {
            for (i, shape) in tool.shapes().enumerate() {
                self.input = i == 0;
                for &id in &shape.declared {
                    let Declaration {
                        value,
                        cyclic,
                        label,
                        ..
                    } = &catalog.declarations[id];
                    if allowed(value).is_some() {
                        continue;
                    }
                    let recursive = *cyclic && self.declared(id).form != Form::Raw;
                    let assign = if recursive { "" } else { "= " };
                    let text = self.write_type(value, label, true, "");
                    let _ = write!(types, "\ntype {} {assign}{text}\n", self.scope.name(id));
                }
                if let Some(symbols) = symbols {
                    let text = self.write_type(&shape.value, "", true, "");
                    let _ = write!(types, "\ntype {} = {text}\n", symbols[i + 1]);
                }
            }
        }
        types += &self.write_constants();
        let import = if self.json {
            "\nimport \"encoding/json\"\n"
        } else {
            ""
        };
        let files = self.file_module.as_ref().map_or(String::new(), |module| {
            format!("\nimport files {}\n", quoted(module))
        });
        format!("{import}{files}{types}")
    }
}

fn write_client(catalog: &Catalog, tools: &Tools, symbols: &[Option<[String; 3]>]) -> String {
    let structured = tools.values().any(|tool| tool.output.is_some());
    let (mut imports, mut helpers) = (vec!["context", "strings"], String::new());
    if !tools.is_empty() {
        imports.extend(["encoding/json", "reflect"]);
        helpers += CALL;
    }
    if structured {
        imports.extend(["bytes", "fmt", "math", "regexp", "strconv"]);
        helpers += STRUCTURED;
    }
    imports.sort();
    let legend = legend(tools, "Each method's doc lists under Hints", "");
    let mut client = format!(
        "\nimport (\n\t\"{}\"\n\n\t\"github.com/modelcontextprotocol/go-sdk/mcp\"\n)\n\n{CALLER}\n// Client calls the server's tools.{}\n{CLIENT}{helpers}",
        imports.join("\"\n\t\""),
        legend
            .map(|legend| format!(" {legend}"))
            .unwrap_or_default()
    );
    for (((name, tool), symbols), shared) in tools.iter().zip(symbols).zip(catalog.tools.values()) {
        let Some([method, input, output]) = symbols else {
            continue;
        };
        let called = quoted(name);
        let structured = format!("structured[{output}](ctx, c.Caller, {called}, input)");
        let (returned, body, within) = match shared.returns {
            Returns::Structured(_) => (
                output.as_str(),
                format!("_, output, err := {structured}\n\treturn output, err"),
                "",
            ),
            Returns::Result(_) => (
                "*mcp.CallToolResult",
                format!("result, _, err := {structured}\n\treturn result, err"),
                "StructuredContent.",
            ),
            Returns::Content => (
                "*mcp.CallToolResult",
                format!("return call(ctx, c.Caller, {called}, input)"),
                "",
            ),
        };
        let lines = documentation(tool, "Arguments:", "  - ", within);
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
        let _ = write!(
            client,
            "func (c Client) {method}(ctx context.Context, input {input}) ({returned}, error) {{\n\t{body}\n}}\n"
        );
    }
    let mut listed = String::new();
    for (name, tool) in tools {
        let schema = |schema: &Value| format!("json.RawMessage({})", quoted(&encode(schema)));
        let input = schema(&tool.input);
        let _ = write!(listed, "\t{{Name: {}, InputSchema: {input}", quoted(name));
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
    let mut scope = Scope::new(catalog, Allocator::reserving(&CLIENT_NAMES));
    let symbols: Vec<Option<[String; 3]>> = catalog
        .methods(method_identifier)
        .into_iter()
        .map(|method| {
            let method = method?;
            let input = scope.names.unique(&format!("{method}Input"));
            let output = scope.names.unique(&format!("{method}Output"));
            Some([method, input, output])
        })
        .collect();
    let mut writer = Writer {
        scope,
        allowed: BTreeMap::new(),
        declared: Map::default(),
        fileless: BTreeSet::new(),
        input: false,
        json: false,
        file_module: None,
    };
    let client = write_client(catalog, tools, &symbols);
    let types = writer.write_types(catalog, &symbols);
    Ok(vec![
        ("client.go", format!("package {package}\n{client}")),
        ("types.go", format!("package {package}\n{types}")),
    ])
}
