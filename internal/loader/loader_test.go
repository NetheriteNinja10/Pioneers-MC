package loader

import (
	"archive/zip"
	"context"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"testing"

	"pioneers-mc/internal/core"
	"pioneers-mc/internal/dl"
	"pioneers-mc/internal/task"
)

func TestNeoForgePrefix(t *testing.T) {
	cases := map[string]string{"1.21.1": "21.1.", "1.21": "21.0.", "1.21.11": "21.11.", "26.3": "26.3.", "26.1.2": "26.1.2."}
	for in, want := range cases {
		if got := NeoForgePrefix(in); got != want {
			t.Errorf("%s: got %s want %s", in, got, want)
		}
	}
}

func TestVersionOrdering(t *testing.T) {
	vs := []Version{{Version: "21.1.9"}, {Version: "21.1.10"}, {Version: "21.1.10-beta"}, {Version: "21.1.2"}, {Version: "11.15.1.2318-1.8.9"}}
	sortVersionsDesc(vs)
	want := []string{"21.1.10", "21.1.10-beta", "21.1.9", "21.1.2", "11.15.1.2318-1.8.9"}
	for i, w := range want {
		if vs[i].Version != w {
			t.Fatalf("position %d: got %s want %s (%+v)", i, vs[i].Version, w, vs)
		}
	}
}

func newMgr(t *testing.T, ep core.Endpoints) *Manager {
	dirs := core.NewDirs(t.TempDir())
	if err := dirs.Ensure(); err != nil {
		t.Fatal(err)
	}
	c := dl.New()
	c.Retries = 0
	return &Manager{Dirs: dirs, EP: ep, HTTP: c}
}

func TestListAndInstallFabricFallback(t *testing.T) {
	mux := http.NewServeMux()
	// "main" fabric rejects the old version, the legacy meta knows it.
	main := httptest.NewServer(mux)
	defer main.Close()
	mux.HandleFunc("/v2/versions/loader/1.8.9", func(w http.ResponseWriter, r *http.Request) { http.Error(w, "no", 400) })
	legacy := http.NewServeMux()
	ls := httptest.NewServer(legacy)
	defer ls.Close()
	legacy.HandleFunc("/v2/versions/loader/1.8.9", func(w http.ResponseWriter, r *http.Request) {
		w.Write([]byte(`[{"loader":{"version":"0.2","stable":false}},{"loader":{"version":"0.1","stable":true}}]`))
	})
	legacy.HandleFunc("/v2/versions/loader/1.8.9/0.1/profile/json", func(w http.ResponseWriter, r *http.Request) {
		w.Write([]byte(`{"id":"fabric-loader-0.1-1.8.9","inheritsFrom":"1.8.9","mainClass":"Knot"}`))
	})
	m := newMgr(t, core.Endpoints{FabricMeta: main.URL, LegacyFabricMeta: ls.URL})
	vs, err := m.List(context.Background(), Fabric, "1.8.9")
	if err != nil || len(vs) != 2 || !vs[1].Recommended || vs[0].Recommended {
		t.Fatalf("list: %+v %v", vs, err)
	}
	if vs, _ := m.List(context.Background(), Fabric, "9.9.9"); len(vs) != 0 {
		t.Fatal("unknown version should list nothing")
	}
	id, err := m.Install(context.Background(), Fabric, "1.8.9", "0.1", "", task.Nop)
	if err != nil || id != "fabric-loader-0.1-1.8.9" {
		t.Fatalf("install: %q %v", id, err)
	}
	if _, err := os.Stat(filepath.Join(m.Dirs.Versions, id, id+".json")); err != nil {
		t.Fatal(err)
	}
	// Second call is served from the marker.
	if id2, err := m.Install(context.Background(), Fabric, "1.8.9", "0.1", "", task.Nop); err != nil || id2 != id {
		t.Fatalf("reinstall: %q %v", id2, err)
	}
}

