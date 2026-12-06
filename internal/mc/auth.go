package mc

import (
	"crypto/md5"
	"fmt"
	"regexp"
)

var usernameRE = regexp.MustCompile(`^[A-Za-z0-9_]{1,16}$`)

func ValidUsername(n string) bool { return usernameRE.MatchString(n) }

// OfflineUUID is the deterministic UUID Minecraft itself derives for offline
// players ("OfflinePlayer:<name>", name-based v3), without dashes.
func OfflineUUID(name string) string {
	h := md5.Sum([]byte("OfflinePlayer:" + name))
	h[6] = h[6]&0x0f | 0x30
	h[8] = h[8]&0x3f | 0x80
	return fmt.Sprintf("%x", h[:])
}
