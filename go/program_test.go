package typ_test

import (
	"encoding/json"
	"os"
	"slices"
	"strings"
	"testing"

	typ "github.com/holon-sh/typr/go"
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
	module, err := host.CompileModule(t.Context(), read(t, "typ.wasm"))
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
	if err := typ.CheckTools(nil); err != nil {
		t.Fatal(err)
	}
}

func TestNamedFilesAreGeneratedAndMarked(t *testing.T) {
	own := &typ.Contract{Tools: []typ.Tool{{Name: "run", Input: json.RawMessage(`{"type":"object"}`)}}}
	for target, names := range map[typ.Target][]string{
		typ.TargetNode:   {typ.TypeScriptModule, typ.TypeScriptDeclarations},
		typ.TargetPython: {typ.PythonOwnTypes},
	} {
		files, err := typ.Generate(typ.GenerateRequest{Target: target, Identity: typ.Identity{Name: "a", Version: "1"}, App: "a", Own: "self", OwnTools: own})
		if err != nil {
			t.Fatal(err)
		}
		for _, name := range names {
			if line, _, _ := strings.Cut(string(files[name]), "\n"); !strings.Contains(line, typ.Marker) {
				t.Errorf("%s %s starts with %q, without %q", target, name, line, typ.Marker)
			}
		}
	}
}
