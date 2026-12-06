package launcher

import (
	"archive/zip"
	"bytes"
	"crypto/sha1"
	"encoding/hex"
	"encoding/json"
	"fmt"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"runtime"
	"strings"
	"testing"
	"time"

	"pioneers-mc/internal/core"
	"pioneers-mc/internal/instance"
	"pioneers-mc/internal/mc"
	"pioneers-mc/internal/task"
)

func TestSplitArgs(t *testing.T) {
	got := SplitArgs(`-Xms1G  -Dname="two words" -Dx='a b' "" plain`)
	want := []string{"-Xms1G", "-Dname=two words", "-Dx=a b", "", "plain"}
	if fmt.Sprint(got) != fmt.Sprint(want) || len(got) != len(want) {
		t.Fatalf("%q", got)
	}
	if len(SplitArgs("   ")) != 0 {
		t.Fatal("blank")
	}
}

func TestLogFormatter(t *testing.T) {
	in := `<log4j:Event logger="net.minecraft.client.Main" timestamp="1796596423167" level="INFO" thread="Render thread">
    <log4j:Message><![CDATA[Setting user: Player]]></log4j:Message>
  </log4j:Event>
plain stdout line
<log4j:Event logger="a.B" timestamp="1796596423277" level="ERROR" thread="Download-2">
    <log4j:Message><![CDATA[first line
second line]]></log4j:Message>
    <log4j:Throwable><![CDATA[java.lang.Boom: x
	at a.b(C.java:1)
]]></log4j:Throwable>
  </log4j:Event>`
	var f LogFormatter
	var out []string
	for _, l := range strings.Split(in, "\n") {
		out = append(out, f.Feed(l)...)
	}
	got := strings.Join(out, "\n")
	for _, want := range []string{"[Render thread/INFO] (Main) Setting user: Player", "plain stdout line", "[Download-2/ERROR] (B) first line", "second line", "java.lang.Boom: x", "\tat a.b(C.java:1)"} {
		if !strings.Contains(got, want) {
			t.Errorf("missing %q in:\n%s", want, got)
		}
	}
	if strings.Contains(got, "<log4j") || strings.Contains(got, "CDATA") {
		t.Errorf("xml leaked:\n%s", got)
	}
}

func sha(b []byte) string { h := sha1.Sum(b); return hex.EncodeToString(h[:]) }

func zipOf(files map[string]string) []byte {
	var buf bytes.Buffer
	zw := zip.NewWriter(&buf)
	for n, b := range files {
		w, _ := zw.Create(n)
		w.Write([]byte(b))
	}
	zw.Close()
	return buf.Bytes()
}

