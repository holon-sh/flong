use std::collections::{BTreeMap, BTreeSet};
use std::ptr;

use crate::json::{escaped_len, quoted, write_string};
use crate::names::{Allocator, Map, ascii_words, type_identifier};
use crate::quote::write_quoted;
use crate::schema::{Basic, Field, Kind, Rest, Shape};
use crate::share::{Catalog, Declaration, Scope, Type};

const HEADER: &str = "# Input alternatives share a result type; redundant overloads are harmless.
# mypy: disable-error-code=overload-cannot-match
from __future__ import annotations

import json as _json

from holon.client import Apps as _Apps
from holon.client import Binding as _Binding
from holon.client import CallOptions as _CallOptions
from holon.client import CompleteResult as _CompleteResult
from holon.client import ToolCall as ToolCall
from holon.client import ToolResult as _ToolResult

import builtins as _builtins
import typing as _typing";

const OWN_HEADER: &str = "# mypy: disable-error-code=overload-cannot-match
from __future__ import annotations

import builtins as _builtins
import typing as _typing

from holon.client import ToolCall as ToolCall";

const TYPE_IMPORTS: &str = "if _typing.TYPE_CHECKING:
    from holon.client import CreateTaskResult as _CreateTaskResult
    from holon.client import DetailedTask as _DetailedTask
    from mcp.types import InputResponses as _InputResponses";

const FILES: &str = "from holon.ext.files import File as _File";
const EVENTS: &str = "from holon.ext.events import Subscription as _Subscription";

const TASKS: &str = "    async def get_task(self, task_id: _builtins.str, *, timeout: _builtins.float | None = ...) -> _DetailedTask: ...
    async def update_task(self, task_id: _builtins.str, input_responses: _InputResponses, *, timeout: _builtins.float | None = ...) -> None: ...
    async def cancel_task(self, task_id: _builtins.str, *, timeout: _builtins.float | None = ...) -> None: ...";

const LIST: &str =
    "    async def list(self) -> _builtins.list[_builtins.dict[_builtins.str, _typing.Any]]: ...";

const LOADS: &str = "\n\n_identity, _contracts, _methods, _own = _json.loads(";

const CLIENTS: &str = ")

def _clients(bindings: _typing.Mapping[str, _Binding] | None = None) -> _Clients:
    apps = _Apps(_identity, _contracts, bindings, own=_own)
    for binding in _methods if bindings is None else _methods.keys() & bindings:
        tools = apps[binding].tools
        for tool, method in _methods[binding].items():
            setattr(tools, method, getattr(tools, tool))
    return _typing.cast(_Clients, apps)

apps = _clients()

def create_apps(bindings: _typing.Mapping[str, _Binding]) -> _Clients:
    return _clients(bindings)
";

const KEYWORDS: [&str; 35] = [
    "False", "None", "True", "and", "as", "assert", "async", "await", "break", "class", "continue",
    "def", "del", "elif", "else", "except", "finally", "for", "from", "global", "if", "import",
    "in", "is", "lambda", "nonlocal", "not", "or", "pass", "raise", "return", "try", "while",
    "with", "yield",
];

const EXPORTS: [&str; 4] = ["Inputs", "Outputs", "InputTypes", "OutputTypes"];

fn identifier(name: &str) -> bool {
    name.starts_with(|first: char| first.is_ascii_alphabetic())
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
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
    if method.starts_with(|first: char| first.is_ascii_digit()) {
        method.insert(0, 'x');
    }
    if KEYWORDS.contains(&method.as_str()) {
        method.push('_');
    }
    method
}

fn block(header: &str, lines: &[String], indent: &str) -> String {
    let body = if lines.is_empty() {
        format!("{indent}pass")
    } else {
        lines.join("\n")
    };
    format!("{header}\n{body}")
}

fn append(text: &mut String, sections: Vec<String>) {
    text.reserve_exact(
        sections
            .iter()
            .map(|section| section.len() + 2)
            .sum::<usize>()
            + 1,
    );
    for section in sections {
        text.push_str("\n\n");
        text.push_str(&section);
    }
}

fn class(name: &str, lines: &[String]) -> String {
    block(&format!("class {name}(_typing.Protocol):"), lines, "    ")
}

fn overloaded(lines: Vec<String>) -> Vec<String> {
    let overload = if lines.len() > 1 {
        "    @_typing.overload\n"
    } else {
        ""
    };
    lines
        .into_iter()
        .map(|line| format!("{overload}{line}"))
        .collect()
}

