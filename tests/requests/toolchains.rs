use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::{TARGETS, files, generate, named, strings};

const ORDERS: &str = include_str!("../../testdata/orders.json");

// read's output is a single string field, so it resolves to its whole result.
const FILES: &str = r##"[{"name": "watch", "inputSchema": {"type": "object"}, "outputSchema": {"type": "object", "$ref": "#/$defs/Nothing", "$defs": {"Nothing": {"anyOf": [false]}}}}, {"name": "poll", "inputSchema": {"type": "object"}, "outputSchema": {"type": "object", "anyOf": [false, {"allOf": [false, {}]}]}}, {"name": "read", "inputSchema": {"type": "object", "properties": {"path": {"type": "string"}}, "required": ["path"]}, "outputSchema": {"type": "object", "properties": {"content": {"type": "string"}}, "required": ["content"]}}]"##;

// export_jobs must run as an MCP task.
const JOBS: &str = r#"[{"name": "export_jobs", "inputSchema": {"type": "object", "properties": {"format": {"enum": ["csv", "json"]}}, "required": ["format"]}, "outputSchema": {"type": "object", "properties": {"url": {"type": "string"}, "rows": {"type": "integer"}}, "required": ["url", "rows"]}, "execution": {"taskSupport": "required"}}, {"name": "export", "inputSchema": {"type": "object", "properties": {"id": {"type": "string"}}, "required": ["id"]}}]"#;

const TWINS: &str = r##"[{"name": "get-order", "inputSchema": {"type": "object"}, "outputSchema": {"type": "object", "$ref": "#/$defs/Order", "$defs": {"Order": {"type": "object", "properties": {"id": {"type": "string"}, "total": {"type": "number"}}, "required": ["id", "total"]}}}}, {"name": "get_order", "inputSchema": {"type": "object"}, "outputSchema": {"type": "object", "$ref": "#/$defs/Order", "$defs": {"Order": {"type": "object", "properties": {"id": {"type": "string"}, "total": {"type": "number"}}, "required": ["id", "total"]}}}}, {"name": "list_orders", "inputSchema": {"type": "object"}, "outputSchema": {"type": "object", "$ref": "#/$defs/Order", "$defs": {"Order": {"type": "object", "properties": {"id": {"type": "string"}, "total": {"type": "number"}}, "required": ["id", "total"]}}}}]"##;

const NODES: &str = r##"[{"name": "tasks", "inputSchema": {"type": "object"}, "outputSchema": {"type": "object", "$ref": "#/$defs/Node", "$defs": {"Node": {"type": "object", "properties": {"title": {"type": "string"}, "children": {"type": "array", "items": {"$ref": "#/$defs/Node"}}}, "required": ["title", "children"]}}}}, {"name": "tree", "inputSchema": {"type": "object"}, "outputSchema": {"type": "object", "$ref": "#/$defs/Node", "$defs": {"Node": {"type": "object", "properties": {"title": {"type": "string"}, "children": {"type": "array", "items": {"$ref": "#/$defs/Node"}}}, "required": ["title", "children"]}}}}], "reserved": ["tasks", "Tasks"]"##;

const LISTS: [(&str, &str); 10] = [
    ("jobs", JOBS),
    ("orders", ORDERS),
    ("files", FILES),
    ("twins", TWINS),
    ("nodes", NODES),
    ("schemas", include_str!("../../testdata/kitchen-sink.json")),
    ("shapes", include_str!("../../testdata/shapes.json")),
    ("recursion", include_str!("../../testdata/recursion.json")),
    ("empty", "[]"),
    (
        "strings",
        r#"[{"name": "t", "description": "Ends */ or \"\"\" or \\ and \u0000 \ufeff \u2028.\n\nMore.", "inputSchema": {"type": "object", "properties": {"a.json.b": {"type": "string", "maxLength": 3, "description": "A */ \"\"\" \\ \u0007"}}}}]"#,
    ),
];

const TSCONFIG: &str = r#"{"compilerOptions":{"strict":true,"noEmit":true,"skipLibCheck":false,"allowJs":true,"target":"ES2023","module":"NodeNext","moduleResolution":"NodeNext","types":["node"],"exactOptionalPropertyTypes":true,"noUncheckedIndexedAccess":true}}"#;

fn installed(path: &str) -> PathBuf {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tooling")
        .join(path);
    assert!(path.exists(), "{} is not installed", path.display());
    path
}

struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Scratch {
        let root = std::env::temp_dir().join(format!("flong-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        Scratch(root)
    }

    fn typescript(name: &str) -> Scratch {
        let app = Scratch::new(name);
        let modules = installed("node_modules");
        std::os::unix::fs::symlink(modules, app.0.join("node_modules")).unwrap();
        app.write("package.json", r#"{"type":"module"}"#);
        app
    }

    fn go(name: &str) -> Scratch {
        let app = Scratch::new(name);
        app.write("go.mod", include_str!("../../tooling/go.mod"));
        app.write("go.sum", include_str!("../../tooling/go.sum"));
        app
    }

    fn write(&self, name: &str, text: &str) {
        let path = self.0.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn write_client(&self, target: &str, name: &str, tools: &str) {
        for (file, text) in files(&generate(target, name, tools)) {
            self.write(&format!("{name}/{file}"), &text);
        }
    }

    fn write_clients(&self, target: &str) {
        for (name, tools) in LISTS {
            self.write_client(target, name, tools);
        }
    }

    fn run(&self, program: impl AsRef<OsStr>, args: &[&str]) -> String {
        let output = Command::new(program)
            .args(args)
            .envs([
                ("GOWORK", "off"),
                ("GOFLAGS", "-mod=readonly"),
                ("GOPROXY", "off"),
            ])
            .current_dir(&self.0)
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&output.stdout).into_owned()
            + &String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{args:?}:\n{text}");
        text
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
#[ignore = "needs tooling/ installed"]
fn generated_typescript_type_checks_against_the_official_client() {
    let app = Scratch::typescript("typescript");
    app.write_clients("typescript");
    app.write("tsconfig.json", TSCONFIG);
    app.write(
        "orders.ts",
        r#"import { Client as Official, type CallToolResult } from "@modelcontextprotocol/client";
import { client, text, tools, ToolError, type ContentResult, type Outputs, type Result, type Tool } from "./orders/index.mjs";
import { client as schemas } from "./schemas/index.mjs";
import { client as files } from "./files/index.mjs";
declare const official: Official;
declare const answered: CallToolResult;
const orders = client(official);
export const total: Promise<number> = orders.get_order({ orderId: "1" }).then(order => order.total);
export const unstructured: Promise<ContentResult> = orders.then({});
export const read: Promise<string> = orders.then().then(text);
export const file: Promise<string> = files(official).read({ path: "a" }).then(result => result.structuredContent.content);
export const fits: Outputs["then"] = answered;
export const quoted = [schemas(official)["runtime.run"]({ code: "1" }), schemas(official)["123"](), schemas(official).class()];
export const listed: readonly Tool[] = tools;
export const failure = (error: unknown): Result | undefined => error instanceof ToolError ? error.result : undefined;
// @ts-expect-error
orders.get_orders({ orderId: "1" });
// @ts-expect-error
orders.get_order({ count: 1 });
// @ts-expect-error
orders.get_order();
// @ts-expect-error
orders.then({ any: 1 } as Record<string, any>);
// @ts-expect-error
schemas(official)["order.list"]().then(order => order.id);
// @ts-expect-error
orders.get_order({ orderId: "1" }).then(order => order.subtotal);
// @ts-expect-error
schemas(official).runtime_run({ code: "1" });
// @ts-expect-error
client({ callTool: async (name: string) => ({ name }) });
"#,
    );
    app.write(
        "schemas.ts",
        r#"import type { Inputs } from "./schemas/index.mjs";
type Sink = Inputs["kitchen-sink"];
export const shortTuple: Sink["tuple"] = ["a"];
// @ts-expect-error
export const longTuple: Sink["tuple"] = ["a", 1, 2];
// @ts-expect-error
export const noItems: Sink["implicitTuple"] = [];
export const enumMember: Sink["scalarEnum"] = 1;
// @ts-expect-error
export const otherConst: Sink["constString"] = "other";
export const unionMember: Sink["oneOf"] = 1;
// @ts-expect-error
export const nonMember: Sink["oneOf"] = null;
export const merged: Sink["all"] = { a: "x", b: 1 };
// @ts-expect-error
export const mergedWithoutA: Sink["all"] = { b: 1 };
export const openObject: Sink["openObj"] = { x: "a", y: 1 };
// @ts-expect-error
export const numberMap: Sink["mapOf"] = { k: 1 };
export const twoNodes: Sink["cycle"] = { value: 1, next: { value: 2 } };
// @ts-expect-error
export const stringInSecondNode: Sink["cycle"] = { value: 1, next: { value: "2" } };
export const inherited: Sink["inherited"] = { id: "a" };
// @ts-expect-error
export const inheritedWithoutBase: Sink["inherited"] = {};
export const required: Sink["requiredEither"] = { id: "a" };
// @ts-expect-error
export const requiredWithoutId: Sink["requiredEither"] = {};
export const noObjectMembers: Sink["objectMembers"] = {};
// @ts-expect-error
export const numberConstructor: Sink["objectMembers"] = { constructor: 1 };
export const conditional: Sink["conditional"] = { id: "a" };
// @ts-expect-error
export const conditionalWithoutId: Sink["conditional"] = {};
export const extended: Sink["extended"] = { id: "a", next: { id: "b" } };
// @ts-expect-error
export const extendedWithoutBase: Sink["extended"] = { id: "a", next: {} };
export const nullValue: Sink["nullable"] = null;
// @ts-expect-error
export const stringValue: Sink["nullable"] = "1";
export const described: Sink["files"] = [{ id: "1", mimeType: "image/png", size: 1 }];
// @ts-expect-error
export const fileNames: Sink["files"] = ["a.png"];
"#,
    );
    app.write_client(
        "typescript",
        "all",
        r#"[{"name": "t", "inputSchema": {"type": "object", "properties": {"p": {"allOf": [{"type": "string"}, {"type": ["string", "integer"]}, {"enum": ["a", 5]}]}}}}]"#,
    );
    app.write(
        "all.ts",
        r#"import type { Inputs } from "./all/index.mjs";
// @ts-expect-error
export const numberBesideString: Inputs["t"] = { p: 5 };
"#,
    );
    app.write(
        "recursion.ts",
        r#"import type { Inputs } from "./recursion/index.mjs";
export const second: Inputs["pair"]["q"] = { z: { y: 1 }, own: { own: {} } };
// @ts-expect-error
export const first: Inputs["pair"]["q"] = { a: { x: "a" } };
export const unfinishedX: Inputs["unfinished_x"]["b"] = { d: { a: { x: "a" } } };
// @ts-expect-error
export const unfinished: Inputs["unfinished"]["b"] = { d: { a: { x: "a" } } };
export const ringX: Inputs["ring_x"]["b"] = { c: { z: { x: "a" } } };
// @ts-expect-error
export const ring: Inputs["ring"]["b"] = { c: { z: { x: "a" } } };
export const crossed: Inputs["crossed"]["d"] = { f: { g: { f: { g: { m: [] } } } } };
// @ts-expect-error
export const uncrossed: Inputs["crossed"]["d"] = { f: { g: { m: [] } } };
"#,
    );
    let tsc = installed("node_modules/typescript/bin/tsc");
    app.run("node", &[tsc.to_str().unwrap(), "-p", "."]);
}

#[test]
#[ignore = "needs tooling/ installed"]
fn generated_python_type_checks_against_the_official_client() {
    let app = Scratch::new("python");
    app.write_clients("python");
    app.write(
        "uses.py",
        r#"from mcp import Client
from mcp.client.session import ClientSession
from mcp.types import CallToolResult

from files import Files
from nodes import Nodes
from orders import TOOLS, Inputs, Orders, Outputs, ToolError, text
from recursion import Inputs as Recursion
from schemas import Inputs as Schemas
from shapes import Inputs as ShapeInputs, InputTypes as ShapeTypes, Shapes

async def use(client: Client, session: ClientSession) -> float:
    minimal: Inputs.get_order = {"orderId": "1"}
    output: Outputs.get_order = await Orders(client).get_order(**minimal)
    unstructured: Outputs.then = await Orders(session).then()
    read: str = text(unstructured)
    file: CallToolResult = await Files(client).read(path="a")
    await Orders(client).get_order(orderId=1)  # type: ignore[arg-type]
    await Orders(client).get_order()  # type: ignore[call-arg]
    await Orders(client).missing()  # type: ignore[attr-defined]
    await Nodes(client).tasks()  # type: ignore[attr-defined]
    try:
        await Orders(client).then()
    except ToolError as error:
        failed: CallToolResult = error.result
    name: str = TOOLS[0]["name"]
    await Shapes(client).choose(name="a")
    await Shapes(client).choose(id=1)
    await Shapes(client).choose(all=True)
    await Shapes(client).choose()  # type: ignore[call-overload]
    return output["total"]

collided: ShapeInputs.collide = {"p": {"e": {"b": {"p": "a"}}}}
collided = {"p": {"e": {"b": {"e": {}}}}}  # type: ignore[typeddict-unknown-key]
item: ShapeTypes.swap.Item = {"a": "a"}
input_item: ShapeTypes.swap.InputItem = {"b": "b"}

pair: Recursion.pair = {"q": {"z": {"y": 1}, "own": {"own": {}}}}
pair = {"q": {"a": {"x": "a"}}}  # type: ignore[typeddict-unknown-key]

sink: Schemas.kitchen_sink = {"tuple": ["a", 1], "literals": "a", "noType": {"p": True}}
sink["tuple"] = "a"  # type: ignore[typeddict-item]
sink["scalarEnum"] = 1
sink["constString"] = "other"  # type: ignore[typeddict-item]
sink["oneOf"] = 1
sink["oneOf"] = None  # type: ignore[typeddict-item]
sink["all"] = {"a": "x", "b": 1}
sink["all"] = {"b": 1}  # type: ignore[typeddict-item]
sink["openObj"] = {"x": "a", "y": 1}
sink["mapOf"] = {"k": 1}  # type: ignore[dict-item]
sink["cycle"] = {"value": 1, "next": {"value": 2}}
sink["cycle"] = {"value": 1, "next": {"value": "2"}}  # type: ignore[typeddict-item]
sink["crossed"] = {"x": {"name": {"q": "a"}}}
sink["component"] = {"children": [{"title": "a", "children": [{"title": "b"}]}]}
sink["component"] = {"children": [{"title": 1}]}  # type: ignore[typeddict-item]
sink["outer"] = {"inner": {"id": "a", "more": "b"}, "z": "c"}
sink["outer"] = {"inner": {"id": "a", "more": 1}}  # type: ignore[typeddict-item]
sink["allConflict"] = 1
sink["emptyAll"] = {"any": 1}
sink["emptyAll"] = 1  # type: ignore[typeddict-item]
sink["inherited"] = {"id": "a"}
sink["inherited"] = {}  # type: ignore[typeddict-item]
sink["inheritedOpen"] = {"m": "a", "more": 1}
sink["requiredEither"] = {"id": "a"}
sink["requiredEither"] = {}  # type: ignore[typeddict-item]
sink["conditional"] = {"id": "a"}
sink["conditional"] = {}  # type: ignore[typeddict-item]
sink["extended"] = {"id": "a", "next": {"id": "b"}}
sink["extended"] = {"id": "a", "next": {}}  # type: ignore[typeddict-item]
sink["nullable"] = None
sink["nullable"] = "1"  # type: ignore[typeddict-item]
sink["files"] = [{"id": "1", "mimeType": "image/png", "size": 1}]
sink["files"] = ["a.png"]  # type: ignore[list-item]
"#,
    );
    let python = installed(".venv/bin/python");
    let mypy = [
        "-m",
        "mypy",
        "--strict",
        "--no-incremental",
        "--cache-dir",
        "/dev/null",
    ];
    let modules = LISTS.map(|(name, _)| format!("{name}/__init__.py"));
    let modules = modules.each_ref().map(String::as_str);
    for sources in [&["."][..], &modules] {
        let args = [mypy.as_slice(), sources].concat();
        app.run(&python, &args);
    }
    let imports = format!(
        "import {}; assert orders.Inputs.get_order.__optional_keys__ == {{'count'}}",
        LISTS.map(|(name, _)| name).join(", ")
    );
    app.run(&python, &["-c", &imports]);
}

#[test]
#[ignore = "needs tooling/ installed"]
fn generated_go_builds_against_the_official_client() {
    let app = Scratch::go("go");
    app.write_clients("go");
    app.write(
        "orders/uses.go",
        r#"package orders

import (
	"context"

	"github.com/modelcontextprotocol/go-sdk/mcp"
)

func use(ctx context.Context, session *mcp.ClientSession) (float64, error) {
	client := Client{Caller: session}
	var count int64 = 1
	output, err := client.GetOrder(ctx, GetOrderInput{OrderID: "1", Count: &count})
	if err != nil {
		return 0, err
	}
	_, err = client.Then(ctx, ThenInput{})
	return output.Total, err
}
"#,
    );
    app.write(
        "schemas/uses.go",
        r#"package schemas

import "encoding/json"

func use(sink KitchenSinkInput) {
	var _ json.RawMessage = sink.Tuple
	var _ *InputValueConstString = sink.ConstString
	var _ json.RawMessage = sink.ScalarEnum
	var _ json.RawMessage = sink.OneOf
	var _ string = sink.All.A
	var _ *int64 = sink.All.B
	var _ json.RawMessage = sink.AllConflict
	var _ *map[string]string = sink.MapOf
	var _ *map[string]json.RawMessage = sink.OpenObj
	for node := sink.Cycle; node != nil; node = node.Next {
		var _ int64 = node.Value
	}
	var _ string = sink.Inherited.ID
	var _ string = sink.RequiredEither.ID
	var _ string = sink.Conditional.ID
	for extended := sink.Extended; extended != nil; extended = extended.Next {
		var _ string = extended.ID
	}
	var _ *int64 = sink.Nullable
	_ = (*sink.Files)[0].ID
	var _ int64 = (*sink.Files)[0].Size
}
"#,
    );
    app.write(
        "shapes/uses.go",
        r#"package shapes

import "encoding/json"

func use(seek SeekInput, pour PourInput, poured PourOutput) {
	var _ json.RawMessage = seek.Offset
	*pour.Unit, pour.Votes[0] = InputUnit_ml, PourInputVotesItem___2b_1
	pour.Size = poured.Size
	poured.Pours = []PourOutputPoursItem{{Size: PourOutputPoursItemSize_small}}
}
"#,
    );
    app.write(
        "recursion/uses.go",
        r#"package recursion

func share(pair PairInput, again PairInnerFirstInput) {
	pair.P = again.P
	pair.A = again.P.A
	_ = *pair.Q.Z.Y
}

func shareCycles(cycle CycleInput, fromC CycleFromCInput, dropped DroppedCycleInput, droppedFromC DroppedCycleFromCInput) {
	cycle.P.B.C = fromC.P
	dropped.P.C = droppedFromC.P
}
"#,
    );
    app.run("go", &["vet", "./..."]);
    let mut gofmt = vec!["-l"];
    gofmt.extend(LISTS.map(|(name, _)| name));
    assert_eq!(app.run("gofmt", &gofmt), "");
}

#[test]
#[ignore = "needs tooling/ installed"]
fn each_client_returns_what_the_tool_answered_or_fails() {
    let app = Scratch::typescript("typescript-calls");
    app.write_client("typescript", "orders", ORDERS);
    app.write_client("typescript", "files", FILES);
    app.write_client(
        "typescript",
        "search",
        r##"[{"name": "search", "inputSchema": {"type": "object", "$ref": "#/$defs/Query", "$defs": {"Query": {"type": "object", "properties": {"query": {"type": "string"}}, "required": ["query"]}}}}]"##,
    );
    app.write(
        "calls.mjs",
        r#"import assert from "node:assert/strict";
import { inspect } from "node:util";
import { client, text, tools, ToolError } from "./orders/index.mjs";
import { client as search } from "./search/index.mjs";
import { client as files, ToolError as FileError } from "./files/index.mjs";
const sent = [];
const results = {
  ok: { content: [], structuredContent: { total: 2 } },
  failed: { isError: true, content: [{ type: "text", text: "no such order" }] },
  missing: { content: [{ type: "text", text: "two" }, { type: "image", data: "", mimeType: "image/png" }, { type: "text", text: "three" }] },
  legacy: { toolResult: "two" },
};
const orders = client({ callTool: async params => (sent.push(params), results[params.arguments.orderId ?? "missing"]) });
assert.deepEqual(await orders.get_order({ orderId: "ok" }), { total: 2 });
assert.deepEqual(sent, [{ name: "get_order", arguments: { orderId: "ok" } }]);
for (const orderId of ["failed", "missing"])
  await assert.rejects(orders.get_order({ orderId }), error => error instanceof ToolError && error.tool === "get_order" && error.result === results[orderId]);
await assert.rejects(orders.get_order({ orderId: "failed" }), /no such order/);
assert.equal(await orders.then(), results.missing);
assert.deepEqual(sent.at(-1), { name: "then", arguments: {} });
assert.equal(text(await orders.then()), "two\nthree");
await assert.rejects(orders.then({ orderId: "legacy" }), error => error instanceof ToolError && error.tool === "then" && error.result === results.legacy);
const answering = result => files({ callTool: async () => result });
const read = { content: [{ type: "text", text: "notes" }], structuredContent: { content: "notes" } };
const file = await answering(read).read({ path: "a" });
assert.equal(file.content, read.content);
assert.equal(inspect(file), "{ structuredContent: { content: 'notes' } }");
await assert.rejects(answering({ content: [] }).read({ path: "a" }), FileError);
for (const name of ["get_paper", "getOrder", "orders_get_order"]) {
  const unknown = error => error instanceof ToolError && error.message === `${name}: no such tool; the tools are get_order({count?, orderId}), then({})`;
  assert.throws(() => orders[name](), unknown);
  assert.throws(() => orders[name]?.(), unknown);
}
const papers = search({});
assert.equal(await papers, papers);
assert.throws(() => papers.get_paper(), { message: "get_paper: no such tool; the tools are search({query})" });
assert.deepEqual(tools.map(tool => [tool.name, Object.keys(tool).sort()]), [["get_order", ["inputSchema", "name", "outputSchema"]], ["then", ["inputSchema", "name"]]]);
"#,
    );
    app.run("node", &["calls.mjs"]);

    let app = Scratch::new("python-calls");
    app.write_client("python", "orders", ORDERS);
    app.write_client("python", "files", FILES);
    let shop = named(["get-order", "get_order", "getOrder", "list-items"]);
    app.write_client("python", "shop", &shop);
    app.write(
        "calls.py",
        r#"import asyncio
from mcp.types import CallToolResult, ImageContent, TextContent
from files import Files, ToolError as FileError
from orders import TOOLS, Orders, ToolError, text
from shop import Shop

sent = []
results = {
    "ok": CallToolResult(content=[], structured_content={"total": 2}),
    "failed": CallToolResult(content=[TextContent(type="text", text="no such order")], is_error=True),
    "missing": CallToolResult(content=[TextContent(type="text", text="two"), ImageContent(type="image", data="", mime_type="image/png"), TextContent(type="text", text="three")]),
}

class Caller:
    async def call_tool(self, name, arguments=None):
        sent.append((name, arguments))
        return results[arguments.get("orderId", "missing")]

def raises(kind, call):
    try:
        call()
    except kind as error:
        return error
    raise AssertionError

async def raises_async(kind, call):
    try:
        await call()
    except kind as error:
        return error
    raise AssertionError

async def main():
    orders = Orders(Caller())
    assert await orders.get_order(orderId="ok") == {"total": 2}
    assert sent == [("get_order", {"orderId": "ok"})]
    for order in ["failed", "missing"]:
        error = await raises_async(ToolError, lambda: orders.get_order(orderId=order))
        assert error.tool == "get_order" and error.result is results[order]
        assert order == "missing" or "no such order" in str(error)
    assert await orders.then() is results["missing"]
    assert text(await orders.then()) == "two\nthree"
    class Answering:
        def __init__(self, result):
            self.result = result

        async def call_tool(self, name, arguments=None):
            return self.result

    read = CallToolResult(content=[], structured_content={"content": "notes"})
    assert await Files(Answering(read)).read(path="a") is read
    await raises_async(FileError, lambda: Files(Answering(CallToolResult(content=[]))).read(path="a"))
    await raises_async(FileError, lambda: Files(Answering(read)).poll())
    for name in ["get_paper", "getOrder", "orders_get_order"]:
        error = raises(AttributeError, lambda: getattr(orders, name))
        assert str(error) == name + ": no such tool; the tools are get_order(**{count?, orderId}), then(**{})"
    assert [(tool["name"], sorted(tool)) for tool in TOOLS] == [("get_order", ["inputSchema", "name", "outputSchema"]), ("then", ["inputSchema", "name"])]
    shop = Shop(Caller())
    await getattr(shop, "list-items")()
    assert sent[-1] == ("list-items", {})
    for name in ["get_order", "get-order"]:
        error = raises(AttributeError, lambda: getattr(shop, name))
        assert str(error) == name + ': no such tool; the tools are caller.call_tool("get-order", {}), getOrder(**{}), caller.call_tool("get_order", {}), list_items(**{}); a tool with no method is called by its own name on the caller', error

asyncio.run(main())
"#,
    );
    app.run(installed(".venv/bin/python"), &["calls.py"]);

    let app = Scratch::go("go-calls");
    app.write_client(
        "go",
        "ledger",
        r#"[{"name": "charge", "inputSchema": {"type": "object", "properties": {"speed": {"enum": ["slow", "fast"]}, "was": {"enum": ["reserved", "declined"]}}, "required": ["speed"]}, "outputSchema": {"type": "object", "properties": {"status": {"enum": ["reserved", "declined"]}, "was": {"enum": ["reserved", null]}}, "required": ["status"]}}]"#,
    );
    let nullable = r#"{"type": ["string", "null"]}"#;
    let date_time = r#"{"type": "string", "format": "date-time"}"#;
    app.write_client("go", "orders", ORDERS);
    app.write_client("go", "files", FILES);
    app.write_client(
        "go",
        "notes",
        &format!(
            r##"[{{"name": "t", "inputSchema": {{"type": "object", "properties": {{"note": {nullable}, "kept": {nullable}}}, "required": ["kept"]}}}},
  {{"name": "u", "inputSchema": {{"type": "object", "$defs": {{"Tree": {{"type": "array", "items": {{"$ref": "#/$defs/Tree"}}}}}},
    "properties": {{"again": {{"anyOf": [{{"$ref": "#/$defs/Tree"}}, {{"type": "null"}}]}}, "at": {date_time}, "cells": {{"type": "array", "items": {{"type": ["array", "null"]}}}}, "counts": {{"type": "object"}}, "kept": {{"type": ["array", "null"]}}, "more": {{"type": "array"}}, "since": {date_time}, "tree": {{"$ref": "#/$defs/Tree"}}}},
    "required": ["at", "cells", "counts", "kept", "tree"]}}}},
  {{"name": "v", "inputSchema": {{"type": "object"}}, "outputSchema": {{"type": "object", "properties": {{"at": {date_time}, "sizes": {{"type": "array", "items": {{"type": "integer"}}}}, "rate": {{}}, "text": {{"type": "string"}}}}, "required": ["at", "sizes", "rate", "text"]}}}}]"##
        ),
    );
    app.write(
        "calls.go",
        r#"package main

import (
	"context"
	"encoding/json"
	"errors"
	"slices"
	"strings"
	"time"

	"app/files"
	"app/ledger"
	"app/notes"
	"app/orders"
	"github.com/modelcontextprotocol/go-sdk/mcp"
)

type answering struct{ result *mcp.CallToolResult }

func (a answering) CallTool(context.Context, *mcp.CallToolParams) (*mcp.CallToolResult, error) {
	return a.result, nil
}

var results = map[string]*mcp.CallToolResult{
	"ok":      {StructuredContent: json.RawMessage(`{"total":2.5}`)},
	"failed":  {IsError: true, Content: []mcp.Content{&mcp.TextContent{Text: "no such order"}}},
	"missing": {Content: []mcp.Content{&mcp.TextContent{Text: "two"}, &mcp.ImageContent{MIMEType: "image/png"}, &mcp.TextContent{Text: "three"}}},
}

type caller struct{ sent string }

func (c *caller) CallTool(_ context.Context, params *mcp.CallToolParams) (*mcp.CallToolResult, error) {
	arguments, err := json.Marshal(params.Arguments)
	c.sent = params.Name + " " + string(arguments)
	input, _ := params.Arguments.(orders.GetOrderInput)
	return results[input.OrderID], err
}

func check(held bool, rule string) {
	if !held {
		panic(rule)
	}
}

func main() {
	ctx, caller := context.Background(), &caller{}
	client := orders.Client{Caller: caller}
	var count int64 = 9007199254740993
	order, err := client.GetOrder(ctx, orders.GetOrderInput{OrderID: "ok", Count: &count})
	check(err == nil && order.Total == 2.5, "the structured content is the output")
	check(caller.sent == `get_order {"count":9007199254740993,"orderId":"ok"}`, caller.sent)
	_, err = client.GetOrder(ctx, orders.GetOrderInput{OrderID: "failed"})
	var failed *orders.Error
	check(errors.As(err, &failed) && failed.Tool == "get_order" && failed.Result == results["failed"], "an error result fails")
	check(strings.Contains(err.Error(), "no such order"), err.Error())
	_, err = client.GetOrder(ctx, orders.GetOrderInput{OrderID: "missing"})
	check(err != nil, "missing structured content fails")
	results[""] = results["missing"]
	result, err := client.Then(ctx, nil)
	check(err == nil && result == results["missing"], "a tool without an output schema answers its result")
	check(caller.sent == "then {}", caller.sent)
	check(orders.Text(result) == "two\nthree", "Text joins the text blocks")
	check(len(orders.Tools) == 2 && orders.Tools[0].OutputSchema != nil && orders.Tools[1].OutputSchema == nil, "the tools are listed")
	read := &mcp.CallToolResult{StructuredContent: json.RawMessage(`{"content":"notes"}`)}
	file, err := files.Client{Caller: answering{read}}.Read(ctx, files.ReadInput{Path: "a"})
	check(err == nil && file == read, "a tool whose output is one string answers its whole result")
	mistyped := &mcp.CallToolResult{StructuredContent: json.RawMessage(`{"content":42}`)}
	_, err = files.Client{Caller: answering{mistyped}}.Read(ctx, files.ReadInput{Path: "a"})
	check(err != nil, "structured content that is not the declared output fails")
	asking := &mcp.CallToolResult{}
	check(json.Unmarshal([]byte(`{"resultType":"input_required","content":[{"type":"text","text":"not yet"}],"inputRequests":{"b":{"method":"elicitation/create","params":{"message":"Which folder?"}},"a":{"method":"elicitation/create","params":{"message":"Sign in.","url":"https://files.example/sign-in"}}}}`), asking) == nil, "the result decodes")
	_, err = files.Client{Caller: answering{asking}}.Read(ctx, files.ReadInput{Path: "a"})
	check(err.Error() == "read: input required: not yet: Sign in. https://files.example/sign-in: Which folder?", err.Error())
	for _, pair := range [][2]string{
		{`{"kept":null}`, `{"kept":null}`},
		{`{"kept":"a","note":null}`, `{"kept":"a"}`},
		{`{"kept":"a","note":"b"}`, `{"kept":"a","note":"b"}`},
	} {
		var input notes.TInput
		check(json.Unmarshal([]byte(pair[0]), &input) == nil, pair[0])
		again, err := json.Marshal(input)
		check(err == nil && string(again) == pair[1], string(again))
	}
	at := time.Date(2026, 1, 2, 3, 4, 5, 0, time.UTC)
	nils := notes.UInput{At: at, Cells: []*[]json.RawMessage{nil}, More: new([]json.RawMessage), Tree: notes.InputTree{nil}}
	_, err = notes.Client{Caller: caller}.U(ctx, nils)
	check(err == nil && caller.sent == `u {"at":"2026-01-02T03:04:05Z","cells":[null],"counts":{},"kept":null,"more":[],"tree":[[]]}`, caller.sent)
	check(nils.Tree[0] == nil, "a call leaves its input as it was")
	cycle := notes.InputTree{nil}
	cycle[0] = cycle
	nils.Again = &cycle
	_, err = notes.Client{Caller: caller}.U(ctx, nils)
	check(err != nil, "an input that points back at itself fails")
	whole := &mcp.CallToolResult{StructuredContent: json.RawMessage(`{"at":"2026-01-02T03:04:05.5Z","sizes":[3.0,1e+16,9007199254740993.0],"rate":1.234567890123456789e-3,"text":"\"3.0"}`)}
	sized, err := notes.Client{Caller: answering{whole}}.V(ctx, nil)
	check(err == nil && sized.At.Equal(at.Add(500*time.Millisecond)) && slices.Equal(sized.Sizes, []int64{3, 1e16, 9007199254740993}) && sized.Text == `"3.0`, "3.0 is an integer")
	check(string(sized.Rate) == "1.234567890123456789e-3", "a decimal keeps its digits")
	declined := &mcp.CallToolResult{StructuredContent: json.RawMessage(`{"status":"declined","was":null}`)}
	charge, err := ledger.Client{Caller: answering{declined}}.Charge(ctx, ledger.ChargeInput{Speed: ledger.ChargeInputSpeed_fast})
	check(err == nil && charge.Status == ledger.ChargeOutputStatus_declined && charge.Was == nil, "a listed string is the value of its name")
	check(charge.Status.String() == "declined", charge.Status.String())
	_, err = ledger.Client{Caller: caller}.Charge(ctx, ledger.ChargeInput{Speed: ledger.ChargeInputSpeed_fast})
	check(caller.sent == `charge {"speed":"fast"}`, caller.sent)
	refused := &mcp.CallToolResult{StructuredContent: json.RawMessage(`{"status":"refused"}`)}
	charge, err = ledger.Client{Caller: answering{refused}}.Charge(ctx, ledger.ChargeInput{Speed: ledger.ChargeInputSpeed_fast})
	check(err == nil && charge.Status.String() == "refused", "a string that the schema does not list is kept")
	check(charge.Status != ledger.ChargeOutputStatus_declined && charge.Status != ledger.ChargeOutputStatus_reserved, "it is none of the listed strings")
	_, err = ledger.Client{Caller: caller}.Charge(ctx, ledger.ChargeInput{Speed: ledger.ChargeInputSpeed_fast, Was: &charge.Status})
	check(caller.sent == `charge {"speed":"fast","was":"refused"}`, caller.sent)
}
"#,
    );
    assert_eq!(app.run("gofmt", &["-l", "notes"]), "");
    app.run("go", &["vet", "./..."]);
    app.run("go", &["run", "calls.go"]);
    let stale = r#"package stale

import "app/ledger"

func refused(charge ledger.ChargeOutput) bool {
	switch charge.Status {
	case "refused":
		return true
	case ledger.ChargeOutputStatus_refused:
		return true
	case ledger.ChargeInputSpeed_fast:
		return true
	}
	return charge.Status == "refused"
}
"#;
    app.write("stale/stale.go", stale);
    let errors = app.run("sh", &["-c", "! go build ./stale"]);
    for line in [7, 9, 11, 14] {
        assert!(errors.contains(&format!("stale.go:{line}:")), "{errors}");
    }

    let app = Scratch::go("go-unions");
    app.write_client(
        "go",
        "work",
        r##"[{
  "name": "next",
  "inputSchema": {"type": "object", "required": ["filter"], "properties": {
    "filter": {"oneOf": [
      {"type": "object", "required": ["kind", "tags"], "properties": {"kind": {"const": "marshal_json"}, "tags": {"type": "array", "items": {"type": "string"}}}},
      {"type": "object", "required": ["kind", "id"], "properties": {"kind": {"const": "unmarshal_json"}, "id": {"type": "string"}}}
    ]},
    "expr": {"$ref": "#/$defs/Expr"}
  }, "$defs": {
    "Expr": {"oneOf": [
      {"type": "object", "required": ["kind", "n"], "properties": {"kind": {"const": "lit"}, "n": {"type": "integer"}}},
      {"type": "object", "required": ["kind", "inner"], "properties": {"kind": {"const": "neg"}, "inner": {"$ref": "#/$defs/Expr"}}},
      {"type": "object", "required": ["kind", "left", "right"], "properties": {"kind": {"const": "add"}, "left": {"$ref": "#/$defs/Expr"}, "right": {"$ref": "#/$defs/Expr"}}},
      {"type": "object", "required": ["kind", "items"], "properties": {"kind": {"const": "list"}, "items": {"type": "array", "items": {"$ref": "#/$defs/Expr"}}}}
    ]}
  }},
  "outputSchema": {
    "type": "object",
    "required": ["item", "expr", "status"],
    "properties": {
      "item": {"anyOf": [{"oneOf": [{"$ref": "#/$defs/Cluster"}, {"$ref": "#/$defs/Delete"}]}, {"$ref": "#/$defs/Nil"}, {"$ref": "#/$defs/Never"}]},
      "expr": {"$ref": "#/$defs/Expr"},
      "status": {"oneOf": [{"$ref": "#/$defs/Ready"}, {"$ref": "#/$defs/Failed"}]}
    },
    "$defs": {
      "Nil": {"type": "null"},
      "Never": false,
      "Cluster": {"type": "object", "required": ["kind", "project_id"], "properties": {"kind": {"const": "CLUSTER"}, "project_id": {"type": "string"}}},
      "Delete": {"type": "object", "required": ["kind", "id"], "properties": {"kind": {"enum": ["ORG", "PROJECT"]}, "id": {"type": "string"}}},
      "Ready": {"type": "object", "required": ["kind", "Kind"], "properties": {"kind": {"const": "ready"}, "Kind": {"type": "integer"}}},
      "Failed": {"type": "object", "required": ["kind", "reason"], "properties": {"kind": {"const": "failed"}, "reason": {"type": "string"}}},
      "Expr": {"oneOf": [
        {"type": "object", "required": ["kind", "n"], "properties": {"kind": {"const": "lit"}, "n": {"type": "integer"}}},
        {"type": "object", "required": ["kind", "inner"], "properties": {"kind": {"const": "neg"}, "inner": {"$ref": "#/$defs/Expr"}}}
      ]}
    }
  }
}]"##,
    );
    app.write(
        "main.go",
        r#"package main

import (
	"context"
	"encoding/json"
	"os"
	"os/exec"

	"app/work"
	"github.com/modelcontextprotocol/go-sdk/mcp"
)

type stub struct{ sent, answer string }

func (s *stub) CallTool(_ context.Context, p *mcp.CallToolParams) (*mcp.CallToolResult, error) {
	raw, err := json.Marshal(p.Arguments)
	s.sent = string(raw)
	return &mcp.CallToolResult{StructuredContent: json.RawMessage(s.answer)}, err
}

func check(ok bool, msg string) {
	if !ok {
		panic(msg)
	}
}

func main() {
	if len(os.Args) > 1 && os.Args[1] == "cycle" {
		neg := &work.InputExprNeg{Kind: work.InputExprNegKind_neg}
		neg.Inner = work.InputExpr{Neg: neg}
		cyclic := work.InputExpr{Neg: neg}
		c := work.Client{Caller: &stub{answer: `{}`}}
		_, err := c.Next(context.Background(), work.NextInput{
			Filter: work.NextInputFilter{UnmarshalJSON2: &work.NextInputFilterUnmarshalJSON2{Kind: work.NextInputFilterUnmarshalJSON2Kind_unmarshal_json, ID: "c"}},
			Expr:   &cyclic,
		})
		check(err != nil, "cyclic pointer call must fail")
		items := make([]work.InputExpr, 1)
		list := &work.InputExprList{Kind: work.InputExprListKind_list, Items: items}
		items[0] = work.InputExpr{List: list}
		_, err = json.Marshal(work.InputExpr{List: list})
		check(err != nil, "cyclic slice marshal must fail")
		return
	}

	ctx := context.Background()
	s := &stub{answer: `{"item":{"kind":"CLUSTER","KIND":"OTHER","project_id":"p1"},"expr":{"kind":"neg","inner":{"kind":"lit","n":7}},"status":{"kind":"ready","Kind":2}}`}
	c := work.Client{Caller: s}
	shared := work.InputExpr{Lit: &work.InputExprLit{Kind: work.InputExprLitKind_lit, N: 5}}
	dag := &work.InputExpr{Add: &work.InputExprAdd{Kind: work.InputExprAddKind_add, Left: shared, Right: shared}}
	out, err := c.Next(ctx, work.NextInput{
		Filter: work.NextInputFilter{MarshalJSON2: &work.NextInputFilterMarshalJSON2{Kind: work.NextInputFilterMarshalJSON2Kind_marshal_json}},
		Expr:   dag,
	})
	check(err == nil, "cluster call failed")
	check(s.sent == `{"expr":{"kind":"add","left":{"kind":"lit","n":5},"right":{"kind":"lit","n":5}},"filter":{"kind":"marshal_json","tags":[]}}`, s.sent)
	check(out.Item != nil && out.Item.Cluster != nil && out.Item.Cluster.Kind == work.OutputClusterKind_CLUSTER && out.Item.Cluster.ProjectID == "p1", "cluster + exact tag preserved")
	reencoded, err := json.Marshal(out.Item)
	check(err == nil && string(reencoded) == `{"kind":"CLUSTER","project_id":"p1"}`, string(reencoded))
	check(out.Expr.Neg != nil && out.Expr.Neg.Inner.Lit != nil && out.Expr.Neg.Inner.Lit.N == 7, "recursive expr")
	check(out.Status.Ready != nil && out.Status.Ready.Kind == 2 && out.Status.Ready.Kind2 == work.OutputReadyKind2_ready, "case-folded sibling key")

	s.answer = `{"item":null,"expr":{"kind":"lit","n":2},"status":{"kind":"failed","reason":"boom"}}`
	out, err = c.Next(ctx, work.NextInput{Filter: work.NextInputFilter{UnmarshalJSON2: &work.NextInputFilterUnmarshalJSON2{Kind: work.NextInputFilterUnmarshalJSON2Kind_unmarshal_json, ID: "y"}}})
	check(err == nil && out.Item == nil && out.Status.Failed != nil && out.Status.Failed.Reason == "boom", "null union via ref")

	for _, validTag := range []work.OutputDeleteKind{work.OutputDeleteKind_ORG, work.OutputDeleteKind_PROJECT} {
		raw, err := json.Marshal(work.NextOutputItem{Delete: &work.OutputDelete{Kind: validTag, ID: "d1"}})
		var decoded work.NextOutputItem
		check(err == nil && json.Unmarshal(raw, &decoded) == nil && decoded.Delete != nil && decoded.Delete.Kind == validTag, validTag.String())
	}
	var wrongCluster work.OutputCluster
	check(json.Unmarshal([]byte(`{"kind":"WRONG","project_id":"p1"}`), &wrongCluster) == nil, "wrong tag")
	for _, invalid := range []work.NextOutputItem{
		{},
		{Cluster: &work.OutputCluster{ProjectID: "p1"}},
		{Cluster: &wrongCluster},
		{Cluster: &work.OutputCluster{Kind: work.OutputClusterKind_CLUSTER, ProjectID: "p1"}, Delete: &work.OutputDelete{Kind: work.OutputDeleteKind_ORG, ID: "d1"}},
	} {
		_, err := json.Marshal(invalid)
		check(err != nil, "invalid union must fail marshal")
	}
	for _, bad := range []string{`{"kind":"UNKNOWN"}`, `{}`, `{"Kind":"CLUSTER","project_id":"p1"}`} {
		var dst work.NextOutputItem
		check(json.Unmarshal([]byte(bad), &dst) != nil, bad)
	}
	subOut, subErr := exec.Command(os.Args[0], "cycle").CombinedOutput()
	check(subErr == nil, "cycle subprocess failed: "+string(subOut))
}
"#,
    );
    assert_eq!(app.run("gofmt", &["-l", "work"]), "");
    app.run("go", &["vet", "./..."]);
    app.run("go", &["run", "main.go"]);
}

#[test]
#[ignore = "needs tooling/ installed"]
fn a_file_argument_takes_the_file_type_of_the_module_a_request_names() {
    let marked = |kind: &str| {
        format!(
            r#"{{"type": {kind}, "x-mcp-file": {{}}, "properties": {{"id": {{"type": "string"}}}}, "required": ["id"]}}"#
        )
    };
    let (file, nullable) = (marked(r#""object""#), marked(r#"["null", "object"]"#));
    let reports = |module: &str| {
        format!(
            r##"[{{"name": "file_report", "inputSchema": {{"type": "object", "properties": {{
  "report": {file},
  "photos": {{"type": "array", "items": {{"$ref": "#/$defs/Photo", "x-mcp-file": {{}}}}}},
  "cover": {{"anyOf": [{file}, {{"type": "null"}}]}},
  "logo": {nullable},
  "source": {{"oneOf": [{{"$ref": "#/$defs/Attachment"}}, {{"type": "string"}}]}},
  "entry": {{"oneOf": [{{"$ref": "#/$defs/Upload"}}, {{"type": "object", "properties": {{"url": {{"type": "string"}}}}, "required": ["url"]}}]}},
  "pages": {{"anyOf": [{{"type": "array", "items": {file}}}, {{"type": "integer"}}]}},
  "named": {{"anyOf": [{{"type": "object", "additionalProperties": {file}}}, {{"type": "integer"}}]}},
  "titled": {{"type": "array", "prefixItems": [{file}, {{"type": "string"}}], "minItems": 2, "items": false}},
  "open": {{"type": "object", "properties": {{"file": {file}}}, "additionalProperties": true}}
}}, "required": ["report", "logo"], "$defs": {{"Upload": {{"type": "object", "properties": {{"file": {file}}}, "required": ["file"]}}, "Attachment": {{"anyOf": [{file}, {{"type": "null"}}]}}, "Photo": {{"type": "object", "properties": {{"id": {{"type": "string"}}}}, "required": ["id"]}}}}}}}}, {{"name": "scan", "inputSchema": {{"type": "object", "anyOf": [{file}, {{"type": "object", "additionalProperties": false}}]}}}}], "fileModule": "{module}""##
        )
    };

    let app = Scratch::typescript("typescript-files");
    app.write_client("typescript", "reports", &reports("../uploads.mjs"));
    app.write("tsconfig.json", TSCONFIG);
    app.write(
        "uploads.d.mts",
        "export interface File { readonly name?: string; readonly size: number; stream(): ReadableStream }\n",
    );
    app.write(
        "uses.ts",
        r#"import type { Inputs } from "./reports/index.mjs";
type Input = Inputs["file_report"];
const file = new Blob(["q3"]);
export const files: Input[] = [{ report: file, photos: [file], cover: file, logo: file, source: file }, { report: file, cover: null, logo: null, source: "q3" }];
const record = { id: "1" };
// @ts-expect-error
export const report: Input = { report: record, logo: null };
// @ts-expect-error
export const photos: Input = { report: file, logo: null, photos: [record] };
// @ts-expect-error
export const cover: Input = { report: file, logo: null, cover: record };
// @ts-expect-error
export const logo: Input = { report: file, logo: record };
// @ts-expect-error
export const source: Input = { report: file, logo: null, source: record };
"#,
    );
    let tsc = installed("node_modules/typescript/bin/tsc");
    app.run("node", &[tsc.to_str().unwrap(), "-p", "."]);

    let app = Scratch::new("python-files");
    app.write_client("python", "reports", &reports("uploads"));
    app.write("uploads.py", "class File: ...\n");
    app.write(
        "uses.py",
        r#"from reports import Reports
from uploads import File

async def use(reports: Reports, file: File) -> None:
    await reports.file_report(report=file, photos=[file], cover=file, logo=file, source=file)
    await reports.file_report(report=file, cover=None, logo=None, source="q3")
    await reports.file_report(report={"id": "1"}, logo=None)  # type: ignore[arg-type]
    await reports.file_report(report=file, logo=None, photos=[{"id": "1"}])  # type: ignore[list-item]
    await reports.file_report(report=file, logo=None, cover={"id": "1"})  # type: ignore[arg-type]
    await reports.file_report(report=file, logo={"id": "1"})  # type: ignore[arg-type]
    await reports.file_report(report=file, logo=None, source={"id": "1"})  # type: ignore[arg-type]
"#,
    );
    let python = installed(".venv/bin/python");
    let mypy = ["-m", "mypy", "--strict", "--cache-dir", "/dev/null"];
    app.run(&python, &[&mypy[..], &["."]].concat());
    app.run(&python, &["-c", "import reports"]);

    let app = Scratch::go("go-files");
    app.write_client("go", "reports", &reports("app/uploads"));
    app.write(
        "uploads/uploads.go",
        r#"package uploads

type File struct {
	Name string
	text string
}

func New(name, text string) File { return File{name, text} }

func (f File) MarshalText() ([]byte, error) { return []byte(f.Name + ":" + f.text), nil }
"#,
    );
    app.write(
        "main.go",
        r#"package main

import (
	"context"
	"encoding/json"
	"fmt"

	"app/reports"
	"app/uploads"
	"github.com/modelcontextprotocol/go-sdk/mcp"
)

type caller struct{}

func (caller) CallTool(_ context.Context, params *mcp.CallToolParams) (*mcp.CallToolResult, error) {
	arguments, err := json.Marshal(params.Arguments)
	fmt.Print(string(arguments))
	return &mcp.CallToolResult{}, err
}

func main() {
	file, client := uploads.New("q3", "text"), reports.Client{Caller: caller{}}
	for _, input := range []reports.FileReportInput{{Report: file, Photos: &[]uploads.File{file}, Cover: &file, Logo: &file, Source: file}, {Report: file, Source: "q3", Entry: reports.InputUpload{File: file}, Pages: []any{file}, Named: map[string]any{"a": file}, Titled: []any{file, "q3"}, Open: &map[string]any{"file": file}}} {
		if _, err := client.FileReport(context.Background(), input); err != nil {
			panic(err)
		}
	}
	if _, err := client.Scan(context.Background(), nil); err != nil {
		panic(err)
	}
}
"#,
    );
    assert_eq!(
        app.run("go", &["run", "main.go"]),
        r#"{"cover":"q3:text","logo":"q3:text","photos":["q3:text"],"report":"q3:text","source":"q3:text"}{"entry":{"file":"q3:text"},"logo":null,"named":{"a":"q3:text"},"open":{"file":"q3:text"},"pages":["q3:text"],"report":"q3:text","source":"q3","titled":["q3:text","q3"]}{}"#
    );
    assert_eq!(app.run("gofmt", &["-l", "reports"]), "");
}

