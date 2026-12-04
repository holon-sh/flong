use std::collections::BTreeSet;
use std::{mem, ptr};

use crate::generate::Files;
use crate::json::quoted;
use crate::names::{Allocator, Map, ascii_words, server_identifier, type_identifier, unusable};
use crate::schema::{self, Kind, Literal, LiteralKind, Parsed};
use crate::share::{Catalog, DeclarationId, EXPORT_NAMES, Field, Merged, Rest, Scope, Type};
use crate::tools::{Doc, Refusal, Tool, Tools, doc, encode_tools, paragraphs, section};

pub const KEYWORDS: [&str; 35] = [
    "False", "None", "True", "and", "as", "assert", "async", "await", "break", "class", "continue",
    "def", "del", "elif", "else", "except", "finally", "for", "from", "global", "if", "import",
    "in", "is", "lambda", "nonlocal", "not", "or", "pass", "raise", "return", "try", "while",
    "with", "yield",
];

const MODULE_NAMES: [&str; 3] = ["Caller", "TOOLS", "ToolError"];

const IMPORTS: &str = "# mypy: disable-error-code=overload-cannot-match
from __future__ import annotations

import builtins as _builtins
import json as _json
import typing as _typing

from mcp.types import CallToolResult as _CallToolResult
from mcp.types import TextContent as _TextContent";

const CALLER: &str = "class Caller(_typing.Protocol):
    async def call_tool(self, name: _builtins.str, arguments: _builtins.dict[_builtins.str, _typing.Any] | None = None) -> _CallToolResult: ...

