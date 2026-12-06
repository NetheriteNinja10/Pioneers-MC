# Pioneers MC
Go (stdlib only) Minecraft launcher: local web UI + CLI. Module `pioneers-mc`.
Build: `go build -o pmc.exe ./cmd/pioneers-mc`; test: `go test ./...`. Isolate data with `PIONEERS_HOME=<dir>`.
Go is installed at %LOCALAPPDATA%\Programs\go\bin (user PATH).

## Pending
- Release: merge, then `git tag v0.1.0 && git push origin v0.1.0` (workflow publishes). Remote: NetheriteNinja10/Pioneers-MC.
- Real EULA text for eula/EULA.txt (placeholder now).
- Microsoft sign-in not implemented (offline mode only); needs Azure client ID from owner.

## Gotchas
- Inheriting profiles need versions/<id>/<id>.jar hard-linked to the vanilla jar (NeoForge -DignoreList).
- Old Forge 1.8.9: no headless installer; apply install_profile.json directly (installLegacyProfile).
- Drop asm-all when modern asm present (Babric b1.7.3).
- Natives-only libs (natives map, no downloads) have no plain jar.
- Forge 1.8.9 versions carry a -1.8.9 suffix; NeoForge maps 1.21.1 -> 21.1., 26.3 -> 26.3.
- Game process must set WaitDelay or Stop can hang.
- Task API returns `lines: []`, never null; UI poller discards stale responses on task change.
- `pioneers-mc ui` skips the terminal EULA prompt (window shows its own).