// The tool that each method calls, and that each of `names` calls if the running client resolves it.
// A tool without a method is listed under an empty name.
fn calls(target: &str, tools: &str, names: &[&str]) -> BTreeSet<(String, String)> {
    let python = installed(".venv/bin/python").to_str().unwrap().to_string();
    let (file, program, command): (_, _, &[&str]) = match target {
        "typescript" => (
            "main.mjs",
            r#"import { client } from "./tools/index.mjs";

const called = [];
const methods = client({ callTool: async ({ name }) => (called.push(name), { content: [] }) });
const calls = [];
for (const name of [...Object.keys(methods), ...process.argv.slice(2)]) {
  let call;
  try { call = methods[name]; } catch { continue; }
  await call();
  calls.push(name, called.at(-1));
}
console.log(JSON.stringify(calls));
"#,
            &["node", "main.mjs"],
        ),
        "python" => (
            "main.py",
            r#"import inspect, json, sys, tools

called = []

class Recorder:
    async def call_tool(self, name, arguments=None):
        called.append(name)
        raise LookupError

client = tools.Tools(Recorder())
methods = [name for name, method in vars(tools.Tools).items() if inspect.iscoroutinefunction(method)]
methods += [name for name in sys.argv[1:] if hasattr(client, name)]
for name in methods:
    try:
        getattr(client, name)().send(None)
    except LookupError:
        pass
listed = [tool["name"] for tool in tools.TOOLS]
assert set(called) <= set(listed)
calls = list(zip(methods, called, strict=True)) + [("", name) for name in listed if name not in called]
print(json.dumps([text for pair in calls for text in pair]))
"#,
            &[&python, "main.py"],
        ),
        _ => (
            "main.go",
            r#"package main

import (
	"context"
	"encoding/json"
	"os"
	"reflect"
	"slices"

	"app/tools"
	"github.com/modelcontextprotocol/go-sdk/mcp"
)

type recorder struct{ called []string }

func (r *recorder) CallTool(_ context.Context, params *mcp.CallToolParams) (*mcp.CallToolResult, error) {
	r.called = append(r.called, params.Name)
	return nil, context.Canceled
}

func main() {
	r := &recorder{}
	client, calls := reflect.ValueOf(tools.Client{Caller: r}), []string{}
	for i := range client.NumMethod() {
		method := client.Method(i)
		method.Call([]reflect.Value{reflect.ValueOf(context.Background()), reflect.Zero(method.Type().In(1))})
		calls = append(calls, client.Type().Method(i).Name, r.called[i])
	}
	listed := map[string]bool{}
	for _, tool := range tools.Tools {
		listed[tool.Name] = true
		if !slices.Contains(r.called, tool.Name) {
			calls = append(calls, "", tool.Name)
		}
	}
	for _, name := range r.called {
		if !listed[name] {
			panic(name)
		}
	}
	if err := json.NewEncoder(os.Stdout).Encode(calls); err != nil {
		panic(err)
	}
}
"#,
            &["go", "run", "main.go"],
        ),
    };
    let app = Scratch::go(&format!("calls-{target}-{}", tools.len()));
    app.write_client(target, "tools", tools);
    app.write(file, program);
    let calls = strings(&app.run(command[0], &[&command[1..], names].concat()));
    let pairs = calls
        .chunks(2)
        .map(|pair| (pair[0].clone(), pair[1].clone()));
    pairs.collect()
}

