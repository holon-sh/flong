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
				for _, fault := range []error{
					CheckTools([]Tool{{Name: name, Input: json.RawMessage(`{"type":`)}}),
					run(context.Background(), "unknown", name, nil),
				} {
					if fault == nil {
						t.Errorf("%s: a call that cannot complete returned no error", name)
					}
				}
				if err := CheckTools([]Tool{{Name: name, Input: json.RawMessage(`{"type":"object"}`)}}); err != nil {
					t.Errorf("%s: a valid tool is refused: %v", name, err)
				}
				if err, want := CheckTools([]Tool{{Name: name, Input: json.RawMessage(`{"type":"string"}`)}}), name+": inputSchema must have type object"; err == nil || err.Error() != want {
					t.Errorf("%s: refusal %v, want %q", name, err, want)
				}
			}
		})
	}
	calls.Wait()
	idle.Lock()
	defer idle.Unlock()
	for _, w := range idle.free {
		for _, held := range [][]byte{w.memory[:cap(w.memory)], w.request.AvailableBuffer(), w.stdout.AvailableBuffer(), w.stderr.AvailableBuffer()} {
			if at := slices.IndexFunc(held[:cap(held)], func(b byte) bool { return b != 0 }); at >= 0 {
				t.Errorf("an idle workspace holds byte %q at %d of %d", held[:cap(held)][at], at, cap(held))
			}
		}
	}
}