func TestListForgeAndNeoForge(t *testing.T) {
	mux := http.NewServeMux()
	srv := httptest.NewServer(mux)
	defer srv.Close()
	mux.HandleFunc("/net/minecraftforge/forge/maven-metadata.xml", func(w http.ResponseWriter, r *http.Request) {
		w.Write([]byte(`<metadata><versioning><versions>
		 <version>1.12.2-14.23.5.2858</version><version>1.12.2-14.23.5.2859</version><version>1.12.2-14.23.5.2860</version>
		 <version>1.8.9-11.15.1.2318-1.8.9</version><version>1.8.9-11.15.1.1875</version><version>1.21.1-52.1.0</version>
		 </versions></versioning></metadata>`))
	})
	mux.HandleFunc("/promos.json", func(w http.ResponseWriter, r *http.Request) {
		w.Write([]byte(`{"promos":{"1.12.2-recommended":"14.23.5.2859","1.8.9-latest":"11.15.1.2318"}}`))
	})
	mux.HandleFunc("/api/maven/versions/releases/net/neoforged/neoforge", func(w http.ResponseWriter, r *http.Request) {
		w.Write([]byte(`{"versions":["21.1.1","21.1.10","21.1.9","21.11.3","21.11.4-beta","26.3.0.5"]}`))
	})
	m := newMgr(t, core.Endpoints{ForgeMaven: srv.URL, ForgePromos: srv.URL + "/promos.json", NeoForgeMaven: srv.URL})
	ctx := context.Background()

	f, _ := m.List(ctx, Forge, "1.12.2")
	if len(f) != 3 || f[0].Version != "14.23.5.2860" || !f[1].Recommended || f[0].Recommended {
		t.Fatalf("forge 1.12.2: %+v", f)
	}
	f, _ = m.List(ctx, Forge, "1.8.9")
	if len(f) != 2 || f[0].Version != "11.15.1.2318-1.8.9" || !f[0].Recommended {
		t.Fatalf("forge 1.8.9: %+v", f)
	}
	if f, _ := m.List(ctx, Forge, "1.12"); len(f) != 0 { // "1.12" must not match "1.12.2-..."
		t.Fatalf("prefix leak: %+v", f)
	}
	n, _ := m.List(ctx, NeoForge, "1.21.1")
	if len(n) != 3 || n[0].Version != "21.1.10" || !n[0].Recommended { // 21.11.x must not leak in
		t.Fatalf("neoforge 1.21.1: %+v", n)
	}
	n, _ = m.List(ctx, NeoForge, "1.21.11")
	if len(n) != 2 || n[0].Version != "21.11.4-beta" || n[0].Stable || n[0].Recommended || n[1].Version != "21.11.3" || !n[1].Recommended {
		t.Fatalf("neoforge 1.21.11: %+v", n)
	}
	if n, _ := m.List(ctx, NeoForge, "26.3"); len(n) != 1 || n[0].Version != "26.3.0.5" {
		t.Fatalf("neoforge 26.3: %+v", n)
	}
	if n, _ := m.List(ctx, NeoForge, "1.12.2"); len(n) != 0 {
		t.Fatal("no neoforge for 1.12.2")
	}
}

func TestLegacyForgeProfileInstall(t *testing.T) {
	m := newMgr(t, core.Endpoints{})
	jar := filepath.Join(t.TempDir(), "installer.jar")
	f, _ := os.Create(jar)
	zw := zip.NewWriter(f)
	w, _ := zw.Create("install_profile.json")
	w.Write([]byte(`{"install":{"path":"net.minecraftforge:forge:1.8.9-1","filePath":"forge-universal.jar"},
	  "versionInfo":{"id":"1.8.9-forge1.8.9-1","inheritsFrom":"1.8.9","mainClass":"net.minecraft.launchwrapper.Launch"}}`))
	w, _ = zw.Create("forge-universal.jar")
	w.Write([]byte("JARDATA"))
	zw.Close()
	f.Close()

	id, err := m.installLegacyProfile(jar, task.Nop)
	if err != nil || id != "1.8.9-forge1.8.9-1" {
		t.Fatalf("%q %v", id, err)
	}
	b, err := os.ReadFile(filepath.Join(m.Dirs.Libraries, "net/minecraftforge/forge/1.8.9-1/forge-1.8.9-1.jar"))
	if err != nil || string(b) != "JARDATA" {
		t.Fatalf("library not extracted: %v %q", err, b)
	}
	if _, err := os.Stat(filepath.Join(m.Dirs.Versions, id, id+".json")); err != nil {
		t.Fatal(err)
	}
	// A modern installer (no versionInfo) is not handled here.
	f, _ = os.Create(jar)
	zw = zip.NewWriter(f)
	w, _ = zw.Create("install_profile.json")
	w.Write([]byte(`{"spec":1,"processors":[]}`))
	zw.Close()
	f.Close()
	if id, err := m.installLegacyProfile(jar, task.Nop); id != "" || err != nil {
		t.Fatalf("modern installer misdetected: %q %v", id, err)
	}
}
