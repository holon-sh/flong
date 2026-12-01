# typ for Go

```bash
go get github.com/holon-sh/typr/go
```

```go
import typ "github.com/holon-sh/typr/go"

files, err := typ.Generate(typ.GenerateRequest{Target: typ.TargetNode, Identity: typ.Identity{Name: "checkout", Version: "1.0.0"}, App: "checkout"})
```

`Generate` returns the generated files by name, or typ's refusal as the error.
