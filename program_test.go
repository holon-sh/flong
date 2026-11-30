package typ_test

import (
	"encoding/json"
	"fmt"
	"maps"
	"os"
	"slices"
	"strings"
	"testing"

	"github.com/holon-sh/typ"
	"github.com/tetratelabs/wazero"
)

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

func TestNestedSchemasGenerateOnEveryTarget(t *testing.T) {
	for _, test := range []struct {
		depth int
		err   string
	}{{128, ""}, {129, "schema nests deeper than 128 levels"}, {4990, "schema nests deeper than 128 levels"}} {
		depth := test.depth
		schema := strings.Repeat(`{"type":"object","properties":{"n":`, depth) + `{"type":"string"}` + strings.Repeat(`}}`, depth)
		var contract typ.Contract
		if err := json.Unmarshal([]byte(`{"tools":[{"name":"nested","inputSchema":`+schema+`,"outputSchema":`+schema+`}]}`), &contract); err != nil {
			t.Fatal(err)
		}
		for _, target := range []typ.Target{typ.TargetNode, typ.TargetBrowser, typ.TargetPython, typ.TargetGo} {
			t.Run(fmt.Sprintf("%s %d", target, depth), func(t *testing.T) {
				request := typ.GenerateRequest{Target: target, Identity: typ.Identity{Name: "a", Version: "1"}, App: "a", Contracts: map[string]*typ.Contract{"deep": &contract}}
				files, err := typ.Generate(request)
				if test.err != "" {
					if err == nil || err.Error() != test.err {
						t.Fatalf("error %v, want %q", err, test.err)
					}
				} else if err != nil || len(files) == 0 {
					t.Fatalf("generated %d files: %v", len(files), err)
				}
			})
		}
		if same, err := typ.SameContract(&contract, &contract); !same || err != nil {
			t.Errorf("a contract nested %d deep is not the same as itself: %v", depth, err)
		}
		if err := typ.CheckTools(contract.Tools); err != nil {
			t.Errorf("a tool nested %d deep fails the check: %v", depth, err)
		}
	}
}

func TestCheckingNoToolsStartsNoProgram(t *testing.T) {
	if allocations := testing.AllocsPerRun(10, func() {
		if err := typ.CheckTools(nil); err != nil {
			t.Fatal(err)
		}
	}); allocations != 0 {
		t.Errorf("checking no tools allocates %v times, want 0", allocations)
	}
}

func TestGeneratedFilesAreTheNamedFilesAndStartWithTheMarker(t *testing.T) {
	own := &typ.Contract{Tools: []typ.Tool{{Name: "run", Input: json.RawMessage(`{"type":"object"}`)}}}
	for _, test := range []struct {
		target  typ.Target
		own     *typ.Contract
		files   []string
		comment string
	}{
		{typ.TargetNode, own, []string{typ.TypeScriptDeclarations, typ.TypeScriptModule}, "//"},
		{typ.TargetBrowser, nil, []string{typ.TypeScriptDeclarations, typ.TypeScriptModule}, "//"},
		{typ.TargetPython, own, []string{"__init__.py", typ.PythonOwnTypes}, "#"},
		{typ.TargetGo, nil, []string{"clients.go", "types.go"}, "//"},
	} {
		files, err := typ.Generate(typ.GenerateRequest{Target: test.target, Identity: typ.Identity{Name: "a", Version: "1"}, App: "a", Own: "self", OwnTools: test.own})
		if err != nil {
			t.Fatal(err)
		}
		if names := slices.Sorted(maps.Keys(files)); !slices.Equal(names, test.files) {
			t.Errorf("%s generated %q, want %q", test.target, names, test.files)
		}
		for name, text := range files {
			if header := test.comment + " " + typ.Marker + " app=a\n"; !strings.HasPrefix(string(text), header) {
				t.Errorf("%s %s does not start with %q", test.target, name, header)
			}
		}
	}
}

func read(t *testing.T, path string) []byte {
	t.Helper()
	data, err := os.ReadFile(path)
	if err != nil {
		t.Fatal(err)
	}
	return data
}
