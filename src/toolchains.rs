use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::answers::files;
use crate::json::{Reader, Value, quoted};

const ORDERS: &str = include_str!("../testdata/orders.json");
const NESTED_TYPES: &str = include_str!("../testdata/nested-types.json");
const KITCHEN_SINK: &str = include_str!("../testdata/kitchen-sink.json");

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
        let root = std::env::temp_dir().join(format!("typ-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        Scratch(root)
    }

    fn write(&self, name: &str, text: &str) {
        let path = self.0.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn output(&self, program: impl AsRef<std::ffi::OsStr>, args: &[&str]) -> (bool, String) {
        let output = Command::new(program)
            .args(args)
            .current_dir(&self.0)
            .envs([
                ("GOWORK", "off"),
                ("GOFLAGS", "-mod=readonly"),
                ("GOPROXY", "off"),
            ])
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&output.stdout).into_owned()
            + &String::from_utf8_lossy(&output.stderr);
        (output.status.success(), text)
    }

    fn run(&self, program: impl AsRef<std::ffi::OsStr>, args: &[&str]) -> String {
        let (success, output) = self.output(program, args);
        assert!(success, "{args:?}:\n{output}");
        output
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn read(text: &str) -> Value {
    let mut reader = Reader::new(text.as_bytes());
    let value = reader
        .value()
        .unwrap_or_else(|_| panic!("not JSON: {text}"));
    reader.end().unwrap();
    value
}

fn generated(target: &str, own: &str, own_tools: &str) -> BTreeMap<String, String> {
    files(&format!(
        r#"{{"generate": {{"target": "{target}", "identity": {{"name": "checkout", "version": "1.0.0"}}, "app": "checkout",
            "requires": {{"orders": {{"name": "orders", "version": "1.0.0"}}}}, "own": "{own}"{own_tools},
            "contracts": {{"orders": {ORDERS}, "with-hyphen": {ORDERS}, "mysql": {NESTED_TYPES}, "empty": {{"tools": []}}, "schemas": {KITCHEN_SINK}}}}}}}"#
    ))
}