class ToolError(Exception):
    def __init__(self, tool: _builtins.str, result: _CallToolResult, message: _builtins.str) -> None:
        self.tool = tool
        self.result = result
        super().__init__(f\"{tool}: {message}\")

def _complete(tool: _builtins.str, result: _CallToolResult) -> _CallToolResult:
    if result.is_error:
        raise ToolError(tool, result, \" \".join(part.text for part in result.content if isinstance(part, _TextContent)) or \"tool failed\")
    return result

def _structured(tool: _builtins.str, result: _CallToolResult) -> _typing.Any:
    if _complete(tool, result).structured_content is None:
        raise ToolError(tool, result, \"the result has no structured content\")
    return result.structured_content";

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
    let mut method = ascii_words(tool).collect::<Vec<_>>().join("_");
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

fn block(header: &str, lines: &[String], indent: &str) -> String {
    if lines.is_empty() {
        format!("{header}\n{indent}pass")
    } else {
        format!("{header}\n{}", lines.join("\n"))
    }
}

fn union(members: &[String]) -> String {
    match members {
        [only] => only.clone(),
        members => format!("_typing.Union[{}]", members.join(", ")),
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
}

impl Emitter<'_> {
    fn emit(&mut self, id: DeclarationId) {
        let value = &self.scope.declarations[id].value;
        self.emitted.insert(id);
        let merging = mem::replace(&mut self.merging, false);
        let name = self.scope.name(id).to_string();
        if let Type::Object {
            fields,
            rest: Rest::Closed,
        } = value
        {
            let members = self.members(fields, &name);
            self.typed_dict(&name, &members);
        } else {
            let rendered = self.render(value, &name);
            self.shapes
                .push(format!("{name}: _typing.TypeAlias = {rendered}"));
        }
        self.merging = merging;
        self.defined.insert(id);
    }

    fn emit_before_use(&mut self, id: DeclarationId) {
        if !self.scope.declarations[id].cyclic && !self.emitted.contains(&id) {
            self.emit(id);
        }
    }

    fn members<'t>(&mut self, fields: impl IntoIterator<Item = &'t Field>, name: &str) -> String {
        let members = fields.into_iter().map(|field| {
            let written = ptr::from_ref(field);
            if let Some(member) = self.members.get(&written) {
                return member.clone();
            }
            let name = format!("{name}{}", type_identifier(&field.name));
            let rendered = self.render(&field.value, &name);
            let key = quoted(&field.name);
            let member = if field.required {
                format!("{key}: {rendered}")
            } else {
                format!("{key}: _typing.NotRequired[{rendered}]")
            };
            self.members.insert(written, member.clone());
            member
        });
        members.collect::<Vec<_>>().join(", ")
    }

    fn typed_dict(&mut self, name: &str, members: &str) {
        let quoted = quoted(name);
        self.shapes.push(format!(
            "{name} = _typing.TypedDict({quoted}, {{{members}}})"
        ));
    }

    fn inline<'t>(&mut self, fields: impl IntoIterator<Item = &'t Field>, name: &str) -> String {
        let members = self.members(fields, name);
        let name = self.scope.names.unique(name);
        self.typed_dict(&name, &members);
        name
    }

    fn render(&mut self, value: &Type, name: &str) -> String {
        let declarations = self.scope.declarations;
        match value {
            Type::Declared(id) => {
                self.emit_before_use(*id);
                let name = self.scope.name(*id);
                if self.defined.contains(id) {
                    name.to_string()
                } else {
                    quoted(name)
                }
            }
            Type::Never => "_typing.Never".into(),
            Type::String => "_builtins.str".into(),
            Type::Integer => "_builtins.int".into(),
            Type::Number => "_builtins.float".into(),
            Type::Boolean => "_builtins.bool".into(),
            Type::Null => "None".into(),
            Type::Literal(Literal { kind, json }) => match kind {
                LiteralKind::Null => "None".into(),
                LiteralKind::String => format!("_typing.Literal[{json}]"),
                LiteralKind::Bool(true) => "_typing.Literal[True]".into(),
                LiteralKind::Bool(false) => "_typing.Literal[False]".into(),
                LiteralKind::Number if json != "-0" && !json.contains(['.', 'e', 'E']) => {
                    format!("_typing.Literal[{json}]")
                }
                LiteralKind::Number => "_builtins.float".into(),
                LiteralKind::Composite => "_builtins.object".into(),
            },
            Type::Array(item) => format!(
                "_builtins.list[{}]",
                self.render(item, &format!("{name}Item"))
            ),
            Type::Tuple { .. } => "_builtins.list[_builtins.object]".into(),
            Type::Union(items) if items.is_empty() => "_typing.Never".into(),
            Type::Union(items) => {
                let rendered: Vec<String> =
                    items.iter().map(|item| self.render(item, name)).collect();
                union(&rendered)
            }
            Type::Intersection(items) => {
                let merging = self.merging;
                if let [only @ Type::Declared(id)] = items.as_slice()
                    && closed(&declarations[*id].value)
                {
                    return self.render(only, name);
                }
                let Some(Merged { fields, .. }) =
                    declarations.merged(items, |base| !merging || !base.cyclic)
                else {
                    return "_builtins.object".into();
                };
                if fields.is_empty() {
                    return map("_builtins.object");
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
            } => self.inline(fields, name),
            Type::Object { .. } => match value.map_value() {
                Some(item) => map(&self.render(item, &format!("{name}Value"))),
                None => map("_builtins.object"),
            },
            Type::Unknown => "_builtins.object".into(),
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
                            (map(&item), item)
                        }
                        None => {
                            let input = self.render(value, name);
                            let argument = if self.scope.names.taken(&input) {
                                format!("_typing.Unpack[{input}]")
                            } else {
                                "_builtins.object".into()
                            };
                            (input, argument)
                        }
                    };
                    inputs.push(input);
                    arguments.push(argument);
                }
            }
        }
        (union(&inputs), arguments)
    }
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

fn map(item: &str) -> String {
    format!("_builtins.dict[_builtins.str, {item}]")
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

fn docstring(tool: &Tool) -> String {
    let Doc {
        description,
        arguments,
        returns,
    } = doc(tool);
    let described = description.len();
    let field = |path: &str, note: &str| format!("        {path}: {note}");
    let lines = paragraphs([
        description,
        section(
            &["Args:", "    **arguments: The tool's arguments."],
            &arguments,
            field,
        ),
        section(
            &["Returns:", "    The tool's structured content."],
            &returns,
            field,
        ),
    ]);
    let mut source = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        let quotes = if i == 0 { "\"\"\"" } else { "" };
        let line = line.replace('\\', "\\\\").replace('"', "\\\"");
        let line = format!("        {quotes}{line}");
        let hang = if i < described { 0 } else { 4 };
        source.extend(wrap(line.trim_end(), indent(&line) + hang));
    }
    match source.as_slice() {
        [] => String::new(),
        [line] if line.chars().count() + 3 <= WIDTH => format!("\n{line}\"\"\""),
        lines => format!("\n{}\n        \"\"\"", lines.join("\n")),
    }
}

