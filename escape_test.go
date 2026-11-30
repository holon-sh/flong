package typ_test

import (
	"bytes"
	"encoding/json"
	"slices"
	"strconv"
	"testing"
	"unicode"
	"unicode/utf8"

	"github.com/holon-sh/typ"
)

func jsonString(text string) string {
	data, _ := json.Marshal(text)
	return string(data)
}

func TestEveryCodePointIsEscapedAsGoEscapesIt(t *testing.T) {
	var runes []rune
	for r := range rune(unicode.MaxRune + 1) {
		if utf8.ValidRune(r) {
			runes = append(runes, r)
		}
	}
	contracts := map[string]*typ.Contract{}
	for chunk := range slices.Chunk(runes, 1<<14) {
		contracts[string(chunk)] = &typ.Contract{}
	}
	for _, test := range []struct {
		target, file string
		escape       func(string) string
	}{
		{"go", "clients.go", strconv.Quote},
		{"node", typ.TypeScriptDeclarations, jsonString},
		{"python", "__init__.py", func(name string) string {
			literal := strconv.QuoteToASCII(jsonString(name))
			return literal[1 : len(literal)-1]
		}},
	} {
		files, err := typ.Generate(t.Context(), typ.GenerateRequest{Target: test.target, Identity: typ.Identity{Name: "a", Version: "1"}, App: "a", GoModule: "example.com/runtime", Contracts: contracts})
		if err != nil {
			t.Fatal(err)
		}
		for name := range contracts {
			if !bytes.Contains(files[test.file], []byte(test.escape(name))) {
				first, _ := utf8.DecodeRuneInString(name)
				t.Errorf("%s %s does not escape the binding that starts at %U as Go does", test.target, test.file, first)
			}
		}
	}
}
