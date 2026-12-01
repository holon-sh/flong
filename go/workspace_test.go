package flong

import (
	"encoding/json"
	"fmt"
	"sync"
	"testing"
)

func TestCallsGetTheirOwnAnswers(t *testing.T) {
	var calls sync.WaitGroup
	for caller := range 16 {
		calls.Go(func() {
			for round := range 8 {
				name := fmt.Sprintf("caller_%d_%d", caller, round)
				if CheckTools([]json.RawMessage{json.RawMessage(`{"name":"` + name)}) == nil {
					t.Errorf("%s: a tool that cannot be encoded was checked", name)
				}
				want := name + ": inputSchema must have type object"
				if got := fmt.Sprint(CheckTools([]json.RawMessage{json.RawMessage(`{"name":"` + name + `","inputSchema":{"type":"string"}}`)})); got != want {
					t.Errorf("%s: %q, want %q", name, got, want)
				}
			}
		})
	}
	calls.Wait()
}
