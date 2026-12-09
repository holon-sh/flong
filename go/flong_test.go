package flong

import (
	"context"
	"errors"
	"os"
	"path/filepath"
	"strings"
	"testing"

	"github.com/tetratelabs/wazero"
	"github.com/tetratelabs/wazero/api"
)

// testModule instantiates the embedded module for one test, closing the
// runtime when that test finishes.
func testModule(t *testing.T) api.Module {
	t.Helper()
	ctx := context.Background()

	r := wazero.NewRuntime(ctx)
	t.Cleanup(func() { r.Close(ctx) })

	mod, err := r.Instantiate(ctx, flongWasm)
	if err != nil {
		t.Fatalf("instantiating flong.wasm: %v", err)
	}
	return mod
}

// TestExamples runs every request in ../examples through the module and
// compares the result against its .answer or .refusal, as ffi/check does.
func TestExamples(t *testing.T) {
	requests, err := filepath.Glob("../examples/*.json")
	if err != nil {
		t.Fatal(err)
	}
	if len(requests) == 0 {
		t.Skip("no examples found; these tests need a flong checkout")
	}

	for _, path := range requests {
		t.Run(filepath.Base(path), func(t *testing.T) {
			request, err := os.ReadFile(path)
			if err != nil {
				t.Fatal(err)
			}

			got, runErr := run(context.Background(), testModule(t), request)
			stem := strings.TrimSuffix(path, ".json")

			if errors.Is(runErr, ErrRefused) {
				compare(t, strings.TrimPrefix(runErr.Error(), "flong refused: "), stem+".refusal")
				return
			}
			if runErr != nil {
				t.Fatalf("running %s: %v", filepath.Base(path), runErr)
			}
			compare(t, got, stem+".answer")
		})
	}
}

// TestEmptyRequest checks that an empty request is refused rather than
// crashing the guest.
func TestEmptyRequest(t *testing.T) {
	_, err := run(context.Background(), testModule(t), nil)
	if !errors.Is(err, ErrRefused) {
		t.Fatalf("want ErrRefused for empty input, got %v", err)
	}
}

// TestDeepNesting pushes a 127-level nested schema through the module, the
// same depth ffi/check uses, to exercise the guest stack size.
func TestDeepNesting(t *testing.T) {
	const depth = 127

	var open, close strings.Builder
	for i := 0; i < depth; i++ {
		open.WriteString(`{"type":"object","properties":{"n":`)
		close.WriteString(`}}`)
	}

	request := `{"generate":{"target":"go","name":"nested","tools":[{"name":"nested","inputSchema":` +
		open.String() + `{}` + close.String() + `}]}}`

	if _, err := run(context.Background(), testModule(t), []byte(request)); err != nil {
		t.Fatalf("127-level nesting: %v", err)
	}
}

// compare reports the first byte at which got and the contents of wantPath
// differ, or a length mismatch if one is a prefix of the other.
func compare(t *testing.T, got, wantPath string) {
	t.Helper()

	b, err := os.ReadFile(wantPath)
	if err != nil {
		t.Fatalf("reading expected output: %v", err)
	}
	want := string(b)
	if got == want {
		return
	}

	name := filepath.Base(wantPath)
	for i := 0; i < len(got) && i < len(want); i++ {
		if got[i] != want[i] {
			t.Fatalf("%s: differs at byte %d (got %d bytes, want %d)\n got: %q\nwant: %q",
				name, i, len(got), len(want), excerpt(got, i), excerpt(want, i))
		}
	}
	t.Fatalf("%s: length differs: got %d bytes, want %d", name, len(got), len(want))
}

func excerpt(s string, i int) string {
	end := i + 40
	if end > len(s) {
		end = len(s)
	}
	return s[i:end]
}
