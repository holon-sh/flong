use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::answers::{files, generate, read};
use crate::json::{Value, quoted};

const ORDERS: &str = include_str!("../testdata/orders.json");
const NESTED_TYPES: &str = include_str!("../testdata/nested-types.json");
const KITCHEN_SINK: &str = include_str!("../testdata/kitchen-sink.json");

const TYPESCRIPT_RUNTIME: &str = "export class ToolCallError extends Error {}\nexport const createApps = (...args) => args, bindApps = createApps, connect = createApps;\nexport const ownClient = name => `own ${name}`;\n";

const TYPESCRIPT_RUNTIME_TYPES: &str = "export type ToolClient<I = unknown, O = unknown, T = unknown, E = unknown> = unknown;\nexport type OwnClient<I = unknown> = unknown;\nexport type Connect<A = unknown> = unknown;\nexport type EndpointBinding = unknown;\nexport type CreateOptions = unknown;\nexport type ToolCall = unknown;\nexport declare class ToolCallError extends Error {}\nexport declare const createApps: unknown, bindApps: unknown, connect: unknown, ownClient: unknown;\n";

const PYTHON_CLIENT: &str = r#"from __future__ import annotations
from types import SimpleNamespace
from typing import Any, Generic, TypeVar
T = TypeVar("T")
class Binding: ...
class CallOptions: ...
class ToolCall: ...
class CompleteResult(Generic[T]): ...
class CreateTaskResult: ...
class DetailedTask: ...
class ToolResult(Generic[T]): ...
def _method(tool: str) -> Any:
    async def call() -> str:
        return tool
    return call
class _App:
    def __init__(self, contract: dict[str, Any]) -> None:
        self.tools = SimpleNamespace(**{tool["name"]: _method(tool["name"]) for tool in contract["tools"]})
created: list[dict[str, Any]] = []
class Apps:
    def __init__(self, identity: dict[str, Any], contracts: dict[str, Any], bindings: Any = None, *, own: str | None = None) -> None:
        created.append({"name": identity["name"], "version": identity["version"], "contracts": list(contracts), "own": own})
        self._apps = {name: _App(contract) for name, contract in contracts.items() if bindings is None or name in bindings}
    def __getitem__(self, name: str) -> _App:
        return self._apps[name]
"#;