fn write_method(name: &str, tool: &Tool, method: &str, arguments: &[String]) -> String {
    let docstring = docstring(tool);
    let name = quoted(name);
    let call = format!("await self._caller.call_tool({name}, {{**arguments}})");
    let output = format!("Outputs.{method}");
    let (returned, result) = if tool.output.is_some() {
        let cast = quoted(&output);
        (
            output.as_str(),
            format!("_typing.cast({cast}, _structured({name}, {call}))"),
        )
    } else {
        ("_CallToolResult", format!("_complete({name}, {call})"))
    };
    let signature = |argument: &str| {
        format!("    async def {method}(self, /, **arguments: {argument}) -> {returned}:")
    };
    let (overloads, argument) = match arguments {
        [argument] => (String::new(), argument.as_str()),
        arguments => {
            let overload =
                |argument: &String| format!("    @_typing.overload\n{} ...\n", signature(argument));
            (arguments.iter().map(overload).collect(), "_builtins.object")
        }
    };
    format!(
        "{overloads}{}{docstring}\n        return {result}",
        signature(argument)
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
    reserved.push(&class);
    reserved.extend(methods.iter().map(String::as_str));
    let mut emitter = Emitter {
        scope: Scope::new(catalog, Allocator::reserving(&reserved)),
        shapes: Vec::new(),
        emitted: BTreeSet::new(),
        defined: BTreeSet::new(),
        members: Map::default(),
        merging: false,
    };
    let mut exports: [Vec<String>; 4] = Default::default();
    let mut body = vec![format!(
        "class {class}:\n    def __init__(self, caller: Caller) -> None:\n        self._caller = caller"
    )];
    for ((name, tool), method) in catalog.tools.iter().zip(&methods) {
        let prefix = type_identifier(name);
        for &id in tool.shapes().flat_map(|shape| &shape.declared) {
            if catalog.declarations[id].cyclic {
                emitter.emit(id);
            }
        }
        let (input, arguments) = emitter.input(&tool.input.value, &format!("{prefix}Input"));
        let output = tool.output.as_ref();
        let output = output.map(|shape| emitter.render(&shape.value, &format!("{prefix}Output")));
        body.push(write_method(name, &tools[name], method, &arguments));
        let rendered = [input].into_iter().chain(output);
        for (i, (shape, rendered)) in tool.shapes().zip(rendered).enumerate() {
            exports[i].push(format!("    {method}: _typing.TypeAlias = {rendered}"));
            let mut types = Vec::new();
            for Field { name, value, .. } in &shape.named {
                if identifier(name) {
                    let label = format!("{prefix}{}{}", EXPORT_NAMES[i], type_identifier(name));
                    let rendered = emitter.render(value, &label);
                    types.push(format!("        {name}: _typing.TypeAlias = {rendered}"));
                }
            }
            if !types.is_empty() {
                exports[i + 2].push(block(&format!("    class {method}:"), &types, "        "));
            }
        }
    }
    let mut sections = vec![IMPORTS.to_string()];
    sections.append(&mut emitter.shapes);
    for (name, lines) in EXPORT_NAMES.iter().zip(&exports) {
        sections.push(block(&format!("class {name}:"), lines, "    "));
    }
    sections.push(format!(
        "TOOLS: _builtins.list[_builtins.dict[_builtins.str, _typing.Any]] = _json.loads({})",
        quoted(&encode_tools(tools))
    ));
    sections.push(CALLER.to_string());
    sections.extend(body);
    Ok(vec![("__init__.py", sections.join("\n\n") + "\n")])
}
