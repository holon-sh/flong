package difftest

import (
	"encoding/json"
	"errors"
	"math/rand/v2"
	"strings"
	"testing"

	"github.com/holon-sh/cli/pkg/mcpcontract"
	"github.com/holon-sh/cli/pkg/mcptype"
	"github.com/holon-sh/typ"
)

func quoted(text string) string {
	data, _ := json.Marshal(text)
	return string(data)
}

func quotedAll(texts ...string) []string {
	out := make([]string, len(texts))
	for i, text := range texts {
		out[i] = quoted(text)
	}
	return out
}

var (
	keys = append(quotedAll("a", "b", "id", "name", "type", "class", "for", "_private", "-", "", "1starts", "Dash-Key", "dash-key", "odd key",
		"x\"quote", "é", "émoji🎉", "a/b~c", "tab\tname", "nl\nname", "\u2028", "<&>", "Value", "items", "properties", "$ref", "Node", "self",
		"if-match", "a.b", "json:\"x\"", "comma,key", "back\\slash", "ünïcode", "value", "Item", "item"),
		"\"inv\xffalid\"", "\"\\ud800x\"", "\"\\ud83d\\ude00\"", "\"\\u00e9\"", "\"cut\xe2\x82\"")
	definitions = append(quotedAll("Node", "Tree", "a/b~c", "list", "for", "_private", "9lives", "Item", "Problem", "", "x\"y", "é"), "\"inv\xffalid\"")
	numbers     = []string{"0", "1", "-0", "1.0", "2.5", "1e21", "1E5", "-3", "12345678901234567890", "1.5e-3", "9223372036854775808", "-9223372036854775809", "2", "3", "0.0", "-1"}
	strs        = append(quotedAll("", "a", "é", "😀", "\u2028", "<&>", "it's \"quoted\"\n", "\x00\x1f\x7f", "class", "-", "1"), "\"\\ud800\"", "\"b\xff\"")
	toolNames   = append(quotedAll("get", "get-order", "get_order", "call_tool", "CallTool", "class", "runtime.run", "order/list", "order.list", "_hidden",
		"123", "-", "émoji🎉", "then", "list", "a b", "Prepare", "prepare", "x"), "\"t\xffool\"")
	badTools   = quotedAll("", "bad\nname", "nul\x00", strings.Repeat("n", 1025))
	aliases    = quotedAll("orders", "with-hyphen", "mysql", "x", "class", "_private", "é", "Orders", "1st", "a b")
	uris       = quotedAll("res://a", "res://é/ü", "res://b", "files://root")
	eventNames = quotedAll("order.shipped", "e", "class", "é", "x-y")
)

type fuzzer struct {
	r           *rand.Rand
	definitions []string
	section     string
	listed      bool
}

func (f *fuzzer) pick(options []string) string {
	return options[f.r.IntN(len(options))]
}

func (f *fuzzer) distinct(options []string, count int) []string {
	picked := make([]string, count)
	for i, j := range f.r.Perm(len(options))[:min(count, len(options))] {
		picked[i] = options[j]
	}
	if count > 1 && f.chance(30) {
		picked[count-1] = picked[0]
	}
	return picked[:min(count, len(options))]
}

func (f *fuzzer) chance(n int) bool {
	return f.r.IntN(n) == 0
}

func object(members ...string) string {
	var kept []string
	for _, member := range members {
		if member != "" {
			kept = append(kept, member)
		}
	}
	return "{" + strings.Join(kept, ",") + "}"
}

func (f *fuzzer) value(depth int) string {
	switch n := f.r.IntN(9); {
	case n < 3:
		return f.pick(numbers)
	case n < 5:
		return f.pick(strs)
	case n == 5:
		return f.pick([]string{"true", "false", "null"})
	case n == 6 && depth < 3:
		items := make([]string, f.r.IntN(3))
		for i := range items {
			items[i] = f.value(depth + 1)
		}
		return "[" + strings.Join(items, ",") + "]"
	case n == 7 && depth < 3:
		return object(f.pick(keys)+":"+f.value(depth+1), f.pick(keys)+":"+f.value(depth+1))
	default:
		return f.pick(numbers)
	}
}