const GO_SDK: &str = "package holon\n\nimport \"context\"\n\ntype ToolSchema struct{ Input, Output string }\n\ntype Dependency struct {\n\tName  string\n\tTools map[string]ToolSchema\n}\n\ntype ToolCall struct {\n\tApp, Name string\n\tArguments any\n}\n\nfunc Call[O any](context.Context, *Dependency, string, any) (O, error) {\n\tvar output O\n\treturn output, nil\n}\n";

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

    fn write(&self, name: &str, text: &str) {
        let path = self.0.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn write_all<'a>(
        &self,
        directory: &str,
        files: impl IntoIterator<Item = (&'a String, &'a String)>,
    ) {
        for (name, text) in files {
            self.write(&format!("{directory}/{name}"), text);
        }
    }

    fn typescript_runtimes(&self) {
        for package in ["holon-sh", "holon-ui"] {
            self.write(
                &format!("node_modules/{package}/package.json"),
                &format!(r#"{{"name":"{package}","type":"module","exports":{{"./runtime":"./runtime.js"}}}}"#),
            );
            self.write(
                &format!("node_modules/{package}/runtime.js"),
                TYPESCRIPT_RUNTIME,
            );
            self.write(
                &format!("node_modules/{package}/runtime.d.ts"),
                TYPESCRIPT_RUNTIME_TYPES,
            );
        }
    }

    fn python_runtime(&self) {
        self.write("holon/client.py", PYTHON_CLIENT);
        self.write(
            "holon/ext/files.py",
            "class File:\n    def __init__(self, data: bytes, *, name: str) -> None: ...\n",
        );
        self.write(
            "holon/ext/events.py",
            "from typing import Generic, TypeVar\nD = TypeVar(\"D\")\nclass Subscription(Generic[D]): ...\n",
        );
        self.write("mcp/types.py", "class InputResponses: ...\n");
    }

    fn output(&self, command: &mut Command) -> (bool, String) {
        let output = command.current_dir(&self.0).output().unwrap();
        let text = String::from_utf8_lossy(&output.stdout).into_owned()
            + &String::from_utf8_lossy(&output.stderr);
        (output.status.success(), text)
    }

    fn run(&self, program: impl AsRef<OsStr>, args: &[&str]) -> String {
        let (success, output) = self.output(Command::new(program).args(args));
        assert!(success, "{args:?}:\n{output}");
        output
    }

    fn go(&self, args: &[&str]) -> String {
        let mut command = Command::new("go");
        command.args(args).envs([
            ("GOWORK", "off"),
            ("GOFLAGS", "-mod=readonly"),
            ("GOPROXY", "off"),
        ]);
        let (success, output) = self.output(&mut command);
        assert!(success, "go {args:?}:\n{output}");
        output
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn generated(members: &str) -> BTreeMap<String, String> {
    files(&generate(&format!(
        r#", "requires": {{"orders": {{"name": "orders", "version": "1.0.0"}}}},
            "contracts": {{"orders": {ORDERS}, "with-hyphen": {ORDERS}, "mysql": {NESTED_TYPES}, "empty": {{"tools": []}}, "schemas": {KITCHEN_SINK}}}{members}"#
    )))
}

fn strings(value: &Value) -> BTreeSet<String> {
    let Value::Array(items) = value else {
        panic!("not an array: {value:?}");
    };
    items
        .iter()
        .map(|item| match item {
            Value::String(text) => text.clone(),
            _ => panic!("not a string: {item:?}"),
        })
        .collect()
}

#[test]
#[ignore = "needs tooling/ installed"]
fn generated_typescript_type_checks() {
    let tsc = installed("node_modules/typescript/bin/tsc");
    let app = Scratch::new("typescript");
    app.typescript_runtimes();
    app.write_all(
        "generated/holon-sh",
        &generated(&format!(
            r#", "target": "node", "own": "self", "own_tools": {ORDERS}"#
        )),
    );
    app.write_all(
        "generated/holon-ui",
        &generated(r#", "target": "browser", "own": "orders""#),
    );
    app.write("package.json", r#"{"type":"module"}"#);
    app.write(
        "tsconfig.json",
        r#"{"compilerOptions":{"strict":true,"noEmit":true,"skipLibCheck":false,"allowJs":true,"target":"ES2023","module":"NodeNext","moduleResolution":"NodeNext"}}"#,
    );
    app.write(
        "uses.ts",
        r#"import type { Inputs } from "./generated/holon-sh/index.mjs";
export const minimal: Inputs["orders"]["get_order"] = { orderId: "1" };
// @ts-expect-error
export const missing: Inputs["orders"]["get_order"] = { count: 1 };
type Sink = Inputs["schemas"]["kitchen-sink"];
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
export const nullValue: Sink["nullable"] = null;
// @ts-expect-error
export const stringValue: Sink["nullable"] = "1";
export const blobs: Sink["files"] = [new Blob(["x"])];
// @ts-expect-error
export const fileNames: Sink["files"] = ["a.png"];
"#,
    );
    app.run("node", &[tsc.to_str().unwrap(), "-p", "."]);
}

#[test]
#[ignore = "needs tooling/ installed"]
fn generated_python_type_checks() {
    let python = installed(".venv/bin/python");
    let app = Scratch::new("python");
    app.python_runtime();
    app.write_all(
        "holon/apps",
        &generated(&format!(
            r#", "target": "python", "own": "self", "own_tools": {ORDERS}"#
        )),
    );
    app.write(
        "uses.py",
        r#"from holon.apps import Inputs
from holon.ext.files import File
minimal: Inputs.orders.get_order = {"orderId": "1"}
missing: Inputs.orders.get_order = {"count": 1}  # type: ignore[typeddict-item]
sink: Inputs.schemas.kitchen_sink = {"tuple": ["a", 1], "literals": "a", "noType": {"p": True}}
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
sink["nullable"] = None
sink["nullable"] = "1"  # type: ignore[typeddict-item]
sink["files"] = [File(b"x", name="a.png")]
sink["files"] = ["a.png"]  # type: ignore[list-item]
"#,
    );
    app.run(
        &python,
        &[
            "-m",
            "mypy",
            "--strict",
            "--no-incremental",
            "--cache-dir",
            "/dev/null",
            "--explicit-package-bases",
            "holon/apps",
            "uses.py",
        ],
    );
}

#[test]
#[ignore = "needs tooling/ installed"]
fn generated_go_builds() {
    let app = Scratch::new("go");
    app.write(
        "go.mod",
        "module app\n\ngo 1.27.0\n\nrequire github.com/holon-sh/sdk-go v0.0.0\n\nreplace github.com/holon-sh/sdk-go => ./sdk\n",
    );
    app.write(
        "sdk/go.mod",
        "module github.com/holon-sh/sdk-go\n\ngo 1.27.0\n",
    );
    app.write("sdk/holon.go", GO_SDK);
    app.write_all("holon", &generated(r#", "target": "go""#));
    app.write(
        "holon/uses.go",
        r#"package holon

import "encoding/json"

var _ = OrdersGetOrderInput{OrderId: "1", Count: nil}

func _(sink SchemasKitchenSinkInput) {
	var _ json.RawMessage = sink.Tuple
	var _ *string = sink.ConstString
	var _ json.RawMessage = sink.ScalarEnum
	var _ json.RawMessage = sink.OneOf
	var _ json.RawMessage = sink.All
	var _ *map[string]string = sink.MapOf
	var _ *map[string]json.RawMessage = sink.OpenObj
	for node := sink.Cycle; node != nil; node = node.Next {
	}
	var _ json.RawMessage = sink.Nullable
	_ = (*sink.Files)[0].Id
}
"#,
    );
    app.go(&["build", "./holon"]);
}

#[test]
#[ignore = "needs tooling/ installed"]
fn typescript_modules_pass_their_identity_and_contracts_to_the_runtime() {
    let identity = r#""a'b\"\\\n\r\t\u0000\u001f\u007fé😀  ""#;
    let requires = r#"{"orders": {"name": "example.com/orders", "version": "1.0.0"}}"#;
    let contracts = format!(r#"{{"orders": {ORDERS}}}"#);
    let root = Scratch::new("runtime");
    root.typescript_runtimes();
    for (module, target, own) in [
        ("plain", "browser", ""),
        ("page", "browser", r#", "own": "orders""#),
        ("server", "node", ""),
        (
            "owner",
            "node",
            r#", "own": "shop", "own_tools": {"tools": []}"#,
        ),
    ] {
        let files = files(&generate(&format!(
            r#", "target": "{target}", "identity": {{"name": {}, "version": "1"}}, "requires": {requires}, "contracts": {contracts}, "app": "shop", "endpoint": "/mcp/shop"{own}"#,
            identity
        )));
        root.write(&format!("{module}.mjs"), &files["index.mjs"]);
    }
    root.write(
        "main.mjs",
        r#"import { apps, createApps, ToolCallError } from "./server.mjs";
import { apps as owner } from "./owner.mjs";
import { connect } from "./page.mjs";
import * as plain from "./plain.mjs";
console.log(JSON.stringify({ apps, owner, bound: createApps({ orders: { endpoint: "mcp:" } }, { timeout: 1 }), opened: connect({ timeout: 1 }), plainConnects: "connect" in plain }));
"#,
    );
    let caller = format!(
        r#"{{"name": {}, "version": "1", "requires": {requires}}}"#,
        identity
    );
    let options = r#"{"timeout": 1}"#;
    assert_eq!(
        read(&root.run("node", &["main.mjs"])),
        read(&format!(
            r#"{{
                "apps": [{caller}, {contracts}],
                "owner": {{"0": {caller}, "1": {contracts}, "shop": "own shop"}},
                "bound": [{caller}, {contracts}, {{"orders": {{"endpoint": "mcp:"}}}}, {options}],
                "opened": [{{"identity": {caller}, "contracts": {contracts}, "own": "orders", "endpoint": "/mcp/shop"}}, {options}],
                "plainConnects": false
            }}"#
        ))
    );
}

#[test]
#[ignore = "needs tooling/ installed"]
fn python_modules_pass_their_identity_and_own_app_to_the_runtime() {
    let python = installed(".venv/bin/python");
    let identity = r#""a'b\"\\\n\r\t\u0000\u001f\u007fé😀 ""#;
    let root = Scratch::new("python-runtime");
    root.python_runtime();
    root.write_all(
        "holon/apps",
        &files(&generate(&format!(
            r#", "target": "python", "identity": {{"name": {}, "version": "1"}}, "own": "daily-digest", "own_tools": {{"tools": [{{"name": "status", "inputSchema": {{"type": "object"}}}}]}}"#,
            identity
        ))),
    );
    let printed = root.run(
        &python,
        &[
            "-c",
            "import json, holon.apps, holon.client; print(json.dumps(holon.client.created))",
        ],
    );
    assert_eq!(
        read(&printed),
        read(&format!(
            r#"[{{"name": {}, "version": "1", "contracts": [], "own": "daily-digest"}}]"#,
            identity
        ))
    );
}

#[test]
#[ignore = "needs tooling/ installed"]
fn python_methods_call_tools_named_otherwise() {
    let python = installed(".venv/bin/python");
    let root = Scratch::new("python-methods");
    root.python_runtime();
    root.write_all("holon/apps", &generated(r#", "target": "python""#));
    root.write(
        "typed.py",
        r#"from holon.apps import Inputs, Outputs, apps
async def use(request: Inputs.schemas.runtime_run) -> Outputs.schemas.runtime_run:
    await apps.schemas.tools.runtime_run(code=1)
    return await apps.schemas.tools.runtime_run(**request)
"#,
    );
    let (_, output) =
        root.output(Command::new(&python).args(["-m", "mypy", "--strict", "typed.py"]));
    assert!(
        output.contains(r#"typed.py:3: error: Argument "code" to "__call__""#)
            && output.contains("Found 1 error"),
        "mypy reported something other than the wrong argument:\n{output}"
    );
    assert_eq!(
        root.run(
            &python,
            &[
                "-c",
                r#"import asyncio; from holon.apps import apps, create_apps; create_apps({"orders": {}}); print(asyncio.run(apps["schemas"].tools.runtime_run()))"#,
            ],
        ),
        "runtime.run\n"
    );
}

#[test]
#[ignore = "needs tooling/ installed"]
fn every_language_reads_back_each_binding_name() {
    let python = installed(".venv/bin/python");
    let characters = ('\0'..=char::MAX).collect::<Vec<_>>();
    let aliases = characters
        .chunks(1 << 14)
        .map(|chunk| chunk.iter().collect::<String>())
        .collect::<BTreeSet<_>>();
    let contracts = aliases
        .iter()
        .map(|alias| format!(r#"{}: {{"tools": []}}"#, quoted(alias)))
        .collect::<Vec<_>>()
        .join(",");
    let root = Scratch::new("names");
    root.typescript_runtimes();
    root.python_runtime();
    for (target, directory) in [("node", "node"), ("python", "holon/apps"), ("go", "go")] {
        root.write_all(
            directory,
            &files(&generate(&format!(
                r#", "target": "{target}", "contracts": {{{contracts}}}"#
            ))),
        );
    }
    root.write(
        "node/main.mjs",
        "import { apps } from \"./index.mjs\";\nconsole.log(JSON.stringify(Object.keys(apps[1])));\n",
    );
    root.write(
        "literals.go",
        "package main\n\nimport (\n\t\"encoding/json\"\n\t\"go/ast\"\n\t\"go/parser\"\n\t\"go/token\"\n\t\"os\"\n\t\"strconv\"\n)\n\nfunc main() {\n\tfile, err := parser.ParseFile(token.NewFileSet(), \"go/clients.go\", nil, 0)\n\tif err != nil {\n\t\tpanic(err)\n\t}\n\tliterals := []string{}\n\tast.Inspect(file, func(node ast.Node) bool {\n\t\tif literal, ok := node.(*ast.BasicLit); ok && literal.Kind == token.STRING {\n\t\t\tvalue, err := strconv.Unquote(literal.Value)\n\t\t\tif err != nil {\n\t\t\t\tpanic(err)\n\t\t\t}\n\t\t\tliterals = append(literals, value)\n\t\t}\n\t\treturn true\n\t})\n\tif err := json.NewEncoder(os.Stdout).Encode(literals); err != nil {\n\t\tpanic(err)\n\t}\n}\n",
    );
    let node = strings(&read(&root.run("node", &["node/main.mjs"])));
    let python = strings(&read(&root.run(
        &python,
        &[
            "-c",
            "import json, holon.apps, holon.client; print(json.dumps(holon.client.created[0]['contracts']))",
        ],
    )));
    let go = strings(&read(&root.go(&["run", "literals.go"])));
    assert!(node == aliases, "node read back other binding names");
    assert!(python == aliases, "python read back other binding names");
    assert!(go.is_superset(&aliases), "go read back other binding names");
}
