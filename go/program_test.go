package flong_test

import (
	"os"
	"testing"

	flong "github.com/holon-sh/flong/go"
)

func read(t *testing.T, path string) []byte {
	t.Helper()
	data, err := os.ReadFile(path)
	if err != nil {
		t.Fatal(err)
	}
	return data
}

func TestNoToolsAreAnEmptyList(t *testing.T) {
	if err := flong.Check(nil); err != nil {
		t.Error(err)
	}
	if _, err := flong.Generate(flong.GenerateRequest{Target: flong.TargetGo, Name: "a"}); err != nil {
		t.Error(err)
	}
}
