use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;
use std::slice;

use crate::generate::{Files, documentation};
use crate::hints::legend;
use crate::json::{Value, encode, quoted};
use crate::names::{
    Allocator, LONGEST_IDENTIFIER, Map, ascii_escaped, ascii_words, finish_identifier,
    server_identifier, unusable,
};
use crate::schema::{Literal, LiteralKind};
use crate::share::{
    Catalog, Declaration, DeclarationId, Declarations, Field, Merged, Rest, Returns, Scope, Type,
};
use crate::tools::{Refusal, Tools, paragraphs, plain};

// Go initialisms from staticcheck ST1003.
const INITIALISMS: [&str; 42] = [
    "ACL", "AMQP", "API", "ASCII", "CPU", "CSS", "DB", "DNS", "EOF", "GID", "GUID", "HTML", "HTTP",
    "HTTPS", "ID", "IP", "JSON", "QPS", "RAM", "RPC", "RTP", "SIP", "SLA", "SMTP", "SQL", "SSH",
    "TCP", "TLS", "TS", "TTL", "UDP", "UI", "UID", "URI", "URL", "UTF8", "UUID", "VM", "XML",
    "XMPP", "XSRF", "XSS",
];

fn initialism_len(part: &str, next: Option<&str>) -> usize {
    if part.eq_ignore_ascii_case("utf") && matches!(next, Some("8" | "8s")) {
        return part.len();
    }
    INITIALISMS
        .iter()
        .filter_map(|item| {
            let (head, rest) = part.split_at_checked(item.len())?;
            let rest = rest
                .strip_prefix('s')
                .or_else(|| rest.strip_suffix('s'))
                .unwrap_or(rest);
            (head.eq_ignore_ascii_case(item) && rest.bytes().all(|b| b.is_ascii_digit()))
                .then_some(item.len())
        })
        .max()
        .unwrap_or(0)
}

fn go_identifier(value: &str, longest: usize) -> String {
    let mut parts = Vec::new();
    for word in ascii_words(value) {
        let b = word.as_bytes();
        let mut start = 0;
        for i in 1..=b.len() {
            if i == b.len()
                || b[i].is_ascii_uppercase()
                    && (!b[i - 1].is_ascii_uppercase()
                        || b.get(i + 1).is_some_and(u8::is_ascii_lowercase))
            {
                parts.push(&word[start..i]);
                start = i;
            }
        }
    }
    let mut name = String::new();
    for (i, part) in parts.iter().enumerate() {
        let upper = initialism_len(part, parts.get(i + 1).copied()).max(1);
        let start = name.len();
        name.push_str(part);
        name[start..start + upper].make_ascii_uppercase();
    }
    finish_identifier(name, longest)
}

