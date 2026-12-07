//go:build !windows

package ui

// screenSize is unknown here; the window manager places the window itself.
func screenSize() (int, int) { return 0, 0 }
