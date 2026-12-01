package flong

import (
	"context"
	"encoding/json"
	"fmt"
	"maps"
	"math"
	"os"
	"strings"
	"sync"
	"testing"

	"github.com/tetratelabs/wazero/api"
	"github.com/tetratelabs/wazero/experimental"
)

var invocations, peak uint64

var counting = sync.OnceValues(func() (engine, error) {
	count := experimental.FunctionListenerFunc(func(_ context.Context, module api.Module, _ api.FunctionDefinition, _ []uint64, _ experimental.StackIterator) {
		invocations++
		peak = max(peak, uint64(module.Memory().Size()))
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
	invocations, peak = 0, 0
	err = call()
	compiled = engines
	if err != nil {
		t.Fatal(err)
	}
	return cost{invocations, peak}
}

func generate(target Target) func([]json.RawMessage) error {
	return func(tools []json.RawMessage) error {
		_, err := Generate(GenerateRequest{Target: target, Name: "a", Tools: tools})
		return err
	}
}

var kinds = []struct {
	name               string
	call               func([]json.RawMessage) error
	memoryPerInputByte float64
}{
	{"typescript", generate(TargetTypeScript), 128},
	{"python", generate(TargetPython), 128},
	{"go", generate(TargetGo), 128},
	{"check", Check, 4},
}

func object(fields string) string {
	return `{"type":"object","properties":{` + fields + `}}`
}

func tools(n int, schema func(i int) string) []json.RawMessage {
	listed := make([]json.RawMessage, n)
	for i := range listed {
		listed[i] = json.RawMessage(fmt.Sprintf(`{"name":"t%d","inputSchema":%s}`, i, schema(i)))
	}
	return listed
}

func tool(schema string) []json.RawMessage {
	return tools(1, func(int) string { return schema })
}

func definitions(n int, definition func(i int) string) []json.RawMessage {
	entries := make([]string, n)
	for i := range entries {
		entries[i] = fmt.Sprintf(`"D%d":%s`, i, definition(i))
	}
	return tool(`{"type":"object","properties":{"root":{"$ref":"#/$defs/D0"}},"$defs":{` + strings.Join(entries, ",") + `}}`)
}

func reference(i int) string { return fmt.Sprintf(`{"$ref":"#/$defs/D%d"}`, i) }

type shape struct {
	name  string
	sizes [2]int
	tools func(n int) []json.RawMessage
}

var shapes = []shape{
	{"kitchen-sink", [2]int{4, 16}, func(n int) []json.RawMessage {
		kitchenSink, err := os.ReadFile("../testdata/kitchen-sink.json")
		if err != nil {
			panic(err)
		}
		var listed []map[string]json.RawMessage
		if err := json.Unmarshal(kitchenSink, &listed); err != nil {
			panic(err)
		}
		var repeated []json.RawMessage
		for range n {
			for _, tool := range listed {
				renamed := maps.Clone(tool)
				renamed["name"] = json.RawMessage(fmt.Sprintf(`"tool-%d"`, len(repeated)))
				data, err := json.Marshal(renamed)
				if err != nil {
					panic(err)
				}
				repeated = append(repeated, data)
			}
		}
		return repeated
	}},
	{"tools", [2]int{256, 1024}, func(n int) []json.RawMessage {
		return tools(n, func(int) string { return object(`"id":{"type":"string"},"count":{"type":"integer"}`) })
	}},
	{"names", [2]int{128, 512}, func(n int) []json.RawMessage {
		return tools(n, func(i int) string {
			return object(fmt.Sprintf(`"item":{"title":"Item","type":"object","properties":{"v":{"const":%d}}}`, i))
		})
	}},
	{"enum", [2]int{256, 1024}, func(n int) []json.RawMessage {
		values := make([]string, n)
		for i := range values {
			values[i] = fmt.Sprintf(`"v%d"`, i)
		}
		return tool(object(`"e":{"enum":[` + strings.Join(values, ",") + `]}`))
	}},
	{"types", [2]int{4096, 16384}, func(n int) []json.RawMessage {
		return tool(`{"type":[` + strings.Repeat(`"string",`, n) + `"string"],"type":"object"}`)
	}},
	{"unread", [2]int{4096, 16384}, func(n int) []json.RawMessage {
		return []json.RawMessage{json.RawMessage(`{"name":"t","inputSchema":{"type":"object"},"_meta":{"a":[` + strings.Repeat("1,", n) + `1]}}`)}
	}},
	{"identifier", [2]int{256, 1024}, func(n int) []json.RawMessage {
		fields := make([]string, n)
		for i := range fields {
			fields[i] = fmt.Sprintf(`"f%d":{}`, i)
		}
		return tool(object(`"` + strings.Repeat("a", 100*n) + `":{},` + strings.Join(fields, ",")))
	}},
	{"depth", [2]int{30, 120}, func(n int) []json.RawMessage {
		return tool(strings.Repeat(`{"type":"object","properties":{"n":`, n) + `{"type":"string"}` + strings.Repeat(`}}`, n))
	}},
	{"references", [2]int{3, 12}, func(n int) []json.RawMessage {
		return definitions(n, func(i int) string {
			return object(`"child":` + reference((i+1)%n) + `,"other":` + reference((i+1)%n))
		})
	}},
	{"uses", [2]int{64, 256}, func(n int) []json.RawMessage {
		values, fields := make([]string, n), make([]string, n)
		for i := range n {
			values[i] = fmt.Sprintf(`"v%d"`, i)
			fields[i] = fmt.Sprintf(`"p%d":%s`, i, reference(0))
		}
		return tool(`{"type":"object","properties":{` + strings.Join(fields, ",") + `},"$defs":{"D0":{"enum":[` + strings.Join(values, ",") + `]}}}`)
	}},
	{"extensions", [2]int{4, 16}, func(n int) []json.RawMessage {
		return definitions(n, func(i int) string {
			base := object(`"id":{"type":"string"}`)
			if i+1 < n {
				base = reference(i + 1)
			}
			extended := `{"allOf":[` + base + `,` + object(`"more":{"type":"string"}`) + `]}`
			return object(`"a":` + extended + `,"b":` + extended)
		})
	}},
	{"cycle", [2]int{8, 32}, func(n int) []json.RawMessage {
		return definitions(n, func(int) string {
			fields := make([]string, n)
			for j := range fields {
				fields[j] = fmt.Sprintf(`"f%d":%s`, j, reference(j))
			}
			return object(strings.Join(fields, ","))
		})
	}},
}

const superlinear = 1.5

func TestCosts(t *testing.T) {
	size := func(tools []json.RawMessage) float64 {
		data, err := json.Marshal(tools)
		if err != nil {
			t.Fatal(err)
		}
		return float64(len(data))
	}
	base := tool(`{"type":"object"}`)
	bases := make([]cost, len(kinds))
	for i, kind := range kinds {
		bases[i] = measure(t, func() error { return kind.call(base) })
	}
	for _, shape := range shapes {
		small, large := shape.tools(shape.sizes[0]), shape.tools(shape.sizes[1])
		sizes := [3]float64{size(base), size(small), size(large)}
		for i, kind := range kinds {
			costs := [3]cost{bases[i], measure(t, func() error { return kind.call(small) }), measure(t, func() error { return kind.call(large) })}
			exponent := math.Log(float64(costs[2].calls-costs[0].calls)/float64(costs[1].calls-costs[0].calls)) / math.Log((sizes[2]-sizes[0])/(sizes[1]-sizes[0]))
			if exponent >= superlinear {
				t.Errorf("%s %s: calls grow as input^%.2f: %v", shape.name, kind.name, exponent, costs)
			}
			if perByte := float64(costs[2].memory-costs[0].memory) / (sizes[2] - sizes[0]); perByte > kind.memoryPerInputByte {
				t.Errorf("%s %s: memory takes %.0f bytes per input byte: %v", shape.name, kind.name, perByte, costs)
			}
		}
	}
}
