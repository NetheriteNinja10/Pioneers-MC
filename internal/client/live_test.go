package client

import (
	"context"
	"os"
	"testing"

	"pioneers-mc/internal/dl"
)

// Run with PMC_LIVE=1: downloads every pinned jar and checks its hash.
func TestLivePins(t *testing.T) {
	if os.Getenv("PMC_LIVE") == "" {
		t.Skip("set PMC_LIVE=1 to download the real jars")
	}
	for _, tg := range Targets {
		if err := Install(context.Background(), dl.New(), t.TempDir(), tg.MC, tg.Loader, &rep{}); err != nil {
			t.Fatalf("%s %s: %v", tg.MC, tg.Loader, err)
		}
	}
}