// mockWorld serves a tiny fake Mojang: manifest, a version, libraries, assets.
func mockWorld(t *testing.T) (*httptest.Server, core.Endpoints) {
	t.Helper()
	files := map[string][]byte{}
	mux := http.NewServeMux()
	srv := httptest.NewServer(mux)
	t.Cleanup(srv.Close)
	serve := func(path string, b []byte) string {
		files[path] = b
		return srv.URL + path
	}

	client := []byte("CLIENT-JAR")
	lib := zipOf(map[string]string{"Lib.class": "x"})
	nat := zipOf(map[string]string{"libnative.so": "native", "META-INF/MANIFEST.MF": "m"})
	asset1, asset2 := []byte("icon-bytes"), []byte("sound-bytes")
	index, _ := json.Marshal(map[string]any{"map_to_resources": false, "objects": map[string]any{
		"icons/a.png":  map[string]any{"hash": sha(asset1), "size": len(asset1)},
		"sounds/b.ogg": map[string]any{"hash": sha(asset2), "size": len(asset2)},
	}})
	serve("/assets/"+sha(asset1)[:2]+"/"+sha(asset1), asset1)
	serve("/assets/"+sha(asset2)[:2]+"/"+sha(asset2), asset2)

	ver, _ := json.Marshal(map[string]any{
		"id": "9.9", "type": "release", "mainClass": "net.test.Main", "assets": "idx",
		"javaVersion": map[string]any{"majorVersion": 17},
		"assetIndex":  map[string]any{"id": "idx", "sha1": sha(index), "size": len(index), "url": serve("/idx.json", index)},
		"downloads":   map[string]any{"client": map[string]any{"url": serve("/client.jar", client), "sha1": sha(client), "size": len(client)}},
		"libraries": []any{
			map[string]any{"name": "t:lib:1", "downloads": map[string]any{"artifact": map[string]any{"path": "t/lib/1/lib-1.jar", "url": serve("/lib.jar", lib), "sha1": sha(lib), "size": len(lib)}}},
			map[string]any{"name": "t:nat:1", "natives": map[string]string{"linux": "natives-linux", "windows": "natives-windows", "osx": "natives-osx"}, "extract": map[string]any{"exclude": []string{"META-INF/"}},
				"downloads": map[string]any{"classifiers": map[string]any{
					"natives-linux":   map[string]any{"path": "t/nat/1/nat-1-natives-linux.jar", "url": serve("/nat.jar", nat), "sha1": sha(nat), "size": len(nat)},
					"natives-windows": map[string]any{"path": "t/nat/1/nat-1-natives-windows.jar", "url": srv.URL + "/nat.jar", "sha1": sha(nat), "size": len(nat)},
					"natives-osx":     map[string]any{"path": "t/nat/1/nat-1-natives-osx.jar", "url": srv.URL + "/nat.jar", "sha1": sha(nat), "size": len(nat)},
				}}},
		},
		"arguments": map[string]any{
			"jvm": []any{"-Djava.library.path=${natives_directory}", "-cp", "${classpath}"},
			"game": []any{"--username", "${auth_player_name}", "--uuid", "${auth_uuid}", "--gameDir", "${game_directory}", "--assetsDir", "${assets_root}",
				map[string]any{"rules": []any{map[string]any{"action": "allow", "features": map[string]any{"has_custom_resolution": true}}}, "value": []string{"--width", "${resolution_width}", "--height", "${resolution_height}"}}},
		},
	})
	verURL := serve("/9.9.json", ver)
	manifest, _ := json.Marshal(map[string]any{
		"latest":   map[string]string{"release": "9.9"},
		"versions": []any{map[string]any{"id": "9.9", "type": "release", "url": verURL, "sha1": sha(ver)}},
	})
	serve("/manifest.json", manifest)

	mux.HandleFunc("/", func(w http.ResponseWriter, r *http.Request) {
		if b, ok := files[r.URL.Path]; ok {
			w.Write(b)
			return
		}
		http.NotFound(w, r)
	})
	return srv, core.Endpoints{
		VersionManifest: srv.URL + "/manifest.json",
		AssetsBase:      srv.URL + "/assets/",
		LibrariesBase:   srv.URL + "/libs/",
	}
}

func fakeJava(t *testing.T, dir string) string {
	t.Helper()
	p := filepath.Join(dir, "fakejava.sh")
	script := `#!/bin/sh
printf '%s\n' "$@" > "$PMC_ARGS_OUT"
echo '<log4j:Event logger="game.Main" timestamp="1796596423167" level="INFO" thread="main">'
echo '  <log4j:Message><![CDATA[hello from the fake game]]></log4j:Message>'
echo '</log4j:Event>'
echo "plain line"
exit ${PMC_EXIT:-0}
`
	if err := os.WriteFile(p, []byte(script), 0o755); err != nil {
		t.Fatal(err)
	}
	return p
}

func waitDone(t *testing.T, tk *task.Task) task.Snapshot {
	t.Helper()
	for i := 0; i < 400; i++ {
		if !tk.Active() {
			return tk.Snapshot(0)
		}
		time.Sleep(25 * time.Millisecond)
	}
	t.Fatalf("task never finished: %+v", tk.Snapshot(0))
	return task.Snapshot{}
}

