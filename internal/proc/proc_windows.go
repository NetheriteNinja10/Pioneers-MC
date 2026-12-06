//go:build windows

// Package proc holds tiny OS-specific process helpers.
package proc

import (
	"os/exec"
	"syscall"
)

// HideWindow stops a console window flashing up for a child process.
func HideWindow(c *exec.Cmd) { c.SysProcAttr = &syscall.SysProcAttr{HideWindow: true} }
