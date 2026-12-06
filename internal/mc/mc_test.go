package mc

import (
	"archive/zip"
	"encoding/json"
	"os"
	"path/filepath"
	"reflect"
	"strings"
	"testing"
)

func TestOfflineUUID(t *testing.T) {
	// Well-known offline-mode UUID of "Notch".
	if got, want := OfflineUUID("Notch"), "b50ad385829d3141a2167e7d7539ba7f"; got != want {
		t.Fatalf("got %s want %s", got, want)
	}
	if !ValidUsername("Steve_1") || ValidUsername("") || ValidUsername("has space") || ValidUsername("waytoolongusername1") {
		t.Fatal("username validation")
	}
}

func TestRules(t *testing.T) {
	linux := Env{OS: "linux", Arch: "x86_64", Features: map[string]bool{}}
	win := Env{OS: "windows", Arch: "x86_64", OSVersion: "10.0"}
	osx := Env{OS: "osx", Arch: "arm64"}
	parse := func(js string) []Rule {
		var r []Rule
		if err := json.Unmarshal([]byte(js), &r); err != nil {
			t.Fatal(err)
		}
		return r
	}
	rules := parse(`[{"action":"allow"},{"action":"disallow","os":{"name":"osx"}}]`)
	if !Allowed(rules, linux) || Allowed(rules, osx) {
		t.Fatal("allow-all then disallow osx")
	}
	rules = parse(`[{"action":"allow","os":{"name":"windows","version":"^10\\."}}]`)
	if !Allowed(rules, win) || Allowed(rules, linux) {
		t.Fatal("windows 10 only")
	}
	rules = parse(`[{"action":"allow","os":{"name":"osx","arch":"arm64"}}]`)
	if !Allowed(rules, osx) || Allowed(rules, Env{OS: "osx", Arch: "x86_64"}) {
		t.Fatal("arch rule")
	}
	rules = parse(`[{"action":"allow","os":{"arch":"x86"}}]`)
	if Allowed(rules, linux) { // x86 means 32-bit only
		t.Fatal("x86 must not match 64-bit")
	}
	rules = parse(`[{"action":"allow","features":{"has_custom_resolution":true}}]`)
	if Allowed(rules, linux) {
		t.Fatal("feature off")
	}
	linux.Features["has_custom_resolution"] = true
	if !Allowed(rules, linux) {
		t.Fatal("feature on")
	}
	if !Allowed(nil, linux) {
		t.Fatal("no rules = allowed")
	}
}

func TestArgsParseAndExpand(t *testing.T) {
	var a Arguments
	err := json.Unmarshal([]byte(`{"game":["--username","${auth_player_name}",
	  {"rules":[{"action":"allow","features":{"has_custom_resolution":true}}],"value":["--width","${resolution_width}"]}],
	 "jvm":[{"rules":[{"action":"allow","os":{"name":"osx"}}],"value":"-XstartOnFirstThread"},"-cp","${classpath}"]}`), &a)
	if err != nil {
		t.Fatal(err)
	}
	vars := map[string]string{"auth_player_name": "Steve", "resolution_width": "800", "classpath": "a:b"}
	env := Env{OS: "linux", Features: map[string]bool{}}
	if got, want := Expand(a.Game, env, vars), []string{"--username", "Steve"}; !reflect.DeepEqual(got, want) {
		t.Fatalf("game %v", got)
	}
	env.Features["has_custom_resolution"] = true
	if got := Expand(a.Game, env, vars); len(got) != 4 || got[3] != "800" {
		t.Fatalf("game with resolution %v", got)
	}
	if got, want := Expand(a.JVM, env, vars), []string{"-cp", "a:b"}; !reflect.DeepEqual(got, want) {
		t.Fatalf("jvm %v", got)
	}
	if Substitute("${nope}/x", vars) != "${nope}/x" {
		t.Fatal("unknown placeholders stay")
	}
}

func TestMavenPath(t *testing.T) {
	cases := map[string]string{
		"org.ow2.asm:asm:9.8":                                  "org/ow2/asm/asm/9.8/asm-9.8.jar",
		"org.lwjgl:lwjgl:3.3.3:natives-linux":                  "org/lwjgl/lwjgl/3.3.3/lwjgl-3.3.3-natives-linux.jar",
		"net.neoforged:neoforge:21.1.1:universal@zip":          "net/neoforged/neoforge/21.1.1/neoforge-21.1.1-universal.zip",
		"org.lwjgl.lwjgl:lwjgl-platform:2.9.4+legacyfabric.18": "org/lwjgl/lwjgl/lwjgl-platform/2.9.4+legacyfabric.18/lwjgl-platform-2.9.4+legacyfabric.18.jar",
	}
	for in, want := range cases {
		if got := MavenPath(in); got != want {
			t.Errorf("%s: got %s want %s", in, got, want)
		}
	}
}

func mustVersion(t *testing.T, s string) *Version {
	t.Helper()
	var v Version
	if err := json.Unmarshal([]byte(s), &v); err != nil {
		t.Fatal(err)
	}
	return &v
}

