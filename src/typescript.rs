use std::fmt::Write;

use crate::execution::{self, Execution, TaskCalls};
use crate::generate::Files;
use crate::hints::legend;
use crate::json::quoted;
use crate::names::Allocator;
use crate::schema::{Literal, LiteralKind};
use crate::share::{Catalog, EXPORT_NAMES, Field, Rest, Scope, Type};
use crate::tools::{Doc, Refusal, Tool, Tools, doc, encode_tools, paragraphs, section, summary};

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
  const call = async (tool, structured, input) => {
    const result = await send(caller, tool, input);
    const content = Array.isArray(result.content);
    if (result.isError) throw new ToolError(tool, result, (content && text(result)) || "the tool failed");
    if (structured) {
      if (typeof result.structuredContent !== "object" || result.structuredContent === null) throw new ToolError(tool, result, "the tool declares an output schema and its result has no structured content");
      return result.structuredContent;
    }
    if (!content) throw new ToolError(tool, result, "the tool declares no output schema and its result has no content");
    return result;
  };
  return new Proxy(Object.fromEntries(tools.map(({ name, outputSchema }) => [name, (input = {}) => call(name, outputSchema !== undefined, input)])), {
    get(methods, key) {
      if (typeof key === "symbol" || key in methods || key === "then" || key === "toJSON") return methods[key];
      const tool = named(key, Object.keys(methods));
      if (tool !== undefined) return methods[tool];
      throw new ToolError(key, undefined, noSuchTool);
    },
  });
}
"#;

// How a client sends a call when no tool must run as a task.
const SEND: &str =
    "const send = (caller, name, input) => caller.callTool({ name, arguments: input });\n";

// How a client sends a call when some tool must run as a task: as the MCP
// 2025-11-25 tool-level negotiation says, through the caller's task API, and
// only to a server that declares tasks.requests.tools.call.
const SEND_TASKS: &str = r#"const tasked = new Set(tools.filter(tool => tool.execution?.taskSupport === "required").map(tool => tool.name));
const send = async (caller, name, input) => {
  const params = { name, arguments: input };
  if (!tasked.has(name)) return caller.callTool(params);
  const tasks = caller.experimental?.tasks;
  if (typeof tasks?.callToolStream !== "function") throw new ToolError(name, undefined, noTaskCalls);
  if (!caller.getServerCapabilities?.()?.tasks?.requests?.tools?.call) throw new ToolError(name, undefined, noTasks);
  let task;
  for await (const message of tasks.callToolStream(params, undefined, { task: {} })) {
    if (message.type === "taskStatus") task = message.task;
    if (message.type === "result") return message.result;
    if (message.type === "error") throw new ToolError(name, undefined, task?.statusMessage || message.error.message);
  }
  throw new ToolError(name, undefined, "the task ended without a result");
};
"#;

const CLIENT_TYPES: &str = "export interface Tool { readonly name: string; readonly inputSchema: { readonly [key: string]: unknown }; readonly outputSchema?: { readonly [key: string]: unknown }; readonly execution?: { readonly taskSupport?: \"forbidden\" | \"optional\" | \"required\" } }
export declare const tools: readonly Tool[];
export interface Result { readonly [key: string]: unknown }
/** What a tool without an output schema resolves to: the MCP content blocks of its result. The tool declares no format for their text, so text(result) joins it for you to parse. */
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

