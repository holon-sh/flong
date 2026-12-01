package flong_test

import (
	"encoding/json"
	"os"
	"slices"
	"strings"
	"testing"

	flong "github.com/holon-sh/flong/go"
	"github.com/tetratelabs/wazero"
)

func read(t *testing.T, path string) []byte {
	t.Helper()
	data, err := os.ReadFile(path)
	if err != nil {
		t.Fatal(err)
	}
	return data
}

func TestProgramImportsOnlyStreamsEnvironmentAndExit(t *testing.T) {
	host := wazero.NewRuntime(t.Context())
	defer host.Close(t.Context())
	module, err := host.CompileModule(t.Context(), read(t, "flong.wasm"))
	if err != nil {
		t.Fatal(err)
	}
	var imports []string
	for _, function := range module.ImportedFunctions() {
		module, name, _ := function.Import()
		imports = append(imports, module+"."+name)
	}
	slices.Sort(imports)
	want := []string{"wasi_snapshot_preview1.environ_get", "wasi_snapshot_preview1.environ_sizes_get", "wasi_snapshot_preview1.fd_read", "wasi_snapshot_preview1.fd_write", "wasi_snapshot_preview1.proc_exit"}
	if !slices.Equal(imports, want) {
		t.Errorf("the program imports %q, want %q", imports, want)
	}
}

func TestCheckingNoToolsPasses(t *testing.T) {
	if err := flong.CheckTools(nil); err != nil {
		t.Fatal(err)
	}
}

func TestNamedFilesAreGeneratedAndMarked(t *testing.T) {
	own := &flong.Contract{Tools: []flong.Tool{{Name: "run", Input: json.RawMessage(`{"type":"object"}`)}}}
	for target, names := range map[flong.Target][]string{
		flong.TargetNode:   {flong.TypeScriptModule, flong.TypeScriptDeclarations},
		flong.TargetPython: {flong.PythonOwnTypes},
	} {
		files, err := flong.Generate(flong.GenerateRequest{Target: target, Identity: flong.Identity{Name: "a", Version: "1"}, App: "a", Own: "self", OwnTools: own})
		if err != nil {
			t.Fatal(err)
		}
		for _, name := range names {
			if line, _, _ := strings.Cut(string(files[name]), "\n"); !strings.Contains(line, flong.Marker) {
				t.Errorf("%s %s starts with %q, without %q", target, name, line, flong.Marker)
			}
		}
	}
}