fn type_identifier(value: &str) -> String {
    go_identifier(value, LONGEST_IDENTIFIER)
}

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
	if e.Result.NeedsInput() {
		for _, id := range slices.Sorted(maps.Keys(e.Result.InputRequests)) {
			if asked, ok := e.Result.InputRequests[id].(*mcp.ElicitParams); ok {
				message += ": " + strings.TrimSpace(asked.Message+" "+asked.URL)
			}
		}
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
		if err = json.Unmarshal(integers(data), &output); err != nil {
			err = fmt.Errorf("%s: %w", name, err)
		}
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

const CHOICE: &str = r#"
// choice is a string whose schema lists the values in the tags of Listed, so
// fields with the same list have the same type. It is not a string itself, so a
// program names the one it means, and stops compiling once the server renames
// it. A server can add a string later, so a result can hold one not listed.
type choice[Listed any] struct{ text string }

func (c choice[Listed]) String() string { return c.text }

func (c choice[Listed]) MarshalText() ([]byte, error) { return []byte(c.text), nil }

func (c *choice[Listed]) UnmarshalText(text []byte) error {
	c.text = string(text)
	return nil
}
"#;

const CYCLE_CHECK: &str = r#"
type cycleKey struct {
	ptr  uintptr
	typ  reflect.Type
	size int
}

func hasRef(k reflect.Kind) bool {
	return k == reflect.Pointer || k == reflect.Interface || k == reflect.Struct || k == reflect.Slice || k == reflect.Array || k == reflect.Map
}

func checkCycle(v reflect.Value, state map[cycleKey]uint8) error {
	for v.Kind() == reflect.Interface {
		if v.IsNil() {
			return nil
		}
		v = v.Elem()
	}
	k := v.Kind()
	if k == reflect.Pointer || k == reflect.Slice || k == reflect.Map {
		if v.IsNil() || (k == reflect.Pointer && v.Type().Elem().Size() == 0) ||
			(k != reflect.Pointer && (v.Len() == 0 || !hasRef(v.Type().Elem().Kind()))) ||
			(k == reflect.Slice && v.Type().Elem().Size() == 0) {
			return nil
		}
		size := 0
		if k == reflect.Slice {
			size = v.Len()
		}
		key := cycleKey{v.Pointer(), v.Type(), size}
		if state[key] == 1 {
			return fmt.Errorf("cyclic value of type %s", v.Type())
		}
		if state[key] == 2 {
			return nil
		}
		state[key] = 1
		defer func() { state[key] = 2 }()
	}
	switch k {
	case reflect.Pointer:
		return checkCycle(v.Elem(), state)
	case reflect.Struct:
		for i := range v.NumField() {
			if f := v.Type().Field(i); f.IsExported() || f.Anonymous {
				if err := checkCycle(v.Field(i), state); err != nil {
					return err
				}
			}
		}
	case reflect.Slice, reflect.Array:
		if k == reflect.Array && !hasRef(v.Type().Elem().Kind()) {
			return nil
		}
		for i := range v.Len() {
			if err := checkCycle(v.Index(i), state); err != nil {
				return err
			}
		}
	case reflect.Map:
		for _, item := range v.Seq2() {
			if err := checkCycle(item, state); err != nil {
				return err
			}
		}
	}
	return nil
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
        Type::DateTime => Some("time.Time"),
        Type::Integer => Some("int64"),
        Type::Number => Some("float64"),
        Type::Boolean => Some("bool"),
        Type::File(_) => Some("files.File"),
        Type::Literal(literal) => match literal.kind {
            LiteralKind::String(_) => Some("string"),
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

fn alternative<'t>(value: &'t Type, declarations: &'t Declarations) -> (Option<&'t Type>, bool) {
    let items = match value.unwrapped() {
        Type::Union(items) => items,
        Type::Intersection(items) if let Some(part) = declarations.part(items) => {
            return alternative(part, declarations);
        }
        value => return (Some(value), false),
    };
    let (mut chosen, mut nullable) = (None, false);
    for item in items {
        if matches!(item, Type::Null)
            || matches!(item, Type::Literal(literal) if literal.kind == LiteralKind::Null)
        {
            nullable = true;
        } else if *item != Type::Never {
            let (Some(value), item_nullable) = alternative(item, declarations) else {
                return (None, false);
            };
            chosen = Some(match chosen {
                None => value,
                Some(chosen) if chosen == value => chosen,
                Some(chosen) => match (fixed(chosen), fixed(value)) {
                    (Some(a), Some(b)) if a == b => match chosen {
                        Type::Literal(_) => value,
                        _ => chosen,
                    },
                    (Some("float64"), Some("int64")) => chosen,
                    (Some("int64"), Some("float64")) => value,
                    _ => match (
                        fixed(declarations.expanded(chosen)),
                        fixed(declarations.expanded(value)),
                    ) {
                        (Some("string"), Some("time.Time"))
                        | (Some("time.Time"), Some("string")) => &Type::String,
                        _ => return (None, false),
                    },
                },
            });
            nullable |= item_nullable;
        }
    }
    (chosen, nullable)
}

/// A string with the code of each character that a Go name cannot have, `in__2d_progress`. Only a code follows two underscores, so no two strings have one name.
fn choice_name(text: &str) -> String {
    let (mut name, mut runes) = (String::new(), text.chars().peekable());
    while let Some(rune) = runes.next() {
        if rune.is_ascii_alphanumeric() || rune == '_' && runes.peek() != Some(&'_') {
            name.push(rune);
        } else {
            let _ = write!(name, "__{:x}_", u32::from(rune));
        }
    }
    name
}

/// The strings of a type that allows nothing else, as JSON, by the name each has in Go.
fn choices<'t>(value: &'t Type, declarations: &'t Declarations) -> BTreeMap<String, &'t str> {
    let (mut pending, mut choices) = (vec![value], BTreeMap::new());
    while let Some(value) = pending.pop() {
        match value.unwrapped() {
            Type::Union(items) => pending.extend(items),
            Type::Intersection(items) => pending.extend(declarations.part(items)),
            Type::Literal(Literal {
                kind: LiteralKind::String(text),
                json,
            }) => {
                choices.insert(choice_name(text), &**json);
            }
            _ => {}
        }
    }
    choices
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

fn listed_string_tags<'t>(
    mut value: &'t Type,
    declarations: &'t Declarations,
) -> Option<Vec<&'t str>> {
    let mut seen = BTreeSet::new();
    loop {
        let (Some(chosen), false) = alternative(value, declarations) else {
            return None;
        };
        match chosen {
            Type::Declared(id) if seen.insert(*id) => value = &declarations[*id].value,
            _ if chosen.is_listed_string() => {
                let mut tags = BTreeSet::new();
                let mut pending = vec![value];
                while let Some(v) = pending.pop() {
                    match v.unwrapped() {
                        Type::Union(items) => pending.extend(items),
                        Type::Intersection(items) => pending.extend(declarations.part(items)),
                        Type::Literal(Literal {
                            kind: LiteralKind::String(text),
                            ..
                        }) => {
                            tags.insert(text.as_str());
                        }
                        _ => {}
                    }
                }
                return (!tags.is_empty()).then(|| tags.into_iter().collect());
            }
            _ => return None,
        }
    }
}

struct Variant<'t> {
    value: &'t Type,
    tag_field: String,
    tags: Vec<&'t str>,
}

