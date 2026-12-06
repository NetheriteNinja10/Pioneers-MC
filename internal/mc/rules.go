// Package mc models Mojang's version JSON: rules, libraries, arguments,
// assets and inheritance (used by Fabric/Forge/NeoForge profiles).
package mc

import (
	"encoding/json"
	"regexp"
	"runtime"
)

type OSRule struct {
	Name    string `json:"name"`
	Arch    string `json:"arch"`
	Version string `json:"version"`
}

type Rule struct {
	Action   string          `json:"action"`
	OS       *OSRule         `json:"os"`
	Features map[string]bool `json:"features"`
}

// Env describes the machine (and launcher features) rules are evaluated on.
type Env struct {
	OS        string // windows | osx | linux
	Arch      string // x86 | x86_64 | arm64
	OSVersion string
	Features  map[string]bool
}

func HostEnv() Env {
	e := Env{Features: map[string]bool{}}
	switch runtime.GOOS {
	case "windows":
		e.OS, e.OSVersion = "windows", "10.0"
	case "darwin":
		e.OS = "osx"
	default:
		e.OS = "linux"
	}
	switch runtime.GOARCH {
	case "386":
		e.Arch = "x86"
	case "arm64":
		e.Arch = "arm64"
	default:
		e.Arch = "x86_64"
	}
	return e
}

func (r Rule) matches(e Env) bool {
	if r.OS != nil {
		if r.OS.Name != "" && r.OS.Name != e.OS {
			return false
		}
		if r.OS.Arch != "" && r.OS.Arch != e.Arch {
			return false
		}
		if r.OS.Version != "" {
			re, err := regexp.Compile(r.OS.Version)
			if err != nil || !re.MatchString(e.OSVersion) {
				return false
			}
		}
	}
	for f, want := range r.Features {
		if e.Features[f] != want {
			return false
		}
	}
	return true
}

// Allowed implements Mojang's rule semantics: no rules means allowed;
// otherwise start disallowed and let each matching rule override, in order.
func Allowed(rules []Rule, e Env) bool {
	if len(rules) == 0 {
		return true
	}
	ok := false
	for _, r := range rules {
		if r.matches(e) {
			ok = r.Action == "allow"
		}
	}
	return ok
}

// Arg is one entry of arguments.game / arguments.jvm: a plain string or a
// {rules, value} object where value is a string or a list.
type Arg struct {
	Value []string
	Rules []Rule
}

func (a *Arg) UnmarshalJSON(b []byte) error {
	var s string
	if json.Unmarshal(b, &s) == nil {
		a.Value = []string{s}
		return nil
	}
	var o struct {
		Rules []Rule          `json:"rules"`
		Value json.RawMessage `json:"value"`
	}
	if err := json.Unmarshal(b, &o); err != nil {
		return err
	}
	a.Rules = o.Rules
	if json.Unmarshal(o.Value, &s) == nil {
		a.Value = []string{s}
		return nil
	}
	return json.Unmarshal(o.Value, &a.Value)
}

func (a Arg) MarshalJSON() ([]byte, error) {
	if len(a.Rules) == 0 && len(a.Value) == 1 {
		return json.Marshal(a.Value[0])
	}
	return json.Marshal(map[string]any{"rules": a.Rules, "value": a.Value})
}

type Arguments struct {
	Game []Arg `json:"game"`
	JVM  []Arg `json:"jvm"`
}

// Expand applies rules and ${placeholder} substitution.
func Expand(args []Arg, e Env, vars map[string]string) []string {
	var out []string
	for _, a := range args {
		if !Allowed(a.Rules, e) {
			continue
		}
		for _, v := range a.Value {
			out = append(out, Substitute(v, vars))
		}
	}
	return out
}

var placeholder = regexp.MustCompile(`\$\{([^}]+)\}`)

// Substitute replaces ${key}; unknown keys are left untouched.
func Substitute(s string, vars map[string]string) string {
	return placeholder.ReplaceAllStringFunc(s, func(m string) string {
		if v, ok := vars[m[2:len(m)-1]]; ok {
			return v
		}
		return m
	})
}
