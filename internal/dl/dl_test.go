package dl

import (
	"context"
	"crypto/sha1"
	"encoding/hex"
	"fmt"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"strings"
	"sync/atomic"
	"testing"
)

func sum(b string) string { h := sha1.Sum([]byte(b)); return hex.EncodeToString(h[:]) }

func TestFetch(t *testing.T) {
	var hits, flaky int32
	mux := http.NewServeMux()
	for i := 0; i < 20; i++ {
		body := strings.Repeat(fmt.Sprint(i), 1000)
		mux.HandleFunc(fmt.Sprintf("/f%d", i), func(w http.ResponseWriter, r *http.Request) {
			atomic.AddInt32(&hits, 1)
			w.Write([]byte(body))
		})
	}
	mux.HandleFunc("/flaky", func(w http.ResponseWriter, r *http.Request) {
		if atomic.AddInt32(&flaky, 1) < 3 {
			http.Error(w, "boom", 503)
			return
		}
		w.Write([]byte("finally"))
	})
	mux.HandleFunc("/corrupt", func(w http.ResponseWriter, r *http.Request) { w.Write([]byte("not what you wanted")) })
	mux.HandleFunc("/missing", func(w http.ResponseWriter, r *http.Request) { http.NotFound(w, r) })
	srv := httptest.NewServer(mux)
	defer srv.Close()

	c := New()
	c.Retries = 4
	dir := t.TempDir()
	var items []Item
	for i := 0; i < 20; i++ {
		body := strings.Repeat(fmt.Sprint(i), 1000)
		items = append(items, Item{URL: fmt.Sprintf("%s/f%d", srv.URL, i), Path: filepath.Join(dir, "a", fmt.Sprintf("f%d", i)), SHA1: sum(body), Size: int64(len(body))})
	}
	items = append(items, items[0]) // duplicates are fetched once
	var last Progress
	if err := c.Fetch(context.Background(), items, func(p Progress) { last = p }); err != nil {
		t.Fatal(err)
	}
	if hits != 20 || last.Files != 20 || last.TotalFiles != 20 || last.Bytes != 30000 {
		t.Fatalf("hits=%d progress=%+v", hits, last)
	}
	// Second run downloads nothing.
	if err := c.Fetch(context.Background(), items, nil); err != nil || hits != 20 {
		t.Fatalf("refetch: hits=%d err=%v", hits, err)
	}
	// Retries transient 5xx.
	f := Item{URL: srv.URL + "/flaky", Path: filepath.Join(dir, "flaky")}
	if err := c.File(context.Background(), f, nil); err != nil || flaky != 3 {
		t.Fatalf("flaky: %v (%d tries)", err, flaky)
	}
	// Hash mismatch fails and leaves no file (nor .part litter).
	bad := Item{URL: srv.URL + "/corrupt", Path: filepath.Join(dir, "bad"), SHA1: sum("expected")}
	c.Retries = 0
	if err := c.File(context.Background(), bad, nil); err == nil || !strings.Contains(err.Error(), "SHA-1") {
		t.Fatalf("want SHA-1 error, got %v", err)
	}
	if ents, _ := os.ReadDir(dir); len(ents) != 2 { // a/ and flaky; no "bad", no .part litter
		t.Fatalf("leftovers: %v", ents)
	}
	// 404 is not retried.
	c.Retries = 4
	if err := c.File(context.Background(), Item{URL: srv.URL + "/missing", Path: filepath.Join(dir, "m")}, nil); err == nil {
		t.Fatal("404 must error")
	}
	// An existing file of the wrong size is replaced.
	p := filepath.Join(dir, "a", "f1")
	os.WriteFile(p, []byte("truncated"), 0o644)
	if err := c.Fetch(context.Background(), items[:2], nil); err != nil {
		t.Fatal(err)
	}
	if b, _ := os.ReadFile(p); len(b) != 1000 {
		t.Fatalf("not repaired: %d bytes", len(b))
	}
	// No URL and not present: clear error.
	if err := c.File(context.Background(), Item{Path: filepath.Join(dir, "nope")}, nil); err == nil || !strings.Contains(err.Error(), "no download URL") {
		t.Fatalf("got %v", err)
	}
}

func TestFixURL(t *testing.T) {
	if fixURL("http://files.example/x") != "https://files.example/x" || fixURL("http://127.0.0.1:1/x") != "http://127.0.0.1:1/x" || fixURL("https://a/b") != "https://a/b" {
		t.Fatal("fixURL")
	}
}
