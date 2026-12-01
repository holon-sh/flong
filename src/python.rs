use crate::json::{quoted, write_members, write_string};
use crate::names::{Allocator, Map, ascii_words, type_identifier};
use crate::quote::{quote, quote_to_ascii};
use crate::schema::{Literal, LiteralKind};
use crate::share::{Catalog, DeclarationId, Declarations, Field, Rest, Scope, Shape, Type};
use std::collections::{BTreeMap, BTreeSet};
use std::ptr;

pub const OWN_TYPES: &str = "_own.py";

const HEADER: &str = "# Input alternatives share a result type; redundant overloads are harmless.
# mypy: disable-error-code=overload-cannot-match
from __future__ import annotations

import json as _json

from holon.client import Apps as _Apps
from holon.client import Binding as _Binding
from holon.client import CallOptions as _CallOptions
from holon.client import CompleteResult as _CompleteResult
from holon.client import ToolCall as ToolCall
from holon.client import ToolResult as _ToolResult";

const OWN_HEADER: &str = "# mypy: disable-error-code=overload-cannot-match
from __future__ import annotations

import builtins as _builtins
import typing as _typing

from holon.client import ToolCall as ToolCall";

const CLIENTS: &str =
    "def _clients(bindings: _typing.Mapping[str, _Binding] | None = None) -> _Clients:
    apps = _Apps(_identity, _contracts, bindings, own=_own)
    for binding in _methods if bindings is None else _methods.keys() & bindings:
        tools = apps[binding].tools
        for tool, method in _methods[binding].items():
            setattr(tools, method, getattr(tools, tool))
    return _typing.cast(_Clients, apps)";

const KEYWORDS: [&str; 35] = [
    "False", "None", "True", "and", "as", "assert", "async", "await", "break", "class", "continue",
    "def", "del", "elif", "else", "except", "finally", "for", "from", "global", "if", "import",
    "in", "is", "lambda", "nonlocal", "not", "or", "pass", "raise", "return", "try", "while",
    "with", "yield",
];

const EXPORT_NAMES: [&str; 4] = ["Inputs", "Outputs", "InputTypes", "OutputTypes"];

type Renamed = BTreeMap<String, BTreeMap<String, String>>;

fn identifier(name: &str) -> bool {
    let mut bytes = name.bytes();
    bytes
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic())
        && bytes.all(|b| b.is_ascii_alphanumeric() || b == b'_')
        && !KEYWORDS.contains(&name)
}

