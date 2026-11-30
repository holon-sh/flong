package typ_test

import (
	"encoding/json"
	"os"
	"os/exec"
	"path/filepath"
	"strings"
	"testing"

	"github.com/holon-sh/typ"
)

func installed(t *testing.T, path string) string {
	t.Helper()
	absolute, err := filepath.Abs(filepath.Join("tooling", path))
	if err != nil {
		t.Fatal(err)
	}
	if _, err := os.Stat(absolute); err != nil {
		t.Skipf("tooling/%s is not installed", path)
	}
	return absolute
}

func generated(t *testing.T, target, own string, ownTools *typ.Contract) map[string][]byte {
	t.Helper()
	orders := string(read(t, "testdata/orders.json"))
	request := typ.GenerateRequest{
		Target: target, Identity: typ.Identity{Name: "checkout", Version: "1.0.0"}, App: "checkout", GoModule: "github.com/holon-sh/sdk-go",
		Requires: map[string]typ.Identity{"orders": {Name: "orders", Version: "1.0.0"}}, Own: own, OwnTools: ownTools,
	}
	contracts := `{"orders": ` + orders + `, "with-hyphen": ` + orders + `, "mysql": ` + string(read(t, "testdata/nested-types.json")) + `, "empty": {"tools": []}, "schemas": ` + string(read(t, "testdata/kitchen-sink.json")) + `}`
	if err := json.Unmarshal([]byte(contracts), &request.Contracts); err != nil {
		t.Fatal(err)
	}
	files, err := typ.Generate(t.Context(), request)
	if err != nil {
		t.Fatal(err)
	}
	for path, text := range files {
		comment := "//"
		if strings.HasSuffix(path, ".py") {
			comment = "#"
		}
		if header := comment + " " + typ.Marker + " app=checkout\n"; !strings.HasPrefix(string(text), header) {
			t.Errorf("%s does not start with %q", path, header)
		}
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
		node, browser := generated(t, "node", "self", &own), generated(t, "browser", "orders", nil)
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
		files := generated(t, "python", "self", &own)
		writeFiles(t, app, map[string][]byte{
			"holon/apps/__init__.py": files["__init__.py"],
			"holon/apps/_own.py":     files[typ.PythonOwnTypes],
			"uses.py": []byte(`from holon.apps import Inputs
minimal: Inputs.orders.get_order = {"orderId": "1"}
missing: Inputs.orders.get_order = {"count": 1}  # type: ignore[typeddict-item]
`),
		})
		run(t, app, nil, python, "-m", "mypy", "--strict", "--no-incremental", "--cache-dir", os.DevNull, "--explicit-package-bases", "holon/apps", "uses.py")
	})
	t.Run("go", func(t *testing.T) {
		app := t.TempDir()
		environment := []string{"GOWORK=off", "GOFLAGS=-mod=readonly", "GOPROXY=off"}
		files := generated(t, "go", "", nil)
		writeFiles(t, app, map[string][]byte{
			"go.mod":           read(t, "tooling/go.mod"),
			"go.sum":           read(t, "tooling/go.sum"),
			"holon/types.go":   files["types.go"],
			"holon/clients.go": files["clients.go"],
			"holon/uses.go": []byte(`package holon

var _ = OrdersGetOrderInput{OrderId: "1", Count: nil}
`),
		})
		download := exec.CommandContext(t.Context(), "go", "mod", "download", "github.com/holon-sh/sdk-go")
		download.Dir, download.Env = app, append(os.Environ(), environment...)
		if download.Run() != nil {
			t.Skip("github.com/holon-sh/sdk-go is not in the module cache")
		}
		run(t, app, environment, "go", "build", "./holon")
	})
}

func read(t *testing.T, path string) []byte {
	t.Helper()
	data, err := os.ReadFile(path)
	if err != nil {
		t.Fatal(err)
	}
	return data
}
