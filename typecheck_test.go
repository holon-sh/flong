//go:build toolchains

package typ_test

import (
	"encoding/json"
	"os"
	"os/exec"
	"path/filepath"
	"testing"

	typ "github.com/holon-sh/typr"
)

func installed(t *testing.T, path string) string {
	t.Helper()
	absolute, err := filepath.Abs(filepath.Join("tooling", path))
	if err != nil {
		t.Fatal(err)
	}
	if _, err := os.Stat(absolute); err != nil {
		t.Fatalf("tooling/%s is not installed", path)
	}
	return absolute
}

func generated(t *testing.T, target typ.Target, own string, ownTools *typ.Contract) map[string][]byte {
	t.Helper()
	orders := string(read(t, "testdata/orders.json"))
	request := typ.GenerateRequest{
		Target: target, Identity: typ.Identity{Name: "checkout", Version: "1.0.0"}, App: "checkout",
		Requires: map[string]typ.Identity{"orders": {Name: "orders", Version: "1.0.0"}}, Own: own, OwnTools: ownTools,
	}
	contracts := `{"orders": ` + orders + `, "with-hyphen": ` + orders + `, "mysql": ` + string(read(t, "testdata/nested-types.json")) + `, "empty": {"tools": []}, "schemas": ` + string(read(t, "testdata/kitchen-sink.json")) + `}`
	if err := json.Unmarshal([]byte(contracts), &request.Contracts); err != nil {
		t.Fatal(err)
	}
	files, err := typ.Generate(request)
	if err != nil {
		t.Fatal(err)
	}
	return files
}

func run(t *testing.T, dir string, environment []string, name string, args ...string) []byte {
	t.Helper()
	command := exec.CommandContext(t.Context(), name, args...)
	command.Dir, command.Env = dir, append(os.Environ(), environment...)
	output, err := command.CombinedOutput()
	if err != nil {
		t.Fatalf("%s %v: %v\n%s", name, args, err, output)
	}
	return output
}

func TestGeneratedClientsTypeCheck(t *testing.T) {
	var own typ.Contract
	if err := json.Unmarshal(read(t, "testdata/orders.json"), &own); err != nil {
		t.Fatal(err)
	}
	t.Run("typescript", func(t *testing.T) {
		modules := installed(t, "node_modules")
		app := t.TempDir()
		node, browser := generated(t, typ.TargetNode, "self", &own), generated(t, typ.TargetBrowser, "orders", nil)
		writeFiles(t, app, map[string][]byte{
			"package.json":                   []byte(`{"type":"module"}`),
			"tsconfig.json":                  []byte(`{"compilerOptions":{"strict":true,"noEmit":true,"skipLibCheck":false,"allowJs":true,"target":"ES2023","module":"NodeNext","moduleResolution":"NodeNext"}}`),
			"generated/holon-sh/index.mjs":   node[typ.TypeScriptModule],
			"generated/holon-sh/index.d.mts": node[typ.TypeScriptDeclarations],
			"generated/holon-ui/index.mjs":   browser[typ.TypeScriptModule],
			"generated/holon-ui/index.d.mts": browser[typ.TypeScriptDeclarations],
			"uses.ts": []byte(`import type { Inputs } from "./generated/holon-sh/index.mjs";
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
`),
		})
		if err := os.Symlink(modules, filepath.Join(app, "node_modules")); err != nil {
			t.Fatal(err)
		}
		run(t, app, nil, "node", filepath.Join(modules, "typescript", "bin", "tsc"), "-p", ".")
	})
	t.Run("python", func(t *testing.T) {
		python := installed(t, ".venv/bin/python")
		app := t.TempDir()
		files := generated(t, typ.TargetPython, "self", &own)
		writeFiles(t, app, map[string][]byte{
			"holon/apps/__init__.py": files["__init__.py"],
			"holon/apps/_own.py":     files[typ.PythonOwnTypes],
			"uses.py": []byte(`from holon.apps import Inputs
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
`),
		})
		run(t, app, nil, python, "-m", "mypy", "--strict", "--no-incremental", "--cache-dir", os.DevNull, "--explicit-package-bases", "holon/apps", "uses.py")
	})
	t.Run("go", func(t *testing.T) {
		app := t.TempDir()
		environment := []string{"GOWORK=off", "GOFLAGS=-mod=readonly", "GOPROXY=off"}
		files := generated(t, typ.TargetGo, "", nil)
		writeFiles(t, app, map[string][]byte{
			"go.mod":           read(t, "tooling/go.mod"),
			"go.sum":           read(t, "tooling/go.sum"),
			"holon/types.go":   files["types.go"],
			"holon/clients.go": files["clients.go"],
			"holon/uses.go": []byte(`package holon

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
`),
		})
		download := exec.CommandContext(t.Context(), "go", "mod", "download", "github.com/holon-sh/sdk-go")
		download.Dir, download.Env = app, append(os.Environ(), environment...)
		if output, err := download.CombinedOutput(); err != nil {
			t.Fatalf("github.com/holon-sh/sdk-go is not in the module cache: %v\n%s", err, output)
		}
		run(t, app, environment, "go", "build", "./holon")
	})
}