fn prepares(arguments: &[String]) -> Vec<String> {
    let prepare =
        |taken| format!("    def prepare(self, /, **arguments: {taken}) -> ToolCall: ...");
    overloaded(arguments.iter().map(prepare).collect())
}

pub fn typed_dict<T>(kind: &Kind<T>) -> bool {
    matches!(
        kind,
        Kind::Object {
            rest: Rest::Closed,
            ..
        }
    )
}

struct Emitter<'s, 'd> {
    scope: &'s mut Scope<'d>,
    shapes: Vec<String>,
    classes: Vec<String>,
    emitted: BTreeSet<usize>,
    merged: Map<*const Field<Type>, String>,
    declaring: bool,
    merging: bool,
    files: bool,
}

impl<'s, 'd> Emitter<'s, 'd> {
    fn new(scope: &'s mut Scope<'d>) -> Self {
        Emitter {
            scope,
            shapes: Vec::new(),
            classes: Vec::new(),
            emitted: BTreeSet::new(),
            merged: Map::default(),
            declaring: false,
            merging: false,
            files: false,
        }
    }

    fn unique(&mut self, name: String) -> String {
        self.scope.names.unique(&name)
    }

    fn declare(&mut self, shape: &Shape<Type, usize>) {
        self.declaring = true;
        for &id in &shape.declared {
            if self.scope.declarations[id].cyclic {
                self.emit(id);
            }
        }
        self.declaring = false;
    }

    fn emit(&mut self, id: usize) {
        let value = &self.scope.declarations[id].value;
        let name = self.scope.name(id).to_string();
        let alias = !typed_dict(&value.kind);
        self.emitted.insert(id);
        if !alias {
            self.scope.names.release(&name);
        }
        let rendered = self.render(value, &name);
        if alias {
            self.shapes
                .push(format!("{name}: _typing.TypeAlias = {rendered}"));
        }
    }

    fn render(&mut self, value: &Type, name: &str) -> String {
        let declarations = self.scope.declarations;
        match &value.kind {
            Kind::Declared(id) => {
                let cyclic = declarations[*id].cyclic;
                if !cyclic && !self.emitted.contains(id) {
                    self.emit(*id);
                }
                let declared = self.scope.name(*id);
                if self.declaring && cyclic {
                    quoted(declared)
                } else {
                    declared.to_string()
                }
            }
            Kind::Basic(basic) => {
                self.files |= *basic == Basic::File;
                match basic {
                    Basic::Unknown => "_builtins.object",
                    Basic::Never => "_typing.Never",
                    Basic::String => "_builtins.str",
                    Basic::Integer => "_builtins.int",
                    Basic::Number => "_builtins.float",
                    Basic::Boolean => "_builtins.bool",
                    Basic::Null => "None",
                    Basic::File => "_File",
                }
                .into()
            }
            Kind::Literal(json) => match json.as_str() {
                "null" => "None".into(),
                "true" => "_typing.Literal[True]".into(),
                "false" => "_typing.Literal[False]".into(),
                _ if json.starts_with(['[', '{']) => "_builtins.object".into(),
                _ if json.starts_with('"') => format!("_typing.Literal[{json}]"),
                _ if json == "-0" || json.contains(['.', 'e', 'E']) => "_builtins.float".into(),
                _ => format!("_typing.Literal[{json}]"),
            },
            Kind::Array(item) => {
                format!(
                    "_builtins.list[{}]",
                    self.render(item, &format!("{name}Item"))
                )
            }
            Kind::Tuple { .. } => "_builtins.list[_builtins.object]".into(),
            Kind::Union(items) if items.is_empty() => "_typing.Never".into(),
            Kind::Union(items) => {
                let rendered: Vec<String> =
                    items.iter().map(|item| self.render(item, name)).collect();
                let cyclic = |item: &Type| matches!(&item.kind, Kind::Declared(id) if declarations[*id].cyclic);
                if self.declaring && items.iter().any(cyclic) {
                    format!("_typing.Union[{}]", rendered.join(", "))
                } else {
                    rendered.join(" | ")
                }
            }
            Kind::Intersection(items) => {
                if let [only] = items.as_slice()
                    && let Kind::Declared(id) = &only.kind
                    && typed_dict(&declarations[*id].value.kind)
                {
                    return self.render(only, name);
                }
                let merging = std::mem::replace(&mut self.merging, true);
                let rendered = self.merge(items, name, !merging);
                self.merging = merging;
                rendered
            }
            Kind::Object {
                fields,
                rest: Rest::Closed,
            } => {
                let members: Vec<String> = fields
                    .iter()
                    .map(|field| self.member(field, name))
                    .collect();
                self.dictionary(&members, name)
            }
            Kind::Object { fields, rest } => {
                let rendered = match rest {
                    Rest::Open(value) if fields.is_empty() => {
                        self.render(value, &format!("{name}Value"))
                    }
                    _ => "_builtins.object".into(),
                };
                format!("_builtins.dict[_builtins.str, {rendered}]")
            }
        }
    }

