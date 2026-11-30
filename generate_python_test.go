//go:build toolchains

package typ_test

import (
	"encoding/json"
	"os/exec"
	"strings"
	"testing"

	"github.com/holon-sh/typ"
)

func TestPythonModulePassesItsIdentityAndOwnAppToTheRuntime(t *testing.T) {
	python, err := exec.LookPath("python3")
	if err != nil {
		t.Fatal(err)
	}
	identity := typ.Identity{Name: "a'b\"\\\n\r\t\x00\x1f\x7fé😀 ", Version: "1"}
	request := typ.GenerateRequest{Target: "python", Identity: identity, App: "caller", Own: "daily-digest"}
	if err := json.Unmarshal([]byte(`{"tools": [{"name": "status", "inputSchema": {"type": "object"}}]}`), &request.OwnTools); err != nil {
		t.Fatal(err)
	}
	files, err := typ.Generate(t.Context(), request)
	if err != nil {
		t.Fatal(err)
	}
	root := t.TempDir()
	writeFiles(t, root, map[string][]byte{
		"holon/apps/__init__.py": files["__init__.py"],
		"holon/client.py":        []byte("import json\nclass Apps:\n    def __init__(self, identity, contracts, bindings, *, own):\n        print(json.dumps({'identity': identity, 'contracts': contracts, 'own': own}))\ndef __getattr__(name):\n    return object\n"),
	})
	output := run(t, root, nil, python, "-c", "import holon.apps")
	var got struct {
		Identity  typ.Identity
		Contracts map[string]any
		Own       string
	}
	if err := json.Unmarshal(output, &got); err != nil || got.Identity != identity || len(got.Contracts) != 0 || got.Own != "daily-digest" {
		t.Fatalf("runtime received %s, %v; want identity %+v, no contracts and own app daily-digest", output, err, identity)
	}
}

const pythonRuntime = `from __future__ import annotations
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
`

func TestPythonMethodsCallToolsNamedOtherwise(t *testing.T) {
	python := installed(t, ".venv/bin/python")
	files := generated(t, "python", "", nil)
	files = map[string][]byte{"holon/apps/__init__.py": files["__init__.py"], "holon/client.py": []byte(pythonRuntime), "holon/ext/files.py": []byte("class File: ...\n"), "mcp/types.py": []byte("class InputResponses: ...\n"), "holon/ext/events.py": []byte("from typing import Generic, TypeVar\nD = TypeVar(\"D\")\nclass Subscription(Generic[D]): ...\n")}
	files["typed.py"] = []byte(`from holon.apps import Inputs, Outputs, apps
async def use(request: Inputs.schemas.runtime_run) -> Outputs.schemas.runtime_run:
    await apps.schemas.tools.runtime_run(code=1)
    return await apps.schemas.tools.runtime_run(**request)
`)
	root := t.TempDir()
	writeFiles(t, root, files)
	run := func(args ...string) string {
		command := exec.CommandContext(t.Context(), python, args...)
		command.Dir = root
		output, _ := command.CombinedOutput()
		return string(output)
	}
	output := run("-m", "mypy", "--strict", "typed.py")
	if !strings.Contains(output, `typed.py:3: error: Argument "code" to "__call__"`) || !strings.Contains(output, "Found 1 error") {
		t.Errorf("mypy reported something other than the wrong argument:\n%s", output)
	}
	output = run("-c", `import asyncio; from holon.apps import apps, create_apps; create_apps({"orders": {}}); print(asyncio.run(apps["schemas"].tools.runtime_run()))`)
	if output != "runtime.run\n" {
		t.Fatalf("runtime_run called %q, want runtime.run", output)
	}
}
