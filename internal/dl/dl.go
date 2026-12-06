// Package dl is a small, resumable-by-retry, hash-verifying parallel downloader.
package dl

import (
	"context"
	"crypto/sha1"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"errors"
	"fmt"
	"hash"
	"io"
	"net"
	"net/http"
	"os"
	"path/filepath"
	"strings"
	"sync"
	"sync/atomic"
	"time"
)

const userAgent = "PioneersMC/0.1 (+https://github.com/NetheriteNinja10/Pioneers-MC)"

type Client struct {
	HTTP    *http.Client
	Workers int
	Retries int
}

func New() *Client {
	tr := &http.Transport{
		Proxy:                 http.ProxyFromEnvironment,
		DialContext:           (&net.Dialer{Timeout: 15 * time.Second, KeepAlive: 30 * time.Second}).DialContext,
		TLSHandshakeTimeout:   15 * time.Second,
		ResponseHeaderTimeout: 30 * time.Second,
		MaxIdleConnsPerHost:   32,
		ForceAttemptHTTP2:     true,
	}
	return &Client{HTTP: &http.Client{Transport: tr}, Workers: 16, Retries: 4}
}

// Item is one file to fetch. SHA1 and Size are optional but enable
// verification and cheap "already downloaded" detection.
type Item struct {
	URL  string
	Path string
	SHA1 string
	Size int64
}

type Progress struct {
	Files, TotalFiles int
	Bytes, TotalBytes int64
}

type HTTPError struct {
	URL    string
	Status int
}

func (e *HTTPError) Error() string { return fmt.Sprintf("GET %s: HTTP %d", e.URL, e.Status) }

// fixURL upgrades plain http:// to https:// (old loader profiles still list
// http mirrors), except for loopback addresses used in tests.
func fixURL(u string) string {
	rest, ok := strings.CutPrefix(u, "http://")
	if !ok {
		return u
	}
	if strings.HasPrefix(rest, "127.0.0.1") || strings.HasPrefix(rest, "localhost") || strings.HasPrefix(rest, "[::1]") {
		return u
	}
	return "https://" + rest
}

func (c *Client) get(ctx context.Context, url string) (*http.Response, error) {
	req, err := http.NewRequestWithContext(ctx, http.MethodGet, fixURL(url), nil)
	if err != nil {
		return nil, err
	}
	req.Header.Set("User-Agent", userAgent)
	resp, err := c.HTTP.Do(req)
	if err != nil {
		return nil, err
	}
	if resp.StatusCode != http.StatusOK {
		resp.Body.Close()
		return nil, &HTTPError{url, resp.StatusCode}
	}
	return resp, nil
}

func retryable(err error) bool {
	var he *HTTPError
	if errors.As(err, &he) {
		return he.Status >= 500 || he.Status == 429 || he.Status == 408
	}
	return !errors.Is(err, context.Canceled)
}

func (c *Client) retry(ctx context.Context, f func() error) error {
	var err error
	for i := 0; i <= c.Retries; i++ {
		if err = f(); err == nil || !retryable(err) || ctx.Err() != nil {
			return err
		}
		select {
		case <-ctx.Done():
			return ctx.Err()
		case <-time.After(time.Duration(300<<i) * time.Millisecond):
		}
	}
	return err
}

// GetBytes downloads a small resource into memory.
func (c *Client) GetBytes(ctx context.Context, url string) ([]byte, error) {
	var out []byte
	err := c.retry(ctx, func() error {
		resp, err := c.get(ctx, url)
		if err != nil {
			return err
		}
		defer resp.Body.Close()
		out, err = io.ReadAll(io.LimitReader(resp.Body, 256<<20))
		return err
	})
	return out, err
}

func (c *Client) GetJSON(ctx context.Context, url string, v any) error {
	b, err := c.GetBytes(ctx, url)
	if err != nil {
		return err
	}
	if err := json.Unmarshal(b, v); err != nil {
		return fmt.Errorf("GET %s: bad JSON: %w", url, err)
	}
	return nil
}

// Exists reports whether item.Path already holds a valid copy.
func Exists(it Item) bool {
	st, err := os.Stat(it.Path)
	if err != nil || st.IsDir() {
		return false
	}
	if it.Size > 0 {
		return st.Size() == it.Size
	}
	if it.SHA1 != "" {
		return fileHash(it.Path, sha1.New()) == strings.ToLower(it.SHA1)
	}
	return st.Size() > 0
}

func fileHash(path string, h hash.Hash) string {
	f, err := os.Open(path)
	if err != nil {
		return ""
	}
	defer f.Close()
	if _, err := io.Copy(h, f); err != nil {
		return ""
	}
	return hex.EncodeToString(h.Sum(nil))
}

