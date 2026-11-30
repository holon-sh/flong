package typ

import (
	"bytes"
	"context"
	_ "embed"
	"encoding/json"
	jsonv2 "encoding/json/v2"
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
	host, err := compiler(ctx)
	if err != nil {
		return engine{}, err
	}
	if _, err := wasi_snapshot_preview1.Instantiate(ctx, host); err != nil {
		return engine{}, err
	}
	module, err := host.CompileModule(experimental.WithCompilationWorkers(ctx, runtime.GOMAXPROCS(0)), program)
	return engine{host, module}, err
})

func compiler(ctx context.Context) (host wazero.Runtime, err error) {
	defer func() {
		if fault := recover(); fault != nil {
			err = fmt.Errorf("typ: wazero's compiler cannot start on this host, which must allow executable memory: %v", fault)
		}
	}()
	return wazero.NewRuntimeWithConfig(ctx, wazero.NewRuntimeConfigCompiler().WithMemoryLimitPages(memoryPages)), nil
}

func run(ctx context.Context, function string, argument, answer any) error {
	if err := ctx.Err(); err != nil {
		return err
	}
	engine, err := compiled()
	if err != nil {
		return err
	}
	w := idle.take()
	defer idle.put(w)
	w.request.WriteString(`{"` + function + `":`)
	if err := jsonv2.MarshalWrite(&w.request, argument, json.DefaultOptionsV1()); err != nil {
		return err
	}
	w.request.WriteByte('}')
	w.stdin.Reset(w.request.Bytes())
	instance, err := engine.runtime.InstantiateModule(experimental.WithMemoryAllocator(ctx, w), engine.module, w.config)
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
		return json.Unmarshal(w.stdout.Bytes(), answer)
	case errors.As(err, &exit) && exit.ExitCode() == 1:
		return errors.New(w.stdout.String())
	default:
		return fmt.Errorf("typ: %w: %s", err, bytes.TrimSpace(w.stderr.Bytes()))
	}
}

type workspace struct {
	request bytes.Buffer
	stdin   bytes.Reader
	stdout  bytes.Buffer
	stderr  bytes.Buffer
	memory  linearMemory
	config  wazero.ModuleConfig
}

func (w *workspace) Allocate(_, _ uint64) experimental.LinearMemory {
	return &w.memory
}

func (w *workspace) clear() {
	for _, buffer := range []*bytes.Buffer{&w.request, &w.stdout, &w.stderr} {
		buffer.Reset()
		held := buffer.AvailableBuffer()
		clear(held[:cap(held)])
	}
	w.stdin.Reset(nil)
	clear(w.memory)
	w.memory = w.memory[:0]
}

type workspaces struct {
	sync.Mutex
	free []*workspace
}

var idle workspaces

func (s *workspaces) take() *workspace {
	s.Lock()
	defer s.Unlock()
	if n := len(s.free); n > 0 {
		w := s.free[n-1]
		s.free = s.free[:n-1]
		return w
	}
	w := new(workspace)
	w.config = wazero.NewModuleConfig().WithName("").WithStdin(&w.stdin).WithStdout(&w.stdout).WithStderr(&w.stderr).WithRandSource(bytes.NewReader(nil))
	return w
}

func (s *workspaces) put(w *workspace) {
	w.clear()
	s.Lock()
	defer s.Unlock()
	s.free = append(s.free, w)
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
	Tools     []Tool         `json:"tools"`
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

func contractOf(contract *Contract) *contractCall {
	if contract == nil {
		return nil
	}
	call := &contractCall{Tools: contract.Tools, Resources: make([]resourceCall, len(contract.Resources)), Events: make([]eventCall, len(contract.Events))}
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
