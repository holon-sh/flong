// Package flong generates type-safe clients for MCP servers.
//
// The generator itself is embedded as a WebAssembly module and run with
// [wazero].
//
// [Generate] turns a server's tool definitions, as returned by tools/list,
// into client source for one target language:
//
//	files, err := flong.Generate(ctx, "go", "orders", tools)
//	// files["client.go"], files["types.go"]
//
// [Check] validates the same definitions without generating anything.
//
// Each call compiles the embedded module before running it, which takes
// roughly 80 ms.
//
// [wazero]: https://wazero.io
package flong

import (
	"context"
	"encoding/json"
	"fmt"
)

// Generate produces client source for target from the given MCP tool
// definitions, keyed by filename.
//
// target names the language to generate for, such as "go", "python" or
// "typescript". name is the client's name, used for the generated package and
// its types. tools holds the objects from a server's tools/list response,
// passed through to flong unchanged.
//
// Definitions flong cannot use produce an error wrapping [ErrRefused], with
// the reason in its message.
func Generate(ctx context.Context, target string, name string, tools []json.RawMessage) (map[string]string, error) {
	mod, closeFn, err := newWasmMod(ctx)
	if err != nil {
		return nil, err
	}
	defer closeFn(ctx)

	request, err := json.Marshal(generateRequest{
		Body: generateBody{Target: target, Name: name, Tools: tools},
	})
	if err != nil {
		return nil, err
	}

	text, err := run(ctx, mod, request)
	if err != nil {
		return nil, err
	}

	var files map[string]string
	if err := json.Unmarshal([]byte(text), &files); err != nil {
		return nil, fmt.Errorf("decoding flong result: %w", err)
	}
	return files, nil
}

// Check validates MCP tool definitions without generating anything. It returns
// nil when every definition is usable, and an error wrapping [ErrRefused]
// describing the problem otherwise.
func Check(ctx context.Context, tools []json.RawMessage) error {
	mod, closeFn, err := newWasmMod(ctx)
	if err != nil {
		return err
	}
	defer closeFn(ctx)

	request, err := json.Marshal(checkRequest{Tools: tools})
	if err != nil {
		return err
	}

	_, err = run(ctx, mod, request)
	return err
}
