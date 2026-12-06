package ui

import (
	"os"
	"os/exec"
	"path/filepath"
	"runtime"

	"pioneers-mc/internal/proc"
)

// OpenApp shows the UI in a chromeless "app" window when a Chromium-based
// browser is installed, otherwise in the default browser.
func OpenApp(url string) {
	for _, b := range chromiumCandidates() {
		if p, err := exec.LookPath(b); err == nil {
			c := exec.Command(p, "--app="+url, "--window-size=1100,760")
			proc.HideWindow(c)
			if c.Start() == nil {
				go c.Wait()
				return
			}
		} else if filepath.IsAbs(b) {
			if _, err := os.Stat(b); err == nil {
				c := exec.Command(b, "--app="+url, "--window-size=1100,760")
				if c.Start() == nil {
					go c.Wait()
					return
				}
			}
		}
	}
	_ = OpenPath(url)
}

func chromiumCandidates() []string {
	switch runtime.GOOS {
	case "windows":
		var out []string
		for _, env := range []string{"ProgramFiles(x86)", "ProgramFiles", "LOCALAPPDATA"} {
			base := os.Getenv(env)
			if base == "" {
				continue
			}
			out = append(out,
				filepath.Join(base, "Microsoft", "Edge", "Application", "msedge.exe"),
				filepath.Join(base, "Google", "Chrome", "Application", "chrome.exe"))
		}
		return out
	case "darwin":
		return []string{
			"/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
			"/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
			"/Applications/Chromium.app/Contents/MacOS/Chromium",
			"/Applications/Brave Browser.app/Contents/MacOS/Brave Browser",
		}
	default:
		return []string{"google-chrome", "google-chrome-stable", "chromium", "chromium-browser", "microsoft-edge", "brave-browser"}
	}
}
