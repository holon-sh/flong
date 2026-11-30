package typ

import (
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
				if CheckTools([]Tool{{Name: name, Input: json.RawMessage(`{"type":`)}}) == nil {
					t.Errorf("%s: a tool whose schema cannot be encoded was checked", name)
				}
				want := name + ": inputSchema must have type object"
				if got := fmt.Sprint(CheckTools([]Tool{{Name: name, Input: json.RawMessage(`{"type":"string"}`)}})); got != want {
					t.Errorf("%s: %q, want %q", name, got, want)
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
