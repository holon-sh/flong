package typ

import (
	"bytes"
	"context"
	_ "embed"
	"encoding/json"
	"errors"
	"fmt"
	"runtime"
	"sync"

	"github.com/tetratelabs/wazero"
	"github.com/tetratelabs/wazero/experimental"
	"github.com/tetratelabs/wazero/imports/wasi_snapshot_preview1"
	"github.com/tetratelabs/wazero/sys"
)

//go:embed typ.wasm
var program []byte

const memoryPages = 16384

type engine struct {
	runtime wazero.Runtime
	module  wazero.CompiledModule
}

var compiled = sync.OnceValues(func() (engine, error) {
	ctx := context.Background()
	host := wazero.NewRuntimeWithConfig(ctx, wazero.NewRuntimeConfigCompiler().WithMemoryLimitPages(memoryPages))
	if _, err := wasi_snapshot_preview1.Instantiate(ctx, host); err != nil {
		return engine{}, err
	}
	module, err := host.CompileModule(experimental.WithCompilationWorkers(ctx, runtime.GOMAXPROCS(0)), program)
	return engine{host, module}, err
})

func run(ctx context.Context, function string, argument, answer any) error {
	if err := ctx.Err(); err != nil {
		return err
	}
	request, err := json.Marshal(map[string]any{function: argument})
	if err != nil {
		return err
	}
	engine, err := compiled()
	if err != nil {
		return err
	}
	var stdout, stderr bytes.Buffer
	config := wazero.NewModuleConfig().WithName("").WithStdin(bytes.NewReader(request)).WithStdout(&stdout).WithStderr(&stderr)
	instance, err := engine.runtime.InstantiateModule(experimental.WithMemoryAllocator(ctx, doubling), engine.module, config)
	if instance != nil {
		_ = instance.Close(ctx)
	}
	if ctxErr := ctx.Err(); ctxErr != nil {
		return ctxErr
	}
	var exit *sys.ExitError
	switch {
	case err == nil && answer == nil:
		return nil
	case err == nil:
		return json.Unmarshal(stdout.Bytes(), answer)
	case errors.As(err, &exit) && exit.ExitCode() == 1:
		return errors.New(stdout.String())
	default:
		return fmt.Errorf("typ: %w: %s", err, bytes.TrimSpace(stderr.Bytes()))
	}
}

type linearMemory []byte

func (m *linearMemory) Reallocate(size uint64) []byte {
	if size > uint64(cap(*m)) {
		grown := make([]byte, size, max(size, 2*uint64(cap(*m))))
		copy(grown, *m)
		*m = grown
	}
	*m = (*m)[:size]
	return *m
}

func (*linearMemory) Free() {}

var doubling = experimental.MemoryAllocatorFunc(func(_, _ uint64) experimental.LinearMemory { return new(linearMemory) })

type toolCall struct {
	Name   string          `json:"name"`
	Input  json.RawMessage `json:"inputSchema,omitempty"`
	Output json.RawMessage `json:"outputSchema,omitempty"`
}

type resourceCall struct {
	URI    string          `json:"uri"`
	Output json.RawMessage `json:"outputSchema,omitempty"`
}

type eventCall struct {
	Name    string          `json:"name"`
	Input   json.RawMessage `json:"inputSchema,omitempty"`
	Payload json.RawMessage `json:"payloadSchema,omitempty"`
}

type contractCall struct {
	Tools     []toolCall     `json:"tools"`
	Resources []resourceCall `json:"resources"`
	Events    []eventCall    `json:"events"`
}

type metadataCall struct {
	Identity Identity          `json:"identity"`
	Schema   *contractCall     `json:"schema"`
	Requires map[string]string `json:"requires"`
}

type changesCall struct {
	Expected  *metadataCall `json:"expected"`
	Published *metadataCall `json:"published"`
}

type generateCall struct {
	Target    string                   `json:"target"`
	Identity  Identity                 `json:"identity"`
	Requires  map[string]Identity      `json:"requires"`
	Contracts map[string]*contractCall `json:"contracts"`
	Own       string                   `json:"own"`
	OwnTools  *contractCall            `json:"own_tools"`
	App       string                   `json:"app"`
	GoModule  string                   `json:"go_module"`
	Endpoint  string                   `json:"endpoint"`
}

func toolsOf(tools []Tool) []toolCall {
	calls := make([]toolCall, len(tools))
	for i, tool := range tools {
		calls[i] = toolCall(tool)
	}
	return calls
}

func contractOf(contract *Contract) *contractCall {
	if contract == nil {
		return nil
	}
	call := &contractCall{Tools: toolsOf(contract.Tools), Resources: make([]resourceCall, len(contract.Resources)), Events: make([]eventCall, len(contract.Events))}
	for i, resource := range contract.Resources {
		call.Resources[i] = resourceCall(resource)
	}
	for i, event := range contract.Events {
		call.Events[i] = eventCall(event)
	}
	return call
}

func metadataOf(document *Metadata) *metadataCall {
	if document == nil {
		return nil
	}
	return &metadataCall{document.Identity, contractOf(document.Schema), document.Requires}
}