fn write_type(out: &mut String, value: &Type, scope: &Scope) {
    match value {
        Type::Declared(id) => out.push_str(scope.name(*id)),
        Type::Unknown => out.push_str("unknown"),
        Type::Never => out.push_str("never"),
        Type::String => out.push_str("string"),
        Type::Integer | Type::Number => out.push_str("number"),
        Type::Boolean => out.push_str("boolean"),
        Type::Null => out.push_str("null"),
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
            let separator = if prefix.is_empty() { "..." } else { ", ..." };
            match rest {
                Rest::Closed => {}
                Rest::Implicit => {
                    out.push_str(separator);
                    out.push_str("unknown[]");
                }
                Rest::Open { value, recursive } => {
                    let (open, close) = if *recursive {
                        ("", "[]")
                    } else {
                        ("Array<", ">")
                    };
                    out.push_str(separator);
                    out.push_str(open);
                    write_type(out, value, scope);
                    out.push_str(close);
                }
            }
            out.push(']');
        }
        Type::Object { fields, rest } => {
            let item = match rest {
                Rest::Closed => None,
                Rest::Implicit | Rest::Open { .. } => {
                    Some(value.map_value().unwrap_or(&Type::Unknown))
                }
            };
            write_object(out, fields, item, scope);
        }
    }
}

fn key(name: &str) -> String {
    let mut runes = name.chars();
    let start = |rune: char| rune.is_ascii_alphabetic() || matches!(rune, '_' | '$');
    if runes.next().is_some_and(start) && runes.all(|rune| start(rune) || rune.is_ascii_digit()) {
        return name.into();
    }
    quoted(name)
}

