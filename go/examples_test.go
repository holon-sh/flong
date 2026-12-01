package flong_test

import (
	"encoding/json"
	"path/filepath"
	"reflect"
	"strings"
	"testing"

	flong "github.com/holon-sh/flong/go"
)

func decode[T any](t *testing.T, data []byte) T {
	t.Helper()
	var value T
	if err := json.Unmarshal(data, &value); err != nil {
		t.Fatal(err)
	}
	return value
}

var functions = map[string]func(t *testing.T, argument []byte) (any, error){
	"parse_metadata": func(_ *testing.T, argument []byte) (any, error) {
		_, err := flong.ParseMetadata(argument)
		return nil, err
	},
	"check_tools": func(t *testing.T, argument []byte) (any, error) {
		return nil, flong.CheckTools(decode[[]flong.Tool](t, argument))
	},
	"same_contract": func(t *testing.T, argument []byte) (any, error) {
		pair := decode[[2]*flong.Contract](t, argument)
		return flong.SameContract(pair[0], pair[1])
	},
	"changes": func(t *testing.T, argument []byte) (any, error) {
		documents := decode[struct{ Expected, Published *flong.Metadata }](t, argument)
		return flong.Changes(documents.Expected, documents.Published)
	},
	"generate": func(t *testing.T, argument []byte) (any, error) {
		generated, err := flong.Generate(decode[flong.GenerateRequest](t, argument))
		files := map[string]string{}
		for name, text := range generated {
			files[name] = string(text)
		}
		return files, err
	},
}

func TestFunctionsGiveTheExamplesTheirRecordedAnswers(t *testing.T) {
	requests, err := filepath.Glob("../examples/*.json")
	if err != nil || len(requests) == 0 {
		t.Fatalf("no examples: %v", err)
	}
	for _, request := range requests {
		path := strings.TrimSuffix(request, ".json")
		if filepath.Base(path) == "malformed" {
			continue
		}
		t.Run(filepath.Base(path), func(t *testing.T) {
			var function string
			var argument json.RawMessage
			for name, value := range decode[map[string]json.RawMessage](t, read(t, path+".json")) {
				function, argument = name, value
			}
			got, err := functions[function](t, argument)
			if err != nil {
				if want := string(read(t, path+".refusal")); err.Error() != want {
					t.Fatalf("refused with %q, want %q", err, want)
				}
				return
			}
			recorded := read(t, path+".answer")
			if got == nil {
				if len(recorded) > 0 {
					t.Fatalf("answered nothing, want %s", recorded)
				}
				return
			}
			want := reflect.New(reflect.TypeOf(got))
			if err := json.Unmarshal(recorded, want.Interface()); err != nil {
				t.Fatal(err)
			}
			if !reflect.DeepEqual(got, want.Elem().Interface()) {
				t.Errorf("answered %v, want %s", got, strings.TrimSpace(string(recorded)))
			}
		})
	}
}
