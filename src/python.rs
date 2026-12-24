use std::collections::BTreeSet;
use std::{mem, ptr};

use crate::generate::{Files, documentation, withheld};
use crate::hints::legend;
use crate::json::quoted;
use crate::names::{
    Allocator, Map, ascii_escaped, ascii_words, server_identifier, type_identifier, unusable,
};
use crate::schema::{self, Kind, Literal, LiteralKind, Parsed};
use crate::share::{
    Catalog, DeclarationId, Declarations, EXPORT_NAMES, Field, Merged, Rest, Returns, Scope, Type,
};
use crate::tools::{
    Refusal, Tool, Tools, description_lines, encode_tools, paragraphs, plain, section, summary,
};

pub const KEYWORDS: [&str; 35] = [
    "False", "None", "True", "and", "as", "assert", "async", "await", "break", "class", "continue",
    "def", "del", "elif", "else", "except", "finally", "for", "from", "global", "if", "import",
    "in", "is", "lambda", "nonlocal", "not", "or", "pass", "raise", "return", "try", "while",
    "with", "yield",
];

const MODULE_NAMES: [&str; 4] = ["Caller", "TOOLS", "ToolError", "text"];

const BUILTINS: [&str; 7] = ["bool", "dict", "float", "int", "list", "object", "str"];
const TYPING: [&str; 10] = [
    "Any",
    "Literal",
    "Never",
    "NotRequired",
    "Protocol",
    "TypeAlias",
    "TypedDict",
    "Union",
    "Unpack",
    "overload",
];
// The names the stub's types and methods use, and those client.pyi uses.
const STUB_TYPING: [&str; 8] = [
    "Literal",
    "Never",
    "NotRequired",
    "TypeAlias",
    "TypedDict",
    "Union",
    "Unpack",
    "overload",
];
const CLIENT_TYPING: [&str; 6] = ["Any", "Literal", "Never", "Protocol", "TypeAlias", "Union"];

#[derive(Clone, Copy)]
struct Spelling {
    builtins: &'static str,
    typing: &'static str,
}

const BARE: Spelling = Spelling {
    builtins: "",
    typing: "",
};
const QUALIFIED: Spelling = Spelling {
    builtins: "_builtins.",
    typing: "_typing.",
};

impl Spelling {
    fn imports(self, typing: &[&str]) -> String {
        if self.typing.is_empty() {
            format!("from typing import {}", typing.join(", "))
        } else {
            "import builtins as _builtins\nimport typing as _typing".into()
        }
    }
}

const IMPORTS: &str = "# mypy: disable-error-code=overload-cannot-match
import builtins as _builtins
import json as _json
import re as _re
import typing as _typing";

const NAMED: &str = r#"def _words(name: _builtins.str) -> _builtins.list[_builtins.str]:
    return [word.lower() for word in _re.split("[^A-Za-z0-9\u0080-\U0010ffff]+|(?<=[a-z0-9])(?=[A-Z])", name)]

def _spelled(name: _builtins.str) -> _builtins.str:
    return "".join(_words(name))

_SERVER_WORDS = _words(_SERVER)

def _folded(name: _builtins.str) -> _builtins.str:
    return "".join(word for word in _words(name) if word not in _SERVER_WORDS)

_SHAPES = {tool["name"]: {key: value for key, value in tool.items() if key != "name"} for tool in TOOLS}

def _named(key: _builtins.str, names: _typing.Collection[_builtins.str]) -> _builtins.str | None:
    if not _re.match("[A-Za-z0-9\u0080-\U0010ffff]", key):
        return None
    for fold in (_spelled, _folded):
        target = fold(key)
        matches = [name for name in names if fold(name) == target]
        distinct = [name for name in matches if not any(other != name and _SHAPES[name] == _SHAPES[other] and _spelled(name) == _spelled(_SERVER) + _spelled(other) for other in matches)]
        if matches:
            return distinct[0] if len(distinct) == 1 else None
    return None"#;

