#!/usr/bin/env bash
# Cross-compiles Pioneers MC for every supported platform into ./dist.
# Needs only Go (1.24+). Output binaries are static and have no dependencies.
set -euo pipefail
cd "$(dirname "$0")/.."
mkdir -p dist
build() {
  local goos=$1 goarch=$2 out=$3
  echo "building $out"
  CGO_ENABLED=0 GOOS=$goos GOARCH=$goarch go build -trimpath -ldflags="-s -w" -o "dist/$out" ./cmd/pioneers-mc
}
build linux   amd64 pioneers-mc-linux-amd64
build linux   arm64 pioneers-mc-linux-arm64
build windows amd64 pioneers-mc-windows-amd64.exe
build windows arm64 pioneers-mc-windows-arm64.exe
build darwin  amd64 pioneers-mc-macos-amd64
build darwin  arm64 pioneers-mc-macos-arm64
ls -lh dist
