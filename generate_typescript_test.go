package typ_test

import (
	"encoding/json"
	"os/exec"
	"reflect"
	"testing"

	"github.com/holon-sh/typ"
)

func TestModulesPassTheirIdentityAndContractsToTheRuntime(t *testing.T) {
	node, err := exec.LookPath("node")
	if err != nil {
		t.Skip("node is not installed")
	}
	identity := typ.Identity{Name: "a'b\"\\\n\r\t\x00\x1f\x7fé😀  ", Version: "1"}
	requires := map[string]typ.Identity{"orders": {Name: "example.com/orders", Version: "1.0.0"}}
	request := typ.GenerateRequest{Identity: identity, Requires: requires, App: "shop"}
	if err := json.Unmarshal([]byte(`{"orders": `+orderContract+`}`), &request.Contracts); err != nil {
		t.Fatal(err)
	}
	files := map[string][]byte{}
	for _, module := range []struct {
		name, target, own string
		tools             *typ.Contract
	}{{"plain", "browser", "", nil}, {"page", "browser", "orders", nil}, {"server", "node", "", nil}, {"owner", "node", "shop", &typ.Contract{}}} {
		request.Target, request.Own, request.OwnTools = module.target, module.own, module.tools
		generated, err := typ.Generate(t.Context(), request)
		if err != nil {
			t.Fatal(err)
		}
		files[module.name+".mjs"] = generated[typ.TypeScriptModule]
	}
	// A stand-in runtime returns what each of its functions was called with.
	runtime := []byte("export class ToolCallError extends Error {}\nexport const createApps = (...args) => args, bindApps = createApps, connect = createApps;\nexport const ownClient = name => `own ${name}`;\n")
	files["main.mjs"] = []byte(`import { apps, createApps, ToolCallError } from "./server.mjs";
import { apps as owner } from "./owner.mjs";
import { connect } from "./page.mjs";
import * as plain from "./plain.mjs";
console.log(JSON.stringify({ apps, owner, bound: createApps({ orders: { endpoint: "mcp:" } }, { timeout: 1 }), opened: connect({ timeout: 1 }), plainConnects: "connect" in plain }));
`)
	for _, pkg := range []string{"holon-sh", "holon-ui"} {
		files["node_modules/"+pkg+"/package.json"] = []byte(`{"name":"` + pkg + `","type":"module","exports":{"./runtime":"./runtime.js"}}`)
		files["node_modules/"+pkg+"/runtime.js"] = runtime
	}
	root := t.TempDir()
	writeFiles(t, root, files)
	command := exec.CommandContext(t.Context(), node, "main.mjs")
	command.Dir = root
	output, err := command.CombinedOutput()
	if err != nil {
		t.Fatalf("generated modules failed to import: %v\n%s", err, output)
	}
	var got struct {
		Apps, Bound, Opened []any
		Owner               map[string]any
		PlainConnects       bool
	}
	if err := json.Unmarshal(output, &got); err != nil {
		t.Fatalf("%v: %s", err, output)
	}
	want := []any{asJSON(t, map[string]any{"name": identity.Name, "version": identity.Version, "requires": requires}), asJSON(t, request.Contracts)}
	if !reflect.DeepEqual(want, got.Apps) {
		t.Errorf("apps were created with %v, want %v", got.Apps, want)
	}
	if owner := map[string]any{"0": want[0], "1": want[1], "shop": "own shop"}; !reflect.DeepEqual(owner, got.Owner) {
		t.Errorf("apps of a server whose own app is shop are %v, want %v", got.Owner, owner)
	}
	options := asJSON(t, map[string]any{"timeout": 1})
	if bound := append(want, asJSON(t, map[string]any{"orders": map[string]any{"endpoint": "mcp:"}}), options); !reflect.DeepEqual(bound, got.Bound) {
		t.Errorf("createApps bound %v, want %v", got.Bound, bound)
	}
	if opened := []any{asJSON(t, map[string]any{"identity": want[0], "contracts": want[1], "own": "orders", "endpoint": "/mcp/shop"}), options}; !reflect.DeepEqual(opened, got.Opened) {
		t.Errorf("connect opened %v, want %v", got.Opened, opened)
	}
	if got.PlainConnects {
		t.Error("a page without its own app has connect")
	}
}

// asJSON is value as JavaScript's JSON.stringify sends it back.
func asJSON(t *testing.T, value any) any {
	t.Helper()
	data, err := json.Marshal(value)
	if err == nil {
		err = json.Unmarshal(data, &value)
	}
	if err != nil {
		t.Fatal(err)
	}
	return value
}