struct Discriminated<'t> {
    tag: &'t str,
    nullable: bool,
    variants: Vec<Variant<'t>>,
}

fn struct_field_name(fields: &[(&Field, bool)], name: &str) -> String {
    let mut names = Allocator::default();
    for &(field, _) in fields {
        let member = names.unique(&type_identifier(&field.name));
        if field.name == name {
            return member;
        }
    }
    unreachable!("discriminator field must exist in struct fields")
}

fn collect_union_branches<'t>(
    value: &'t Type,
    declarations: &'t Declarations,
    active: &mut BTreeSet<DeclarationId>,
    done: &mut BTreeSet<DeclarationId>,
    branches: &mut Vec<&'t Type>,
    nullable: &mut bool,
) -> bool {
    match value.unwrapped() {
        Type::Null => *nullable = true,
        Type::Literal(literal) if literal.kind == LiteralKind::Null => *nullable = true,
        Type::Never => {}
        Type::Union(items) => {
            for item in items {
                if !collect_union_branches(item, declarations, active, done, branches, nullable) {
                    return false;
                }
            }
        }
        Type::Intersection(items) if let Some(part) = declarations.part(items) => {
            return collect_union_branches(part, declarations, active, done, branches, nullable);
        }
        Type::Declared(id) => {
            let body = declarations[*id].value.unwrapped();
            let leaf = matches!(body, Type::Object { .. })
                || matches!(body, Type::Intersection(items) if declarations.part(items).is_none());
            if leaf {
                if done.insert(*id) {
                    branches.push(value.unwrapped());
                }
            } else if !done.contains(id) {
                if !active.insert(*id) {
                    return false;
                }
                let ok =
                    collect_union_branches(body, declarations, active, done, branches, nullable);
                active.remove(id);
                if !ok {
                    return false;
                }
                done.insert(*id);
            }
        }
        other @ (Type::Object { .. } | Type::Intersection(_)) => branches.push(other),
        _ => return false,
    }
    true
}

