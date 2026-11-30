package difftest

import (
	"encoding/json"
	"errors"
	"fmt"
	"maps"
	"os"
	"slices"
	"strings"
	"testing"

	"github.com/holon-sh/cli/pkg/mcpcontract"
	"github.com/holon-sh/cli/pkg/mcptype"
	"github.com/holon-sh/typ"
)

func fixture(t testing.TB, name string) string {
	t.Helper()
	data, err := os.ReadFile(name)
	if err != nil {
		t.Fatal(err)
	}
	return string(data)
}

func message(err error) string {
	if err == nil {
		return "<nil>"
	}
	return err.Error()
}

func sameError(want, got error) string {
	if message(want) != message(got) {
		return fmt.Sprintf("error %q, want %q", message(got), message(want))
	}
	return ""
}

func firstDifference(want, got string) string {
	wantLines, gotLines := strings.Split(want, "\n"), strings.Split(got, "\n")
	for i := range max(len(wantLines), len(gotLines)) {
		var w, g string
		if i < len(wantLines) {
			w = wantLines[i]
		}
		if i < len(gotLines) {
			g = gotLines[i]
		}
		if w != g {
			return fmt.Sprintf("line %d:\n  want %q\n  got  %q", i+1, w, g)
		}
	}
	return "equal lines, different bytes"
}

func sameFiles(want, got map[string][]byte) string {
	paths := slices.Sorted(maps.Keys(want))
	if gotPaths := slices.Sorted(maps.Keys(got)); !slices.Equal(paths, gotPaths) {
		return fmt.Sprintf("files %q, want %q", gotPaths, paths)
	}
	for _, path := range paths {
		if string(want[path]) != string(got[path]) {
			return fmt.Sprintf("%s differs at %s", path, firstDifference(string(want[path]), string(got[path])))
		}
	}
	return ""
}

var targets = []string{"", "node", "browser", "python", "go"}

func sameGeneration(t *testing.T, request []byte) {
	t.Helper()
	for _, target := range targets {
		var want mcptype.GenerateRequest
		var got typ.GenerateRequest
		if err := errors.Join(json.Unmarshal(request, &want), json.Unmarshal(request, &got)); err != nil {
			t.Fatal(err)
		}
		if target != "" {
			want.Target, got.Target = target, target
		}
		wantFiles, wantErr := mcptype.Generate(t.Context(), want)
		gotFiles, gotErr := typ.Generate(t.Context(), got)
		difference := sameError(wantErr, gotErr)
		if difference == "" {
			difference = sameFiles(wantFiles, gotFiles)
		}
		if difference != "" {
			t.Errorf("target %q: %s", want.Target, difference)
		}
	}
}

func notebookTools() string {
	problem := `"Problem":{"type":"object","required":["title"],"properties":{"title":{"type":"string"},"detail":{"type":"string"}}}`
	params := `"NotebookParams":{"type":"object","required":["path"],"properties":{"path":{"type":"string"}}}`
	headers := `"headers":{"type":"object","properties":{"if-match":{"type":"string"}}}`
	reply := func(body string, defs ...string) string {
		return `{"anyOf":[{"type":"object","required":["status","body"],"properties":{"status":{"const":200},"body":` + body + `}},` +
			`{"type":"object","required":["status","body"],"properties":{"status":{"type":"integer","minimum":400},"body":{"$ref":"#/$defs/Problem"}}}],` +
			`"$defs":{` + strings.Join(append(defs, problem), ",") + `}}`
	}
	mutation := func(body ...string) string {
		properties := []string{`"params":{"$ref":"#/$defs/NotebookParams"}`, headers}
		defs := []string{params}
		if len(body) > 0 {
			properties = append(properties, `"body":{"$ref":"#/$defs/SaveRequest"}`)
			defs = append(defs, `"SaveRequest":{"type":"object","required":["content"],"properties":{"content":{"type":"string"}}}`)
		}
		return `{"type":"object","additionalProperties":false,"properties":{` + strings.Join(properties, ",") + `},"$defs":{` + strings.Join(defs, ",") + `}}`
	}
	tool := func(name, input, output string) string {
		return `{"name":"` + name + `","inputSchema":` + input + `,"outputSchema":` + output + `}`
	}
	notebook := `"Notebook":{"type":"object","properties":{"path":{"type":"string"}}}`
	return `{"tools":[` + strings.Join([]string{
		tool("autosave", mutation("SaveRequest"), reply(`{"$ref":"#/$defs/Notebook"}`, notebook)),
		tool("notebook_create", `{"type":"object","properties":{"body":{"$ref":"#/$defs/CreateRequest"}},"$defs":{"CreateRequest":{"type":"object","properties":{"name":{"type":"string"}}}}}`, reply(`{"type":"null"}`)),
		tool("notebook_delete", mutation(), reply(`{"type":"null"}`)),
		tool("notebook_save", mutation("SaveRequest"), reply(`{"$ref":"#/$defs/Notebook"}`, notebook)),
		tool("notebook_save_as", mutation("SaveRequest"), reply(`{"$ref":"#/$defs/Notebook"}`, notebook)),
	}, ",") + `]}`
}

