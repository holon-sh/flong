package typ_test

import (
	"encoding/json"
	"fmt"
	"strings"
	"testing"

	typ "github.com/holon-sh/typr"
)

type generationCase struct{ input string }

func (c generationCase) run(t *testing.T) (map[string][]byte, error) {
	var request typ.GenerateRequest
	if err := json.Unmarshal([]byte(c.input), &request); err != nil {
		t.Fatal(err)
	}
	return typ.Generate(request)
}

func TestGenerateRejectsInvalidRequests(t *testing.T) {
	for _, test := range []struct{ name, patch string }{
		{"app-newline", `"app": "marker\nimport os"`},
		{"app-line-separator", `"app": "marker\u2028import os"`},
		{"app-blank", `"app": " \u3000 "`},
		{"binding-empty", `"contracts": {"": {"tools": []}}`},
		{"contract-null", `"contracts": {"x": null}`},
		{"bad-target", `"target": "wasm"`},
		{"identity-empty", `"identity": {"name": "", "version": "1"}`},
		{"identity-version-empty", `"identity": {"name": "a", "version": ""}`},
		{"own-tools-without-own", `"own_tools": {"tools": []}`},
		{"own-tools-for-browser", `"target": "browser", "own": "self", "own_tools": {"tools": []}`},
		{"own-app-also-dependency", `"own": "x", "own_tools": {"tools": []}, "contracts": {"x": {"tools": []}}`},
		{"tool-name-newline", `"contracts": {"x": {"tools": [{"name":"re\nad", "inputSchema":{"type":"object"}}]}}`},
		{"tool-name-nul", `"contracts": {"x": {"tools": [{"name":"re\u0000ad", "inputSchema":{"type":"object"}}]}}`},
		{"tool-name-too-long", `"contracts": {"x": {"tools": [{"name":"` + strings.Repeat("n", 1025) + `", "inputSchema":{"type":"object"}}]}}`},
		{"duplicate-tool", `"contracts": {"x": {"tools": [{"name":"read", "inputSchema":{"type":"object"}}, {"name":"read", "inputSchema":{"type":"object"}}]}}`},
		{"output-null", `"contracts": {"x": {"tools": [{"name":"read", "inputSchema":{"type":"object"}, "outputSchema":null}]}}`},
		{"event-input-untyped", `"contracts": {"x": {"tools": [], "events": [{"name":"e", "inputSchema":{"properties":{}}, "payloadSchema":{}}]}}`},
		{"duplicate-event", `"contracts": {"x": {"tools": [], "events": [{"name":"e", "inputSchema":{"type":"object"}, "payloadSchema":{}}, {"name":"e", "inputSchema":{"type":"object"}, "payloadSchema":{}}]}}`},
		{"resource-output-missing", `"contracts": {"x": {"tools": [], "resources": [{"uri":"r://a"}]}}`},
		{"duplicate-resource", `"contracts": {"x": {"tools": [], "resources": [{"uri":"r://a", "outputSchema":{}}, {"uri":"r://a", "outputSchema":{}}]}}`},
		{"unresolved-ref", `"contracts": {"x": {"tools": [{"name": "t", "inputSchema": {"type": "object", "properties": {"p": {"$ref": "#/nope"}}}}]}}`},
		{"external-ref-in-cycle", `"contracts": {"x": {"tools": [{"name": "t", "inputSchema": {"type": "object", "properties": {"p": {"$ref": "#/$defs/A"}}, "$defs": {"A": {"anyOf": [{"$ref": "/$defs/B"}]}, "B": {"$ref": "#/$defs/A"}}}}]}}`},
		{"schema-number", `"contracts": {"x": {"tools": [{"name": "t", "inputSchema": {"type": "object", "properties": {"p": 5}}}]}}`},
		{"schema-too-deep-through-ref", `"contracts": {"x": {"tools": [{"name": "t", "inputSchema": {"type": "object", "properties": {"direct": {"$ref": "#/$defs/D"}, "nested": ` + strings.Repeat(`{"type": "array", "items": `, 70) + `{"$ref": "#/$defs/D"}` + strings.Repeat(`}`, 70) + `}, "$defs": {"D": ` + strings.Repeat(`{"type": "array", "items": `, 70) + `{}` + strings.Repeat(`}`, 70) + `}}}]}}`},
	} {
		t.Run(test.name, func(t *testing.T) {
			if _, err := (generationCase{input: `{"target": "node", "identity": {"name": "a", "version": "1"}, "app": "a", ` + test.patch + `}`}).run(t); err == nil {
				t.Fatal("accepted an invalid generation request")
			}
		})
	}
}

func TestSchemasWithinTheLimitsGenerate(t *testing.T) {
	definitions := []string{`"Tree": {"type": "object", "properties": {"children": {"type": "array", "items": {"$ref": "#/$defs/Tree"}}}}`}
	for i := range 40 {
		next := fmt.Sprintf(`{"$ref": "#/$defs/L%d"}`, i+1)
		other := next
		if i == 39 {
			next, other = `{"$ref": "#/$defs/L0"}`, `{"$ref": "#/$defs/Tree"}`
		}
		definitions = append(definitions, fmt.Sprintf(`"L%d": {"type": "object", "properties": {"child": %s, "other": %s}}`, i, next, other))
	}
	chain := `{"type": "object", "properties": {"root": {"$ref": "#/$defs/L0"}}, "$defs": {` + strings.Join(definitions, ", ") + `}}`
	arrays := func(depth int, items string) string {
		return strings.Repeat(`{"type": "array", "items": `, depth) + items + strings.Repeat(`}`, depth)
	}
	deep := `{"type": "object", "properties": {"a": {"$ref": "#/$defs/Bridge"}, "z": ` + arrays(64, `{"$ref": "#/$defs/Bridge"}`) + `}, "$defs": {
		"Bridge": {"type": "object", "properties": {"node": {"$ref": "#/$defs/Node"}}},
		"Node": {"type": "object", "properties": {"next": ` + arrays(64, `{"$ref": "#/$defs/Node"}`) + `}}}}`
	for _, schema := range []string{chain, deep} {
		if _, err := (generationCase{input: `{"target": "node", "identity": {"name": "a", "version": "1"}, "app": "a", "contracts": {"x": {"tools": [{"name": "t", "inputSchema": ` + schema + `}]}}}`}).run(t); err != nil {
			t.Fatal(err)
		}
	}
}

func TestCheckToolsHoldsNamesToTheMCPRule(t *testing.T) {
	for _, test := range []struct {
		name  string
		valid bool
	}{
		{"", false},
		{"re\nad", false},
		{"re\rad", false},
		{"re\x00ad", false},
		{strings.Repeat("n", 1025), false},
		{strings.Repeat("n", 1024), true},
		{"a\tb\u2028c", true},
	} {
		err := typ.CheckTools([]typ.Tool{{Name: test.name, Input: json.RawMessage(`{"type": "object"}`)}})
		if (err == nil) != test.valid {
			t.Errorf("CheckTools(%.20q) = %v, want valid %v", test.name, err, test.valid)
		}
	}
}
