package typ

import (
	"bytes"
	"context"
	_ "embed"
	"encoding/json"
	"flag"
	"fmt"
	"math"
	"os"
	"strings"
	"sync"
	"testing"

	"github.com/tetratelabs/wazero/api"
	"github.com/tetratelabs/wazero/experimental"
)

var update = flag.Bool("update", false, "rewrite testdata/costs.txt and the examples' answers with what the module returns")

//go:embed testdata/kitchen-sink.json
var kitchenSink []byte

var invocations uint64

var counting = sync.OnceValues(func() (engine, error) {
	count := experimental.FunctionListenerFunc(func(context.Context, api.Module, api.FunctionDefinition, []uint64, experimental.StackIterator) {
		invocations++
	})
	return compile(experimental.WithFunctionListenerFactory(context.Background(), experimental.FunctionListenerFactoryFunc(func(api.FunctionDefinition) experimental.FunctionListener {
		return count
	})))
})

type cost struct{ calls, memory uint64 }

func measure(t *testing.T, call func() error) cost {
	t.Helper()
	listening, err := counting()
	if err != nil {
		t.Fatal(err)
	}
	engines := compiled
	compiled = func() (engine, error) { return listening, nil }
	idle = workspaces{}
	w := idle.take()
	idle.put(w)
	invocations = 0
	err = call()
	compiled = engines
	if err != nil {
		t.Fatal(err)
	}
	return cost{invocations, uint64(len(w.memory))}
}

func document(contract *Contract) *Metadata {
	return &Metadata{Identity: Identity{Name: "a", Version: "1"}, Schema: contract}
}

func generate(target Target) func(*Contract) error {
	return func(contract *Contract) error {
		_, err := Generate(GenerateRequest{Target: target, Identity: Identity{Name: "a", Version: "1"}, App: "a", Contracts: map[string]*Contract{"x": contract}})
		return err
	}
}

var kinds = []struct {
	name string
	call func(*Contract) error
}{
	{"node", generate(TargetNode)},
	{"browser", generate(TargetBrowser)},
	{"python", generate(TargetPython)},
	{"go", generate(TargetGo)},
	{"check", func(contract *Contract) error { return CheckTools(contract.Tools) }},
	{"parse", func(contract *Contract) error {
		data, err := json.Marshal(document(contract))
		if err == nil {
			_, err = ParseMetadata(data)
		}
		return err
	}},
	{"same", func(contract *Contract) error { _, err := SameContract(contract, contract); return err }},
	{"changes", func(contract *Contract) error { _, err := Changes(document(contract), document(contract)); return err }},
}

func object(fields string) string {
	return `{"type":"object","properties":{` + fields + `}}`
}

func tools(n int, schema func(i int) string) *Contract {
	contract := &Contract{}
	for i := range n {
		contract.Tools = append(contract.Tools, Tool{Name: fmt.Sprintf("t%d", i), Input: json.RawMessage(schema(i))})
	}
	return contract
}

func tool(schema string) *Contract {
	return tools(1, func(int) string { return schema })
}

func definitions(n int, definition func(i int) string) *Contract {
	entries := make([]string, n)
	for i := range entries {
		entries[i] = fmt.Sprintf(`"D%d":%s`, i, definition(i))
	}
	return tool(`{"type":"object","properties":{"root":{"$ref":"#/$defs/D0"}},"$defs":{` + strings.Join(entries, ",") + `}}`)
}

func reference(i int) string { return fmt.Sprintf(`{"$ref":"#/$defs/D%d"}`, i) }

type shape struct {
	name     string
	sizes    [2]int
	contract func(n int) *Contract
}

