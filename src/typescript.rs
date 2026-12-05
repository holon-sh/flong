use std::fmt::Write;

use crate::generate::Files;
use crate::json::quoted;
use crate::names::Allocator;
use crate::schema::{Literal, LiteralKind};
use crate::share::{Catalog, Declarations, EXPORT_NAMES, Field, Rest, Scope, Type};
use crate::tools::{Doc, Refusal, Tool, Tools, doc, encode_tools, paragraphs, section};

const CLIENT: &str = r#"export class ToolError extends Error {
  constructor(tool, result, reason) {
    super(`${tool}: ${reason}`);
    this.name = "ToolError";
    this.tool = tool;
    this.result = result;
  }
}
const text = result => Array.isArray(result.content) ? result.content.filter(part => part.type === "text").map(part => part.text).join("\n") : "";
export function client(caller) {
  const call = async (tool, structured, input) => {
    const result = await caller.callTool({ name: tool, arguments: input });
    if (result.isError) throw new ToolError(tool, result, text(result) || "the tool failed");
    if (!structured) return result;
    if (typeof result.structuredContent !== "object" || result.structuredContent === null) throw new ToolError(tool, result, "the tool declares an output schema and its result has no structured content");
    return result.structuredContent;
  };
  return new Proxy(Object.fromEntries(tools.map(({ name, outputSchema }) => [name, (input = {}) => call(name, outputSchema !== undefined, input)])), {
    get(methods, key) {
      if (typeof key === "symbol" || key in methods || key === "then" || key === "toJSON") return methods[key];
      throw new ToolError(key, undefined, `no such tool; the tools are ${signatures}`);
    },
  });
}
"#;

const CLIENT_TYPES: &str = "export interface Tool { readonly name: string; readonly inputSchema: { readonly [key: string]: unknown }; readonly outputSchema?: { readonly [key: string]: unknown } }
export declare const tools: readonly Tool[];
export interface Result { readonly [key: string]: unknown }
export interface Caller<R extends Result = Result> { callTool(params: { name: string; arguments?: Record<string, unknown> }): Promise<R> }
export declare class ToolError extends Error { readonly tool: string; readonly result: Result | undefined }
export type Client<R extends Result = Result> = { readonly [T in keyof Inputs]: (...input: {} extends Inputs[T] ? [input?: Inputs[T]] : [input: Inputs[T]]) => Promise<T extends keyof Outputs ? Outputs[T] : R> };
export declare function client<R extends Result>(caller: Caller<R>): Client<R>;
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

fn write_object(out: &mut String, fields: &[Field], item: Option<&Type>, scope: &Scope) {
    out.push_str("{ ");
    for field in fields {
        out.push_str(&quoted(&field.name));
        if !field.required {
            out.push('?');
        }
        out.push_str(": ");
        write_type(out, &field.value, scope);
        out.push_str("; ");
    }
    if let Some(item) = item {
        out.push_str("[key: string]: ");
        write_type(out, item, scope);
        out.push_str("; ");
    }
    out.push('}');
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

fn write_doc(out: &mut String, tool: &Tool) {
    let Doc {
        description,
        arguments,
        returns,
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
    let lines = paragraphs([description, [arguments, returns].concat()]);
    if lines.is_empty() {
        return;
    }
    out.push_str("  /**\n");
    for line in &lines {
        let line = format!("   * {}", line.replace("*/", "*\\/"));
        let _ = writeln!(out, "{}", line.trim_end());
    }
    out.push_str("   */\n");
}

fn write_types(catalog: &Catalog, tools: &Tools, scope: &Scope) -> String {
    let mut types = String::new();
    let mut exports = EXPORT_NAMES.map(|name| format!("export interface {name} {{\n"));
    for (name, tool) in &catalog.tools {
        write_doc(&mut exports[0], &tools[name]);
        for (index, shape) in tool.shapes().enumerate() {
            for &id in &shape.declared {
                let _ = write!(types, "export type {} = ", scope.name(id));
                write_type(&mut types, &catalog.declarations[id].value, scope);
                types.push_str(";\n");
            }
            let name = quoted(name);
            let _ = write!(exports[index], "  {name}: ");
            write_type(&mut exports[index], &shape.value, scope);
            exports[index].push_str(";\n");
            if shape.named.is_empty() {
                continue;
            }
            let _ = write!(exports[index + 2], "  {name}: ");
            write_object(&mut exports[index + 2], &shape.named, None, scope);
            exports[index + 2].push_str(";\n");
        }
    }
    types + &exports.join("}\n") + "}\n"
}

fn expanded<'t>(value: &'t Type, declarations: &'t Declarations) -> &'t Type {
    match value.unwrapped() {
        Type::Declared(id) => declarations[*id].value.unwrapped(),
        value => value,
    }
}

fn signatures(catalog: &Catalog) -> String {
    let declarations = &catalog.declarations;
    let signatures = catalog.tools.iter().map(|(name, tool)| {
        let alternatives = match expanded(&tool.input.value, declarations) {
            Type::Union(items) if !items.is_empty() => items.as_slice(),
            value => std::slice::from_ref(value),
        };
        let alternatives = alternatives.iter().map(|alternative| {
            let items = match expanded(alternative, declarations) {
                Type::Intersection(items) => items.as_slice(),
                value => std::slice::from_ref(value),
            };
            let Some(merged) = declarations.merged(items, |_| true) else {
                return "...".to_string();
            };
            let fields = merged.fields.iter().map(|field| {
                let optional = if field.required { "" } else { "?" };
                format!("{}{optional}", field.name)
            });
            format!("{{{}}}", fields.collect::<Vec<_>>().join(", "))
        });
        format!("{name}({})", alternatives.collect::<Vec<_>>().join(" | "))
    });
    signatures.collect::<Vec<_>>().join(", ")
}

pub fn package(_: &str, catalog: &Catalog, tools: &Tools) -> Result<Files, Refusal> {
    let scope = Scope::new(catalog, Allocator::reserving(&EXPORT_NAMES));
    let types = write_types(catalog, tools, &scope) + CLIENT_TYPES;
    let tools = quoted(&encode_tools(tools));
    let signatures = quoted(&signatures(catalog));
    Ok(vec![
        (
            "index.mjs",
            format!(
                "export const tools = JSON.parse({tools});\nconst signatures = {signatures};\n{CLIENT}"
            ),
        ),
        ("index.d.mts", types),
    ])
}
