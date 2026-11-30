package typ_test

import (
	"encoding/json"
	"testing"

	"github.com/holon-sh/typ"
)

type generationCase struct{ input string }

func (c generationCase) run(t *testing.T) (map[string][]byte, error) {
	var request typ.GenerateRequest
	if err := json.Unmarshal([]byte(c.input), &request); err != nil {
		t.Fatal(err)
	}
	return typ.Generate(t.Context(), request)
}

func TestGenerateRejectsInvalidRequests(t *testing.T) {
	for _, test := range []struct{ name, patch string }{
		{"go-module-missing", `"target": "go", "go_module": ""`},
		{"app-newline", `"app": "marker\nimport os"`},
		{"binding-empty", `"contracts": {"": {"tools": []}}`},
		{"bad-target", `"target": "wasm"`},
		{"identity-empty", `"identity": {"name": "", "version": "1"}`},
		{"duplicate-tool", `"contracts": {"x": {"tools": [{"name":"read", "inputSchema":{"type":"object"}}, {"name":"read", "inputSchema":{"type":"object"}}]}}`},
		{"output-null", `"contracts": {"x": {"tools": [{"name":"read", "inputSchema":{"type":"object"}, "outputSchema":null}]}}`},
		{"duplicate-event", `"contracts": {"x": {"tools": [], "events": [{"name":"e", "inputSchema":{"type":"object"}, "payloadSchema":{}}, {"name":"e", "inputSchema":{"type":"object"}, "payloadSchema":{}}]}}`},
		{"duplicate-resource", `"contracts": {"x": {"tools": [], "resources": [{"uri":"r://a", "outputSchema":{}}, {"uri":"r://a", "outputSchema":{}}]}}`},
		{"unresolved-ref", `"contracts": {"x": {"tools": [{"name": "t", "inputSchema": {"type": "object", "properties": {"p": {"$ref": "#/nope"}}}}]}}`},
		{"external-ref-in-cycle", `"contracts": {"x": {"tools": [{"name": "t", "inputSchema": {"type": "object", "properties": {"p": {"$ref": "#/$defs/A"}}, "$defs": {"A": {"anyOf": [{"$ref": "/$defs/B"}]}, "B": {"$ref": "#/$defs/A"}}}}]}}`},
		{"schema-number", `"contracts": {"x": {"tools": [{"name": "t", "inputSchema": {"type": "object", "properties": {"p": 5}}}]}}`},
	} {
		t.Run(test.name, func(t *testing.T) {
			if _, err := (generationCase{input: `{"target": "node", "identity": {"name": "a", "version": "1"}, "app": "a", "go_module": "example.com/runtime", ` + test.patch + `}`}).run(t); err == nil {
				t.Fatal("accepted an invalid generation request")
			}
		})
	}
}