func (f *fuzzer) annotations() string {
	if !f.chance(4) {
		return ""
	}
	return f.pick([]string{`"description":"d"`, `"title":` + f.pick(strs), `"$comment":"c"`, `"examples":[1]`, `"default":` + f.pick(numbers), `"format":"email"`, `"minimum":` + f.pick(numbers)})
}

func (f *fuzzer) leaf() string {
	return f.pick([]string{`{"type":"string"}`, `{"type":"integer"}`, `{"type":"number"}`, `{"type":"boolean"}`, `{"type":"null"}`, `{}`, `{"format":"email"}`, `true`, `false`, `{"type":"unknown"}`})
}

func (f *fuzzer) rest(key string, depth int) string {
	switch f.r.IntN(4) {
	case 0:
		return ""
	case 1:
		return `"` + key + `":false`
	case 2:
		return `"` + key + `":true`
	default:
		return `"` + key + `":` + f.schema(depth+1)
	}
}

func (f *fuzzer) properties(depth int) string {
	members := make([]string, f.r.IntN(5))
	for i := range members {
		members[i] = f.pick(keys) + ":" + f.schema(depth+1)
	}
	return object(members...)
}

func (f *fuzzer) required() string {
	items := make([]string, f.r.IntN(4))
	for i := range items {
		if f.chance(8) {
			items[i] = f.pick(numbers)
		} else {
			items[i] = f.pick(keys)
		}
	}
	return `"required":[` + strings.Join(items, ",") + `]`
}

func (f *fuzzer) objectSchema(depth int) string {
	kind := f.pick([]string{`"type":"object"`, `"type":"object"`, "", `"type":7`, `"type":"Object"`})
	members := []string{kind, `"properties":` + f.properties(depth), f.annotations()}
	if f.chance(2) {
		members = append(members, f.required())
	}
	members = append(members, f.rest("additionalProperties", depth))
	if f.chance(5) {
		members = append(members, `"title":`+f.pick(strs))
	}
	if f.chance(10) {
		members = append(members, `"properties":`+f.properties(depth))
	}
	return object(members...)
}

func (f *fuzzer) reference() string {
	switch n := f.r.IntN(20); {
	case n < 12 && len(f.definitions) > 0:
		name := f.pick(f.definitions)
		pointer := strings.ReplaceAll(strings.ReplaceAll(name[1:len(name)-1], "~", "~0"), "/", "~1")
		return `{"$ref":"#/` + f.section + `/` + pointer + `"` + f.optional(`,"description":"r"`) + `}`
	case n < 15:
		return `{"$ref":"#"}`
	case n == 15 && f.chance(4):
		return `{"$ref":"#/properties/` + f.pick([]string{"a", "b", "id", "items"}) + `"}`
	case n == 16 && f.listed:
		return `{"$ref":"#/$defs/list/prefixItems/` + f.pick([]string{"0", "1", "0", "-0", "00", "+0"}) + `"}`
	case n == 17 && f.chance(10):
		return `{"$ref":"#/$defs/missing"}`
	case n == 18 && f.chance(10):
		return `{"$ref":"other.json#/x"}`
	case f.listed:
		return `{"$ref":"#/$defs/a~1b~0c"}`
	default:
		return `{"$ref":"#"}`
	}
}

func (f *fuzzer) optional(text string) string {
	if f.chance(3) {
		return text
	}
	return ""
}

func (f *fuzzer) schemas(depth, count int) string {
	items := make([]string, count)
	for i := range items {
		items[i] = f.schema(depth + 1)
	}
	return "[" + strings.Join(items, ",") + "]"
}

