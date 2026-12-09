package flong

import (
	"context"
	_ "embed"
	"encoding/binary"
	"errors"
	"fmt"

	"github.com/tetratelabs/wazero"
	"github.com/tetratelabs/wazero/api"
)

//go:embed flong.wasm
var flongWasm []byte

// ErrRefused reports that flong parsed the request but declined to generate.
var ErrRefused = errors.New("flong refused")

const (
	outcomeSize = 12
	statusOK    = 0
)

// outcome mirrors Outcome in wasm/src/lib.rs — three little-endian u32s.
type outcome struct {
	textPtr  uint32
	textSize uint32
	status   uint32
}

func readOutcome(m api.Memory, ptr uint32) (outcome, error) {
	b, ok := m.Read(ptr, outcomeSize)
	if !ok {
		return outcome{}, fmt.Errorf("reading outcome at %d: out of range (memory size %d)", ptr, m.Size())
	}
	return outcome{
		textPtr:  binary.LittleEndian.Uint32(b[0:4]),
		textSize: binary.LittleEndian.Uint32(b[4:8]),
		status:   binary.LittleEndian.Uint32(b[8:12]),
	}, nil
}

func newWasmMod(ctx context.Context) (api.Module, func(context.Context) error, error) {
	r := wazero.NewRuntime(ctx)
	mod, err := r.Instantiate(ctx, flongWasm)
	if err != nil {
		r.Close(ctx)
		return nil, nil, err
	}
	return mod, r.Close, nil
}

// run performs one flong request against an instantiated module and returns the
// response text. A refusal comes back as an error wrapping ErrRefused.
func run(ctx context.Context, mod api.Module, request []byte) (string, error) {
	var (
		alloc    = mod.ExportedFunction("alloc")
		dealloc  = mod.ExportedFunction("dealloc")
		flongRun = mod.ExportedFunction("run")
		mem      = mod.Memory()
	)

	requestSize := uint64(len(request))

	results, err := alloc.Call(ctx, requestSize)
	if err != nil {
		return "", fmt.Errorf("alloc(%d): %w", requestSize, err)
	}
	requestPtr := results[0]
	defer dealloc.Call(ctx, requestPtr, requestSize)

	if !mem.Write(uint32(requestPtr), request) {
		return "", fmt.Errorf("writing request at %d (%d bytes): out of range (memory size %d)",
			requestPtr, requestSize, mem.Size())
	}

	results, err = flongRun.Call(ctx, requestPtr, requestSize)
	if err != nil {
		return "", fmt.Errorf("run: %w", err)
	}
	outcomePtr := results[0]
	defer dealloc.Call(ctx, outcomePtr, outcomeSize)

	o, err := readOutcome(mem, uint32(outcomePtr))
	if err != nil {
		return "", err
	}
	defer dealloc.Call(ctx, uint64(o.textPtr), uint64(o.textSize))

	raw, ok := mem.Read(o.textPtr, o.textSize)
	if !ok {
		return "", fmt.Errorf("reading result at %d (%d bytes): out of range", o.textPtr, o.textSize)
	}
	text := string(raw)

	if o.status != statusOK {
		return "", fmt.Errorf("%w: %s", ErrRefused, text)
	}
	return text, nil
}