const SDK_IMPORTS: &str = "from mcp.types import CallToolResult as _CallToolResult
from mcp.types import TextContent as _TextContent";

const STUB_IMPORTS: &str =
    "# Each method raises ToolError if its tool fails. Full docs: client.pyi.
# mypy: disable-error-code=overload-cannot-match";

const CALLER: &str = "class Caller(_typing.Protocol):
    async def call_tool(self, name: _builtins.str, arguments: _builtins.dict[_builtins.str, _typing.Any] | None = None) -> _CallToolResult: ...

class ToolError(Exception):
    def __init__(self, tool: _builtins.str, result: _CallToolResult, message: _builtins.str) -> None:
        self.tool = tool
        self.result = result
        super().__init__(f\"{tool}: {message}\")

def text(result: _CallToolResult) -> _builtins.str:
    return \"\\n\".join(block.text for block in result.content if isinstance(block, _TextContent))

def _complete(tool: _builtins.str, result: _CallToolResult) -> _CallToolResult:
    if result.is_error:
        raise ToolError(tool, result, text(result) or \"tool failed\")
    return result

def _whole(tool: _builtins.str, result: _CallToolResult) -> _CallToolResult:
    if _complete(tool, result).structured_content is None:
        raise ToolError(tool, result, \"the result has no structured content\")
    return result

def _structured(tool: _builtins.str, result: _CallToolResult) -> _typing.Any:
    return _whole(tool, result).structured_content";

fn identifier(name: &str) -> bool {
    let mut bytes = name.bytes();
    bytes
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic())
        && bytes.all(|b| b.is_ascii_alphanumeric() || b == b'_')
        && !KEYWORDS.contains(&name)
}

fn method_name(tool: &str) -> String {
    if identifier(tool) {
        return tool.to_string();
    }
    let mut method = ascii_words(&ascii_escaped(tool))
        .collect::<Vec<_>>()
        .join("_");
    if method.is_empty() {
        method = "value".into();
    }
    if method.starts_with(|rune: char| rune.is_ascii_digit()) {
        method.insert(0, 'x');
    }
    if KEYWORDS.contains(&method.as_str()) {
        method.push('_');
    }
    method
}

fn block(header: String, members: &[String], separator: &str, indent: &str) -> String {
    let body = if members.is_empty() {
        format!("{indent}pass")
    } else {
        members.join(separator)
    };
    header + "\n" + &body
}

fn union(spelling: Spelling, members: &[String]) -> String {
    let literal = format!("{}Literal[", spelling.typing);
    let (literals, others): (Vec<&String>, Vec<&String>) = members
        .iter()
        .partition(|member| member.starts_with(&literal));
    let values = literals
        .iter()
        .map(|member| &member[literal.len()..member.len() - 1]);
    let values = values.collect::<Vec<_>>().join(", ");
    let merged = (!literals.is_empty()).then(|| format!("{literal}{values}]"));
    let members = merged.into_iter().chain(others.into_iter().cloned());
    match members.collect::<Vec<_>>().as_slice() {
        [only] => only.clone(),
        members => format!("{}Union[{}]", spelling.typing, members.join(", ")),
    }
}

pub fn declares(value: &Parsed) -> bool {
    matches!(
        value.kind(),
        Kind::Object {
            rest: schema::Rest::Closed,
            ..
        }
    )
}

struct Emitter<'d> {
    scope: Scope<'d>,
    shapes: Vec<String>,
    emitted: BTreeSet<DeclarationId>,
    defined: BTreeSet<DeclarationId>,
    members: Map<*const Field, String>,
    merging: bool,
    spelling: Spelling,
    // The declared names that the expressions rendered at the top level use.
    referenced: BTreeSet<String>,
}

impl Emitter<'_> {
    fn builtin(&self, name: &str) -> String {
        format!("{}{name}", self.spelling.builtins)
    }

    fn typing(&self, name: &str) -> String {
        format!("{}{name}", self.spelling.typing)
    }

    fn map(&self, item: &str) -> String {
        format!("{}[{}, {item}]", self.builtin("dict"), self.builtin("str"))
    }

    fn emit(&mut self, id: DeclarationId) {
        let declaration = &self.scope.declarations[id];
        self.emitted.insert(id);
        let merging = mem::replace(&mut self.merging, false);
        let referenced = mem::take(&mut self.referenced);
        let name = self.scope.name(id).to_string();
        if let Type::Object {
            fields,
            rest: Rest::Closed,
        } = &declaration.value
        {
            let members = self.members(own(fields), &name);
            self.typed_dict(&name, &members, &declaration.tags);
        } else {
            let rendered = self.render(&declaration.value, &name);
            let alias = self.typing("TypeAlias");
            let doc = docstring(facts(&declaration.tags).as_slice(), 0, 0);
            self.shapes
                .push(format!("{name}: {alias} = {rendered}{doc}"));
        }
        self.merging = merging;
        self.referenced = referenced;
        self.defined.insert(id);
    }

    fn emit_before_use(&mut self, id: DeclarationId) {
        if !self.scope.declarations[id].cyclic && !self.emitted.contains(&id) {
            self.emit(id);
        }
    }

    fn members<'t>(
        &mut self,
        fields: impl IntoIterator<Item = (&'t Field, bool)>,
        name: &str,
    ) -> Vec<(&'t Field, String)> {
        let members = fields.into_iter().map(|(field, required)| {
            let written = ptr::from_ref(field);
            let rendered = if let Some(rendered) = self.members.get(&written) {
                rendered.clone()
            } else {
                let name = format!("{name}{}", type_identifier(&field.name));
                let rendered = self.render(&field.value, &name);
                self.members.insert(written, rendered.clone());
                rendered
            };
            let member = if required {
                rendered
            } else {
                format!("{}[{rendered}]", self.typing("NotRequired"))
            };
            (field, member)
        });
        members.collect()
    }

    // Each field's facts follow it, unless a key cannot be written as a class
    // attribute. Then the facts follow the functional form, under Attributes.
    // Fields with facts are set apart by blank lines.
    fn typed_dict(&mut self, name: &str, members: &[(&Field, String)], tags: &[String]) {
        let typed_dict = self.typing("TypedDict");
        if members.iter().all(|(field, _)| identifier(&field.name)) {
            let notes: Vec<Option<String>> = members
                .iter()
                .map(|(field, _)| facts(&field.tags))
                .collect();
            let separator = if notes.iter().any(Option::is_some) {
                "\n\n"
            } else {
                "\n"
            };
            let lines = members.iter().zip(&notes).map(|((field, member), note)| {
                let doc = docstring(note.as_slice(), 4, 0);
                format!("    {}: {member}{doc}", field.name)
            });
            let doc = docstring(facts(tags).as_slice(), 4, 0);
            let header = format!("class {name}({typed_dict}):{doc}");
            let lines = lines.collect::<Vec<_>>();
            self.shapes.push(block(header, &lines, separator, "    "));
            return;
        }
        let entries = members
            .iter()
            .map(|(field, member)| format!("{}: {member}", quoted(&field.name)));
        let entries = entries.collect::<Vec<_>>().join(", ");
        let noted = members
            .iter()
            .filter_map(|(field, _)| Some((plain(&field.name), facts(&field.tags)?)));
        let noted = section(
            &["Attributes:"],
            &noted.collect::<Vec<_>>(),
            |(name, facts)| format!("    {name}: {facts}"),
        );
        let docs = [Vec::from_iter(facts(tags)), noted].concat();
        let doc = docstring(&docs, 0, 4);
        self.shapes.push(format!(
            "{name} = {typed_dict}({}, {{{entries}}}){doc}",
            quoted(name)
        ));
    }

    fn inline<'t>(
        &mut self,
        fields: impl IntoIterator<Item = (&'t Field, bool)>,
        name: &str,
    ) -> String {
        let referenced = mem::take(&mut self.referenced);
        let members = self.members(fields, name);
        self.referenced = referenced;
        let name = self.scope.names.unique(name);
        self.typed_dict(&name, &members, &[]);
        self.referenced.insert(name.clone());
        name
    }

    fn render(&mut self, value: &Type, name: &str) -> String {
        let declarations = self.scope.declarations;
        match value {
            Type::Declared(id) => {
                self.emit_before_use(*id);
                let name = self.scope.name(*id);
                self.referenced.insert(name.to_string());
                if self.defined.contains(id) {
                    name.to_string()
                } else {
                    quoted(name)
                }
            }
            Type::Never => self.typing("Never"),
            Type::String => self.builtin("str"),
            Type::Integer => self.builtin("int"),
            Type::Number => self.builtin("float"),
            Type::Boolean => self.builtin("bool"),
            Type::Null => "None".into(),
            Type::Literal(Literal { kind, json }) => match kind {
                LiteralKind::Null => "None".into(),
                LiteralKind::String => format!("{}[{json}]", self.typing("Literal")),
                LiteralKind::Bool(true) => format!("{}[True]", self.typing("Literal")),
                LiteralKind::Bool(false) => format!("{}[False]", self.typing("Literal")),
                // mypy rejects an integer Literal whose digits, sign aside, exceed 2**63 - 1.
                LiteralKind::Number
                    if json != "-0" && json.parse::<i64>().is_ok_and(|n| n != i64::MIN) =>
                {
                    format!("{}[{json}]", self.typing("Literal"))
                }
                LiteralKind::Number => self.builtin("float"),
                LiteralKind::Composite => self.builtin("object"),
            },
            Type::Array(item) => {
                let item = self.render(item, &format!("{name}Item"));
                format!("{}[{item}]", self.builtin("list"))
            }
            Type::Tuple { .. } => format!("{}[{}]", self.builtin("list"), self.builtin("object")),
            Type::Union(items) if items.is_empty() => self.typing("Never"),
            Type::Union(items) => {
                let rendered: Vec<String> =
                    items.iter().map(|item| self.render(item, name)).collect();
                union(self.spelling, &rendered)
            }
            Type::Intersection(items) => {
                let merging = self.merging;
                if let [only @ Type::Declared(id)] = items.as_slice()
                    && closed(&declarations[*id].value)
                {
                    return self.render(only, name);
                }
                let Some(Merged { fields, open }) =
                    declarations.merged(items, |base| !merging || !base.cyclic)
                else {
                    return self.render(declarations.part(items).unwrap_or(&Type::Unknown), name);
                };
                if open || fields.is_empty() {
                    return self.map(&self.builtin("object"));
                }
                for item in items {
                    if let Type::Declared(id) = item.unwrapped() {
                        self.emit_before_use(*id);
                    }
                }
                self.merging = true;
                let rendered = self.inline(fields, name);
                self.merging = merging;
                rendered
            }
            Type::Object {
                fields,
                rest: Rest::Closed,
            } => self.inline(own(fields), name),
            Type::Object { .. } => {
                let item = value.map_value().unwrap_or(&Type::Unknown);
                let item = self.render(item, &format!("{name}Value"));
                self.map(&item)
            }
            Type::Unknown => self.builtin("object"),
        }
    }

    fn input(&mut self, value: &Type, name: &str) -> (String, Vec<String>) {
        let declarations = self.scope.declarations;
        let (mut inputs, mut arguments) = (Vec::new(), Vec::new());
        let mut listed = BTreeSet::new();
        let mut pending = vec![value];
        while let Some(value) = pending.pop() {
            match value {
                Type::Declared(id) if !listed.insert(*id) => {}
                Type::Declared(id) if !closed(&declarations[*id].value) => {
                    pending.push(&declarations[*id].value);
                }
                Type::Union(items) if !items.is_empty() => pending.extend(items.iter().rev()),
                _ => {
                    let (input, argument) = match value.map_value() {
                        Some(item) => {
                            let item = self.render(item, &format!("{name}Value"));
                            (self.map(&item), item)
                        }
                        None => {
                            let input = self.render(value, name);
                            let argument = if self.referenced.contains(&input) {
                                format!("{}[{input}]", self.typing("Unpack"))
                            } else {
                                self.builtin("object")
                            };
                            (input, argument)
                        }
                    };
                    inputs.push(input);
                    arguments.push(argument);
                }
            }
        }
        (union(self.spelling, &inputs), arguments)
    }
}

