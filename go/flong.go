// Package flong generates type-safe clients for MCP servers and checks tool
// definitions against the MCP specification using an embedded WebAssembly
// module run with [wazero].
//
// [wazero]: https://wazero.io
package flong

import (
	"bytes"
	"context"
	_ "embed"
	"encoding/json"
	"errors"
	"fmt"
	"strings"
	"sync"

	"github.com/tetratelabs/wazero"
	"github.com/tetratelabs/wazero/imports/wasi_snapshot_preview1"
	"github.com/tetratelabs/wazero/sys"
)

//go:embed flong.wasm
var flongWasm []byte

// Target identifies a client language that flong generates.
type Target string

const (
	TypeScript Target = "typescript"
	Python     Target = "python"
	Go         Target = "go"
)

// Finding is one MCP specification issue reported by [Check].
type Finding struct {
	Rule    string `json:"rule"`
	Tool    string `json:"tool"`
	Message string `json:"message"`
	Spec    string `json:"spec"`
}

// RefusedError reports that flong refused a request.
type RefusedError string

func (e RefusedError) Error() string { return string(e) }

// Generate produces client source for target from MCP tool definitions, keyed
// by filename. Unusable inputs return a [RefusedError].
func Generate[T any](ctx context.Context, target Target, name string, tools []T) (map[string]string, error) {
	if tools == nil {
		tools = []T{}
	}
	return call[map[string]string](ctx, map[string]any{
		"generate": map[string]any{"target": target, "name": name, "tools": tools},
	})
}

// Check inspects MCP tool definitions against the MCP specification and
// returns any findings. Unusable inputs return a [RefusedError].
func Check[T any](ctx context.Context, tools []T) ([]Finding, error) {
	if tools == nil {
		tools = []T{}
	}
	return call[[]Finding](ctx, map[string]any{"check": tools})
}

type wasmModule struct {
	rt  wazero.Runtime
	mod wazero.CompiledModule
}

var compileWasm = sync.OnceValues(func() (wasmModule, error) {
	ctx := context.Background()
	r := wazero.NewRuntimeWithConfig(ctx, wazero.NewRuntimeConfig().WithCloseOnContextDone(true))
	if _, err := wasi_snapshot_preview1.Instantiate(ctx, r); err != nil {
		_ = r.Close(ctx)
		return wasmModule{}, err
	}
	m, err := r.CompileModule(ctx, flongWasm)
	if err != nil {
		_ = r.Close(ctx)
		return wasmModule{}, err
	}
	return wasmModule{r, m}, nil
})

func call[T any](ctx context.Context, request any) (T, error) {
	var zero T
	encoded, err := json.Marshal(request)
	if err != nil {
		return zero, err
	}
	raw, err := run(ctx, encoded)
	if err != nil {
		return zero, err
	}
	var out T
	if err := json.Unmarshal(raw, &out); err != nil {
		return zero, err
	}
	return out, nil
}

func run(ctx context.Context, request []byte) ([]byte, error) {
	w, err := compileWasm()
	if err != nil {
		return nil, err
	}
	var stdout, stderr bytes.Buffer
	cfg := wazero.NewModuleConfig().
		WithName("").
		WithStdin(bytes.NewReader(request)).
		WithStdout(&stdout).
		WithStderr(&stderr)
	mod, err := w.rt.InstantiateModule(ctx, w.mod, cfg)
	if mod != nil {
		_ = mod.Close(context.WithoutCancel(ctx))
	}
	var exit *sys.ExitError
	if errors.As(err, &exit) {
		switch exit.ExitCode() {
		case 0:
			return stdout.Bytes(), nil
		case 1:
			return nil, RefusedError(stdout.String())
		case 2:
			return nil, fmt.Errorf("flong: %s", strings.TrimSpace(stderr.String()))
		}
	}
	if err != nil {
		return nil, err
	}
	return stdout.Bytes(), nil
}
