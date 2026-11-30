package typ

import (
	"context"
	"encoding/json"
	"fmt"
	"slices"
	"sync"
	"testing"
)

func TestCallsGetTheirOwnAnswersAndLeaveNoBytesBehind(t *testing.T) {
	var calls sync.WaitGroup
	for caller := range 16 {
		calls.Go(func() {
			for round := range 8 {
				name := fmt.Sprintf("caller_%d_%d", caller, round)
				for _, call := range []struct {
					err  error
					want string
				}{
					{CheckTools([]Tool{{Name: name, Input: json.RawMessage(`{"type":`)}}), "json: error calling MarshalJSON for type *jsontext.Value: unexpected end of JSON input"},
					{run(context.Background(), "unknown", name, nil), "typ: module closed with exit_code(2): typ: malformed request at byte 11"},
					{CheckTools([]Tool{{Name: name, Input: json.RawMessage(`{"type":"string"}`)}}), name + ": inputSchema must have type object"},
				} {
					if got := fmt.Sprint(call.err); got != call.want {
						t.Errorf("%s: %q, want %q", name, got, call.want)
					}
				}
			}
		})
	}
	calls.Wait()
	idle.Lock()
	defer idle.Unlock()
	for _, w := range idle.free {
		memory := w.memory[:cap(w.memory)]
		if at := slices.IndexFunc(memory, func(b byte) bool { return b != 0 }); at >= 0 {
			t.Errorf("an idle workspace's memory holds byte %q at %d of %d", memory[at], at, len(memory))
		}
	}
}