fn own(fields: &[Field]) -> impl Iterator<Item = (&Field, bool)> {
    fields.iter().map(|field| (field, field.required))
}

fn facts(tags: &[String]) -> Option<String> {
    (!tags.is_empty()).then(|| tags.join(", "))
}

fn closed(value: &Type) -> bool {
    matches!(
        value,
        Type::Object {
            rest: Rest::Closed,
            ..
        }
    )
}

// A declaration is read once: where each names the one before twice, the work would double at every step.
fn never(value: &Type, declarations: &Declarations, read: &mut Map<DeclarationId, bool>) -> bool {
    match value {
        Type::Never => true,
        Type::Union(items) => items.iter().all(|item| never(item, declarations, read)),
        Type::Intersection(items) => items.iter().any(|item| never(item, declarations, read)),
        Type::Declared(id) => {
            if let Some(&never) = read.get(id) {
                return never;
            }
            let never = never(&declarations[*id].value, declarations, read);
            read.insert(*id, never);
            never
        }
        _ => false,
    }
}

const WIDTH: usize = 80;

fn indent(line: &str) -> usize {
    line.len() - line.trim_start_matches(' ').len()
}

fn wrap(line: &str, hang: usize) -> Vec<String> {
    if line.chars().count() <= WIDTH {
        return vec![line.into()];
    }
    let (mut lines, mut current) = (Vec::new(), line[..indent(line)].to_string());
    for word in line.split_whitespace() {
        let fresh = current.trim_start().is_empty();
        if !fresh && current.chars().count() + 1 + word.chars().count() > WIDTH {
            lines.push(mem::replace(&mut current, " ".repeat(hang)));
        } else if !fresh {
            current.push(' ');
        }
        current.push_str(word);
    }
    lines.push(current);
    lines
}