func TestPrepareAndLaunchEndToEnd(t *testing.T) {
	if runtime.GOOS == "windows" {
		t.Skip("fake java is a shell script")
	}
	_, ep := mockWorld(t)
	root := t.TempDir()
	l, err := New(core.NewDirs(filepath.Join(root, "home")), ep)
	if err != nil {
		t.Fatal(err)
	}
	l.HTTP.Retries = 0
	l.SetConfig(core.Config{Username: "Alex", DefaultMemoryMB: 1536})

	argsOut := filepath.Join(root, "args.txt")
	t.Setenv("PMC_ARGS_OUT", argsOut)
	in := &instance.Instance{Name: "Test", MCVersion: "9.9", Width: 800, Height: 600, JVMArgs: `-Dfoo="a b"`, JavaPath: fakeJava(t, root)}
	if err := l.NewInstance(t.Context(), in); err != nil {
		t.Fatal(err)
	}
	if in.MemoryMB != 1536 {
		t.Fatalf("default memory not applied: %d", in.MemoryMB)
	}
	if err := l.NewInstance(t.Context(), &instance.Instance{Name: "Nope", MCVersion: "0.0"}); err == nil {
		t.Fatal("unknown version accepted")
	}
	if err := l.NewInstance(t.Context(), &instance.Instance{Name: "Nope", MCVersion: "9.9", Loader: "forge"}); err == nil {
		t.Fatal("unknown loader endpoints should fail")
	}

	// Prepare only.
	tk, started, err := l.Start(in.ID, false)
	if err != nil || !started {
		t.Fatal(err)
	}
	if sn := waitDone(t, tk); sn.State != task.Done {
		t.Fatalf("prepare: %+v", sn)
	}
	d := l.Dirs
	for _, p := range []string{
		filepath.Join(d.Versions, "9.9", "9.9.json"), filepath.Join(d.Versions, "9.9", "9.9.jar"),
		filepath.Join(d.Libraries, "t/lib/1/lib-1.jar"), filepath.Join(d.Assets, "indexes", "idx.json"),
		filepath.Join(l.Store.NativesDir(in.ID), "libnative.so"),
	} {
		if _, err := os.Stat(p); err != nil {
			t.Errorf("missing %s", p)
		}
	}
	if _, err := os.Stat(filepath.Join(l.Store.NativesDir(in.ID), "META-INF")); err == nil {
		t.Error("excluded natives entry extracted")
	}

	// Launch.
	tk, started, err = l.Start(in.ID, true)
	if err != nil || !started {
		t.Fatalf("start: %v", err)
	}
	if _, again, _ := l.Start(in.ID, true); again && tk.Active() {
		t.Error("a second launch of a busy instance must be refused")
	}
	sn := waitDone(t, tk)
	if sn.State != task.Done {
		t.Fatalf("launch: %+v", sn)
	}
	log := strings.Join(sn.Lines, "\n")
	if !strings.Contains(log, "(Main) hello from the fake game") || !strings.Contains(log, "plain line") || strings.Contains(log, "<log4j") {
		t.Errorf("console output:\n%s", log)
	}

	b, err := os.ReadFile(argsOut)
	if err != nil {
		t.Fatal(err)
	}
	args := strings.Split(strings.TrimSpace(string(b)), "\n")
	has := func(a string) int {
		for i, x := range args {
			if x == a {
				return i
			}
		}
		t.Errorf("arg %q missing in %q", a, args)
		return -1
	}
	has("-Xmx1536M")
	has("-Dfoo=a b")
	has("net.test.Main")
	if i := has("--username"); i >= 0 && args[i+1] != "Alex" {
		t.Errorf("username %q", args[i+1])
	}
	if i := has("--uuid"); i >= 0 && len(args[i+1]) != 32 {
		t.Errorf("uuid %q", args[i+1])
	}
	if i := has("--width"); i >= 0 && (args[i+1] != "800" || args[i+3] != "600") {
		t.Errorf("resolution %q", args[i:i+4])
	}
	if i := has("--gameDir"); i >= 0 && args[i+1] != l.Store.GameDir(in.ID) {
		t.Errorf("gameDir %q", args[i+1])
	}
	if i := has("-cp"); i >= 0 {
		cp := args[i+1]
		if !strings.Contains(cp, "lib-1.jar") || !strings.HasSuffix(cp, "9.9.jar") || strings.Contains(cp, "natives-linux") {
			t.Errorf("classpath %q", cp)
		}
	}
	// main class comes after all JVM args and before game args
	if has("net.test.Main") > has("--username") {
		t.Error("main class must precede game arguments")
	}
	if got, _ := l.Store.Get(in.ID); got.LastPlayed.IsZero() {
		t.Error("LastPlayed not recorded")
	}

	// A crashing game is reported as failed with its exit code.
	t.Setenv("PMC_EXIT", "3")
	tk, _, _ = l.Start(in.ID, true)
	if sn := waitDone(t, tk); sn.State != task.Failed || sn.ExitCode != 3 {
		t.Fatalf("crash: %+v", sn)
	}
}