#[test]
#[ignore = "needs tooling/ installed"]
fn every_language_reads_back_each_tool_name() {
    let names = ('\0'..=char::MAX)
        .filter(|rune| !matches!(rune, '\0' | '\r' | '\n'))
        .collect::<Vec<_>>()
        .chunks(256)
        .map(|chunk| chunk.iter().collect())
        .collect::<BTreeSet<String>>();
    let tools = named(names.iter().map(String::as_str));
    for target in TARGETS {
        let called = calls(target, &tools, &[]);
        let called = called.iter().filter(|(method, _)| !method.is_empty());
        let called = called.map(|(_, name)| name.as_str());
        let names: BTreeSet<&str> = names.iter().map(String::as_str).collect();
        assert!(
            called.collect::<BTreeSet<_>>() == names,
            "{target} read back other tool names"
        );
    }
}

#[test]
#[ignore = "needs tooling/ installed"]
fn a_tool_has_a_method_only_under_a_name_nothing_else_takes() {
    let long = format!("get{}_and_delete", "_page".repeat(40));
    let long_go = format!("Get{}AndDelete", "Page".repeat(40));
    let methods = [
        ["9", "x9", ""],
        ["Caller", "", ""],
        ["Outputs", "", ""],
        ["X9", "X9", ""],
        ["_hidden", "hidden", "Hidden"],
        ["a-b", "", ""],
        ["a_b", "", ""],
        ["class", "class_", "Class"],
        ["getUserID", "getUserID", ""],
        ["getUserId", "getUserId", ""],
        ["get_api_url", "get_api_url", "GetAPIURL"],
        ["http2xx_status", "http2xx_status", "Http2xxStatus"],
        ["http_2xx_status", "http_2xx_status", "HTTP2xxStatus"],
        ["list_repo_ids", "list_repo_ids", "ListRepoIDs"],
        ["runtime.run", "runtime_run", "RuntimeRun"],
        ["tasks", "", ""],
        ["tools", "", "Tools"],
        ["ÅInput", "u00c5Input", "U00c5Input"],
        [&long, &long, &long_go],
    ];
    let tools = named(methods.map(|[tool, ..]| tool));
    let tools = tools + r#", "reserved": ["tasks", "Tasks", "tools"]"#;
    for (target, column) in TARGETS.into_iter().zip(0..) {
        let expected = methods.map(|row| (row[column].to_string(), row[0].to_string()));
        assert_eq!(calls(target, &tools, &[]), expected.into(), "{target}");
    }
}

