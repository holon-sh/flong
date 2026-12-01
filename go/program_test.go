package flong_test

import (
	"os"
	"slices"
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

func TestNoToolsAreAnEmptyList(t *testing.T) {
	if err := flong.CheckTools(nil); err != nil {
		t.Error(err)
	}
	if _, err := flong.Generate(flong.GenerateRequest{Target: flong.TargetGo, Name: "a"}); err != nil {
		t.Error(err)
	}
}
