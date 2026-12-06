#!/usr/bin/env sh
# Pioneers MC installer for Linux and macOS.
# Uses a prebuilt binary from ./dist (or next to this script), otherwise builds
# from source if Go is installed. The installer itself shows the EULA and asks
# you to accept it before anything is installed.
set -eu
cd "$(dirname "$0")"

os=$(uname -s | tr '[:upper:]' '[:lower:]'); [ "$os" = darwin ] && os=macos
case "$(uname -m)" in x86_64|amd64) arch=amd64 ;; aarch64|arm64) arch=arm64 ;; *) arch=unknown ;; esac

bin=""
for c in "dist/pioneers-mc-$os-$arch" "pioneers-mc-$os-$arch" "pioneers-mc"; do
  [ -x "$c" ] && { bin=$c; break; }
done
if [ -z "$bin" ]; then
  command -v go >/dev/null 2>&1 || { echo "No prebuilt binary found and Go is not installed." >&2; exit 1; }
  echo "Building from source..."
  mkdir -p dist && go build -trimpath -ldflags="-s -w" -o dist/pioneers-mc ./cmd/pioneers-mc
  bin=dist/pioneers-mc
fi
exec "./$bin" install "$@"
