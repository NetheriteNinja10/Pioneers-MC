//go:build !windows

// Package proc holds tiny OS-specific process helpers.
package proc

import "os/exec"

// HideWindow is a no-op outside Windows.
func HideWindow(*exec.Cmd) {}