func TestResolveLibraries(t *testing.T) {
	v := mustVersion(t, `{"libraries":[
	 {"name":"x:child:2","url":"https://m.example/"},
	 {"name":"x:child:1","downloads":{"artifact":{"path":"x/child/1/child-1.jar","url":"u","sha1":"s","size":1}}},
	 {"name":"org.lwjgl:lwjgl:3:natives-linux","downloads":{"artifact":{"path":"p/linux.jar","url":"u1"}},"rules":[{"action":"allow","os":{"name":"linux"}}]},
	 {"name":"org.lwjgl:lwjgl:3:natives-windows","downloads":{"artifact":{"path":"p/win.jar","url":"u2"}},"rules":[{"action":"allow","os":{"name":"windows"}}]},
	 {"name":"old:plat:1","natives":{"linux":"natives-linux","windows":"natives-windows-${arch}"},"extract":{"exclude":["META-INF/"]}},
	 {"name":"old:withdl:1","natives":{"linux":"natives-linux"},"downloads":{"classifiers":{"natives-linux":{"path":"old/n.jar","url":"un","sha1":"x","size":5}}}}
	]}`)
	l := v.ResolveLibraries(Env{OS: "linux", Arch: "x86_64"}, "/lib", "https://libs.example/")
	var names []string
	for _, c := range l.Classpath {
		rel, _ := filepath.Rel(filepath.FromSlash("/lib"), c)
		names = append(names, filepath.ToSlash(rel))
	}
	// child:2 wins over child:1 (first wins), linux natives only, old-style natives not on classpath.
	want := []string{"x/child/2/child-2.jar", "p/linux.jar"}
	if !reflect.DeepEqual(names, want) {
		t.Fatalf("classpath %v want %v", names, want)
	}
	if len(l.Natives) != 2 || !strings.HasSuffix(filepath.ToSlash(l.Natives[0].Path), "old/plat/1/plat-1-natives-linux.jar") || l.Natives[0].Exclude[0] != "META-INF/" {
		t.Fatalf("natives %+v", l.Natives)
	}
	for _, it := range l.Items {
		if strings.Contains(it.Path, "child-2") && it.URL != "https://m.example/x/child/2/child-2.jar" {
			t.Fatalf("maven url %s", it.URL)
		}
		if strings.Contains(it.Path, "plat-1-natives-linux") && it.URL != "https://libs.example/old/plat/1/plat-1-natives-linux.jar" {
			t.Fatalf("fallback url %s", it.URL)
		}
	}
	w := v.ResolveLibraries(Env{OS: "windows", Arch: "x86"}, "/lib", "https://libs.example/")
	if len(w.Natives) != 1 || !strings.HasSuffix(filepath.ToSlash(w.Natives[0].Path), "plat-1-natives-windows-32.jar") {
		t.Fatalf("windows ${arch}: %+v", w.Natives)
	}
}

func TestConflictingASMIsDropped(t *testing.T) {
	v := mustVersion(t, `{"libraries":[{"name":"org.ow2.asm:asm:9.10.1"},{"name":"net.minecraft:launchwrapper:1.5"},{"name":"org.ow2.asm:asm-all:4.1"}]}`)
	l := v.ResolveLibraries(Env{OS: "linux", Arch: "x86_64"}, "/lib", "https://x/")
	if len(l.Classpath) != 2 || strings.Contains(strings.Join(l.Classpath, " "), "asm-all") {
		t.Fatalf("asm-all must be dropped when modern ASM is present: %v", l.Classpath)
	}
	// ...but a legacy-only version (e.g. Forge 1.8.9) keeps it.
	v = mustVersion(t, `{"libraries":[{"name":"org.ow2.asm:asm-all:5.0.3"}]}`)
	if l := v.ResolveLibraries(Env{OS: "linux", Arch: "x86_64"}, "/lib", "https://x/"); len(l.Classpath) != 1 {
		t.Fatalf("legacy asm-all must stay: %v", l.Classpath)
	}
}

func writeVersion(t *testing.T, dir, id, body string) {
	t.Helper()
	os.MkdirAll(filepath.Join(dir, id), 0o755)
	if err := os.WriteFile(filepath.Join(dir, id, id+".json"), []byte(body), 0o644); err != nil {
		t.Fatal(err)
	}
}

