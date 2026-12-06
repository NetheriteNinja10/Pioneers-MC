package mc

import (
	"encoding/json"
	"fmt"
	"os"
	"path/filepath"
	"strings"
)

type Download struct {
	ID        string `json:"id,omitempty"`
	Path      string `json:"path,omitempty"`
	SHA1      string `json:"sha1,omitempty"`
	Size      int64  `json:"size,omitempty"`
	TotalSize int64  `json:"totalSize,omitempty"`
	URL       string `json:"url,omitempty"`
}

type JavaVersion struct {
	Component    string `json:"component"`
	MajorVersion int    `json:"majorVersion"`
}

type LogConfig struct {
	Argument string   `json:"argument"`
	File     Download `json:"file"`
	Type     string   `json:"type"`
}

type Version struct {
	ID                 string              `json:"id"`
	InheritsFrom       string              `json:"inheritsFrom,omitempty"`
	Jar                string              `json:"jar,omitempty"`
	Type               string              `json:"type,omitempty"`
	MainClass          string              `json:"mainClass,omitempty"`
	MinecraftArguments string              `json:"minecraftArguments,omitempty"`
	Arguments          *Arguments          `json:"arguments,omitempty"`
	Libraries          []Library           `json:"libraries,omitempty"`
	Assets             string              `json:"assets,omitempty"`
	AssetIndex         *Download           `json:"assetIndex,omitempty"`
	Downloads          map[string]Download `json:"downloads,omitempty"`
	JavaVersion        *JavaVersion        `json:"javaVersion,omitempty"`
	Logging            *struct {
		Client *LogConfig `json:"client"`
	} `json:"logging,omitempty"`

	// JarID is the version whose <id>.jar is the game client (the root of
	// the inheritsFrom chain). Filled by LoadResolved.
	JarID string `json:"-"`
}

func versionFile(versionsDir, id string) string {
	return filepath.Join(versionsDir, id, id+".json")
}

// LoadResolved reads versions/<id>/<id>.json and folds in everything it
// inherits from, so the result is self-contained.
func LoadResolved(versionsDir, id string) (*Version, error) {
	return loadResolved(versionsDir, id, 0)
}

func loadResolved(dir, id string, depth int) (*Version, error) {
	if depth > 8 {
		return nil, fmt.Errorf("version %s: inheritsFrom chain too deep", id)
	}
	b, err := os.ReadFile(versionFile(dir, id))
	if err != nil {
		return nil, fmt.Errorf("version %s is not installed: %w", id, err)
	}
	var v Version
	if err := json.Unmarshal(b, &v); err != nil {
		return nil, fmt.Errorf("version %s: %w", id, err)
	}
	if v.ID == "" {
		v.ID = id
	}
	if v.InheritsFrom == "" {
		v.JarID = v.ID
		if v.Jar != "" { // standalone profile that borrows another version's jar
			v.JarID = v.Jar
		}
		return &v, nil
	}
	parent, err := loadResolved(dir, v.InheritsFrom, depth+1)
	if err != nil {
		return nil, err
	}
	return merge(parent, &v), nil
}

func merge(parent, child *Version) *Version {
	out := *child
	out.JarID = parent.JarID
	out.InheritsFrom = ""
	if out.MainClass == "" {
		out.MainClass = parent.MainClass
	}
	if out.Type == "" {
		out.Type = parent.Type
	}
	if out.Assets == "" {
		out.Assets = parent.Assets
	}
	if out.AssetIndex == nil {
		out.AssetIndex = parent.AssetIndex
	}
	if out.Logging == nil {
		out.Logging = parent.Logging
	}
	if out.JavaVersion == nil || (parent.JavaVersion != nil && parent.JavaVersion.MajorVersion > out.JavaVersion.MajorVersion) {
		if parent.JavaVersion != nil {
			out.JavaVersion = parent.JavaVersion
		}
	}
	out.Downloads = map[string]Download{}
	for k, d := range parent.Downloads {
		out.Downloads[k] = d
	}
	for k, d := range child.Downloads {
		out.Downloads[k] = d
	}
	// Child libraries first so they win when de-duplicated.
	out.Libraries = append(append([]Library{}, child.Libraries...), parent.Libraries...)

	// Arguments. Modern parents and children simply concatenate (parent
	// first). A legacy parent (string) is replaced when the child supplies
	// its own game arguments (Babric) and kept when it only adds JVM flags.
	pa, ca := parent.Arguments, child.Arguments
	switch {
	case child.MinecraftArguments != "":
		out.MinecraftArguments = child.MinecraftArguments
		out.Arguments = ca
		if ca != nil && pa != nil {
			out.Arguments = &Arguments{JVM: append(append([]Arg{}, pa.JVM...), ca.JVM...), Game: ca.Game}
		}
	case ca != nil && len(ca.Game) > 0 && parent.MinecraftArguments != "" && (pa == nil || len(pa.Game) == 0):
		out.MinecraftArguments = ""
		out.Arguments = &Arguments{JVM: ca.JVM, Game: ca.Game}
		if pa != nil {
			out.Arguments.JVM = append(append([]Arg{}, pa.JVM...), ca.JVM...)
		}
	default:
		out.MinecraftArguments = parent.MinecraftArguments
		if pa == nil {
			out.Arguments = ca
		} else if ca == nil {
			out.Arguments = pa
		} else {
			out.Arguments = &Arguments{
				Game: append(append([]Arg{}, pa.Game...), ca.Game...),
				JVM:  append(append([]Arg{}, pa.JVM...), ca.JVM...),
			}
		}
	}
	return &out
}

// JavaMajor is the Java version this Minecraft needs. Versions older than
// 1.17 omit javaVersion and run on Java 8.
func (v *Version) JavaMajor() int {
	if v.JavaVersion != nil && v.JavaVersion.MajorVersion > 0 {
		return v.JavaVersion.MajorVersion
	}
	return 8
}

// GameArgs returns the expanded game arguments.
func (v *Version) GameArgs(e Env, vars map[string]string) []string {
	if v.Arguments != nil && len(v.Arguments.Game) > 0 {
		return Expand(v.Arguments.Game, e, vars)
	}
	var out []string
	for _, f := range strings.Fields(v.MinecraftArguments) {
		out = append(out, Substitute(f, vars))
	}
	return out
}

// JVMArgs returns the expanded JVM arguments, guaranteeing a classpath and
// natives path even for legacy versions that declare none.
func (v *Version) JVMArgs(e Env, vars map[string]string) []string {
	var out []string
	if v.Arguments != nil {
		out = Expand(v.Arguments.JVM, e, vars)
	}
	hasCP, hasLib := false, false
	for _, a := range out {
		if a == "-cp" || a == "-classpath" {
			hasCP = true
		}
		if strings.HasPrefix(a, "-Djava.library.path=") {
			hasLib = true
		}
	}
	if !hasLib {
		out = append(out, "-Djava.library.path="+vars["natives_directory"])
	}
	if !hasCP {
		out = append(out, "-cp", vars["classpath"])
	}
	return out
}
