use std::fmt::Write;

use crate::generate::Files;
use crate::hints::legend;
use crate::json::quoted;
use crate::names::Allocator;
use crate::schema::{Literal, LiteralKind};
use crate::share::{
    Catalog, DeclarationId, EXPORT_NAMES, Field, Rest, Returns, Scope, Shape, Type,
};
use crate::tools::{
    Refusal, Tool, Tools, description_lines, encode_tools, notes, paragraphs, section, summary,
};

const INDEX: &str = "// client(caller).<tool>(Inputs[tool]) resolves to Outputs[tool] and throws ToolError if the tool fails. Full docs: client.d.mts.
export * from \"./client.mjs\";
";

const IMPORT_CONTENT_RESULT: &str = "import type { ContentResult } from \"./client.mjs\";\n";

const CLIENT: &str = r#"export class ToolError extends Error {
  constructor(tool, result, reason) {
    super(`${tool}: ${reason}`);
    this.name = "ToolError";
    this.tool = tool;
    this.result = result;
  }
}
export const text = result => result.content.filter(block => block.type === "text").map(block => block.text).join("\n");
const words = name => name.split(/[^A-Za-z0-9\u0080-\uFFFF]+|(?<=[a-z0-9])(?=[A-Z])/).map(word => word.toLowerCase());
const spelled = name => words(name).join("");
const serverWords = words(server);
const folded = name => words(name).filter(word => !serverWords.includes(word)).join("");
const shapes = new Map(tools.map(({ name, ...shape }) => [name, JSON.stringify(shape)]));
const named = (key, names) => {
  if (!/^[A-Za-z0-9\u0080-\uFFFF]/.test(key)) return undefined;
  for (const fold of [spelled, folded]) {
    const target = fold(key);
    const matches = names.filter(name => fold(name) === target);
    const distinct = matches.filter(name => !matches.some(other => other !== name && shapes.get(name) === shapes.get(other) && spelled(name) === spelled(server) + spelled(other)));
    if (matches.length > 0) return distinct.length === 1 ? distinct[0] : undefined;
  }
};
export function client(caller) {
  const call = async (tool, structured, whole, input) => {
    const result = await caller.callTool({ name: tool, arguments: input });
    const content = Array.isArray(result.content);
    if (result.isError) throw new ToolError(tool, result, (content && text(result)) || "the tool failed");
    if (structured) {
      if (typeof result.structuredContent !== "object" || result.structuredContent === null) throw new ToolError(tool, result, "the tool declares an output schema and its result has no structured content");
      if (!whole) return result.structuredContent;
    }
    if (!content) throw new ToolError(tool, result, "the tool's result has no content");
    return whole ? Object.defineProperty({ ...result }, "content", { enumerable: false }) : result;
  };
  return new Proxy(Object.fromEntries(tools.map(({ name, outputSchema }) => [name, (input = {}) => call(name, outputSchema !== undefined, wholeResults.has(name), input)])), {
    get(methods, key) {
      if (typeof key === "symbol" || key in methods || key === "then" || key === "toJSON") return methods[key];
      const tool = named(key, Object.keys(methods));
      if (tool !== undefined) return methods[tool];
      throw new ToolError(key, undefined, noSuchTool);
    },
  });
}
"#;

// How a client sends a call when some tool must run as a task. Under
// [tool-level negotiation](https://modelcontextprotocol.io/specification/2025-11-25/basic/utilities/tasks#tool-level-negotiation)
// it makes a task call only to a server that declares tasks.requests.tools.call.
const SEND_TASKS: &str = r#"const send = async (caller, params) => {
  const { name } = params;
  const declared = caller.getServerCapabilities?.();
  if (!tasked.has(name) || (declared && !declared.tasks?.requests?.tools?.call)) return caller.callTool(params);
  const tasks = caller.experimental?.tasks;
  if (typeof tasks?.callToolStream !== "function") throw new ToolError(name, undefined, `the server requires it to run as an MCP task (execution.taskSupport "required"), and the caller has no experimental.tasks.callToolStream; nothing was sent`);
  let task = {};
  for await (const message of tasks.callToolStream(params, undefined, { task: {} })) {
    if (message.type === "taskStatus") task = message.task;
    if (message.type === "result") return message.result;
    if (message.type === "error") {
      if (task.statusMessage && ["failed", "cancelled"].includes(task.status)) throw new ToolError(name, undefined, task.statusMessage);
      // The stream leaves out the result of a tool that failed.
      if (task.status === "failed") return tasks.getTaskResult(task.taskId, { safeParse: data => ({ success: true, data }) });
      throw message.error;
    }
  }
  throw new ToolError(name, undefined, "the task ended without a result");
};
"#;