// A quote can end the string only beside another quote or at a line's end.
fn escaped(line: &str) -> String {
    if !line.contains(['\\', '"']) {
        return line.into();
    }
    let line = line.replace('\\', "\\\\");
    let mut runes = line.chars().peekable();
    let mut escaped = String::with_capacity(line.len());
    while let Some(rune) = runes.next() {
        if rune == '"' && runes.peek().is_none_or(|&next| next == '"') {
            escaped.push('\\');
        }
        escaped.push(rune);
    }
    escaped
}

// The docstring of lines, written at a column. One that does not fit on one
// line puts its quotes on lines of their own. A line that wraps continues at
// its own indent, or `hang` columns further in if it is indented.
fn docstring(lines: &[String], column: usize, hang: usize) -> String {
    let pad = " ".repeat(column);
    if let [line] = lines {
        let line = format!("{pad}\"\"\"{}\"\"\"", escaped(line));
        if line.chars().count() <= WIDTH {
            return format!("\n{line}");
        }
    }
    if lines.is_empty() {
        return String::new();
    }
    let mut source = vec![format!("{pad}\"\"\"")];
    for line in lines {
        let hang = if line.starts_with(' ') { hang } else { 0 };
        let line = format!("{pad}{}", escaped(line));
        source.extend(wrap(line.trim_end(), indent(&line) + hang));
    }
    source.push(format!("{pad}\"\"\""));
    format!("\n{}", source.join("\n"))
}