#[test]
#[ignore = "needs tooling/ installed"]
fn generated_typescript_type_checks() {
    let modules = installed("node_modules");
    let app = Scratch::new("typescript");
    let node = generated("node", "self", &format!(r#", "own_tools": {ORDERS}"#));
    let browser = generated("browser", "orders", "");
    app.write("package.json", r#"{"type":"module"}"#);
    app.write(
        "tsconfig.json",
        r#"{"compilerOptions":{"strict":true,"noEmit":true,"skipLibCheck":false,"allowJs":true,"target":"ES2023","module":"NodeNext","moduleResolution":"NodeNext"}}"#,
    );
    for (package, files) in [("holon-sh", &node), ("holon-ui", &browser)] {
        for name in ["index.mjs", "index.d.mts"] {
            app.write(&format!("generated/{package}/{name}"), &files[name]);
        }
    }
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
    std::os::unix::fs::symlink(&modules, app.0.join("node_modules")).unwrap();
    let tsc = modules.join("typescript/bin/tsc");
    app.run("node", &[tsc.to_str().unwrap(), "-p", "."]);
}

#[test]
#[ignore = "needs tooling/ installed"]
fn generated_python_type_checks() {
    let python = installed(".venv/bin/python");
    let app = Scratch::new("python");
    let files = generated("python", "self", &format!(r#", "own_tools": {ORDERS}"#));
    app.write("holon/apps/__init__.py", &files["__init__.py"]);
    app.write("holon/apps/_own.py", &files["_own.py"]);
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
    let module = installed("go.mod");
    let app = Scratch::new("go");
    let files = generated("go", "", "");
    app.write("go.mod", &std::fs::read_to_string(&module).unwrap());
    app.write(
        "go.sum",
        &std::fs::read_to_string(installed("go.sum")).unwrap(),
    );
    app.write("holon/types.go", &files["types.go"]);
    app.write("holon/clients.go", &files["clients.go"]);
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
    let (cached, output) = app.output("go", &["mod", "download", "github.com/holon-sh/sdk-go"]);
    assert!(
        cached,
        "github.com/holon-sh/sdk-go is not in the module cache:\n{output}"
    );
    app.run("go", &["build", "./holon"]);
}

#[test]
#[ignore = "needs tooling/ installed"]
fn typescript_modules_pass_their_identity_and_contracts_to_the_runtime() {
    let identity = "a'b\"\\\n\r\t\0\u{1f}\u{7f}é😀  ";
    let requires = r#"{"orders": {"name": "example.com/orders", "version": "1.0.0"}}"#;
    let contracts = format!(r#"{{"orders": {ORDERS}}}"#);
    let root = Scratch::new("runtime");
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
        let files = files(&format!(
            r#"{{"generate": {{"target": "{target}", "identity": {{"name": {}, "version": "1"}}, "requires": {requires}, "contracts": {contracts}, "app": "shop", "endpoint": "/mcp/shop"{own}}}}}"#,
            quoted(identity)
        ));
        root.write(&format!("{module}.mjs"), &files["index.mjs"]);
    }
    for package in ["holon-sh", "holon-ui"] {
        root.write(
            &format!("node_modules/{package}/package.json"),
            &format!(
                r#"{{"name":"{package}","type":"module","exports":{{"./runtime":"./runtime.js"}}}}"#
            ),
        );
        root.write(
            &format!("node_modules/{package}/runtime.js"),
            "export class ToolCallError extends Error {}\nexport const createApps = (...args) => args, bindApps = createApps, connect = createApps;\nexport const ownClient = name => `own ${name}`;\n",
        );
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
        quoted(identity)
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
    let identity = "a'b\"\\\n\r\t\0\u{1f}\u{7f}é😀 ";
    let files = files(&format!(
        r#"{{"generate": {{"target": "python", "identity": {{"name": {}, "version": "1"}}, "app": "caller", "own": "daily-digest", "own_tools": {{"tools": [{{"name": "status", "inputSchema": {{"type": "object"}}}}]}}}}}}"#,
        quoted(identity)
    ));
    let root = Scratch::new("python-runtime");
    root.write("holon/apps/__init__.py", &files["__init__.py"]);
    root.write(
        "holon/client.py",
        "import json\nclass Apps:\n    def __init__(self, identity, contracts, bindings, *, own):\n        print(json.dumps({'name': identity['name'], 'version': identity['version'], 'contracts': contracts, 'own': own}))\ndef __getattr__(name):\n    return object\n",
    );
    assert_eq!(
        read(&root.run(&python, &["-c", "import holon.apps"])),
        read(&format!(
            r#"{{"name": {}, "version": "1", "contracts": {{}}, "own": "daily-digest"}}"#,
            quoted(identity)
        ))
    );
}

const PYTHON_RUNTIME: &str = r#"from __future__ import annotations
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
class Apps:
    def __init__(self, identity: object, contracts: dict[str, Any], bindings: Any = None, *, own: str | None = None) -> None:
        self._apps = {name: _App(contract) for name, contract in contracts.items() if bindings is None or name in bindings}
    def __getitem__(self, name: str) -> _App:
        return self._apps[name]
"#;

#[test]
#[ignore = "needs tooling/ installed"]
fn python_methods_call_tools_named_otherwise() {
    let python = installed(".venv/bin/python");
    let files = generated("python", "", "");
    let root = Scratch::new("python-methods");
    root.write("holon/apps/__init__.py", &files["__init__.py"]);
    root.write("holon/client.py", PYTHON_RUNTIME);
    root.write("holon/ext/files.py", "class File: ...\n");
    root.write("mcp/types.py", "class InputResponses: ...\n");
    root.write(
        "holon/ext/events.py",
        "from typing import Generic, TypeVar\nD = TypeVar(\"D\")\nclass Subscription(Generic[D]): ...\n",
    );
    root.write(
        "typed.py",
        r#"from holon.apps import Inputs, Outputs, apps
async def use(request: Inputs.schemas.runtime_run) -> Outputs.schemas.runtime_run:
    await apps.schemas.tools.runtime_run(code=1)
    return await apps.schemas.tools.runtime_run(**request)
"#,
    );
    let (_, output) = root.output(&python, &["-m", "mypy", "--strict", "typed.py"]);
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
fn every_code_point_is_escaped_as_go_escapes_it() {
    let characters = ('\0'..=char::MAX).collect::<Vec<_>>();
    let aliases = characters
        .chunks(1 << 14)
        .map(|chunk| chunk.iter().collect::<String>())
        .collect::<Vec<_>>();
    let contracts = aliases
        .iter()
        .map(|alias| format!(r#"{}: {{"tools": []}}"#, quoted(alias)))
        .collect::<Vec<_>>()
        .join(",");
    let root = Scratch::new("escapes");
    for (target, file) in [
        ("go", "clients.go"),
        ("node", "index.d.mts"),
        ("python", "__init__.py"),
    ] {
        let files = files(&format!(
            r#"{{"generate": {{"target": "{target}", "identity": {{"name": "a", "version": "1"}}, "app": "a", "contracts": {{{contracts}}}}}}}"#
        ));
        root.write(file, &files[file]);
    }
    let aliases = aliases
        .iter()
        .map(|alias| quoted(alias))
        .collect::<Vec<_>>();
    root.write("aliases.json", &format!("[{}]", aliases.join(",")));
    root.write(
        "escapes.go",
        r#"package main

import (
	"bytes"
	"encoding/json"
	"fmt"
	"os"
	"strconv"
	"unicode/utf8"
)

func main() {
	var aliases []string
	data, err := os.ReadFile("aliases.json")
	if err == nil {
		err = json.Unmarshal(data, &aliases)
	}
	if err != nil {
		panic(err)
	}
	jsonString := func(text string) string {
		data, _ := json.Marshal(text)
		return string(data)
	}
	escapes := map[string]func(string) string{
		"clients.go":  strconv.Quote,
		"index.d.mts": jsonString,
		"__init__.py": func(text string) string {
			literal := strconv.QuoteToASCII(jsonString(text))
			return literal[1 : len(literal)-1]
		},
	}
	failed := false
	for file, escape := range escapes {
		text, err := os.ReadFile(file)
		if err != nil {
			panic(err)
		}
		for _, alias := range aliases {
			if !bytes.Contains(text, []byte(escape(alias))) {
				first, _ := utf8.DecodeRuneInString(alias)
				fmt.Printf("%s does not escape the binding that starts at %U as Go does\n", file, first)
				failed = true
			}
		}
	}
	if failed {
		os.Exit(1)
	}
}
"#,
    );
    root.run("go", &["run", "escapes.go"]);
}