fn write_object(out: &mut String, fields: &[Field], item: Option<&Type>, scope: &Scope) {
    let mut entries = Vec::new();
    for field in fields {
        let mut entry = String::new();
        write_tags(&mut entry, &field.tags);
        entry.push_str(&key(&field.name));
        if !field.required {
            entry.push('?');
        }
        entry.push_str(": ");
        write_type(&mut entry, &field.value, scope);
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

fn write_tags(out: &mut String, tags: &[String]) {
    write_comment(out, &tagged(tags));
}

fn tagged(tags: &[impl AsRef<str>]) -> Vec<String> {
    tags.iter()
        .map(|tag| format!("@{}", tag.as_ref()))
        .collect()
}

// A doc comment on one line if it has one, else with each on a line of its own.
fn write_comment(out: &mut String, lines: &[String]) {
    let lines: Vec<String> = lines
        .iter()
        .map(|line| line.replace("*/", "*\\/"))
        .collect();
    match lines.as_slice() {
        [] => {}
        [line] => {
            let _ = writeln!(out, "/** {line} */");
        }
        lines => {
            let _ = writeln!(out, "/**\n * {}\n */", lines.join("\n * "));
        }
    }
}

fn indented(text: &str) -> String {
    text.replace('\n', "\n  ")
}

fn write_list(out: &mut String, items: &[Type], separator: &str, scope: &Scope) {
    out.push('(');
    for (i, item) in items.iter().enumerate() {
        if i > 0 {
            out.push_str(separator);
        }
        write_type(out, item, scope);
    }
    out.push(')');
}

// The tags of what the tool's server says of it: whether it must run as a
// task, then each hint that holds, all TSDoc modifier tags.
fn tool_tags(tool: &Tool) -> Vec<String> {
    let task = (tool.execution == Execution::Task).then_some(execution::TAG.to_string());
    task.into_iter().chain(tagged(&tool.hints.held())).collect()
}

fn write_summary(out: &mut String, tool: &Tool) {
    let lines = [Vec::from_iter(summary(tool)), tool_tags(tool)].concat();
    let mut comment = String::new();
    write_comment(&mut comment, &lines);
    for line in comment.lines() {
        let _ = writeln!(out, "  {line}");
    }
}

fn write_doc(out: &mut String, name: &str, tool: &Tool) {
    let Doc {
        description,
        arguments,
        returns,
        ..
    } = doc(tool);
    let parameter = |path: &str, note: &str| format!("@param input.{path} - {note}");
    let arguments = section(
        &["@param input - The tool's arguments."],
        &arguments,
        parameter,
    );
    let field = |path: &str, note: &str| format!("- {path}: {note}");
    let returns = section(
        &["@returns The tool's structured content."],
        &returns,
        field,
    );
    let tags = [arguments, returns, tool_tags(tool)].concat();
    let lines = paragraphs([description, tags]);
    if lines.is_empty() {
        return;
    }
    out.push_str("  /**\n");
    for line in &lines {
        let line = format!("   * {}", line.replace("*/", "*\\/"));
        let _ = writeln!(out, "{}", line.trim_end());
    }
    let _ = writeln!(out, "   */\n  {}: Client[{}];", key(name), quoted(name));
}

fn write_types(catalog: &Catalog, tools: &Tools, scope: &Scope) -> [String; 2] {
    let mut types = String::new();
    let mut imported = vec!["Inputs", "Outputs"];
    let mut exports = EXPORT_NAMES.map(|name| format!("export interface {name} {{\n"));
    let mut docs = String::from("export interface Docs {\n");
    for (name, tool) in &catalog.tools {
        write_summary(&mut exports[0], &tools[name]);
        write_doc(&mut docs, name, &tools[name]);
        for (index, shape) in tool.shapes().enumerate() {
            for &id in &shape.declared {
                imported.push(scope.name(id));
                let _ = write!(types, "export type {} = ", scope.name(id));
                write_type(&mut types, &catalog.declarations[id].value, scope);
                types.push_str(";\n");
            }
            let name = key(name);
            let mut value = String::new();
            write_type(&mut value, &shape.value, scope);
            let _ = writeln!(exports[index], "  {name}: {};", indented(&value));
            if shape.named.is_empty() {
                continue;
            }
            let _ = write!(exports[index + 2], "  {name}: ");
            write_object(&mut exports[index + 2], &shape.named, None, scope);
            exports[index + 2].push_str(";\n");
        }
        if tool.output.is_none() {
            let _ = writeln!(exports[1], "  {}: ContentResult;", key(name));
        }
    }
    let [inputs, outputs, input_types, output_types] = exports.map(|export| export + "}\n");
    let imported = imported.join(", ");
    let untyped = catalog.tools.values().any(|tool| tool.output.is_none());
    let content_result = if untyped { IMPORT_CONTENT_RESULT } else { "" };
    let tasks = if tasked(tools) {
        format!("// {}\n", execution::LEGEND)
    } else {
        String::new()
    };
    [
        format!(
            "import type {{ {imported} }} from \"./index.mjs\";\n{CLIENT_TYPES}{input_types}{output_types}{docs}}}\n"
        ),
        format!(
            "{INDEX}{content_result}// Each tool's doc tags {}\n{tasks}{inputs}{outputs}{types}",
            legend("@")
        ),
    ]
}

const TASK_CALLS: TaskCalls = TaskCalls::Made;

fn tasked(tools: &Tools) -> bool {
    tools.values().any(|tool| tool.execution == Execution::Task)
}

pub fn package(name: &str, catalog: &Catalog, tools: &Tools) -> Result<Files, Refusal> {
    let scope = Scope::new(catalog, Allocator::reserving(&EXPORT_NAMES));
    let [client, index] = write_types(catalog, tools, &scope);
    let no_such_tool =
        quoted(&catalog.no_such_tool(catalog.tools.keys().map(|name| Some(name.as_str())), ""));
    let send = if tasked(tools) {
        let refusal = |reason: &str| {
            quoted(&format!(
                "{}, {reason}; nothing was sent",
                execution::REQUIRED
            ))
        };
        format!(
            "const noTaskCalls = {};\nconst noTasks = {};\n{SEND_TASKS}",
            refusal("and the caller has no experimental.tasks.callToolStream"),
            refusal("and the server declares no tasks.requests.tools.call")
        )
    } else {
        SEND.to_string()
    };
    let tools = quoted(&encode_tools(tools, TASK_CALLS));
    let server = quoted(name);
    Ok(vec![
        ("client.d.mts", client),
        (
            "index.mjs",
            format!(
                "export const tools = JSON.parse({tools});\nconst noSuchTool = {no_such_tool};\nconst server = {server};\n{send}{CLIENT}"
            ),
        ),
        ("index.d.mts", index),
    ])
}