const RESULT: &str = "_CallToolResult";

// The method's definition and its declaration. The definition returns
// Outputs.<method> and carries the whole description; the declaration
// returns the output's type and carries the summary. Both carry the hints.
fn write_method(
    spelling: Spelling,
    name: &str,
    tool: &Tool,
    method: &str,
    arguments: &[String],
    returns: &Returns<String>,
    never: bool,
) -> (String, String) {
    let name = quoted(name);
    let call = format!("await self._caller.call_tool({name}, {{**arguments}})");
    let output = format!("Outputs.{method}");
    let (declared, returned, result) = match returns {
        Returns::Structured(declared) if never => {
            let reason = quoted("no result satisfies the tool's output schema");
            let error = format!("ToolError({name}, _complete({name}, {call}), {reason})");
            (declared.as_str(), output.as_str(), error)
        }
        Returns::Structured(declared) => {
            let cast = quoted(&output);
            let result = format!("_typing.cast({cast}, _structured({name}, {call}))");
            (declared.as_str(), output.as_str(), result)
        }
        Returns::Result(_) => (RESULT, RESULT, format!("_whole({name}, {call})")),
        Returns::Content => (RESULT, RESULT, format!("_complete({name}, {call})")),
    };
    let verb = if never { "raise" } else { "return" };
    let signature = |argument: &str, returned: &str| {
        format!("    async def {method}(self, /, **arguments: {argument}) -> {returned}:")
    };
    let overload = match arguments {
        [_] => String::new(),
        _ => format!("    @{}overload\n", spelling.typing),
    };
    let hints = section(&["Hints:"], &tool.hints.held(), |h| format!("    {h}"));
    let summary = docstring(
        &paragraphs([Vec::from_iter(summary(tool)), hints.clone()]),
        8,
        0,
    );
    let summary = if summary.is_empty() { " ..." } else { &summary };
    let declare = |(i, arg): (usize, &String)| {
        let body = if i == 0 { summary } else { " ..." };
        format!("{overload}{}{body}", signature(arg, declared))
    };
    let stub: Vec<String> = arguments.iter().enumerate().map(declare).collect();
    let stub = stub.join("\n");
    let (overloads, argument) = match arguments {
        [argument] => (String::new(), argument.clone()),
        arguments => (
            arguments
                .iter()
                .map(|arg| format!("{overload}{} ...\n", signature(arg, returned)))
                .collect(),
            format!("{}object", spelling.builtins),
        ),
    };
    let docstring = docstring(&paragraphs([description_lines(tool), hints]), 8, 0);
    let defined = format!(
        "{overloads}{}{docstring}\n        {verb} {result}",
        signature(&argument, returned)
    );
    (defined, stub)
}