// File downloads one item (no-op when already valid). onBytes is told how
// many bytes arrived; on a retry it is called with negative numbers to undo.
func (c *Client) File(ctx context.Context, it Item, onBytes func(int64)) error {
	if Exists(it) {
		return nil
	}
	if it.URL == "" {
		return fmt.Errorf("%s is missing and has no download URL", it.Path)
	}
	return c.retry(ctx, func() error {
		var got int64
		err := c.fetchOnce(ctx, it, func(n int64) {
			got += n
			if onBytes != nil {
				onBytes(n)
			}
		})
		if err != nil && onBytes != nil {
			onBytes(-got)
		}
		return err
	})
}

func (c *Client) fetchOnce(ctx context.Context, it Item, onBytes func(int64)) error {
	ctx, cancel := context.WithTimeout(ctx, 15*time.Minute)
	defer cancel()
	resp, err := c.get(ctx, it.URL)
	if err != nil {
		return err
	}
	defer resp.Body.Close()
	if err := os.MkdirAll(filepath.Dir(it.Path), 0o755); err != nil {
		return err
	}
	tmp, err := os.CreateTemp(filepath.Dir(it.Path), filepath.Base(it.Path)+".*.part")
	if err != nil {
		return err
	}
	defer os.Remove(tmp.Name())
	h := sha1.New()
	buf := make([]byte, 64<<10)
	var total int64
	for {
		n, rerr := resp.Body.Read(buf)
		if n > 0 {
			tmp.Write(buf[:n])
			h.Write(buf[:n])
			total += int64(n)
			onBytes(int64(n))
		}
		if rerr == io.EOF {
			break
		}
		if rerr != nil {
			tmp.Close()
			return rerr
		}
	}
	if err := tmp.Close(); err != nil {
		return err
	}
	if it.Size > 0 && total != it.Size {
		return fmt.Errorf("%s: size mismatch (got %d, want %d)", it.URL, total, it.Size)
	}
	if it.SHA1 != "" && hex.EncodeToString(h.Sum(nil)) != strings.ToLower(it.SHA1) {
		return fmt.Errorf("%s: SHA-1 mismatch", it.URL)
	}
	return os.Rename(tmp.Name(), it.Path)
}

// Fetch downloads all items in parallel. Duplicate paths are fetched once.
func (c *Client) Fetch(ctx context.Context, items []Item, cb func(Progress)) error {
	seen := map[string]bool{}
	var todo []Item
	var totalBytes int64
	for _, it := range items {
		if seen[it.Path] {
			continue
		}
		seen[it.Path] = true
		if Exists(it) {
			continue
		}
		todo = append(todo, it)
		totalBytes += it.Size
	}
	if len(todo) == 0 {
		return nil
	}
	ctx, cancel := context.WithCancel(ctx)
	defer cancel()

	var doneFiles int32
	var doneBytes int64
	report := func() {
		if cb != nil {
			cb(Progress{int(atomic.LoadInt32(&doneFiles)), len(todo), atomic.LoadInt64(&doneBytes), totalBytes})
		}
	}
	report()

	jobs := make(chan Item)
	var wg sync.WaitGroup
	var once sync.Once
	var firstErr error
	workers := c.Workers
	if workers < 1 {
		workers = 8
	}
	var lastReport int64
	for i := 0; i < workers; i++ {
		wg.Add(1)
		go func() {
			defer wg.Done()
			for it := range jobs {
				err := c.File(ctx, it, func(n int64) {
					atomic.AddInt64(&doneBytes, n)
					now := time.Now().UnixMilli()
					if last := atomic.LoadInt64(&lastReport); now-last > 150 && atomic.CompareAndSwapInt64(&lastReport, last, now) {
						report()
					}
				})
				if err != nil {
					once.Do(func() { firstErr = err; cancel() })
					return
				}
				atomic.AddInt32(&doneFiles, 1)
				report()
			}
		}()
	}
feed:
	for _, it := range todo {
		select {
		case jobs <- it:
		case <-ctx.Done():
			break feed
		}
	}
	close(jobs)
	wg.Wait()
	if firstErr != nil {
		return firstErr
	}
	return ctx.Err()
}

// VerifySHA256 checks a file against a hex SHA-256 digest.
func VerifySHA256(path, want string) error {
	if got := fileHash(path, sha256.New()); got != strings.ToLower(want) {
		return fmt.Errorf("%s: SHA-256 mismatch", filepath.Base(path))
	}
	return nil
}
