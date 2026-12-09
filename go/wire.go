package flong

import "encoding/json"

type generateRequest struct {
	Body generateBody `json:"generate"`
}
type generateBody struct {
	Target string            `json:"target"`
	Name   string            `json:"name"`
	Tools  []json.RawMessage `json:"tools"`
}

type checkRequest struct {
	Tools []json.RawMessage `json:"check"`
}