var shapes = []shape{
	{"kitchen-sink", [2]int{4, 16}, func(n int) *Contract {
		contract := &Contract{}
		for i := range n {
			var copy Contract
			if err := json.Unmarshal(kitchenSink, &copy); err != nil {
				panic(err)
			}
			for _, tool := range copy.Tools {
				tool.Name = fmt.Sprintf("%s-%d", tool.Name, i)
				contract.Tools = append(contract.Tools, tool)
			}
			for _, resource := range copy.Resources {
				resource.URI = fmt.Sprintf("%s/%d", resource.URI, i)
				contract.Resources = append(contract.Resources, resource)
			}
			for _, event := range copy.Events {
				event.Name = fmt.Sprintf("%s-%d", event.Name, i)
				contract.Events = append(contract.Events, event)
			}
		}
		return contract
	}},
	{"tools", [2]int{256, 1024}, func(n int) *Contract {
		return tools(n, func(int) string { return object(`"id":{"type":"string"},"count":{"type":"integer"}`) })
	}},
	{"names", [2]int{128, 512}, func(n int) *Contract {
		return tools(n, func(i int) string {
			return object(fmt.Sprintf(`"item":{"title":"Item","type":"object","properties":{"v":{"const":%d}}}`, i))
		})
	}},
	{"enum", [2]int{256, 1024}, func(n int) *Contract {
		values := make([]string, n)
		for i := range values {
			values[i] = fmt.Sprintf(`"v%d"`, i)
		}
		return tool(object(`"e":{"enum":[` + strings.Join(values, ",") + `]}`))
	}},
	{"depth", [2]int{30, 120}, func(n int) *Contract {
		return tool(strings.Repeat(`{"type":"object","properties":{"n":`, n) + `{"type":"string"}` + strings.Repeat(`}}`, n))
	}},
	{"references", [2]int{3, 12}, func(n int) *Contract {
		return definitions(n, func(i int) string {
			return object(`"child":` + reference((i+1)%n) + `,"other":` + reference((i+1)%n))
		})
	}},
	{"cycle", [2]int{8, 32}, func(n int) *Contract {
		return definitions(n, func(int) string {
			fields := make([]string, n)
			for j := range fields {
				fields[j] = fmt.Sprintf(`"f%d":%s`, j, reference(j))
			}
			return object(strings.Join(fields, ","))
		})
	}},
}

const (
	superlinear        = 1.5
	memoryPerInputByte = 128
)

func TestCosts(t *testing.T) {
	size := func(contract *Contract) float64 {
		data, err := json.Marshal(contract)
		if err != nil {
			t.Fatal(err)
		}
		return float64(len(data))
	}
	base := tool(`{"type":"object"}`)
	lines := []string{"shape call size calls memory"}
	bases := make([]cost, len(kinds))
	for i, kind := range kinds {
		bases[i] = measure(t, func() error { return kind.call(base) })
		lines = append(lines, fmt.Sprintf("base %s 1 %d %d", kind.name, bases[i].calls, bases[i].memory))
	}
	for _, shape := range shapes {
		small, large := shape.contract(shape.sizes[0]), shape.contract(shape.sizes[1])
		sizes := [3]float64{size(base), size(small), size(large)}
		for i, kind := range kinds {
			costs := [3]cost{bases[i], measure(t, func() error { return kind.call(small) }), measure(t, func() error { return kind.call(large) })}
			exponent := math.Log(float64(costs[2].calls-costs[0].calls)/float64(costs[1].calls-costs[0].calls)) / math.Log((sizes[2]-sizes[0])/(sizes[1]-sizes[0]))
			if exponent >= superlinear {
				t.Errorf("%s %s: calls grow as input^%.2f: %v", shape.name, kind.name, exponent, costs)
			}
			if perByte := float64(costs[2].memory-costs[0].memory) / (sizes[2] - sizes[0]); perByte > memoryPerInputByte {
				t.Errorf("%s %s: memory takes %.0f bytes per input byte: %v", shape.name, kind.name, perByte, costs)
			}
			lines = append(lines, fmt.Sprintf("%s %s %d %d %d", shape.name, kind.name, shape.sizes[1], costs[2].calls, costs[2].memory))
		}
	}
	golden(t, "testdata/costs.txt", []byte(strings.Join(lines, "\n")+"\n"))
}

func golden(t *testing.T, path string, got []byte) {
	t.Helper()
	if *update {
		if err := os.WriteFile(path, got, 0o644); err != nil {
			t.Fatal(err)
		}
		return
	}
	want, err := os.ReadFile(path)
	if err != nil {
		t.Fatal(err)
	}
	if !bytes.Equal(got, want) {
		t.Errorf("%s differs; rerun with -update and explain the change:\n%s", path, got)
	}
}