    fn member(&mut self, field: &Field<Type>, name: &str) -> String {
        let mut member = self.render(
            &field.value,
            &format!("{name}{}", type_identifier(&field.name)),
        );
        if !field.required {
            member = format!("_typing.NotRequired[{member}]");
        }
        format!("{}: {member}", quoted(&field.name))
    }

    fn dictionary(&mut self, members: &[String], name: &str) -> String {
        let name = self.scope.names.unique(name);
        self.shapes.push(format!(
            "{name} = _typing.TypedDict({}, {{{}}})",
            quoted(&name),
            members.join(", ")
        ));
        name
    }

    fn merge(&mut self, items: &[Type], name: &str, inline: bool) -> String {
        let declarations = self.scope.declarations;
        let mut combined: BTreeMap<&str, (&Field<Type>, bool)> = BTreeMap::new();
        for item in items {
            let (kind, declared) = match &item.kind {
                Kind::Declared(id) if inline || !declarations[*id].cyclic => {
                    (&declarations[*id].value.kind, true)
                }
                kind => (kind, false),
            };
            let Kind::Object { fields, .. } = kind else {
                return "_builtins.object".into();
            };
            for field in fields {
                if combined
                    .get(field.name.as_str())
                    .is_some_and(|(previous, _)| *previous != field)
                {
                    return "_builtins.object".into();
                }
                combined.insert(&field.name, (field, declared));
            }
        }
        if combined.is_empty() {
            return "_builtins.dict[_builtins.str, _builtins.object]".into();
        }
        let mut members = Vec::with_capacity(combined.len());
        for (field, declared) in combined.into_values() {
            if let Some(member) = self.merged.get(&ptr::from_ref(field)) {
                members.push(member.clone());
                continue;
            }
            let member = self.member(field, name);
            if declared {
                self.merged.insert(field, member.clone());
            }
            members.push(member);
        }
        self.dictionary(&members, name)
    }

    fn input(&mut self, value: &Type, name: &str) -> (String, Vec<String>) {
        let declarations = self.scope.declarations;
        let (mut inputs, mut arguments) = (Vec::new(), Vec::new());
        let (mut listed, mut pending) = (BTreeSet::new(), vec![value]);
        while let Some(value) = pending.pop() {
            match &value.kind {
                Kind::Declared(id) if !listed.insert(*id) => {}
                Kind::Declared(id) if !typed_dict(&declarations[*id].value.kind) => {
                    pending.push(&declarations[*id].value);
                }
                Kind::Union(items) if !items.is_empty() => pending.extend(items.iter().rev()),
                _ => {
                    let input = self.render(value, name);
                    let item = input.strip_prefix("_builtins.dict[_builtins.str, ");
                    arguments.push(match item {
                        _ if self.scope.names.taken(&input) => format!("_typing.Unpack[{input}]"),
                        Some(item) => item.strip_suffix(']').unwrap_or(item).to_string(),
                        None => "_builtins.object".to_string(),
                    });
                    inputs.push(input);
                }
            }
        }
        (inputs.join(" | "), arguments)
    }

    fn tool(&mut self, prefix: &str, signatures: Vec<String>, method: &str) -> String {
        let protocol = self.unique(format!("{prefix}Tool"));
        self.classes.push(class(&protocol, &signatures));
        format!("    {method}: {protocol}")
    }
}