// What an index says once of the tag on a tool that must run as a task.
const TASK_LEGEND: &str = "// A tool tagged @taskSupport required runs as an MCP task: its method calls it through caller.experimental.tasks.callToolStream and resolves when the task completes. It throws ToolError, sending nothing, if the caller has no such method.\n";

const CLIENT_TYPES: &str = "export interface Tool { readonly name: string; readonly inputSchema: { readonly [key: string]: unknown }; readonly outputSchema?: { readonly [key: string]: unknown } }
export declare const tools: readonly Tool[];
export interface Result { readonly [key: string]: unknown }
/** The MCP content blocks of a tool's result: what a tool without an output schema resolves to. The tool declares no format for their text, so text(result) joins it for you to parse. */
export interface ContentResult {
  content: Array<
    | { type: \"text\"; text: string }
    | { type: \"image\" | \"audio\"; data: string; mimeType: string }
    | { type: \"resource_link\"; uri: string; name: string; title?: string | undefined; description?: string | undefined; mimeType?: string | undefined; size?: number | undefined }
    | { type: \"resource\"; resource: { uri: string; mimeType?: string | undefined; text: string } | { uri: string; mimeType?: string | undefined; blob: string } }
  >;
}
export interface Caller { callTool(params: { name: string; arguments?: Record<string, unknown> }): Promise<Result> }
export declare class ToolError extends Error { readonly tool: string; readonly result: Result | undefined }
export type Client = { readonly [T in keyof Inputs]: (...input: {} extends Inputs[T] ? [input?: Inputs[T]] : [input: Inputs[T]]) => Promise<Outputs[T]> };
export declare function client(caller: Caller): Client;
/** The text of a result's text blocks, joined by newlines: text(await client(caller).<tool>(input)). */
export declare function text(result: ContentResult): string;
";

#[derive(Clone, Copy)]
struct Side<'s> {
    scope: &'s Scope<'s>,
    input: bool,
}

impl<'s> Side<'s> {
    fn name(self, id: DeclarationId) -> &'s str {
        self.scope.name(id)
    }
}

fn write_type(out: &mut String, value: &Type, scope: Side) {
    match value {
        Type::Declared(id) => out.push_str(scope.name(*id)),
        Type::Unknown => out.push_str("unknown"),
        Type::Never => out.push_str("never"),
        Type::String => out.push_str("string"),
        Type::Integer | Type::Number => out.push_str("number"),
        Type::Boolean => out.push_str("boolean"),
        Type::Null => out.push_str("null"),
        Type::File(module) => {
            let _ = write!(out, "import({}).File", quoted(module));
        }
        Type::Literal(Literal {
            kind: LiteralKind::Composite,
            ..
        }) => out.push_str("unknown"),
        Type::Literal(literal) => out.push_str(&literal.json),
        Type::Array(item) => {
            out.push_str("Array<");
            write_type(out, item, scope);
            out.push('>');
        }
        Type::Union(items) if items.is_empty() => out.push_str("never"),
        Type::Union(items) => write_list(out, items, " | ", scope),
        Type::Intersection(items) if items.is_empty() => out.push_str("unknown"),
        Type::Intersection(items) => write_list(out, items, " & ", scope),
        Type::Tuple { prefix, min, rest } => {
            out.push('[');
            for (i, item) in prefix.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                write_type(out, item, scope);
                if i as i64 >= *min {
                    out.push('?');
                }
            }
            let rest = match rest {
                Rest::Closed => None,
                Rest::Implicit => Some(&Type::Unknown),
                Rest::Open(value) => Some(&**value),
            };
            if let Some(rest) = rest {
                out.push_str(if prefix.is_empty() { "..." } else { ", ..." });
                write_type(out, rest, scope);
                out.push_str("[]");
            }
            out.push(']');
        }
        Type::Object { fields, rest } => {
            let item = match rest {
                // In a result, never would hide that a field of another alternative may be missing.
                Rest::Closed if fields.is_empty() && scope.input => Some(&Type::Never),
                Rest::Closed => None,
                Rest::Implicit | Rest::Open(_) => Some(value.map_value().unwrap_or(&Type::Unknown)),
            };
            write_object(out, fields, item, scope);
        }
    }
}

// The members of Object: https://github.com/microsoft/TypeScript/blob/v4.9.5/doc/spec-ARCHIVED.md#3.11.1
const INHERITED: [&str; 7] = [
    "constructor",
    "hasOwnProperty",
    "isPrototypeOf",
    "propertyIsEnumerable",
    "toLocaleString",
    "toString",
    "valueOf",
];

fn key(name: &str) -> String {
    let mut runes = name.chars();
    let start = |rune: char| rune.is_ascii_alphabetic() || matches!(rune, '_' | '$');
    if runes.next().is_some_and(start) && runes.all(|rune| start(rune) || rune.is_ascii_digit()) {
        return name.into();
    }
    quoted(name)
}

fn write_object(out: &mut String, fields: &[Field], item: Option<&Type>, scope: Side) {
    let mut entries = Vec::new();
    for field in fields {
        let mut entry = String::new();
        write_comment(&mut entry, "", &tagged(&field.tags));
        entry.push_str(&key(&field.name));
        if !field.required {
            entry.push('?');
        }
        entry.push_str(": ");
        write_type(&mut entry, &field.value, scope);
        if !field.required && INHERITED.contains(&field.name.as_str()) {
            let _ = write!(entry, " | Object[{}]", quoted(&field.name));
        }
        entries.push(entry + ";");
    }
    if let Some(item) = item {
        let mut entry = String::from("[key: string]: ");
        write_type(&mut entry, item, scope);
        entries.push(entry + ";");
    }
    let split = entries.iter().any(|entry| entry.contains('\n'));
    let start = if split { "\n" } else { " " };
    let body: String = entries
        .iter()
        .map(|entry| format!("{start}{entry}"))
        .collect();
    let body = if split { indented(&body) } else { body };
    let _ = write!(out, "{{{body}{start}}}");
}

fn tagged(tags: &[impl AsRef<str>]) -> Vec<String> {
    tags.iter()
        .map(|tag| format!("@{}", tag.as_ref()))
        .collect()
}

// The TSDoc modifier tags of what the server says of a tool: whether it must
// run as a task, then each hint that holds.
fn tool_tags(tool: &Tool) -> Vec<String> {
    let task = tool.task.then_some("taskSupport required");
    tagged(&Vec::from_iter(task.into_iter().chain(tool.hints.held())))
}

// A doc comment on one line if it has one, else with each on a line of its own.
fn write_comment(out: &mut String, indent: &str, lines: &[String]) {
    match lines {
        [] => {}
        [line] => {
            let _ = writeln!(out, "{indent}/** {} */", escaped(line));
        }
        lines => write_block(out, indent, lines),
    }
}

fn write_block(out: &mut String, indent: &str, lines: &[String]) {
    let _ = writeln!(out, "{indent}/**");
    for line in lines {
        let space = if line.is_empty() { "" } else { " " };
        let _ = writeln!(out, "{indent} *{space}{}", escaped(line));
    }
    let _ = writeln!(out, "{indent} */");
}

fn escaped(line: &str) -> String {
    line.replace("*/", "*\\/")
}

fn indented(text: &str) -> String {
    text.replace('\n', "\n  ")
}

fn write_list(out: &mut String, items: &[Type], separator: &str, scope: Side) {
    out.push('(');
    for (i, item) in items.iter().enumerate() {
        if i > 0 {
            out.push_str(separator);
        }
        write_type(out, item, scope);
    }
    out.push(')');
}

fn write_doc(out: &mut String, name: &str, tool: &Tool, whole: bool) {
    let [arguments, returns] = notes(tool);
    let arguments = section("@param input - The tool's arguments.", &arguments, |note| {
        format!("@param input.{} - {}", note.path, note.text())
    });
    let (lead, within) = if whole {
        (
            "@returns The tool's result: its content blocks, and its structuredContent.",
            "structuredContent.",
        )
    } else {
        ("@returns The tool's structured content.", "")
    };
    let returns = section(lead, &returns, |note| {
        format!("- {within}{}: {}", note.path, note.text())
    });
    let tags = [arguments, returns, tool_tags(tool)].concat();
    let lines = paragraphs([description_lines(tool), tags]);
    if lines.is_empty() {
        return;
    }
    write_block(out, "  ", &lines);
    let _ = writeln!(out, "  {}: Client[{}];", key(name), quoted(name));
}

fn result(tool: &crate::share::Tool) -> (bool, Option<&Type>) {
    let whole = matches!(tool.returns, Returns::Result(_));
    (whole, tool.returns.output().map(|shape| &shape.value))
}

fn write_types(catalog: &Catalog, tools: &Tools, scope: &Scope) -> [String; 2] {
    let [mut inputs, mut outputs, mut types, mut docs]: [String; 4] = Default::default();
    let [mut input_types, mut output_types]: [String; 2] = Default::default();
    let mut imported = vec!["Inputs", "Outputs"];
    let shared = catalog.tools.values().map(result).find(|shared| {
        let tools = catalog.tools.values().map(result);
        let tools = tools.filter(|result| result == shared).count();
        tools > 1 && tools * 2 > catalog.tools.len()
    });
    let (mut listed, mut heritage) = (Vec::new(), None);
    for (name, tool) in &catalog.tools {
        let (key, listing, result) = (key(name), &tools[name], result(tool));
        let lines = [Vec::from_iter(summary(listing)), tool_tags(listing)].concat();
        write_comment(&mut inputs, "  ", &lines);
        write_doc(&mut docs, name, listing, result.0);
        let mut write_shape = |shape: &Shape, named: &mut String, input: bool| {
            let scope = Side { scope, input };
            for &id in &shape.declared {
                let declaration = &catalog.declarations[id];
                imported.push(scope.name(id));
                write_comment(&mut types, "", &tagged(&declaration.tags));
                let _ = write!(types, "export type {} = ", scope.name(id));
                write_type(&mut types, &declaration.value, scope);
                types.push_str(";\n");
            }
            if !shape.named.is_empty() {
                let _ = write!(named, "  {key}: ");
                write_object(named, &shape.named, None, scope);
                named.push_str(";\n");
            }
            let mut value = String::new();
            write_type(&mut value, &shape.value, scope);
            value
        };
        let input = write_shape(&tool.input, &mut input_types, true);
        let _ = writeln!(inputs, "  {key}: {};", indented(&input));
        let output = match &tool.returns {
            Returns::Structured(output) => write_shape(output, &mut output_types, false),
            Returns::Result(output) => {
                let output = write_shape(output, &mut output_types, false);
                format!("ContentResult & {{ structuredContent: {output} }}")
            }
            Returns::Content => "ContentResult".into(),
        };
        if shared == Some(result) {
            heritage = Some(output);
        } else {
            listed.push(quoted(name));
            let _ = writeln!(outputs, "  {key}: {};", indented(&output));
        }
    }
    let heritage = match (heritage, listed.as_slice()) {
        (None, _) => String::new(),
        (Some(output), []) => format!(" extends Record<keyof Inputs, {output}>"),
        (Some(output), listed) => {
            let listed = listed.join(" | ");
            format!(" extends Record<Exclude<keyof Inputs, {listed}>, {output}>")
        }
    };
    let imported = imported.join(", ");
    let untyped = catalog
        .tools
        .values()
        .any(|tool| !matches!(tool.returns, Returns::Structured(_)));
    let content_result = if untyped { IMPORT_CONTENT_RESULT } else { "" };
    let legend = legend(tools, "Each tool's doc tags", "@");
    let legend = legend
        .map(|legend| format!("// {legend}\n"))
        .unwrap_or_default();
    let task_legend = if tasked(tools) { TASK_LEGEND } else { "" };
    [
        format!(
            "import type {{ {imported} }} from \"./index.mjs\";\n{CLIENT_TYPES}export interface InputTypes {{\n{input_types}}}\nexport interface OutputTypes {{\n{output_types}}}\nexport interface Docs {{\n{docs}}}\n"
        ),
        format!(
            "{INDEX}{content_result}{legend}{task_legend}export interface Inputs {{\n{inputs}}}\nexport interface Outputs{heritage} {{\n{outputs}}}\n{types}"
        ),
    ]
}

fn tasked(tools: &Tools) -> bool {
    tools.values().any(|tool| tool.task)
}

pub fn package(name: &str, catalog: &Catalog, tools: &Tools) -> Result<Files, Refusal> {
    let scope = Scope::new(catalog, Allocator::reserving(&EXPORT_NAMES));
    let [client, index] = write_types(catalog, tools, &scope);
    let no_such_tool = quoted(&catalog.no_such_tool(catalog.tools.keys().map(String::as_str), ""));
    let whole = catalog
        .tools
        .iter()
        .filter(|(_, tool)| matches!(tool.returns, Returns::Result(_)));
    let whole: Vec<String> = whole.map(|(name, _)| quoted(name)).collect();
    let whole = whole.join(", ");
    let tasked = tools.iter().filter(|(_, tool)| tool.task);
    let tasked: Vec<String> = tasked.map(|(name, _)| quoted(name)).collect();
    let runtime = if tasked.is_empty() {
        CLIENT.into()
    } else {
        let client = CLIENT.replace("caller.callTool(", "send(caller, ");
        let tasked = tasked.join(", ");
        format!("const tasked = new Set([{tasked}]);\n{SEND_TASKS}{client}")
    };
    let tools = quoted(&encode_tools(tools));
    let server = quoted(name);
    Ok(vec![
        ("client.d.mts", client),
        (
            "index.mjs",
            format!(
                "export const tools = JSON.parse({tools});\nconst noSuchTool = {no_such_tool};\nconst server = {server};\nconst wholeResults = new Set([{whole}]);\n{runtime}"
            ),
        ),
        ("index.d.mts", index),
    ])
}