func TestGenerationMatchesCLI(t *testing.T) {
	kitchenSink, orders, nested := fixture(t, "../testdata/kitchen-sink.json"), fixture(t, "../testdata/orders.json"), fixture(t, "../testdata/nested-types.json")
	identity := `"identity": {"name": "checkout", "version": "1.0.0"}, "app": "checkout", "go_module": "example.com/runtime", "requires": {"orders": {"name": "orders", "version": "1.0.0"}}`
	dependencies := `"contracts": {"orders": ` + orders + `, "with-hyphen": ` + orders + `, "mysql": ` + nested + `, "empty": {"tools": []}, "schemas": ` + kitchenSink + `}`
	invalid := `{"target": "node", "identity": {"name": "a", "version": "1"}, "app": "a", "go_module": "example.com/runtime", `
	for name, request := range map[string]string{
		"kitchen sink":        `{` + identity + `, ` + dependencies + `}`,
		"own tools":           `{` + identity + `, ` + dependencies + `, "own": "self", "own_tools": ` + kitchenSink + `}`,
		"own browser app":     `{` + identity + `, "contracts": {"orders": ` + orders + `}, "own": "orders"}`,
		"own app dependency":  `{` + identity + `, "contracts": {"orders": ` + orders + `}, "own": "orders", "own_tools": {"tools": []}}`,
		"runtime identity":    `{"identity": {"name": "a'b\"\\\n\r\t\u0000\u001f\u007fé😀  ", "version": "1"}, "requires": {"orders": {"name": "example.com/orders", "version": "1.0.0"}}, "app": "shop", "go_module": "example.com/runtime", "contracts": {"orders": ` + orders + `}}`,
		"python own":          `{"identity": {"name": "a'b\"\\\n\r\t\u0000\u001f\u007fé😀 ", "version": "1"}, "app": "caller", "own": "daily-digest", "own_tools": {"tools": [{"name": "status", "inputSchema": {"type": "object"}}]}}`,
		"notebooks":           `{` + identity + `, "contracts": {"notebooks": ` + notebookTools() + `}}`,
		"go-module-missing":   invalid + `"target": "go", "go_module": ""}`,
		"app-newline":         invalid + `"app": "marker\nimport os"}`,
		"binding-empty":       invalid + `"contracts": {"": {"tools": []}}}`,
		"bad-target":          invalid + `"target": "wasm"}`,
		"identity-empty":      invalid + `"identity": {"name": "", "version": "1"}}`,
		"duplicate-tool":      invalid + `"contracts": {"x": {"tools": [{"name":"read", "inputSchema":{"type":"object"}}, {"name":"read", "inputSchema":{"type":"object"}}]}}}`,
		"output-null":         invalid + `"contracts": {"x": {"tools": [{"name":"read", "inputSchema":{"type":"object"}, "outputSchema":null}]}}}`,
		"duplicate-event":     invalid + `"contracts": {"x": {"tools": [], "events": [{"name":"e", "inputSchema":{"type":"object"}, "payloadSchema":{}}, {"name":"e", "inputSchema":{"type":"object"}, "payloadSchema":{}}]}}}`,
		"duplicate-resource":  invalid + `"contracts": {"x": {"tools": [], "resources": [{"uri":"r://a", "outputSchema":{}}, {"uri":"r://a", "outputSchema":{}}]}}}`,
		"unresolved-ref":      invalid + `"contracts": {"x": {"tools": [{"name": "t", "inputSchema": {"type": "object", "properties": {"p": {"$ref": "#/nope"}}}}]}}}`,
		"external-ref":        invalid + `"contracts": {"x": {"tools": [{"name": "t", "inputSchema": {"type": "object", "properties": {"p": {"$ref": "#/$defs/A"}}, "$defs": {"A": {"anyOf": [{"$ref": "/$defs/B"}]}, "B": {"$ref": "#/$defs/A"}}}}]}}}`,
		"schema-number":       invalid + `"contracts": {"x": {"tools": [{"name": "t", "inputSchema": {"type": "object", "properties": {"p": 5}}}]}}}`,
		"resource-missing":    invalid + `"contracts": {"x": {"tools": [], "resources": [{"uri":"r://a"}]}}}`,
		"event-schema-null":   invalid + `"contracts": {"x": {"tools": [], "events": [{"name":"e", "inputSchema":null, "payloadSchema":{}}]}}}`,
		"contract-null":       invalid + `"contracts": {"x": null}}`,
		"app-separator":       invalid + `"app": "a\u2028b"}`,
		"app-space":           invalid + `"app": " \u3000 "}`,
		"own-tools-no-own":    invalid + `"own_tools": {"tools": []}}`,
		"unknown-target-utf8": invalid + `"target": "\u00e9\u0007\u2028"}`,
	} {
		t.Run(name, func(t *testing.T) {
			sameGeneration(t, []byte(request))
		})
	}
}