func (f *fuzzer) schema(depth int) string {
	if depth > 8 && !f.chance(4) || depth > 14 {
		return f.leaf()
	}
	switch f.r.IntN(17) {
	case 0:
		return f.leaf()
	case 1, 2:
		return f.objectSchema(depth)
	case 3:
		return object(`"type":"array"`, f.rest("items", depth), f.annotations())
	case 4:
		return object(`"type":"array"`, `"prefixItems":`+f.schemas(depth, f.r.IntN(3)), f.rest("items", depth), f.optional(`"minItems":`+f.pick(numbers)))
	case 5:
		return object(`"type":"array"`, `"items":`+f.schemas(depth, f.r.IntN(3)), f.rest("additionalItems", depth), f.optional(`"minItems":`+f.pick(numbers)))
	case 6:
		key := f.pick([]string{"anyOf", "oneOf", "allOf", "allOf"})
		return object(`"`+key+`":`+f.schemas(depth, f.r.IntN(4)), f.optional(`"type":"object"`))
	case 7, 8:
		return f.reference()
	case 9:
		values := make([]string, f.r.IntN(4))
		for i := range values {
			values[i] = f.value(0)
		}
		return object(`"enum":[`+strings.Join(values, ",")+`]`, f.annotations())
	case 10:
		return object(`"const":` + f.value(0))
	case 11:
		kinds := make([]string, 1+f.r.IntN(3))
		for i := range kinds {
			kinds[i] = f.pick([]string{`"string"`, `"null"`, `"integer"`, `"array"`, `"object"`, `5`, `["string"]`})
		}
		return object(`"type":[`+strings.Join(kinds, ",")+`]`, f.optional(`"items":`+f.leaf()), f.optional(`"properties":`+f.properties(depth)))
	case 12:
		return object(`"type":"object"`, `"x-mcp-file":{"accept":["image/png"]}`, `"properties":{"id":{"type":"string"},"size":{"type":"integer"}}`, `"required":["id"]`)
	case 13:
		if f.chance(30) {
			return f.pick([]string{"5", `"schema"`, "null", "[]"})
		}
		return f.pick([]string{`{"type":"string","type":"integer"}`, `{"properties":{"a":{"type":"string"}},"properties":{"b":{"type":"null"}}}`, `{"not":{"type":"string"}}`})
	case 14:
		if !f.chance(10) {
			return f.leaf()
		}
		inner := f.leaf()
		for range 118 + f.r.IntN(20) {
			if f.chance(2) {
				inner = `{"type":"array","items":` + inner + `}`
			} else {
				inner = `{"type":"object","properties":{"n":` + inner + `}}`
			}
		}
		return inner
	default:
		return f.objectSchema(depth)
	}
}

func (f *fuzzer) root(input bool) string {
	f.definitions = f.distinct(definitions, f.r.IntN(5))
	f.section = f.pick([]string{"$defs", "$defs", "definitions"})
	f.listed = f.section == "$defs" && f.chance(3)
	section := f.section
	var defs []string
	for _, name := range f.definitions {
		defs = append(defs, name+":"+f.schema(1))
	}
	if f.listed {
		defs = append(defs, `"list":{"type":"array","prefixItems":[{"type":"string"},{"$ref":"#/$defs/list"}]}`, `"a/b~c":{"type":"integer"}`)
	}
	kind := `"type":"object"`
	if input && f.chance(25) {
		kind = f.pick([]string{`"Type":"object"`, `"type":"string"`, `"TYPE":"object","type":"string"`, `"type":"string","tYpe":"object"`})
	} else if !input && !f.chance(3) {
		return object(`"`+section+`":`+object(defs...), `"anyOf":`+f.schemas(0, 1+f.r.IntN(2)))
	}
	members := []string{kind, `"properties":` + f.properties(0), f.rest("additionalProperties", 0), `"` + section + `":` + object(defs...)}
	if f.chance(2) {
		members = append(members, f.required())
	}
	return object(members...)
}

func (f *fuzzer) contract() string {
	var tools []string
	for _, name := range f.distinct(toolNames, 1+f.r.IntN(5)) {
		if f.chance(40) {
			name = f.pick(badTools)
		}
		input := f.root(true)
		if f.chance(40) {
			input = f.pick([]string{"null", "[]", `"object"`})
		}
		output := ""
		switch n := f.r.IntN(10); {
		case n < 5:
			output = `,"outputSchema":` + f.root(false)
		case n == 5 && f.chance(10):
			output = `,"outputSchema":` + f.pick([]string{"null", "5", "[]"})
		}
		tools = append(tools, `{"name":`+name+`,"inputSchema":`+input+output+`}`)
	}
	var resources, events []string
	for _, uri := range f.distinct(uris, f.r.IntN(3)) {
		output := `,"outputSchema":` + f.root(false)
		if f.chance(60) {
			output = f.pick([]string{"", `,"outputSchema":null`})
		}
		resources = append(resources, `{"uri":`+uri+output+`}`)
	}
	for _, name := range f.distinct(eventNames, f.r.IntN(3)) {
		input := f.root(true)
		if f.chance(60) {
			input = `{"properties":{}}`
		}
		events = append(events, `{"name":`+name+`,"inputSchema":`+input+`,"payloadSchema":`+f.root(false)+`}`)
	}
	return `{"tools":[` + strings.Join(tools, ",") + `],"resources":[` + strings.Join(resources, ",") + `],"events":[` + strings.Join(events, ",") + `]}`
}