fn discriminated_union<'t>(
    value: &'t Type,
    declarations: &'t Declarations,
    expand: bool,
) -> Option<Discriminated<'t>> {
    let Type::Union(_) = value.unwrapped() else {
        return None;
    };
    let (mut branches, mut nullable) = (Vec::new(), false);
    if !collect_union_branches(
        value,
        declarations,
        &mut BTreeSet::new(),
        &mut BTreeSet::new(),
        &mut branches,
        &mut nullable,
    ) || branches.len() < 2
    {
        return None;
    }
    let mut member_fields = Vec::with_capacity(branches.len());
    for &branch in &branches {
        let target = match branch {
            Type::Declared(id) => &declarations[*id].value,
            other => other,
        };
        member_fields.push(struct_fields(
            target,
            declarations,
            expand || matches!(branch, Type::Declared(_)),
        )?);
    }
    for &(candidate, required) in &member_fields[0] {
        if !required {
            continue;
        }
        let mut all_tags = BTreeSet::new();
        let mut variants = Vec::with_capacity(branches.len());
        let mut valid = true;
        for (&branch, fields) in branches.iter().zip(&member_fields) {
            let Some(&(field, true)) = fields.iter().find(|(f, _)| f.name == candidate.name) else {
                valid = false;
                break;
            };
            let Some(tags) = listed_string_tags(&field.value, declarations) else {
                valid = false;
                break;
            };
            if tags.iter().any(|&tag| !all_tags.insert(tag)) {
                valid = false;
                break;
            }
            variants.push(Variant {
                value: branch,
                tag_field: struct_field_name(fields, &candidate.name),
                tags,
            });
        }
        if valid {
            return Some(Discriminated {
                tag: &candidate.name,
                nullable,
                variants,
            });
        }
    }
    None
}

struct Writer<'s> {
    scope: Scope<'s>,
    declared: Map<DeclarationId, Kind>,
    fileless: BTreeSet<DeclarationId>,
    input: bool,
    imports: BTreeSet<(&'s str, &'static str)>,
    choice: &'static str,
    cycle: &'static str,
    types: String,
}