fn method_name(tool: &str) -> String {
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

fn methods(tools: &Catalog) -> BTreeMap<String, String> {
    let mut methods = BTreeMap::new();
    let mut claimed: Map<String, usize> = Map::default();
    for name in tools.keys().filter(|name| !name.starts_with('_')) {
        let method = if identifier(name) {
            name.clone()
        } else {
            method_name(name)
        };
        *claimed.entry(method.clone()).or_default() += 1;
        methods.insert(name.clone(), method);
    }
    methods.retain(|name, method| name == method || claimed[method] <= 1);
    methods
}

fn block(header: &str, lines: &[String], indent: &str) -> String {
    if lines.is_empty() {
        format!("{header}\n{indent}pass")
    } else {
        format!("{header}\n{}", lines.join("\n"))
    }
}

fn overloaded(mut lines: Vec<String>) -> Vec<String> {
    if lines.len() > 1 {
        for line in &mut lines {
            line.insert_str(0, "    @_typing.overload\n");
        }
    }
    lines
}

fn prepares(arguments: &[String]) -> Vec<String> {
    overloaded(
        arguments
            .iter()
            .map(|argument| {
                format!("    def prepare(self, /, **arguments: {argument}) -> ToolCall: ...")
            })
            .collect(),
    )
}

fn typed_dict(value: &Type) -> bool {
    matches!(
        value,
        Type::Object {
            rest: Rest::Closed,
            ..
        }
    )
}

struct Emitter<'s, 'd> {
    scope: &'s mut Scope<'d>,
    shapes: Vec<String>,
    emitted: BTreeSet<DeclarationId>,
    merged: Map<*const Field, String>,
    declaring: bool,
    merging: bool,
    files: bool,
}

impl<'s, 'd> Emitter<'s, 'd> {
    fn new(scope: &'s mut Scope<'d>) -> Self {
        Emitter {
            scope,
            shapes: Vec::new(),
            emitted: BTreeSet::new(),
            merged: Map::default(),
            declaring: false,
            merging: false,
            files: false,
        }
    }

    fn declare(&mut self, shape: &Shape) {
        let declarations = self.scope.declarations;
        self.declaring = true;
        for &id in &shape.declared {
            if declarations[id].cyclic {
                self.emit(id);
            }
        }
        self.declaring = false;
    }

    fn emit(&mut self, id: DeclarationId) {
        let declarations = self.scope.declarations;
        let declaration = &declarations[id];
        self.emitted.insert(id);
        let name = self.scope.name(id).to_string();
        if typed_dict(&declaration.value) {
            self.scope.names.release(&name);
            self.render(&declaration.value, &name);
        } else {
            let rendered = self.render(&declaration.value, &name);
            self.shapes
                .push(format!("{name}: _typing.TypeAlias = {rendered}"));
        }
    }

    fn render(&mut self, value: &Type, name: &str) -> String {
        let declarations = self.scope.declarations;
        match value {
            Type::Declared(id) => {
                let cyclic = declarations[*id].cyclic;
                if !cyclic && !self.emitted.contains(id) {
                    self.emit(*id);
                }
                if self.declaring && cyclic {
                    quoted(self.scope.name(*id))
                } else {
                    self.scope.name(*id).to_string()
                }
            }
            Type::Never => "_typing.Never".into(),
            Type::String => "_builtins.str".into(),
            Type::Integer => "_builtins.int".into(),
            Type::Number => "_builtins.float".into(),
            Type::Boolean => "_builtins.bool".into(),
            Type::File => {
                self.files = true;
                "_File".into()
            }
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
                let quoted_member = items
                    .iter()
                    .any(|item| matches!(item, Type::Declared(id) if declarations[*id].cyclic));
                if self.declaring && quoted_member {
                    format!("_typing.Union[{}]", rendered.join(", "))
                } else {
                    rendered.join(" | ")
                }
            }
            Type::Intersection(items) => {
                if let [only @ Type::Declared(id)] = items.as_slice()
                    && typed_dict(&declarations[*id].value)
                {
                    return self.render(only, name);
                }
                let inline = !self.merging;
                self.merging = true;
                let rendered = self.merge(items, name, inline);
                if inline {
                    self.merging = false;
                }
                rendered
            }
            Type::Object { fields, rest } if !typed_dict(value) => {
                let rendered = match rest {
                    Rest::Open { value, .. } if fields.is_empty() => {
                        self.render(value, &format!("{name}Value"))
                    }
                    Rest::Open { .. } | Rest::Implicit | Rest::Closed => "_builtins.object".into(),
                };
                format!("_builtins.dict[_builtins.str, {rendered}]")
            }
            Type::Object { fields, .. } => {
                let members: Vec<String> = fields
                    .iter()
                    .map(|field| self.member(field, name))
                    .collect();
                self.dictionary(&members, name)
            }
            Type::Unknown => "_builtins.object".into(),
        }
    }

    fn member(&mut self, field: &Field, name: &str) -> String {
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
            quote(&name),
            members.join(", ")
        ));
        name
    }

    fn merge(&mut self, items: &[Type], name: &str, inline: bool) -> String {
        let declarations = self.scope.declarations;
        let mut combined: BTreeMap<&str, (&Field, bool)> = BTreeMap::new();
        for item in items {
            let (item, declared) = match item {
                Type::Declared(id) if inline || !declarations[*id].cyclic => {
                    (&declarations[*id].value, true)
                }
                item => (item, false),
            };
            let Type::Object { fields, .. } = item else {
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
        let mut listed = BTreeSet::new();
        let mut pending = vec![value];
        while let Some(value) = pending.pop() {
            match value {
                Type::Declared(id) if !listed.insert(*id) => {}
                Type::Declared(id) if !typed_dict(&declarations[*id].value) => {
                    pending.push(&declarations[*id].value);
                }
                Type::Union(items) if !items.is_empty() => pending.extend(items.iter().rev()),
                _ => {
                    let input = self.render(value, name);
                    arguments.push(if self.scope.names.taken(&input) {
                        format!("_typing.Unpack[{input}]")
                    } else if let Some(item) = input.strip_prefix("_builtins.dict[_builtins.str, ")
                    {
                        item.strip_suffix(']').unwrap_or(item).to_string()
                    } else {
                        "_builtins.object".to_string()
                    });
                    inputs.push(input);
                }
            }
        }
        (inputs.join(" | "), arguments)
    }

    fn tool(
        &mut self,
        clients: &mut Vec<String>,
        prefix: &str,
        signatures: Vec<String>,
        method: &str,
    ) -> String {
        let protocol = self.scope.names.unique(&format!("{prefix}Tool"));
        clients.push(block(
            &format!("class {protocol}(_typing.Protocol):"),
            &signatures,
            "    ",
        ));
        format!("    {method}: {protocol}")
    }
}

fn generate(
    catalogs: &BTreeMap<String, Catalog>,
    events: &BTreeMap<String, Catalog>,
    own: Option<(&String, &Catalog)>,
    scope: &mut Scope,
) -> (String, Option<String>, Renamed) {
    let mut emitter = Emitter::new(&mut *scope);
    let mut renamed = Renamed::new();
    let mut clients = Vec::new();
    let mut exports: [Vec<String>; 4] = Default::default();
    let (mut fields, mut indices) = (Vec::new(), Vec::new());
    for (binding, tools) in catalogs {
        let binding_name = type_identifier(binding);
        let app_name = emitter.scope.names.unique(&format!("{binding_name}App"));
        let tools_name = emitter.scope.names.unique(&format!("{binding_name}Tools"));
        let (mut methods_list, mut calls, mut starts) = (Vec::new(), Vec::new(), Vec::new());
        let mut app_exports: [Vec<String>; 4] = Default::default();
        emitter.scope.name_declarations(binding, tools);
        let mut tool_methods = methods(tools);
        for (name, tool) in tools {
            let prefix = format!("{binding_name}{}", type_identifier(name));
            emitter.declare(&tool.input);
            emitter.declare(&tool.output);
            let (input, arguments) = emitter.input(&tool.input.value, &format!("{prefix}Input"));
            let output = emitter.render(&tool.output.value, &format!("{prefix}Output"));
            let returned = if tool.structured {
                output.as_str()
            } else {
                "_CompleteResult[_builtins.object]"
            };
            let mut signatures = Vec::new();
            for argument in &arguments {
                let call = format!(
                    "(self, name: _typing.Literal[{}], options: _CallOptions | None = ..., /, **arguments: {argument}) -> _ToolResult[{output}]",
                    quoted(name)
                );
                calls.push(format!("    async def call_tool{call}: ..."));
                starts.push(format!(
                    "    async def start_task{call} | _CreateTaskResult: ..."
                ));
                signatures.push(format!("    async def __call__(self, options: _CallOptions | None = ..., /, **arguments: {argument}) -> {returned}: ..."));
            }
            let Some(method) = tool_methods.get(name) else {
                continue;
            };
            let mut lines = overloaded(signatures);
            lines.extend(prepares(&arguments));
            methods_list.push(emitter.tool(&mut clients, &prefix, lines, method));
            for (i, (rendered, shape)) in [(&input, &tool.input), (&output, &tool.output)]
                .into_iter()
                .enumerate()
            {
                if i == 1 && !tool.structured {
                    continue;
                }
                app_exports[i].push(format!("        {method}: _typing.TypeAlias = {rendered}"));
                let mut types = Vec::new();
                for (member, value) in &shape.named {
                    if identifier(member) {
                        let rendered = emitter.render(
                            value,
                            &format!("{prefix}{}{}", EXPORT_NAMES[i], type_identifier(member)),
                        );
                        types.push(format!(
                            "            {member}: _typing.TypeAlias = {rendered}"
                        ));
                    }
                }
                app_exports[i + 2].push(block(
                    &format!("        class {method}:"),
                    &types,
                    "            ",
                ));
            }
        }
        tool_methods.retain(|tool, method| tool != method);
        if !tool_methods.is_empty() {
            renamed.insert(binding.clone(), tool_methods);
        }
        let events_name = emitter.scope.names.unique(&format!("{binding_name}Events"));
        let ext_name = emitter.scope.names.unique(&format!("{binding_name}Ext"));
        let app_events = &events[binding];
        emitter.scope.name_declarations(binding, app_events);
        let mut subscriptions = Vec::new();
        for (name, event) in app_events {
            let prefix = format!("{binding_name}{}", type_identifier(name));
            emitter.declare(&event.input);
            emitter.declare(&event.output);
            let (arguments, _) = emitter.input(&event.input.value, &format!("{prefix}Arguments"));
            let data = emitter.render(&event.output.value, &format!("{prefix}Data"));
            subscriptions.push(format!(
                "    def subscribe(self, name: _typing.Literal[{}], arguments: {arguments}, /, *, cursor: _builtins.str | None = ..., max_age: _builtins.float | None = ..., delivery: _typing.Literal[\"poll\", \"push\"] | None = ..., on_gap: _typing.Callable[[], _builtins.object] | None = ...) -> _Subscription[{data}]: ...",
                quoted(name)
            ));
        }
        let mut event_methods = vec!["    async def list(self) -> _builtins.list[_builtins.dict[_builtins.str, _typing.Any]]: ...".to_string()];
        event_methods.extend(overloaded(subscriptions));
        clients.push(block(
            &format!("class {tools_name}(_typing.Protocol):"),
            &methods_list,
            "    ",
        ));
        clients.push(block(
            &format!("class {events_name}(_typing.Protocol):"),
            &event_methods,
            "    ",
        ));
        clients.push(block(
            &format!("class {ext_name}(_typing.Protocol):"),
            &[format!("    events: {events_name}")],
            "    ",
        ));
        let mut app = vec![
            format!("    tools: {tools_name}"),
            format!("    ext: {ext_name}"),
        ];
        app.extend(overloaded(calls));
        app.extend(overloaded(starts));
        app.extend([
            "    async def get_task(self, task_id: _builtins.str, *, timeout: _builtins.float | None = ...) -> _DetailedTask: ...".to_string(),
            "    async def update_task(self, task_id: _builtins.str, input_responses: _InputResponses, *, timeout: _builtins.float | None = ...) -> None: ...".to_string(),
            "    async def cancel_task(self, task_id: _builtins.str, *, timeout: _builtins.float | None = ...) -> None: ...".to_string(),
        ]);
        clients.push(block(
            &format!("class {app_name}(_typing.Protocol):"),
            &app,
            "    ",
        ));
        if identifier(binding) {
            fields.push(format!("    {binding}: {app_name}"));
            for (export, lines) in exports.iter_mut().zip(app_exports) {
                export.push(block(&format!("    class {binding}:"), &lines, "        "));
            }
        }
        indices.push(format!(
            "    def __getitem__(self, name: _typing.Literal[{}]) -> {app_name}: ...",
            quoted(binding)
        ));
    }
    let Emitter { shapes, files, .. } = emitter;
    let subscribes = events.values().any(|events| !events.is_empty());
    let mut owner = Emitter::new(scope);
    let mut owned = Vec::new();
    let mut own_import = String::new();
    if let Some((own, own_tools)) = own {
        let own_name = type_identifier(own);
        let app_name = owner.scope.names.unique(&format!("{own_name}App"));
        let tools_name = owner.scope.names.unique(&format!("{own_name}Tools"));
        owner.scope.name_declarations(own, own_tools);
        let mut methods_list = Vec::new();
        for (name, tool) in own_tools {
            owner.declare(&tool.input);
            if !identifier(name) {
                continue;
            }
            let prefix = format!("{own_name}{}", type_identifier(name));
            let (_, arguments) = owner.input(&tool.input.value, &format!("{prefix}Input"));
            methods_list.push(owner.tool(&mut owned, &prefix, prepares(&arguments), name));
        }
        owned.push(block(
            &format!("class {tools_name}(_typing.Protocol):"),
            &methods_list,
            "    ",
        ));
        owned.push(block(
            &format!("class {app_name}(_typing.Protocol):"),
            &[format!("    tools: {tools_name}")],
            "    ",
        ));
        own_import = format!("\n    from ._own import {app_name}");
        if identifier(own) {
            fields.push(format!("    {own}: {app_name}"));
        }
        indices.push(format!(
            "    def __getitem__(self, name: _typing.Literal[{}]) -> {app_name}: ...",
            quoted(own)
        ));
    }
    let mut imports = "import builtins as _builtins\nimport typing as _typing".to_string();
    if files {
        imports.push_str("\n\nfrom holon.ext.files import File as _File");
    }
    if subscribes && !files {
        imports.push('\n');
    }
    if subscribes {
        imports.push_str("\nfrom holon.ext.events import Subscription as _Subscription");
    }
    imports.push_str("\n\nif _typing.TYPE_CHECKING:\n    from holon.client import CreateTaskResult as _CreateTaskResult\n    from holon.client import DetailedTask as _DetailedTask\n    from mcp.types import InputResponses as _InputResponses");
    imports.push_str(&own_import);
    let mut sections = vec![imports];
    sections.extend(shapes);
    for (name, lines) in EXPORT_NAMES.iter().zip(&exports) {
        sections.push(block(&format!("class {name}:"), lines, "    "));
    }
    sections.extend(clients);
    fields.extend(overloaded(indices));
    sections.push(block("class _Clients(_typing.Protocol):", &fields, "    "));
    let module = sections.join("\n\n") + "\n";
    let own = own.map(|_| {
        let mut imports = OWN_HEADER.to_string();
        if owner.files {
            imports.push_str("\nfrom holon.ext.files import File as _File");
        }
        let mut sections = vec![imports];
        sections.extend(owner.shapes);
        sections.extend(owned);
        sections.join("\n\n") + "\n"
    });
    (module, own, renamed)
}

pub fn package(
    catalogs: &BTreeMap<String, Catalog>,
    events: &BTreeMap<String, Catalog>,
    own: Option<(&String, &Catalog)>,
    caller: &str,
    contracts: &str,
    declarations: &Declarations,
) -> Vec<(&'static str, String)> {
    let mut scope = Scope::new(
        declarations,
        Allocator::reserving(&["Inputs", "Outputs", "InputTypes", "OutputTypes", "ToolCall"]),
    );
    let (module, own_types, methods) = generate(catalogs, events, own, &mut scope);
    let mut renamed = String::new();
    write_members(&mut renamed, &methods, |out, methods| {
        write_members(out, methods, |out, method| write_string(out, method))
    });
    let own_alias = own.map_or_else(|| "null".to_string(), |(alias, _)| quoted(alias));
    let literal = quote_to_ascii(&format!("[{caller},{contracts},{renamed},{own_alias}]"));
    let mut module = [
        HEADER.to_string(),
        module,
        format!("_identity, _contracts, _methods, _own = _json.loads({literal})"),
        CLIENTS.to_string(),
        "apps = _clients()".to_string(),
        "def create_apps(bindings: _typing.Mapping[str, _Binding]) -> _Clients:\n    return _clients(bindings)".to_string(),
    ]
    .join("\n\n");
    module.push('\n');
    let mut files = vec![("__init__.py", module)];
    files.extend(own_types.map(|own| (OWN_TYPES, own)));
    files
}