fn write_doc(method: &str, tool: &Tool, whole: bool) -> Option<String> {
    let within = if whole { "structured_content." } else { "" };
    let docstring = docstring(&documentation(tool, "Args:", "    ", within), 4, 4);
    (!docstring.is_empty()).then(|| format!("    {method} = _Client.{method}{docstring}"))
}

fn declare_caller(spelling: Spelling) -> String {
    let (b, t) = (spelling.builtins, spelling.typing);
    format!(
        "class Caller({t}Protocol):
    async def call_tool(self, name: {b}str, arguments: {b}dict[{b}str, {t}Any] | None = None) -> _CallToolResult: ...

class ToolError(Exception):
    tool: {b}str
    result: _CallToolResult
    def __init__(self, tool: {b}str, result: _CallToolResult, message: {b}str) -> None: ...

def text(result: _CallToolResult) -> {b}str:
    \"\"\"Joins the text blocks of a tool's result with newlines.

    A tool without an output schema declares no format for its text, so
    parsing it is up to the program.
    \"\"\""
    )
}

pub fn package(name: &str, catalog: &Catalog, tools: &Tools) -> Result<Files, Refusal> {
    let class = server_identifier(name)?;
    let mut reserved = [EXPORT_NAMES.as_slice(), &MODULE_NAMES].concat();
    if KEYWORDS.contains(&class.as_str()) || reserved.contains(&class.as_str()) {
        let reason = format!("gives the Python class name {class}, which the module cannot use");
        return Err(unusable(name, &reason));
    }
    let methods = catalog.methods(method_name);
    let fields = catalog.tools.values().flat_map(|tool| tool.shapes());
    let fields = fields
        .flat_map(|shape| &shape.named)
        .map(|field| field.name.as_str());
    let members = methods.iter().map(String::as_str).chain(fields);
    let members: Vec<&str> = members.chain([class.as_str()]).collect();
    let shadowed = members
        .iter()
        .any(|name| BUILTINS.contains(name) || TYPING.contains(name));
    let spelling = if shadowed { QUALIFIED } else { BARE };
    reserved.extend(members);
    reserved.extend(BUILTINS.iter().chain(&TYPING).copied());
    let mut emitter = Emitter {
        scope: Scope::new(catalog, Allocator::reserving(&reserved)),
        shapes: Vec::new(),
        emitted: BTreeSet::new(),
        defined: BTreeSet::new(),
        members: Map::default(),
        merging: false,
        spelling,
        referenced: BTreeSet::new(),
    };
    let alias = format!("{}TypeAlias", spelling.typing);
    let mut exports: [Vec<String>; 4] = Default::default();
    let (called, uncalled): (Vec<_>, Vec<_>) = methods
        .iter()
        .zip(&catalog.tools)
        .partition(|(_, (tool, _))| tools.contains_key(*tool));
    let named = called.iter().map(|&(method, (_, tool))| (method, tool));
    let mut no_such_tool = catalog.no_such_tool(named, "**");
    let (mut names, mut unknown) = ("_METHODS", "tool is None");
    if !uncalled.is_empty() {
        // A name for a tool the client cannot call must not find another tool.
        (names, unknown) = ("_SHAPES", "tool not in _METHODS");
        let uncalled: Vec<&str> = uncalled.iter().map(|(method, _)| method.as_str()).collect();
        no_such_tool += &format!(
            "; this client cannot call a tool that must run as an MCP task (execution.taskSupport \"required\"): {}",
            uncalled.join(", ")
        );
    }
    let no_such_tool = quoted(&format!(": {no_such_tool}"));
    let mut body = vec![format!(
        "class {class}:\n    def __init__(self, caller: Caller) -> None:\n        self._caller = caller\n\n    def __getattr__(self, name: _builtins.str) -> _typing.Any:\n        tool = name if name in _METHODS else _named(name, {names})\n        if {unknown}:\n            raise _builtins.AttributeError(name + {no_such_tool})\n        return _builtins.getattr(self, _METHODS[tool])"
    )];
    let mut declared = vec![format!(
        "class {class}:\n    def __init__(self, caller: Caller) -> None: ..."
    )];
    let mut docs = Vec::new();
    for ((name, tool), method) in catalog.tools.iter().zip(&methods) {
        let prefix = type_identifier(name);
        for &id in tool.shapes().flat_map(|shape| &shape.declared) {
            if catalog.declarations[id].cyclic {
                emitter.emit(id);
            }
        }
        let (input, arguments) = emitter.input(&tool.input.value, &format!("{prefix}Input"));
        let output = format!("{prefix}Output");
        let returns = tool
            .returns
            .map(|shape| emitter.render(&shape.value, &output));
        if let Some(listed) = tools.get(name) {
            let output = tool.returns.output();
            let never = output.is_some_and(|shape| {
                never(&shape.value, &catalog.declarations, &mut Map::default())
            });
            let (defined, stub) =
                write_method(spelling, name, listed, method, &arguments, &returns, never);
            body.push(defined);
            declared.push(stub);
            let whole = matches!(returns, Returns::Result(_));
            docs.extend(write_doc(method, listed, whole));
        } else {
            let typed = format!("Inputs.{method} and Outputs.{method} type");
            declared.push(format!("    # {}", withheld(name, &typed)));
        }
        let output = match returns {
            Returns::Structured(output) => output,
            Returns::Result(_) | Returns::Content => RESULT.into(),
        };
        exports[0].push(format!("    {method}: {alias} = {input}"));
        exports[1].push(format!("    {method}: {alias} = {output}"));
        for (i, shape) in tool.shapes().enumerate() {
            let mut types = Vec::new();
            for Field { name, value, .. } in &shape.named {
                if identifier(name) {
                    let label = format!("{prefix}{}{}", EXPORT_NAMES[i], type_identifier(name));
                    let rendered = emitter.render(value, &label);
                    types.push(format!("        {name}: {alias} = {rendered}"));
                }
            }
            if !types.is_empty() {
                let header = format!("    class {method}:");
                exports[i + 2].push(block(header, &types, "\n", "        "));
            }
        }
    }
    let types = emitter.shapes;
    let exports: Vec<String> = EXPORT_NAMES
        .iter()
        .zip(&exports)
        .map(|(name, lines)| block(format!("class {name}:"), lines, "\n", "    "))
        .collect();
    let (b, t) = (spelling.builtins, spelling.typing);
    let tools_type = format!("{b}list[{b}dict[{b}str, {t}Any]]");
    let imports = match spelling.typing {
        "" => format!("{IMPORTS}\n{}\n\n{SDK_IMPORTS}", spelling.imports(&TYPING)),
        _ => format!("{IMPORTS}\n\n{SDK_IMPORTS}"),
    };
    let listed = quoted(&encode_tools(tools));
    let listed = format!("TOOLS: {tools_type} = _json.loads({listed})");
    let entries: Vec<String> = called
        .iter()
        .map(|(method, (tool, _))| format!("{}: {}", quoted(tool), quoted(method)))
        .collect();
    let uncalled = uncalled
        .iter()
        .map(|(_, (tool, _))| format!("\n\n_SHAPES[{}] = {{}}", quoted(tool)));
    let methods = format!(
        "_SERVER = {}\n_METHODS: _builtins.dict[_builtins.str, _builtins.str] = {{{}}}\n\n{NAMED}{}",
        quoted(name),
        entries.join(", "),
        uncalled.collect::<String>()
    );
    let mut module = vec![imports.as_str()];
    module.extend(types.iter().chain(&exports).map(String::as_str));
    module.extend([&listed, CALLER, &methods]);
    module.extend(body.iter().map(String::as_str));
    let module = module.join("\n\n") + "\n";
    let sdk = "from mcp.types import CallToolResult as _CallToolResult";
    let exported = EXPORT_NAMES.iter().chain(&MODULE_NAMES);
    let exported = exported.map(|name| format!("{name} as {name}"));
    let legend = legend(tools, "Each method's docstring lists under Hints", "");
    let mut stub = vec![format!(
        "{STUB_IMPORTS}\n{}{}\n\n{sdk}\nfrom .client import {}",
        legend
            .map(|legend| format!("# {legend}\n"))
            .unwrap_or_default(),
        spelling.imports(&STUB_TYPING),
        exported.collect::<Vec<_>>().join(", ")
    )];
    stub.extend(types);
    stub.extend(declared);
    let imported = (!docs.is_empty()).then(|| format!("{class} as _Client"));
    let imported: Vec<String> = imported.into_iter().chain(emitter.referenced).collect();
    let mut header = format!("{}\n\n{sdk}", spelling.imports(&CLIENT_TYPING));
    if !imported.is_empty() {
        header += &format!("\nfrom . import {}", imported.join(", "));
    }
    let mut client = vec![header];
    client.extend(exports);
    client.push(format!("TOOLS: {tools_type}"));
    client.push(declare_caller(spelling));
    client.push(block("class Docs:".into(), &docs, "\n\n", "    "));
    Ok(vec![
        ("__init__.py", module),
        ("__init__.pyi", stub.join("\n\n") + "\n"),
        ("client.pyi", client.join("\n\n") + "\n"),
    ])
}
