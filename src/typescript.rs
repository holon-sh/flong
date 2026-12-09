use std::fmt::Write;
use std::iter;

use crate::generate::Files;
use crate::hints::legend;
use crate::json::quoted;
use crate::names::{Allocator, Map};
use crate::schema::{Literal, LiteralKind};
use crate::share::{Catalog, DeclarationId, EXPORT_NAMES, Field, Rest, Returns, Scope, Type};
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
  const call = async (tool, structured, whole, input) => {
    const result = await caller.callTool({ name: tool, arguments: input });
    const content = Array.isArray(result.content);
    if (result.isError) throw new ToolError(tool, result, (content && text(result)) || "the tool failed");
    if (structured) {
      if (typeof result.structuredContent !== "object" || result.structuredContent === null) throw new ToolError(tool, result, "the tool declares an output schema and its result has no structured content");
      if (!whole) return result.structuredContent;
    }
    if (!content) throw new ToolError(tool, result, "the tool's result has no content");
    return result;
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

fn write_summary(out: &mut String, tool: &Tool) {
    // Each hint that holds for the tool is a TSDoc modifier tag.
    let lines = [Vec::from_iter(summary(tool)), tagged(&tool.hints.held())].concat();
    let mut comment = String::new();
    write_comment(&mut comment, &lines);
    for line in comment.lines() {
        let _ = writeln!(out, "  {line}");
    }
}

fn write_doc(out: &mut String, name: &str, tool: &Tool, whole: bool) {
    let Doc {
        description,
        hints,
        arguments,
        returns,
    } = doc(tool);
    let parameter = |path: &str, note: &str| format!("@param input.{path} - {note}");
    let arguments = section(
        &["@param input - The tool's arguments."],
        &arguments,
        parameter,
    );
    let (lead, within) = if whole {
        (
            "@returns The tool's result: its content blocks, and its structuredContent.",
            "structuredContent.",
        )
    } else {
        ("@returns The tool's structured content.", "")
    };
    let field = |path: &str, note: &str| format!("- {within}{path}: {note}");
    let returns = section(&[lead], &returns, field);
    let tags = [arguments, returns, tagged(&hints)].concat();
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

fn count_uses(value: &Type, uses: &mut Map<DeclarationId, usize>) {
    let rest = |rest: &Rest, uses: &mut Map<DeclarationId, usize>| {
        if let Rest::Open { value, .. } = rest {
            count_uses(value, uses);
        }
    };
    match value {
        Type::Declared(id) => *uses.entry(*id).or_default() += 1,
        Type::Array(item) => count_uses(item, uses),
        Type::Union(items) | Type::Intersection(items) => {
            items.iter().for_each(|item| count_uses(item, uses));
        }
        Type::Tuple {
            prefix, rest: open, ..
        } => {
            prefix.iter().for_each(|item| count_uses(item, uses));
            rest(open, uses);
        }
        Type::Object { fields, rest: open } => {
            fields
                .iter()
                .for_each(|field| count_uses(&field.value, uses));
            rest(open, uses);
        }
        _ => {}
    }
}

fn write_types(catalog: &Catalog, tools: &Tools, scope: &Scope) -> [String; 2] {
    let mut types = String::new();
    let mut imported = vec!["Inputs", "Outputs"];
    let mut exports = EXPORT_NAMES.map(|name| format!("export interface {name} {{\n"));
    let mut docs = String::from("export interface Docs {\n");
    let mut uses = Map::<DeclarationId, usize>::default();
    for shape in catalog.tools.values().flat_map(|tool| tool.shapes()) {
        let named = shape.named.iter().map(|field| &field.value);
        let declared = shape
            .declared
            .iter()
            .map(|&id| &catalog.declarations[id].value);
        for value in iter::once(&shape.value).chain(named).chain(declared) {
            count_uses(value, &mut uses);
        }
    }
    let mut outputs = Vec::<(&String, String)>::new();
    for (name, tool) in &catalog.tools {
        write_summary(&mut exports[0], &tools[name]);
        let whole = matches!(tool.returns, Returns::Result(_));
        write_doc(&mut docs, name, &tools[name], whole);
        for (index, shape) in tool.shapes().enumerate() {
            // A name for a tool's whole value that nothing else uses says no more than Inputs[tool].
            let whole_value = match &shape.value {
                Type::Declared(id) if uses[id] == 1 && !catalog.declarations[*id].cyclic => {
                    Some(*id)
                }
                _ => None,
            };
            for &id in &shape.declared {
                if whole_value == Some(id) {
                    continue;
                }
                imported.push(scope.name(id));
                let _ = write!(types, "export type {} = ", scope.name(id));
                write_type(&mut types, &catalog.declarations[id].value, scope);
                types.push_str(";\n");
            }
            let property = key(name);
            let mut value = String::new();
            let inlined = whole_value.map(|id| &catalog.declarations[id].value);
            write_type(&mut value, inlined.unwrap_or(&shape.value), scope);
            if whole && index == 1 {
                value = format!("ContentResult & {{ structuredContent: {value} }}");
            }
            if index == 0 {
                let _ = writeln!(exports[0], "  {property}: {};", indented(&value));
            } else {
                outputs.push((name, value));
            }
            if shape.named.is_empty() {
                continue;
            }
            let _ = write!(exports[index + 2], "  {property}: ");
            write_object(&mut exports[index + 2], &shape.named, None, scope);
            exports[index + 2].push_str(";\n");
        }
        if let Returns::Content = tool.returns {
            outputs.push((name, "ContentResult".into()));
        }
    }
    // A result that most tools resolve to is written once, as what Outputs extends, and the others are listed.
    let shared = outputs.iter().map(|(_, value)| value).find(|value| {
        let tools = outputs.iter().filter(|(_, other)| other == *value).count();
        tools > 1 && tools * 2 > outputs.len()
    });
    let mut listed = Vec::new();
    for (name, value) in &outputs {
        if shared != Some(value) {
            let _ = writeln!(exports[1], "  {}: {};", key(name), indented(value));
            listed.push(quoted(name));
        }
    }
    if let Some(value) = shared {
        let tools = match listed.as_slice() {
            [] => "keyof Inputs".to_string(),
            listed => format!("Exclude<keyof Inputs, {}>", listed.join(" | ")),
        };
        let heritage = format!("Outputs extends Record<{tools}, {value}>");
        exports[1] = exports[1].replacen("Outputs", &heritage, 1);
    }
    let [inputs, outputs, input_types, output_types] = exports.map(|export| export + "}\n");
    let imported = imported.join(", ");
    let untyped = catalog
        .tools
        .values()
        .any(|tool| !matches!(tool.returns, Returns::Structured(_)));
    let content_result = if untyped { IMPORT_CONTENT_RESULT } else { "" };
    // The legend of the hint tags is for an index that has one.
    let hinted = catalog
        .tools
        .keys()
        .any(|name| !tools[name].hints.held().is_empty());
    let legend = if hinted {
        format!("// Each tool's doc tags {}\n", legend("@"))
    } else {
        String::new()
    };
    [
        format!(
            "import type {{ {imported} }} from \"./index.mjs\";\n{CLIENT_TYPES}{input_types}{output_types}{docs}}}\n"
        ),
        format!("{INDEX}{content_result}{legend}{inputs}{outputs}{types}"),
    ]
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
    let tools = quoted(&encode_tools(tools));
    let server = quoted(name);
    Ok(vec![
        ("client.d.mts", client),
        (
            "index.mjs",
            format!(
                "export const tools = JSON.parse({tools});\nconst noSuchTool = {no_such_tool};\nconst server = {server};\nconst wholeResults = new Set([{whole}]);\n{CLIENT}"
            ),
        ),
        ("index.d.mts", index),
    ])
}
