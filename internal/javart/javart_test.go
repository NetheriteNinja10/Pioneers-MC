package javart

import (
	"archive/tar"
	"archive/zip"
	"bytes"
	"compress/gzip"
	"context"
	"crypto/sha256"
	"encoding/hex"
	"fmt"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"runtime"
	"strings"
	"sync/atomic"
	"testing"

	"pioneers-mc/internal/core"
	"pioneers-mc/internal/dl"
)

// fakeJRE builds a Temurin-shaped archive whose "java" prints a version.
func fakeJRE(t *testing.T, evil bool) (data []byte, name string) {
	t.Helper()
	exe := "#!/bin/sh\necho 'openjdk version \"fake\"' >&2\n"
	if runtime.GOOS == "windows" {
		// zip archive with a (non-runnable) java.exe; extraction is what we test
		var buf bytes.Buffer
		zw := zip.NewWriter(&buf)
		w, _ := zw.Create("jdk-1/bin/java.exe")
		w.Write([]byte("MZ"))
		zw.Close()
		return buf.Bytes(), "jre.zip"
	}
	var buf bytes.Buffer
	gz := gzip.NewWriter(&buf)
	tw := tar.NewWriter(gz)
	add := func(h *tar.Header, body string) {
		h.Size = int64(len(body))
		tw.WriteHeader(h)
		tw.Write([]byte(body))
	}
	add(&tar.Header{Name: "jdk-1/bin/java", Mode: 0o755, Typeflag: tar.TypeReg}, exe)
	add(&tar.Header{Name: "jdk-1/release", Mode: 0o644, Typeflag: tar.TypeReg}, "JAVA_VERSION=fake")
	tw.WriteHeader(&tar.Header{Name: "jdk-1/lib/link", Typeflag: tar.TypeSymlink, Linkname: "../release"})
	if evil {
		add(&tar.Header{Name: "jdk-1/../../escape.txt", Mode: 0o644, Typeflag: tar.TypeReg}, "bad")
		tw.WriteHeader(&tar.Header{Name: "jdk-1/lib/evil", Typeflag: tar.TypeSymlink, Linkname: "/etc/passwd"})
	}
	tw.Close()
	gz.Close()
	return buf.Bytes(), "jre.tar.gz"
}

func TestEnsure(t *testing.T) {
	if runtime.GOOS == "windows" {
		t.Skip("fake java is a shell script")
	}
	data, name := fakeJRE(t, true)
	sum := sha256.Sum256(data)
	var apiHits, binHits int32
	mux := http.NewServeMux()
	srv := httptest.NewServer(mux)
	defer srv.Close()
	mux.HandleFunc("/v3/assets/latest/21/hotspot", func(w http.ResponseWriter, r *http.Request) {
		atomic.AddInt32(&apiHits, 1)
		q := r.URL.Query()
		if q.Get("image_type") != "jre" || q.Get("os") == "" || q.Get("architecture") == "" {
			http.Error(w, "bad query", 400)
			return
		}
		fmt.Fprintf(w, `[{"binary":{"package":{"name":%q,"link":%q,"checksum":%q}},"version":{"semver":"21.0.1+1"}}]`,
			name, srv.URL+"/bin/"+name, hex.EncodeToString(sum[:]))
	})
	mux.HandleFunc("/bin/", func(w http.ResponseWriter, r *http.Request) { atomic.AddInt32(&binHits, 1); w.Write(data) })
	mux.HandleFunc("/v3/assets/latest/99/hotspot", func(w http.ResponseWriter, r *http.Request) { w.Write([]byte("[]")) })

	root := t.TempDir()
	m := &Manager{Dirs: core.NewDirs(filepath.Join(root, "home")), EP: core.Endpoints{Adoptium: srv.URL}, HTTP: dl.New()}
	if err := m.Dirs.Ensure(); err != nil {
		t.Fatal(err)
	}
	j, err := m.Ensure(context.Background(), 21, nil)
	if err != nil {
		t.Fatal(err)
	}
	if !strings.HasSuffix(j, filepath.Join("bin", "java")) {
		t.Fatalf("java path %s", j)
	}
	if st, _ := os.Stat(j); st.Mode()&0o111 == 0 {
		t.Fatal("java must be executable")
	}
	if _, err := os.Stat(filepath.Join(root, "escape.txt")); err == nil {
		t.Fatal("path traversal in archive escaped")
	}
	if _, err := os.Lstat(filepath.Join(filepath.Dir(filepath.Dir(j)), "lib", "evil")); err == nil {
		t.Fatal("absolute symlink must be dropped")
	}
	if l, err := os.Readlink(filepath.Join(filepath.Dir(filepath.Dir(j)), "lib", "link")); err != nil || l != "../release" {
		t.Fatalf("inner symlink lost: %v %q", err, l)
	}
	// Cached: no more network.
	if j2, err := m.Ensure(context.Background(), 21, nil); err != nil || j2 != j || apiHits != 1 || binHits != 1 {
		t.Fatalf("second Ensure: %v api=%d bin=%d", err, apiHits, binHits)
	}
	if m.Find(21) != j || m.Find(8) != "" {
		t.Fatal("Find")
	}
	if _, err := m.Ensure(context.Background(), 99, nil); err == nil || !strings.Contains(err.Error(), "no Java 99") {
		t.Fatalf("unavailable major: %v", err)
	}
	// Corrupt download is rejected, nothing installed.
	data[len(data)-1] ^= 0xff
	m.Remove(21)
	if _, err := m.Ensure(context.Background(), 21, nil); err == nil || m.Find(21) != "" {
		t.Fatalf("checksum mismatch must fail: %v", err)
	}
}