#[test]
#[ignore = "needs tooling/ installed"]
fn a_tool_the_server_adds_changes_no_method_of_another_tool() {
    let listed = ["call_tool", "get-order", "getInvoice", "refund"];
    let adds = ["CallTool", "get_order", "get_invoice"];
    let names = [&listed[..], &adds].concat();
    for target in TARGETS {
        let before = calls(target, &named(listed), &names);
        let before: BTreeMap<_, _> = before.into_iter().collect();
        for added in adds {
            let tools = named(listed.into_iter().chain([added]));
            let after = calls(target, &tools, &names);
            for (method, tool) in after.iter().filter(|(method, _)| !method.is_empty()) {
                let called = before.get(method).unwrap_or(tool);
                assert_eq!(
                    called, tool,
                    "{target}: {method}, once the server adds {added}"
                );
            }
        }
    }
}

#[test]
#[ignore = "needs tooling/ installed"]
fn a_tool_that_must_run_as_a_task_runs_as_one() {
    let app = Scratch::typescript("typescript-tasks");
    app.write_client("typescript", "jobs", JOBS);
    // The caller answers as Client does in @modelcontextprotocol/sdk 1.32.2,
    // whose callToolStream yields the task's statuses, then its result or error.
    // Client in @modelcontextprotocol/client 2.5.0 has no such method.
    app.write(
        "tasks.mjs",
        r#"import assert from "node:assert/strict";
import { client, ToolError } from "./jobs/index.mjs";

const sent = [];
const file = { url: "https://jobs.example/1.csv", rows: 1 };
const capable = { tasks: { requests: { tools: { call: {} } } } };
const connect = (messages, capabilities, stored) => client({
  callTool: async params => (sent.push([params]), { content: [] }),
  getServerCapabilities: () => capabilities,
  experimental: { tasks: { async *callToolStream(params, _, options) { sent.push([params, options]); yield* messages; }, getTaskResult: async () => stored } },
});

const jobs = connect([{ type: "result", result: { content: [], structuredContent: file } }], capable);
await jobs.export({ id: "1" });
assert.deepEqual(await jobs.export_jobs({ format: "csv" }), file);
const calls = [[{ name: "export", arguments: { id: "1" } }], [{ name: "export_jobs", arguments: { format: "csv" } }, { task: {} }]];
assert.deepEqual(sent, calls);

const failing = (task, stored) => connect([{ type: "taskStatus", task }, { type: "error", error: new Error("connection closed") }], capable, stored);
const fails = async (caller, tool, reason) => assert.rejects(caller.export_jobs({ format: "csv" }), error => error instanceof ToolError === tool && reason.test(error.message));
await fails(failing({ status: "failed", statusMessage: "the disk is full" }), true, /the disk is full/);
await fails(failing({ status: "failed" }, { isError: true, content: [{ type: "text", text: "no such format" }] }), true, /no such format/);
await fails(failing({ status: "working", statusMessage: "10 of 50 exported" }), false, /connection closed/);

sent.length = 0;
const taskless = { callTool: async params => sent.push([params]), getServerCapabilities: () => capable };
await fails(client(taskless), true, /callToolStream/);
assert.deepEqual(sent, []);

// To a server that does not declare tasks, a call is a plain one whatever the tool says.
await connect([], {}).export_jobs({ format: "csv" }).catch(() => {});
assert.deepEqual(sent, [[{ name: "export_jobs", arguments: { format: "csv" } }]]);
"#,
    );
    app.run("node", &["tasks.mjs"]);
}