impl<'s> Writer<'s> {
    fn declared(&mut self, id: DeclarationId) -> Kind {
        if let Some(&kind) = self.declared.get(&id) {
            return kind;
        }
        let Declaration { value, cyclic, .. } = &self.scope.declarations[id];
        let (chosen, nullable) = alternative(value, self.scope.declarations);
        let (form, nullable, cyclic) = match chosen {
            Some(Type::Declared(target)) => {
                let kind = self.declared(*target);
                (kind.form, kind.nullable | nullable, kind.cyclic)
            }
            Some(v) if struct_fields(v, self.scope.declarations, true).is_some() => {
                (Form::Value, nullable, *cyclic)
            }
            Some(Type::Array(_)) => (Form::Nilable, nullable, *cyclic),
            Some(v @ Type::Object { .. }) => {
                (Form::Nilable, nullable, *cyclic && v.map_value().is_some())
            }
            Some(v) if fixed(v).is_some() => (Form::Value, nullable, false),
            None if !self.takes_file(value)
                && let Some(union) = discriminated_union(value, self.scope.declarations, true) =>
            {
                (Form::Value, union.nullable, false)
            }
            _ => (Form::Raw, nullable, false),
        };
        let kind = Kind {
            form,
            nullable,
            cyclic,
        };
        self.declared.insert(id, kind);
        kind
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

    fn raw_type(&mut self, value: &Type, prefix: &str) -> String {
        if self.takes_file(value) {
            format!("{prefix}any")
        } else {
            self.imports.insert(("encoding/json", ""));
            format!("{prefix}{RAW_MESSAGE}")
        }
    }

    fn write_union(&mut self, name: &str, union: &Discriminated<'s>, expand: bool) {
        let direction = if self.input { "Input" } else { "Output" };
        let mut field_names = Allocator::default();
        field_names.unique("MarshalJSON");
        field_names.unique("UnmarshalJSON");
        let mut variants = Vec::with_capacity(union.variants.len());
        for variant in &union.variants {
            let base = match variant.value {
                Type::Declared(id) => {
                    let decl = self.scope.name(*id);
                    decl.strip_prefix(direction)
                        .filter(|rest| rest.as_bytes().first().is_some_and(u8::is_ascii_uppercase))
                        .unwrap_or(decl)
                        .to_string()
                }
                _ => type_identifier(variant.tags[0]),
            };
            let field = field_names.unique(&base);
            let (ty, _) = self.write_type(variant.value, &format!("{name}{field}"), expand, None);
            variants.push((field, ty, &variant.tag_field, &variant.tags));
        }
        self.cycle = CYCLE_CHECK;
        self.imports.extend([
            ("bytes", ""),
            ("encoding/json", ""),
            ("fmt", ""),
            ("reflect", ""),
        ]);
        let max_name = variants.iter().map(|(f, ..)| f.len()).max().unwrap_or(0);
        let tag_lit = quoted(union.tag);
        let mut out = format!("\ntype {name} struct {{\n");
        for (field, ty, ..) in &variants {
            let _ = writeln!(out, "\t{field:max_name$} *{ty}");
        }
        let _ = writeln!(
            out,
            "}}\n\nfunc (u {name}) MarshalJSON() ([]byte, error) {{"
        );
        out.push_str("\tvar chosen any\n\tvar bad error\n\tcount := 0\n");
        for (field, _, tag_field, tags) in &variants {
            let expr = format!("u.{field}.{tag_field}.String()");
            let cases: Vec<String> = tags.iter().map(|t| quoted(t)).collect();
            let _ = writeln!(
                out,
                "\tif u.{field} != nil {{\n\t\tchosen = u.{field}\n\t\tcount++\n\t\tswitch {expr} {{\n\t\tcase {}:\n\t\tdefault:\n\t\t\tbad = fmt.Errorf(\"{name}: {field} %s got %q\", {tag_lit}, {expr})\n\t\t}}\n\t}}",
                cases.join(", ")
            );
        }
        let _ = writeln!(
            out,
            "\tif count != 1 {{\n\t\treturn nil, fmt.Errorf(\"{name}: expected 1 variant, got %d\", count)\n\t}}\n\tif bad != nil {{\n\t\treturn nil, bad\n\t}}\n\tif err := checkCycle(reflect.ValueOf(chosen), map[cycleKey]uint8{{}}); err != nil {{\n\t\treturn nil, err\n\t}}\n\treturn json.Marshal(chosen)\n}}\n"
        );
        let _ = writeln!(out, "func (u *{name}) UnmarshalJSON(data []byte) error {{");
        let _ = writeln!(
            out,
            "\tif string(bytes.TrimSpace(data)) == \"null\" {{\n\t\t*u = {name}{{}}\n\t\treturn nil\n\t}}\n\tvar fields map[string]json.RawMessage\n\tif err := json.Unmarshal(data, &fields); err != nil {{\n\t\treturn err\n\t}}\n\trawTag, ok := fields[{tag_lit}]\n\tif !ok || string(bytes.TrimSpace(rawTag)) == \"null\" {{\n\t\treturn fmt.Errorf(\"{name}: missing %s\", {tag_lit})\n\t}}\n\tvar tag string\n\tif err := json.Unmarshal(rawTag, &tag); err != nil {{\n\t\treturn err\n\t}}\n\tswitch tag {{"
        );
        for (field, ty, tag_field, tags) in &variants {
            let cases: Vec<String> = tags.iter().map(|t| quoted(t)).collect();
            let _ = writeln!(
                out,
                "\tcase {}:\n\t\tvar v {ty}\n\t\tif err := json.Unmarshal(data, &v); err != nil {{\n\t\t\treturn err\n\t\t}}\n\t\tv.{tag_field}.text = tag\n\t\t*u = {name}{{{field}: &v}}\n\t\treturn nil",
                cases.join(", ")
            );
        }
        let _ = writeln!(
            out,
            "\tdefault:\n\t\treturn fmt.Errorf(\"{name}: unknown %s %q\", {tag_lit}, tag)\n\t}}\n}}"
        );
        self.types.push_str(&out);
    }

    /// Writes a type, declaring it under `name` when `assign` is given or when it is a struct or list of strings.
    fn write_type(
        &mut self,
        value: &'s Type,
        name: &str,
        expand: bool,
        assign: Option<&str>,
    ) -> (String, Kind) {
        let declarations = self.scope.declarations;
        let (chosen, nullable) = alternative(value, declarations);
        let kind = |form| Kind {
            form,
            nullable,
            cyclic: false,
        };
        let (text, kind) = match chosen {
            Some(Type::Declared(id)) => {
                let mut kind = self.declared(*id);
                kind.nullable |= nullable;
                (self.scope.name(*id).into(), kind)
            }
            Some(chosen) if let Some(fields) = struct_fields(chosen, declarations, expand) => {
                let name = assign.map_or_else(|| self.scope.names.unique(name), |_| name.into());
                let merged = matches!(chosen, Type::Intersection(_));
                let body = self.write_struct(&fields, &name, expand && !merged);
                let _ = writeln!(self.types, "\ntype {name} {}{body}", assign.unwrap_or("= "));
                return (name, kind(Form::Value));
            }
            Some(chosen) if chosen.is_listed_string() => {
                let name = assign.map_or_else(|| self.scope.names.unique(name), |_| name.into());
                self.choice = CHOICE;
                let (mut tags, mut listed) = (String::new(), String::new());
                // No other name has an underscore.
                for (choice, text) in choices(value, declarations) {
                    let _ = writeln!(listed, "\nvar {name}_{choice} = {name}{{{text}}}");
                    let _ = writeln!(tags, "\t_ string {}", quoted(&format!("is:{text}")));
                }
                let _ = write!(
                    self.types,
                    "\ntype {name} {}choice[struct {{\n{tags}}}]\n{listed}",
                    assign.unwrap_or("= ")
                );
                return (name, kind(Form::Value));
            }
            Some(Type::Array(item)) => {
                let item = self.write_element(item, &format!("{name}Item"), expand);
                (format!("[]{item}"), kind(Form::Nilable))
            }
            Some(value) if let Some(item) = value.map_value() => {
                let item = self.write_element(item, &format!("{name}Value"), expand);
                (format!("map[string]{item}"), kind(Form::Nilable))
            }
            Some(Type::Object { .. }) => (self.raw_type(value, "map[string]"), kind(Form::Nilable)),
            Some(chosen) if let Some(text) = fixed(chosen) => {
                let import = match chosen {
                    Type::File(module) => Some((module.as_str(), "files ")),
                    Type::DateTime => Some(("time", "")),
                    _ => None,
                };
                self.imports.extend(import);
                (text.into(), kind(Form::Value))
            }
            None if !self.takes_file(value)
                && let Some(union) = discriminated_union(value, declarations, expand) =>
            {
                let name = assign.map_or_else(|| self.scope.names.unique(name), |_| name.into());
                self.write_union(&name, &union, expand);
                return (
                    name,
                    Kind {
                        form: Form::Value,
                        nullable: union.nullable,
                        cyclic: false,
                    },
                );
            }
            _ => (self.raw_type(value, ""), kind(Form::Raw)),
        };
        if let Some(assign) = assign {
            let _ = writeln!(self.types, "\ntype {name} {assign}{text}");
        }
        (text, kind)
    }

    fn write_element(&mut self, value: &'s Type, name: &str, expand: bool) -> String {
        let (text, kind) = self.write_type(value, name, expand, None);
        let pointed = kind.form == Form::Value || kind.form == Form::Nilable && self.input;
        let pointer = if kind.nullable && pointed { "*" } else { "" };
        format!("{pointer}{text}")
    }

    fn write_struct(&mut self, fields: &[(&'s Field, bool)], name: &str, expand: bool) -> String {
        let mut names = Allocator::default();
        let mut rows = Vec::with_capacity(fields.len());
        for &(field, required) in fields {
            let member = names.unique(&type_identifier(&field.name));
            let (text, kind) =
                self.write_type(&field.value, &format!("{name}{member}"), expand, None);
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
            rows.push([member, text, quoted(&format!("json:{tag}{nil}"))]);
        }
        let [names, types] = [0, 1].map(|i| rows.iter().map(|row| row[i].len()).max().unwrap_or(0));
        let mut out = String::from("struct {\n");
        for [name, text, tag] in rows {
            let _ = writeln!(out, "\t{name:names$} {text:types$} {tag}");
        }
        out + "}"
    }

    fn write_types(&mut self, catalog: &'s Catalog, symbols: &[Option<[String; 3]>]) -> String {
        for (tool, symbols) in catalog.tools.values().zip(symbols) {
            for (i, shape) in tool.shapes().enumerate() {
                self.input = i == 0;
                for &id in &shape.declared {
                    let assign = if self.declared(id).cyclic { "" } else { "= " };
                    let name = self.scope.name(id).to_string();
                    self.write_type(&catalog.declarations[id].value, &name, true, Some(assign));
                }
                if let Some(symbols) = symbols {
                    self.write_type(&shape.value, &symbols[i + 1], true, Some("= "));
                }
            }
        }
        let imports: Vec<String> = self
            .imports
            .iter()
            .map(|(path, prefix)| format!("{prefix}{}", quoted(path)))
            .collect();
        let imports = match imports.as_slice() {
            [] => String::new(),
            [only] => format!("\nimport {only}\n"),
            many => format!("\nimport (\n\t{}\n)\n", many.join("\n\t")),
        };
        imports + self.choice + self.cycle + &self.types
    }
}

fn write_client(catalog: &Catalog, tools: &Tools, symbols: &[Option<[String; 3]>]) -> String {
    let structured = tools.values().any(|tool| tool.output.is_some());
    let (mut imports, mut helpers) = (vec!["context", "maps", "slices", "strings"], String::new());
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
        client.push('\n');
        if !lines.is_empty() {
            let lead = vec![format!("{method} calls the {} tool.", plain(name))];
            for line in paragraphs([lead, lines]) {
                let _ = writeln!(client, "{}", format!("// {line}").trim_end());
            }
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
    let mut scope = Scope::new(catalog, Allocator::default(), type_identifier);
    let symbols: Vec<Option<[String; 3]>> = catalog
        .methods(|tool| go_identifier(&ascii_escaped(tool), usize::MAX))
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
        declared: Map::default(),
        fileless: BTreeSet::new(),
        input: false,
        imports: BTreeSet::new(),
        choice: "",
        cycle: "",
        types: String::new(),
    };
    let client = write_client(catalog, tools, &symbols);
    let types = writer.write_types(catalog, &symbols);
    Ok(vec![
        ("client.go", format!("package {package}\n{client}")),
        ("types.go", format!("package {package}\n{types}")),
    ])
}
