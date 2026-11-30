module github.com/holon-sh/typ/difftest

go 1.27.0

replace github.com/holon-sh/typ => ../

require (
	github.com/holon-sh/cli v0.0.1-dev.81.0.20261130150043-481d2cbd2e65
	github.com/holon-sh/typ v0.0.0-00010101000000-000000000000
)

require (
	github.com/holon-sh/protocol v0.0.1-dev.26.0.20261125011422-45c14147617e // indirect
	github.com/opencontainers/go-digest v1.0.0 // indirect
	github.com/tetratelabs/wazero v1.12.0 // indirect
	golang.org/x/sys v0.48.0 // indirect
)
