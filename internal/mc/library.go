package mc

import (
	"path/filepath"
	"strings"

	"pioneers-mc/internal/dl"
)

type Library struct {
	Name      string `json:"name"`
	URL       string `json:"url,omitempty"`
	SHA1      string `json:"sha1,omitempty"`
	Size      int64  `json:"size,omitempty"`
	Downloads *struct {
		Artifact    *Download           `json:"artifact,omitempty"`
		Classifiers map[string]Download `json:"classifiers,omitempty"`
	} `json:"downloads,omitempty"`
	Natives map[string]string `json:"natives,omitempty"`
	Extract *struct {
		Exclude []string `json:"exclude"`
	} `json:"extract,omitempty"`
	Rules []Rule `json:"rules,omitempty"`
}

// MavenPath converts group:artifact:version[:classifier][@ext] to a
// repository-relative path.
func MavenPath(name string) string {
	ext := "jar"
	if i := strings.LastIndex(name, "@"); i >= 0 {
		name, ext = name[:i], name[i+1:]
	}
	p := strings.Split(name, ":")
	if len(p) < 3 {
		return name
	}
	file := p[1] + "-" + p[2]
	if len(p) > 3 {
		file += "-" + p[3]
	}
	return strings.ReplaceAll(p[0], ".", "/") + "/" + p[1] + "/" + p[2] + "/" + file + "." + ext
}

// dedupeKey is group:artifact[:classifier] - the same library at different
// versions collides, which is how a loader replaces a vanilla dependency.
func dedupeKey(name string) string {
	if i := strings.LastIndex(name, "@"); i >= 0 {
		name = name[:i]
	}
	p := strings.Split(name, ":")
	if len(p) < 3 {
		return name
	}
	k := p[0] + ":" + p[1]
	if len(p) > 3 {
		k += ":" + p[3]
	}
	return k
}

func withClassifier(name, classifier string) string {
	ext := ""
	if i := strings.LastIndex(name, "@"); i >= 0 {
		name, ext = name[:i], name[i:]
	}
	return name + ":" + classifier + ext
}

func (l Library) mavenDownload(path string, sha1 string, size int64, fallbackBase string) Download {
	base := l.URL
	if base == "" {
		base = fallbackBase
	}
	if !strings.HasSuffix(base, "/") {
		base += "/"
	}
	return Download{Path: path, URL: base + path, SHA1: sha1, Size: size}
}

// conflicts lists libraries that must not coexist with a replacement because
// they contain the same classes. Old versions (and loaders layered on them,
// e.g. Babric on Beta 1.7.3) ship the all-in-one ASM 4/5 jar, which makes
// Fabric Loader abort when it finds the modern split ASM jars next to it.
var conflicts = map[string]string{
	"org.ow2.asm:asm-all": "org.ow2.asm:asm",
}

func supersededBy(key string, present map[string]bool) bool {
	repl, ok := conflicts[key]
	return ok && present[repl]
}

// NativeJar is a jar whose contents are unpacked into the natives directory.
type NativeJar struct {
	Path    string
	Exclude []string
}

type Libs struct {
	Classpath []string
	Natives   []NativeJar
	Items     []dl.Item
}

// ResolveLibraries picks the libraries that apply on env, de-duplicates them
// (earlier entries win) and returns classpath, natives and what to download.
func (v *Version) ResolveLibraries(env Env, libDir, fallbackBase string) *Libs {
	out := &Libs{}
	seen := map[string]bool{}
	add := func(d Download) string {
		path := filepath.Join(libDir, filepath.FromSlash(d.Path))
		out.Items = append(out.Items, dl.Item{URL: d.URL, Path: path, SHA1: d.SHA1, Size: d.Size})
		return path
	}
	arch := "64"
	if env.Arch == "x86" {
		arch = "32"
	}
	present := map[string]bool{}
	for _, l := range v.Libraries {
		if Allowed(l.Rules, env) {
			present[dedupeKey(l.Name)] = true
		}
	}
	for _, l := range v.Libraries {
		if !Allowed(l.Rules, env) {
			continue
		}
		key := dedupeKey(l.Name)
		if seen[key] || supersededBy(key, present) {
			continue
		}
		seen[key] = true

		// Main artifact (on the classpath).
		var main *Download
		switch {
		case l.Downloads != nil && l.Downloads.Artifact != nil:
			d := *l.Downloads.Artifact
			if d.Path == "" {
				d.Path = MavenPath(l.Name)
			}
			main = &d
		case l.Downloads == nil && len(l.Natives) == 0:
			d := l.mavenDownload(MavenPath(l.Name), l.SHA1, l.Size, fallbackBase)
			main = &d
		}
		// (A library that only has a "natives" map and no downloads block has
		// no plain jar: just the per-OS classifier jar handled below.)
		if main != nil {
			out.Classpath = append(out.Classpath, add(*main))
		}

		// Legacy natives (classifier jars that are unpacked, not put on the classpath).
		if cls, ok := l.Natives[env.OS]; ok {
			cls = strings.ReplaceAll(cls, "${arch}", arch)
			var nd *Download
			if l.Downloads != nil {
				if d, ok := l.Downloads.Classifiers[cls]; ok {
					if d.Path == "" {
						d.Path = MavenPath(withClassifier(l.Name, cls))
					}
					nd = &d
				}
			} else {
				d := l.mavenDownload(MavenPath(withClassifier(l.Name, cls)), "", 0, fallbackBase)
				nd = &d
			}
			if nd != nil {
				p := add(*nd)
				nj := NativeJar{Path: p}
				if l.Extract != nil {
					nj.Exclude = l.Extract.Exclude
				}
				out.Natives = append(out.Natives, nj)
			}
		}
	}
	return out
}