func TestKill(t *testing.T) {
	if runtime.GOOS == "windows" {
		t.Skip("shell script")
	}
	_, ep := mockWorld(t)
	root := t.TempDir()
	l, _ := New(core.NewDirs(filepath.Join(root, "home")), ep)
	java := filepath.Join(root, "sleepy.sh")
	os.WriteFile(java, []byte("#!/bin/sh\necho started\nsleep 60\n"), 0o755)
	in := &instance.Instance{Name: "k", MCVersion: "9.9", MemoryMB: 512, JavaPath: java}
	if err := l.NewInstance(t.Context(), in); err != nil {
		t.Fatal(err)
	}
	tk, _, _ := l.Start(in.ID, true)
	for i := 0; i < 200 && tk.State() != task.Running; i++ {
		time.Sleep(20 * time.Millisecond)
	}
	if tk.State() != task.Running {
		t.Fatalf("never ran: %+v", tk.Snapshot(0))
	}
	start := time.Now()
	tk.Kill()
	sn := waitDone(t, tk)
	if sn.State != task.Done || time.Since(start) > 8*time.Second {
		t.Fatalf("a user-stopped game should end cleanly and promptly (%v): %+v", time.Since(start), sn)
	}
	if !strings.Contains(strings.Join(sn.Lines, "\n"), "was stopped") {
		t.Errorf("no stop message: %v", sn.Lines)
	}
}

func TestOfflineUsesCachedManifest(t *testing.T) {
	srv, ep := mockWorld(t)
	root := t.TempDir()
	l, _ := New(core.NewDirs(filepath.Join(root, "home")), ep)
	l.HTTP.Retries = 0
	if _, err := l.Versions(t.Context(), false); err == nil {
		// 9.9 is not a "supported" id, so the curated list is empty - but must not error.
	}
	vs, err := l.Versions(t.Context(), true)
	if err != nil || len(vs) != 1 || vs[0].Supported {
		t.Fatalf("versions: %+v %v", vs, err)
	}
	srv.Close() // network goes away
	os.Chtimes(filepath.Join(l.Dirs.Cache, "version_manifest_v2.json"), time.Now().Add(-time.Hour), time.Now().Add(-time.Hour))
	if vs, err := l.Versions(t.Context(), true); err != nil || len(vs) != 1 {
		t.Fatalf("stale cache should be used offline: %v", err)
	}
}

func TestSnapshotLinesNeverNil(t *testing.T) {
	m := task.NewManager()
	tk, _ := m.Start("x")
	tk.Logf("one")
	sn := tk.Snapshot(1)
	if sn.Lines == nil || len(sn.Lines) != 0 || sn.Next != 1 {
		t.Fatalf("%+v", sn)
	}
	if b, _ := json.Marshal(sn); !strings.Contains(string(b), `"lines":[]`) {
		t.Fatalf("lines must marshal as []: %s", b)
	}
}

func TestInheritingProfileGetsOwnJar(t *testing.T) {
	_, ep := mockWorld(t)
	l, _ := New(core.NewDirs(filepath.Join(t.TempDir(), "home")), ep)
	vd := l.Dirs.Versions
	os.MkdirAll(filepath.Join(vd, "9.9"), 0o755)
	os.WriteFile(filepath.Join(vd, "9.9", "9.9.json"), []byte(`{"id":"9.9","mainClass":"M"}`), 0o644)
	os.WriteFile(filepath.Join(vd, "9.9", "9.9.jar"), []byte("VANILLA"), 0o644)
	os.MkdirAll(filepath.Join(vd, "neo-1"), 0o755)
	os.WriteFile(filepath.Join(vd, "neo-1", "neo-1.json"), []byte(`{"id":"neo-1","inheritsFrom":"9.9"}`), 0o644)
	v, err := mc.LoadResolved(vd, "neo-1")
	if err != nil {
		t.Fatal(err)
	}
	jar, err := l.clientJar(v)
	if err != nil || filepath.Base(jar) != "neo-1.jar" {
		t.Fatalf("jar=%s err=%v (must be named after the profile)", jar, err)
	}
	if b, _ := os.ReadFile(jar); string(b) != "VANILLA" {
		t.Fatalf("contents %q", b)
	}
	if jar2, _ := l.clientJar(v); jar2 != jar { // idempotent
		t.Fatal("second call differs")
	}
	van, _ := mc.LoadResolved(vd, "9.9")
	if j, _ := l.clientJar(van); filepath.Base(j) != "9.9.jar" {
		t.Fatalf("vanilla uses its own jar: %s", j)
	}
}
