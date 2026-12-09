package flong

import (
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"os"
	"path/filepath"
	"reflect"
	"strings"
	"sync"
	"testing"
)

func TestLibrary(t *testing.T) {
	ctx := context.Background()
	type tool struct {
		Name        string         `json:"name"`
		InputSchema map[string]any `json:"inputSchema,omitempty"`
	}
	tools := []tool{{
		Name: "read",
		InputSchema: map[string]any{
			"type":       "object",
			"properties": map[string]any{"size": map[string]any{"const": "é"}},
		},
	}}

	const spec = "https://modelcontextprotocol.io/specification/2025-11-25/schema"
	want := []Finding{
		{"parameter-description", "read", "read: parameter size has no description", spec + "#tool-inputschema"},
		{"output-schema", "read", "read: has no outputSchema", spec + "#tool-outputschema"},
		{"behavior-hints", "read", "read: declares no readOnlyHint, destructiveHint, idempotentHint or openWorldHint", spec + "#toolannotations"},
	}
	if got, err := Check(ctx, tools); err != nil || !reflect.DeepEqual(got, want) {
		t.Fatalf("Check = (%+v, %v), want (%+v, nil)", got, err, want)
	}
	if got, err := Check[tool](ctx, nil); err != nil || len(got) != 0 {
		t.Fatalf("Check(nil) = (%+v, %v), want empty", got, err)
	}
	if _, err := Check(ctx, []tool{{Name: "read"}}); !isRefused(err) {
		t.Fatalf("Check(untyped) err = %v, want RefusedError", err)
	}

	files, err := Generate(ctx, Go, "orders", tools)
	if err != nil {
		t.Fatalf("Generate: %v", err)
	}
	if !strings.Contains(files["client.go"], "package orders") {
		t.Fatalf("client.go missing package declaration")
	}
	if !strings.Contains(files["client.go"]+files["types.go"], "é") {
		t.Fatalf("generated files dropped UTF-8 const")
	}
	if _, err := Generate[tool](ctx, Python, "empty", nil); err != nil {
		t.Fatalf("Generate(nil): %v", err)
	}
	if _, err := Generate(ctx, Target("rust"), "orders", tools); !isRefused(err) {
		t.Fatalf("Generate(rust) err = %v, want RefusedError", err)
	}
}

func TestExamples(t *testing.T) {
	if _, err := run(context.Background(), nil); !isRefused(err) {
		t.Fatalf("empty request err = %v, want RefusedError", err)
	}
	paths, err := filepath.Glob("../examples/*.json")
	if err != nil || len(paths) == 0 {
		t.Skip("no ../examples/*.json found")
	}
	for _, path := range paths {
		t.Run(filepath.Base(path), func(t *testing.T) {
			req, err := os.ReadFile(path)
			if err != nil {
				t.Fatal(err)
			}
			got, runErr := run(context.Background(), req)
			stem := strings.TrimSuffix(path, ".json")
			var refused RefusedError
			if errors.As(runErr, &refused) {
				want, err := os.ReadFile(stem + ".refusal")
				if err != nil || string(refused) != string(want) {
					t.Fatalf("refusal = %q, want %q (err=%v)", refused, want, err)
				}
				return
			}
			if runErr != nil {
				t.Fatal(runErr)
			}
			want, err := os.ReadFile(stem + ".answer")
			if err != nil || string(got) != string(want) {
				t.Fatalf("answer mismatch (got %d bytes, want %d bytes, err=%v)", len(got), len(want), err)
			}
		})
	}
}

func TestDeepNesting(t *testing.T) {
	ctx := context.Background()
	nested := func(depth int) []json.RawMessage {
		s := strings.Repeat(`{"type":"object","properties":{"n":`, depth) + `{}` + strings.Repeat(`}}`, depth)
		return []json.RawMessage{json.RawMessage(`{"name":"nested","inputSchema":` + s + `}`)}
	}
	if _, err := Generate(ctx, Go, "nested", nested(127)); err != nil {
		t.Fatalf("depth 127 failed: %v", err)
	}
	if _, err := Generate(ctx, Go, "nested", nested(129)); !isRefused(err) {
		t.Fatalf("depth 129 err = %v, want RefusedError", err)
	}
}

func TestConcurrencyAndCancel(t *testing.T) {
	tools := []json.RawMessage{json.RawMessage(`{"name":"ping","inputSchema":{"type":"object"}}`)}
	var wg sync.WaitGroup
	for i := range 8 {
		wg.Go(func() {
			name := fmt.Sprintf("svc%d", i)
			if files, err := Generate(context.Background(), Go, name, tools); err != nil || !strings.Contains(files["client.go"], "package "+name) {
				t.Errorf("Generate(%s) = %v", name, err)
			}
		})
	}
	wg.Wait()

	canceled, cancel := context.WithCancel(context.Background())
	cancel()
	if _, err := Generate(canceled, Go, "ping", tools); !errors.Is(err, context.Canceled) {
		t.Fatalf("canceled err = %v, want context.Canceled", err)
	}
	if _, err := Generate(context.Background(), Go, "ping", tools); err != nil {
		t.Fatalf("call after cancellation failed: %v", err)
	}
}

func isRefused(err error) bool {
	var r RefusedError
	return errors.As(err, &r) && r != ""
}
