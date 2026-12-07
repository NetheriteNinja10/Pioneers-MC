//go:build windows

package ui

import "syscall"

// screenSize returns the primary screen size in pixels (0, 0 if unknown).
func screenSize() (int, int) {
	f := syscall.NewLazyDLL("user32.dll").NewProc("GetSystemMetrics")
	w, _, _ := f.Call(0) // SM_CXSCREEN
	h, _, _ := f.Call(1) // SM_CYSCREEN
	return int(w), int(h)
}