func TestEveryCodePointIsQuotedAsCLIQuotesIt(t *testing.T) {
	var runes []rune
	for r := rune(0); r <= 0x10FFFF; r++ {
		if r < 0xD800 || r > 0xDFFF {
			runes = append(runes, r)
		}
	}
	contracts := map[string]any{}
	for chunk := range slices.Chunk(runes, 0x4000) {
		contracts[string(chunk)] = map[string]any{"tools": []any{}}
	}
	identity := string(runes[:0x10000])
	request, err := json.Marshal(map[string]any{
		"identity": map[string]string{"name": identity, "version": string(runes[0x10000:0x20000])},
		"requires": map[string]any{string(runes[0x20000:0x30000]): map[string]string{"name": identity, "version": "1"}},
		"app":      "codepoints", "go_module": string(runes[0x30000:0x30100]), "contracts": contracts,
	})
	if err != nil {
		t.Fatal(err)
	}
	sameGeneration(t, request)
}

func TestContractRulesMatchCLI(t *testing.T) {
	kitchenSink, orders := fixture(t, "../testdata/kitchen-sink.json"), fixture(t, "../testdata/orders.json")
	digest := "sha256:" + strings.Repeat("0a", 32)
	for name, document := range map[string]string{
		"kitchen sink":     `{"identity": {"name": "a", "version": "1"}, "schema": ` + kitchenSink + `, "requires": {"orders": "` + digest + `"}}`,
		"no schema":        `{"identity": {"name": "a", "version": "1"}}`,
		"identity":         `{"identity": {"name": "a", "version": ""}}`,
		"alias":            `{"identity": {"name": "a", "version": "1"}, "requires": {"": "` + digest + `"}}`,
		"digest":           `{"identity": {"name": "a", "version": "1"}, "requires": {"x": "sha256:` + strings.Repeat("A", 64) + `"}}`,
		"sha512":           `{"identity": {"name": "a", "version": "1"}, "requires": {"x": "sha512:` + strings.Repeat("0", 128) + `"}}`,
		"unknown member":   `{"identity": {"name": "a", "version": "1"}, "extra": 1}`,
		"duplicate member": `{"identity": {"name": "a", "version": "1"}, "schema": {"tools": [], "tools": []}}`,
		"invalid utf-8":    "{\"identity\": {\"name\": \"a\xffb\", \"version\": \"1\"}, \"schema\": {\"tools\": [{\"name\": \"t\xfe\", \"inputSchema\": {\"type\": \"object\", \"properties\": {\"k\xfd\": {\"const\": \"v\xe2\x82\"}}}}]}}",
		"tool name":        `{"identity": {"name": "a", "version": "1"}, "schema": {"tools": [{"name": "bad\nname\u00e9", "inputSchema": {"type": "object"}}]}}`,
		"resource":         `{"identity": {"name": "a", "version": "1"}, "schema": {"tools": [], "resources": [{"uri": "r://a"}]}}`,
		"event type":       `{"identity": {"name": "a", "version": "1"}, "schema": {"tools": [], "events": [{"name": "e", "inputSchema": {"Type": "object"}, "payloadSchema": {}}]}}`,
		"syntax":           `{"identity": {"name": "a", "version": "1"`,
		"orders":           `{"identity": {"name": "a", "version": "1"}, "schema": ` + orders + `}`,
	} {
		t.Run(name, func(t *testing.T) {
			sameDocument(t, []byte(document))
		})
	}
}