func (f *fuzzer) request(orders string) string {
	contract := f.contract()
	contracts := []string{f.pick(aliases) + ":" + contract}
	if f.chance(2) {
		contracts = append(contracts, `"orders":`+orders)
	}
	if f.chance(3) {
		contracts = append(contracts, f.pick(aliases)+":"+contract)
	}
	own := ""
	if f.chance(4) {
		own = `,"own":"self","own_tools":` + f.contract()
	}
	name := f.pick(quotedAll("checkout", "a'b\"\\\n", "é😀", "<&>\u2028"))
	if f.chance(40) {
		name = `""`
	}
	return `{"identity":{"name":` + name + `,"version":"1"},"app":"app","go_module":"example.com/runtime","requires":{"orders":{"name":"orders","version":"1"}},"contracts":` + object(contracts...) + own + `}`
}

func FuzzGeneration(f *testing.F) {
	for seed := range uint64(300) {
		f.Add(seed)
	}
	orders := fixture(f, "../testdata/orders.json")
	f.Fuzz(func(t *testing.T, seed uint64) {
		fuzz := &fuzzer{r: rand.New(rand.NewPCG(seed, 1))}
		sameGeneration(t, []byte(fuzz.request(orders)))
	})
}

func FuzzContracts(f *testing.F) {
	for seed := range uint64(300) {
		f.Add(seed)
	}
	f.Fuzz(func(t *testing.T, seed uint64) {
		fuzz := &fuzzer{r: rand.New(rand.NewPCG(seed, 2))}
		digest := `"sha256:` + strings.Repeat("ab", 32) + `"`
		if fuzz.chance(10) {
			digest = fuzz.pick([]string{`"sha256:abc"`, `"md5:` + strings.Repeat("ab", 16) + `"`, `""`})
		}
		document := func() string {
			return `{"identity":{"name":"a","version":` + fuzz.pick([]string{`"1"`, `"2"`, `""`}) + `},"schema":` + fuzz.contract() + `,"requires":{"x":` + digest + `}}`
		}
		expected, published := document(), document()
		sameDocument(t, []byte(expected))
		var wantA, wantB mcpcontract.Metadata
		var gotA, gotB typ.Metadata
		if errors.Join(json.Unmarshal([]byte(expected), &wantA), json.Unmarshal([]byte(published), &wantB), json.Unmarshal([]byte(expected), &gotA), json.Unmarshal([]byte(published), &gotB)) != nil {
			return
		}
		for _, pair := range [][2]int{{0, 0}, {0, 1}, {1, 0}} {
			wants, gots := []*mcpcontract.Metadata{&wantA, &wantB}, []*typ.Metadata{&gotA, &gotB}
			want, wantErr := mcptype.Changes(wants[pair[0]], wants[pair[1]])
			got, gotErr := typ.Changes(gots[pair[0]], gots[pair[1]])
			if difference := sameError(wantErr, gotErr); difference != "" || strings.Join(want, "\n") != strings.Join(got, "\n") {
				t.Errorf("Changes %v: %s %q, want %q", pair, difference, got, want)
			}
			wantSame, wantErr := mcptype.SameContract(wants[pair[0]].Schema, wants[pair[1]].Schema)
			gotSame, gotErr := typ.SameContract(gots[pair[0]].Schema, gots[pair[1]].Schema)
			if difference := sameError(wantErr, gotErr); difference != "" || wantSame != gotSame {
				t.Errorf("SameContract %v: %s %v, want %v", pair, difference, gotSame, wantSame)
			}
		}
		want, wantErr := mcptype.Changes(&wantA, nil)
		got, gotErr := typ.Changes(&gotA, nil)
		if difference := sameError(wantErr, gotErr); difference != "" || strings.Join(want, "\n") != strings.Join(got, "\n") {
			t.Errorf("Changes against nothing: %s %q, want %q", difference, got, want)
		}
	})
}
