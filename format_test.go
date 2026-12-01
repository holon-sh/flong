package typ

import (
	"bytes"
	"errors"
	"flag"
	"maps"
	"os"
	"path/filepath"
	"regexp"
	"slices"
	"strings"
	"testing"

	"github.com/tetratelabs/wazero"
	"github.com/tetratelabs/wazero/imports/wasi_snapshot_preview1"
	"github.com/tetratelabs/wazero/sys"
)

var update = flag.Bool("update", false, "rewrite the examples' answers with what the module returns")

func read(t *testing.T, path string) []byte {
	t.Helper()
	data, err := os.ReadFile(path)
	if err != nil {
		t.Fatal(err)
	}
	return data
}

func examples(t *testing.T) []string {
	t.Helper()
	requests, err := filepath.Glob("examples/*.json")
	if err != nil || len(requests) == 0 {
		t.Fatalf("no examples: %v", err)
	}
	return requests
}

func TestExamplesGetTheirRecordedAnswers(t *testing.T) {
	host := wazero.NewRuntime(t.Context())
	defer host.Close(t.Context())
	wasi_snapshot_preview1.MustInstantiate(t.Context(), host)
	module, err := host.CompileModule(t.Context(), program)
	if err != nil {
		t.Fatal(err)
	}
	for _, request := range examples(t) {
		t.Run(filepath.Base(request), func(t *testing.T) {
			var stdout bytes.Buffer
			_, err := host.InstantiateModule(t.Context(), module, wazero.NewModuleConfig().WithName("").WithStdin(bytes.NewReader(read(t, request))).WithStdout(&stdout))
			outcome := ".answer"
			if exit := (*sys.ExitError)(nil); errors.As(err, &exit) && exit.ExitCode() == 1 {
				outcome = ".refusal"
			} else if err != nil {
				t.Fatal(err)
			}
			golden(t, strings.TrimSuffix(request, ".json")+outcome, stdout.Bytes())
		})
	}
}

func golden(t *testing.T, path string, got []byte) {
	t.Helper()
	if *update {
		if err := os.WriteFile(path, got, 0o644); err != nil {
			t.Fatal(err)
		}
		return
	}
	want, err := os.ReadFile(path)
	if err != nil {
		t.Fatal(err)
	}
	if !bytes.Equal(got, want) {
		t.Errorf("%s differs; rerun with -update and explain the change:\n%s", path, got)
	}
}

func TestFormatDocumentsEveryMemberTheReaderAccepts(t *testing.T) {
	member := regexp.MustCompile("\"(\\w+)\" =>")
	function := regexp.MustCompile(`^(?:pub )?fn (\w+)`)
	reader := map[string][]string{}
	object := ""
	for _, line := range strings.Split(string(read(t, "src/wire.rs")), "\n") {
		if found := function.FindStringSubmatch(line); found != nil {
			object = strings.ToUpper(found[1][:1]) + found[1][1:] + " member"
			if found[1] == "request" {
				object = "Function"
			}
		}
		for _, found := range member.FindAllStringSubmatch(line, -1) {
			reader[object] = append(reader[object], found[1])
		}
	}
	table, row := regexp.MustCompile(`^\| (Function|\w+ member) \|`), regexp.MustCompile("^\\| `(\\w+)` \\|")
	documented := map[string][]string{}
	heading := ""
	for _, line := range strings.Split(string(read(t, "FORMAT.md")), "\n") {
		if found := table.FindStringSubmatch(line); found != nil {
			heading = found[1]
		} else if found := row.FindStringSubmatch(line); found != nil {
			documented[heading] = append(documented[heading], found[1])
		}
	}
	for _, names := range reader {
		slices.Sort(names)
	}
	for _, names := range documented {
		slices.Sort(names)
	}
	if !maps.EqualFunc(reader, documented, slices.Equal) {
		t.Errorf("FORMAT.md documents %q, but src/wire.rs reads %q", documented, reader)
	}
	key := regexp.MustCompile(`"(\w+)"\s*:`)
	used := map[string]bool{}
	for _, request := range examples(t) {
		for _, found := range key.FindAllSubmatch(read(t, request), -1) {
			used[string(found[1])] = true
		}
	}
	for _, names := range reader {
		for _, name := range names {
			if !used[name] {
				t.Errorf("no example uses %q", name)
			}
		}
	}
}