func sameDocument(t *testing.T, data []byte) {
	t.Helper()
	want, wantErr := mcptype.ParseMetadata(data)
	got, gotErr := typ.ParseMetadata(data)
	if wantErr != nil {
		wantErr = errors.New(strings.ReplaceAll(wantErr.Error(), "mcpcontract.", "typ."))
	}
	if difference := sameError(wantErr, gotErr); difference != "" {
		t.Errorf("ParseMetadata: %s", difference)
	}
	wantJSON, gotJSON := mustJSON(t, want), mustJSON(t, got)
	if string(wantJSON) != string(gotJSON) {
		t.Errorf("ParseMetadata decoded %s, want %s", gotJSON, wantJSON)
	}
	if want == nil || want.Schema == nil {
		return
	}
	var wantTools []mcpcontract.Tool
	var gotTools []typ.Tool
	if err := errors.Join(json.Unmarshal(mustJSON(t, want.Schema.Tools), &wantTools), json.Unmarshal(mustJSON(t, got.Schema.Tools), &gotTools)); err != nil {
		t.Fatal(err)
	}
	var wantCheck error
	for _, tool := range wantTools {
		if wantCheck = mcptype.CheckTool(tool); wantCheck != nil {
			break
		}
	}
	if difference := sameError(wantCheck, typ.CheckTools(gotTools)); difference != "" {
		t.Errorf("CheckTools: %s", difference)
	}
}

func mustJSON(t testing.TB, value any) []byte {
	t.Helper()
	data, err := json.Marshal(value)
	if err != nil {
		t.Fatal(err)
	}
	return data
}

func TestDeepNestingMatchesCLI(t *testing.T) {
	nest := func(open, inner, close string, depth int) string {
		return strings.Repeat(open, depth) + inner + strings.Repeat(close, depth)
	}
	for name, schema := range map[string]string{
		"objects at the limit": nest(`{"type":"object","properties":{"n":`, `{"type":"string"}`, `}}`, 128),
		"objects past it":      nest(`{"type":"object","properties":{"n":`, `{"type":"string"}`, `}}`, 129),
		"arrays":               nest(`{"type":"array","items":`, `{"type":"string"}`, `}`, 9980),
		"objects":              nest(`{"type":"object","properties":{"n":`, `{"type":"string"}`, `}}`, 4990),
		"unions":               nest(`{"anyOf":[{"type":"null"},`, `{"type":"string"}`, `]}`, 4990),
		"constant":             `{"const":` + nest("[", "1", "]", 9980) + `}`,
		"negations":            nest(`{"not":`, `{"type":"string","description":"x"}`, `}`, 9970),
		"enumeration":          `{"enum":[` + nest("[", "1", "]", 9970) + `,2]}`,
		"constant object":      `{"const":` + nest(`{"a":`, "1", "}", 9980) + `}`,
		"enumerated objects":   `{"enum":[` + nest(`{"a":`, "1", "}", 9970) + `,{"b":2}]}`,
		"properties":           nest(`{"properties":{"a":`, `{}`, `}}`, 4990),
	} {
		t.Run(name, func(t *testing.T) {
			contract := `{"tools":[{"name":"t","inputSchema":{"type":"object","properties":{"p":` + schema + `}},"outputSchema":` + schema + `}],"resources":[{"uri":"r://x","outputSchema":` + schema + `}]}`
			sameGeneration(t, []byte(`{"identity":{"name":"a","version":"1"},"app":"a","go_module":"example.com/runtime","contracts":{"x":`+contract+`}}`))
			document := []byte(`{"identity":{"name":"a","version":"1"},"schema":` + contract + `}`)
			sameDocument(t, document)
			var want mcpcontract.Metadata
			var got typ.Metadata
			if err := errors.Join(json.Unmarshal(document, &want), json.Unmarshal(document, &got)); err != nil {
				t.Fatal(err)
			}
			wantChanges, wantErr := mcptype.Changes(&want, &want)
			gotChanges, gotErr := typ.Changes(&got, &got)
			if difference := sameError(wantErr, gotErr); difference != "" || strings.Join(wantChanges, "\n") != strings.Join(gotChanges, "\n") {
				t.Errorf("Changes: %s %q, want %q", difference, gotChanges, wantChanges)
			}
			wantSame, wantErr := mcptype.SameContract(want.Schema, want.Schema)
			gotSame, gotErr := typ.SameContract(got.Schema, got.Schema)
			if difference := sameError(wantErr, gotErr); difference != "" || wantSame != gotSame {
				t.Errorf("SameContract: %s %v, want %v", difference, gotSame, wantSame)
			}
		})
	}
}
