package typ

import (
	"context"
	"encoding/json"
	"encoding/json/jsontext"
	jsonv2 "encoding/json/v2"

	"github.com/holon-sh/protocol"
)

const (
	Marker    = "holon-generated-apps-v1"
	MediaType = "application/vnd.holon.mcp-contract.v1+json"
)

// TypeScriptModule is the generated clients' module, beside its declarations in index.d.mts. Its .mjs
// keeps it an ES module in a CommonJS project.
const TypeScriptModule = "index.mjs"

const TypeScriptDeclarations = "index.d.mts"

const PythonOwnTypes = "_own.py"

type Tool struct {
	Name   string          `json:"name"`
	Input  json.RawMessage `json:"inputSchema"`
	Output json.RawMessage `json:"outputSchema,omitempty"`
}

type Resource struct {
	URI    string          `json:"uri"`
	Output json.RawMessage `json:"outputSchema"`
}

// Event is an event type a server lists with events/list, from MCP Events, the draft extension of
// the Triggers & Events Working Group: the schemas of a subscription's arguments and of an
// occurrence's data.
type Event struct {
	Name    string          `json:"name"`
	Input   json.RawMessage `json:"inputSchema"`
	Payload json.RawMessage `json:"payloadSchema"`
}

type Contract struct {
	Tools     []Tool     `json:"tools"`
	Resources []Resource `json:"resources,omitempty"`
	Events    []Event    `json:"events,omitempty"`
}

// MarshalJSON writes "tools" as an array even when there are none, as the v1
// contract document requires.
func (c Contract) MarshalJSON() ([]byte, error) {
	type wire Contract
	if c.Tools == nil {
		c.Tools = []Tool{}
	}
	return json.Marshal(wire(c))
}

type Identity struct {
	Name    string `json:"name"`
	Version string `json:"version"`
}

// Metadata is the contract document stored as an OCI blob. Requires pins each
// dependency to its exact document bytes in the consumer's repository.
type Metadata struct {
	Identity Identity          `json:"identity"`
	Schema   *Contract         `json:"schema,omitempty"`
	Requires map[string]string `json:"requires,omitempty"`
}

// GenerateRequest asks for one target's typed client package: node, browser, python or go.
// Empty optional strings use their defaults; GoModule is required for Go.
type GenerateRequest struct {
	Target    string               `json:"target"`
	Identity  Identity             `json:"identity"`
	Requires  map[string]Identity  `json:"requires,omitempty"`
	Contracts map[string]*Contract `json:"contracts,omitempty"`
	Own       string               `json:"own,omitempty"`
	OwnTools  *Contract            `json:"own_tools,omitempty"`
	App       string               `json:"app,omitempty"`
	GoModule  string               `json:"go_module,omitempty"`
}

// ParseMetadata decodes a contract document, or reports why data is not one.
func ParseMetadata(data []byte) (*Metadata, error) {
	var document Metadata
	if err := jsonv2.Unmarshal(data, &document, jsonv2.RejectUnknownMembers(true), jsontext.AllowInvalidUTF8(true)); err != nil {
		return nil, err
	}
	if err := run(context.Background(), "parse_metadata", metadataOf(&document), nil); err != nil {
		return nil, err
	}
	return &document, nil
}

// CheckTools requires each tool to have a valid MCP name and an [MCP Tool] inputSchema that is an
// object of type object.
//
// [MCP Tool]: https://modelcontextprotocol.io/specification/2026-07-28/schema#tool
func CheckTools(tools []Tool) error {
	return run(context.Background(), "check_tools", toolsOf(tools), nil)
}

// SameContract reports whether two contracts are equal once annotations are removed and unordered
// keywords sorted.
func SameContract(a, b *Contract) (bool, error) {
	var same bool
	err := run(context.Background(), "same_contract", []*contractCall{contractOf(a), contractOf(b)}, &same)
	return same, err
}

// Changes describes each way published breaks expected if it is deployed: identity first, then tools by name,
// then resources by URI. Empty means compatible.
func Changes(expected, published *Metadata) ([]string, error) {
	var changes []string
	if err := run(context.Background(), "changes", changesCall{metadataOf(expected), metadataOf(published)}, &changes); err != nil {
		return nil, err
	}
	return changes, nil
}

// Generate returns the generated sources by relative path.
func Generate(ctx context.Context, options GenerateRequest) (map[string][]byte, error) {
	contracts := make(map[string]*contractCall, len(options.Contracts))
	for alias, contract := range options.Contracts {
		contracts[alias] = contractOf(contract)
	}
	request := generateCall{options.Target, options.Identity, options.Requires, contracts, options.Own, contractOf(options.OwnTools), options.App, options.GoModule, protocol.AppPath(options.App)}
	var generated map[string]string
	if err := run(ctx, "generate", request, &generated); err != nil {
		return nil, err
	}
	files := make(map[string][]byte, len(generated))
	for path, text := range generated {
		files[path] = []byte(text)
	}
	return files, nil
}
