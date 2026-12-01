package flong_test

import (
	"encoding/json"
	"fmt"
	"strings"
	"sync"
	"testing"

	flong "github.com/holon-sh/flong/go"
)

func TestCallsGetTheirOwnAnswers(t *testing.T) {
	var calls sync.WaitGroup
	for caller := range 16 {
		calls.Go(func() {
			for round := range 8 {
				name := fmt.Sprintf("caller_%d_%d", caller, round)
				if flong.Check([]json.RawMessage{json.RawMessage(`{"name":"` + name)}) == nil {
					t.Errorf("%s: a tool that cannot be encoded was checked", name)
				}
				refused := flong.Check([]json.RawMessage{json.RawMessage(`{"name":"` + name + `","inputSchema":{"type":"string"}}`)})
				if refused == nil || !strings.Contains(refused.Error(), name) {
					t.Errorf("%s: %v", name, refused)
				}
			}
		})
	}
	calls.Wait()
}