pub fn package(
    marker: &str,
    catalogs: &[(String, Catalog)],
    events: &[(String, Catalog)],
    own: Option<&(String, Catalog)>,
    payload: String,
    declarations: &[Declaration],
) -> Vec<(&'static str, String)> {
    let reserved = ["Inputs", "Outputs", "InputTypes", "OutputTypes", "ToolCall"];
    let mut scope = Scope::new(declarations, Allocator::reserving(&reserved));
    let mut emitter = Emitter::new(&mut scope);
    let mut renamed = Vec::new();
    let mut exports: [Vec<String>; 4] = Default::default();
    let (mut fields, mut indices) = (Vec::new(), Vec::new());
    let index = |binding: &str, app: &str| {
        let name = quoted(binding);
        format!("    def __getitem__(self, name: _typing.Literal[{name}]) -> {app}: ...")
    };
    for ((binding, tools), (_, events)) in catalogs.iter().zip(events) {
        let binding_name = type_identifier(binding);
        let app_name = emitter.unique(format!("{binding_name}App"));
        let tools_name = emitter.unique(format!("{binding_name}Tools"));
        let (mut members, mut calls, mut starts) = (Vec::new(), Vec::new(), Vec::new());
        let mut app_exports: [Vec<String>; 4] = Default::default();
        emitter.scope.name_declarations(binding, tools);
        let (mut claimed, mut methods) = (Map::<String, usize>::default(), Vec::new());
        for (name, _) in tools.iter().filter(|(name, _)| !name.starts_with('_')) {
            *claimed.entry(method_name(name)).or_default() += 1;
        }
        for (name, tool) in tools {
            let prefix = format!("{binding_name}{}", type_identifier(name));
            emitter.declare(&tool.input);
            emitter.declare(&tool.output);
            let (input, arguments) = emitter.input(&tool.input.value, &format!("{prefix}Input"));
            let output = emitter.render(&tool.output.value, &format!("{prefix}Output"));
            let returned = if tool.structured {
                &*output
            } else {
                "_CompleteResult[_builtins.object]"
            };
            let (literal, mut signatures) = (quoted(name), Vec::new());
            for argument in &arguments {
                let call = format!(
                    "(self, name: _typing.Literal[{literal}], options: _CallOptions | None = ..., /, **arguments: {argument}) -> _ToolResult[{output}]"
                );
                calls.push(format!("    async def call_tool{call}: ..."));
                starts.push(format!(
                    "    async def start_task{call} | _CreateTaskResult: ..."
                ));
                signatures.push(format!("    async def __call__(self, options: _CallOptions | None = ..., /, **arguments: {argument}) -> {returned}: ..."));
            }
            let method = &method_name(name);
            if name.starts_with('_') || method != name && claimed[method] > 1 {
                continue;
            }
            if method != name {
                methods.push((name, method.clone()));
            }
            let mut lines = overloaded(signatures);
            lines.extend(prepares(&arguments));
            members.push(emitter.tool(&prefix, lines, method));
            let shapes = [
                Some((input, &tool.input)),
                tool.structured.then_some((output, &tool.output)),
            ];
            for (i, (rendered, shape)) in shapes.into_iter().flatten().enumerate() {
                app_exports[i].push(format!("        {method}: _typing.TypeAlias = {rendered}"));
                let mut types = Vec::new();
                for (member, value) in shape.named.iter().filter(|(member, _)| identifier(member)) {
                    let name = format!("{prefix}{}{}", EXPORTS[i], type_identifier(member));
                    let rendered = emitter.render(value, &name);
                    types.push(format!(
                        "            {member}: _typing.TypeAlias = {rendered}"
                    ));
                }
                let header = format!("        class {method}:");
                app_exports[i + 2].push(block(&header, &types, "            "));
            }
        }

        if !methods.is_empty() {
            renamed.push((binding, methods));
        }
        let events_name = emitter.unique(format!("{binding_name}Events"));
        let ext_name = emitter.unique(format!("{binding_name}Ext"));
        emitter.scope.name_declarations(binding, events);
        let mut subscriptions = Vec::new();
        for (name, event) in events {
            let prefix = format!("{binding_name}{}", type_identifier(name));
            emitter.declare(&event.input);
            emitter.declare(&event.output);
            let (arguments, _) = emitter.input(&event.input.value, &format!("{prefix}Arguments"));
            let data = emitter.render(&event.output.value, &format!("{prefix}Data"));
            let name = quoted(name);
            subscriptions.push(format!("    def subscribe(self, name: _typing.Literal[{name}], arguments: {arguments}, /, *, cursor: _builtins.str | None = ..., max_age: _builtins.float | None = ..., delivery: _typing.Literal[\"poll\", \"push\"] | None = ..., on_gap: _typing.Callable[[], _builtins.object] | None = ...) -> _Subscription[{data}]: ..."));
        }
        let listed = [vec![LIST.to_string()], overloaded(subscriptions)].concat();
        let app = vec![
            format!("    tools: {tools_name}"),
            format!("    ext: {ext_name}"),
        ];
        let app = [
            app,
            overloaded(calls),
            overloaded(starts),
            vec![TASKS.to_string()],
        ]
        .concat();
        emitter.classes.extend([
            class(&tools_name, &members),
            class(&events_name, &listed),
            class(&ext_name, &[format!("    events: {events_name}")]),
            class(&app_name, &app),
        ]);
        if identifier(binding) {
            fields.push(format!("    {binding}: {app_name}"));
            for (export, lines) in exports.iter_mut().zip(app_exports) {
                export.push(block(&format!("    class {binding}:"), &lines, "        "));
            }
        }
        indices.push(index(binding, &app_name));
    }
    let Emitter {
        shapes,
        classes,
        files,
        ..
    } = emitter;
    let mut extensions = Vec::from_iter(files.then_some(FILES));
    extensions.extend(
        events
            .iter()
            .any(|(_, events)| !events.is_empty())
            .then_some(EVENTS),
    );
    let mut type_imports = TYPE_IMPORTS.to_string();
    let mut own_file = None;
    if let Some((own, tools)) = own {
        let mut owner = Emitter::new(&mut scope);
        let own_name = type_identifier(own);
        let app_name = owner.unique(format!("{own_name}App"));
        let tools_name = owner.unique(format!("{own_name}Tools"));
        owner.scope.name_declarations(own, tools);
        let mut members = Vec::new();
        for (name, tool) in tools {
            owner.declare(&tool.input);
            if identifier(name) {
                let prefix = format!("{own_name}{}", type_identifier(name));
                let (_, arguments) = owner.input(&tool.input.value, &format!("{prefix}Input"));
                members.push(owner.tool(&prefix, prepares(&arguments), name));
            }
        }
        type_imports += &format!("\n    from ._own import {app_name}");
        if identifier(own) {
            fields.push(format!("    {own}: {app_name}"));
        }
        indices.push(index(own, &app_name));
        owner.classes.push(class(&tools_name, &members));
        owner
            .classes
            .push(class(&app_name, &[format!("    tools: {tools_name}")]));
        let files = if owner.files { ["\n", FILES] } else { ["", ""] };
        let mut text = [marker, OWN_HEADER, files[0], files[1]].concat();
        append(&mut text, owner.shapes);
        append(&mut text, owner.classes);
        text.push('\n');
        own_file = Some(("_own.py", text));
    }
    let mut sections = Vec::new();
    if !extensions.is_empty() {
        sections.push(extensions.join("\n"));
    }
    sections.push(type_imports);
    sections.extend(shapes);
    for (name, lines) in EXPORTS.iter().zip(&exports) {
        sections.push(block(&format!("class {name}:"), lines, "    "));
    }
    sections.extend(classes);
    fields.extend(overloaded(indices));
    sections.push(class("_Clients", &fields) + "\n");
    drop(exports);
    let mut tail = String::from(",{");
    for (i, (binding, methods)) in renamed.into_iter().enumerate() {
        tail.push_str(if i > 0 { "," } else { "" });
        write_string(&mut tail, binding);
        for (i, (tool, method)) in methods.into_iter().enumerate() {
            tail.push_str(if i > 0 { "," } else { ":{" });
            write_string(&mut tail, tool);
            tail.push(':');
            write_string(&mut tail, &method);
        }
        tail.push('}');
    }
    tail.push_str("},");
    tail.push_str(&own.map_or_else(|| "null".into(), |(alias, _)| quoted(alias)));
    tail.push(']');
    let mut literal = String::new();
    write_quoted(&mut literal, &tail, true);
    let lengths = sections
        .iter()
        .map(|section| section.len() + 2)
        .sum::<usize>();
    let fixed = marker.len() + HEADER.len() + LOADS.len() + literal.len() + CLIENTS.len();
    let mut module = String::with_capacity(lengths + fixed + escaped_len(&payload) + 2);
    module.push_str(marker);
    module.push_str(HEADER);
    append(&mut module, sections);
    module.push_str(LOADS);
    write_quoted(&mut module, &payload, true);
    drop(payload);
    module.pop();
    module.push_str(&literal[1..]);
    module.push_str(CLIENTS);
    [("__init__.py", module)]
        .into_iter()
        .chain(own_file)
        .collect()
}
