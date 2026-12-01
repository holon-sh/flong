package flong

import "encoding/json"

type Target string

const (
	TargetTypeScript Target = "typescript"
	TargetPython     Target = "python"
	TargetGo         Target = "go"
)

type GenerateRequest struct {
	Target Target            `json:"target"`
	Name   string            `json:"name"`
	Tools  []json.RawMessage `json:"tools"`
}

func Load() error {
	_, err := compiled()
	return err
}

func CheckTools(tools []json.RawMessage) error {
	return run("check_tools", tools, nil)
}

func Generate(request GenerateRequest) (map[string][]byte, error) {
	var generated map[string]string
	if err := run("generate", request, &generated); err != nil {
		return nil, err
	}
	files := make(map[string][]byte, len(generated))
	for path, text := range generated {
		files[path] = []byte(text)
	}
	return files, nil
}