func TestInheritance(t *testing.T) {
	dir := t.TempDir()
	writeVersion(t, dir, "1.21.1", `{"id":"1.21.1","type":"release","mainClass":"Vanilla","assets":"17",
	  "assetIndex":{"id":"17","url":"u"},"downloads":{"client":{"url":"c","sha1":"s"}},
	  "javaVersion":{"majorVersion":21},"libraries":[{"name":"g:a:1"}],
	  "arguments":{"game":["--username","${auth_player_name}"],"jvm":["-cp","${classpath}"]}}`)
	// Forge-style: concatenates arguments, adds libs, own main class.
	writeVersion(t, dir, "forge", `{"id":"forge","inheritsFrom":"1.21.1","mainClass":"cpw.Bootstrap","libraries":[{"name":"g:a:2"},{"name":"f:b:1"}],
	  "arguments":{"game":["--launchTarget","forge_client"],"jvm":["-DlibraryDirectory=${library_directory}"]}}`)
	v, err := LoadResolved(dir, "forge")
	if err != nil {
		t.Fatal(err)
	}
	if v.MainClass != "cpw.Bootstrap" || v.JarID != "1.21.1" || v.JavaMajor() != 21 || v.Assets != "17" || v.Downloads["client"].URL != "c" {
		t.Fatalf("merge: %+v", v)
	}
	if len(v.Libraries) != 3 || v.Libraries[0].Name != "g:a:2" { // child first
		t.Fatalf("libs %+v", v.Libraries)
	}
	vars := map[string]string{"auth_player_name": "S", "library_directory": "/L", "classpath": "CP", "natives_directory": "/N"}
	env := Env{OS: "linux"}
	if got := strings.Join(v.GameArgs(env, vars), " "); got != "--username S --launchTarget forge_client" {
		t.Fatalf("game: %s", got)
	}
	if got := strings.Join(v.JVMArgs(env, vars), " "); got != "-cp CP -DlibraryDirectory=/L -Djava.library.path=/N" {
		t.Fatalf("jvm: %s", got)
	}

	// Legacy parent (string args) + Babric-style child that supplies its own game args.
	writeVersion(t, dir, "b1.7.3", `{"id":"b1.7.3","type":"old_beta","mainClass":"Launch","minecraftArguments":"${auth_player_name} ${auth_session}"}`)
	writeVersion(t, dir, "babric", `{"id":"babric","inheritsFrom":"b1.7.3","mainClass":"Knot","arguments":{"game":["${auth_player_name}","--gameDir","${game_directory}"],"jvm":["-cp","${classpath}"]}}`)
	b, _ := LoadResolved(dir, "babric")
	if got := strings.Join(b.GameArgs(env, map[string]string{"auth_player_name": "P", "game_directory": "/g"}), " "); got != "P --gameDir /g" {
		t.Fatalf("babric game: %s", got)
	}
	if b.JavaMajor() != 8 {
		t.Fatal("no javaVersion means Java 8")
	}

	// Legacy Forge: child has its own string; parent has string too.
	writeVersion(t, dir, "oldforge", `{"id":"oldforge","inheritsFrom":"b1.7.3","jar":"b1.7.3","minecraftArguments":"${auth_player_name} --tweakClass X"}`)
	f, _ := LoadResolved(dir, "oldforge")
	if got := strings.Join(f.GameArgs(env, map[string]string{"auth_player_name": "P"}), " "); got != "P --tweakClass X" {
		t.Fatalf("oldforge: %s", got)
	}
	// Standalone profile that borrows a jar.
	writeVersion(t, dir, "standalone", `{"id":"standalone","jar":"1.7.10","mainClass":"M"}`)
	s, _ := LoadResolved(dir, "standalone")
	if s.JarID != "1.7.10" {
		t.Fatalf("jar key: %s", s.JarID)
	}
	if _, err := LoadResolved(dir, "missing"); err == nil {
		t.Fatal("missing version must error")
	}
}

func TestExtractNatives(t *testing.T) {
	dir := t.TempDir()
	jar := filepath.Join(dir, "n.jar")
	f, _ := os.Create(jar)
	zw := zip.NewWriter(f)
	for name, body := range map[string]string{"liblwjgl.so": "x", "META-INF/MANIFEST.MF": "m", "../evil.so": "bad", "sub/dir.so": "y"} {
		w, _ := zw.Create(name)
		w.Write([]byte(body))
	}
	zw.Close()
	f.Close()
	out := filepath.Join(dir, "natives")
	os.MkdirAll(out, 0o755)
	os.WriteFile(filepath.Join(out, "stale.so"), []byte("old"), 0o644)
	if err := ExtractNatives([]NativeJar{{Path: jar, Exclude: []string{"META-INF/"}}}, out); err != nil {
		t.Fatal(err)
	}
	for _, want := range []string{"liblwjgl.so", "sub/dir.so"} {
		if _, err := os.Stat(filepath.Join(out, want)); err != nil {
			t.Errorf("missing %s", want)
		}
	}
	for _, bad := range []string{"META-INF", "stale.so", "../evil.so"} {
		if _, err := os.Stat(filepath.Join(out, bad)); err == nil {
			t.Errorf("%s should not exist", bad)
		}
	}
	if _, err := os.Stat(filepath.Join(dir, "evil.so")); err == nil {
		t.Error("zip-slip escaped the natives directory")
	}
}

func TestSupportedList(t *testing.T) {
	for _, v := range []string{"26.3", "1.21.11", "1.21.1", "1.12.2", "1.8.9", "b1.7.3"} {
		if !IsSupported(v) {
			t.Errorf("%s must be supported", v)
		}
	}
	if IsSupported("1.7.10") {
		t.Error("1.7.10 is not in the supported set")
	}
}
