package typ_test

import (
	"encoding/json"
	"strings"
	"testing"

	typ "github.com/holon-sh/typr"
)

func TestParseMetadataRefusesDocumentsOutsideTheFormat(t *testing.T) {
	for _, test := range []struct{ name, patch string }{
		{"unknown-member", `"extra": 1`},
		{"duplicate-member", `"schema": {"tools": [], "tools": []}`},
		{"alias-empty", `"requires": {"": "sha256:` + strings.Repeat("0a", 32) + `"}`},
		{"digest-uppercase", `"requires": {"x": "sha256:` + strings.Repeat("0A", 32) + `"}`},
	} {
		t.Run(test.name, func(t *testing.T) {
			if _, err := typ.ParseMetadata([]byte(`{"identity": {"name": "a", "version": "1"}, ` + test.patch + `}`)); err == nil {
				t.Fatal("accepted a document outside the format")
			}
		})
	}
}

func TestParseMetadataDecodesInvalidUTF8AsEncodingJSONDoes(t *testing.T) {
	document := []byte("{\"identity\": {\"name\": \"a\xffb\", \"version\": \"1\"}}")
	var want typ.Metadata
	if err := json.Unmarshal(document, &want); err != nil {
		t.Fatal(err)
	}
	got, err := typ.ParseMetadata(document)
	if err != nil || got.Identity != want.Identity {
		t.Fatalf("ParseMetadata = %+v, %v; want identity %+v", got, err, want.Identity)
	}
}
