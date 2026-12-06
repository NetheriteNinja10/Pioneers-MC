// Package eula embeds the EULA text and records whether the user accepted it.
package eula

import (
	"crypto/sha256"
	_ "embed"
	"encoding/hex"
	"encoding/json"
	"errors"
	"os"
	"path/filepath"
	"time"
)

//go:embed EULA.txt
var Text string

// Hash identifies the exact EULA text. Changing the text invalidates every
// earlier acceptance, so users are asked again.
func Hash() string {
	h := sha256.Sum256([]byte(Text))
	return hex.EncodeToString(h[:])
}

type record struct {
	Accepted   bool      `json:"accepted"`
	Hash       string    `json:"hash"`
	AcceptedAt time.Time `json:"acceptedAt"`
}

func file(root string) string { return filepath.Join(root, "eula.json") }

// Accepted reports whether the current EULA text has been accepted.
func Accepted(root string) bool {
	b, err := os.ReadFile(file(root))
	if err != nil {
		return false
	}
	var r record
	if json.Unmarshal(b, &r) != nil {
		return false
	}
	return r.Accepted && r.Hash == Hash()
}

// Accept records acceptance of the current EULA text.
func Accept(root string) error {
	if root == "" {
		return errors.New("eula: empty root")
	}
	if err := os.MkdirAll(root, 0o755); err != nil {
		return err
	}
	b, _ := json.MarshalIndent(record{true, Hash(), time.Now().UTC()}, "", "  ")
	return os.WriteFile(file(root), b, 0o644)
}

// Revoke removes any recorded acceptance.
func Revoke(root string) error {
	err := os.Remove(file(root))
	if errors.Is(err, os.ErrNotExist) {
		return nil
	}
	return err
}
