package ui

import (
	"errors"
	"io"
	"net/http"
	"os"
	"strings"

	"pioneers-mc/internal/preset"
	"pioneers-mc/internal/task"
)

const maxPackBytes = 2 << 30

type apiFn func(pattern string, needEULA bool, h http.HandlerFunc)

// extras registers mod browsing, modpack import and presets.
func (s *Server) extras(api apiFn) {
	api("GET /api/mods/search", true, func(w http.ResponseWriter, r *http.Request) {
		q := r.URL.Query()
		hits, err := s.L.SearchMods(r.Context(), q.Get("source"), q.Get("q"), q.Get("instance"))
		if err != nil {
			fail(w, 400, err)
			return
		}
		writeJSON(w, 200, hits)
	})
	api("GET /api/instances/{id}/mods", true, func(w http.ResponseWriter, r *http.Request) {
		mods, err := s.L.ListMods(r.PathValue("id"))
		if err != nil {
			fail(w, 404, err)
			return
		}
		writeJSON(w, 200, mods)
	})
	api("POST /api/instances/{id}/mods", true, func(w http.ResponseWriter, r *http.Request) {
		var req struct{ Source, ID string }
		if err := decode(r, &req); err != nil || req.ID == "" {
			fail(w, 400, errors.New("source and id are required"))
			return
		}
		files, err := s.L.AddMod(r.Context(), r.PathValue("id"), req.Source, req.ID, task.Nop)
		if err != nil {
			fail(w, 400, err)
			return
		}
		writeJSON(w, 200, map[string]any{"installed": files})
	})
	api("PUT /api/instances/{id}/mods", true, func(w http.ResponseWriter, r *http.Request) {
		var req struct {
			Name    string
			Enabled bool
		}
		if err := decode(r, &req); err != nil {
			fail(w, 400, err)
			return
		}
		if err := s.L.SetModEnabled(r.PathValue("id"), req.Name, req.Enabled); err != nil {
			fail(w, 400, err)
			return
		}
		writeJSON(w, 200, map[string]bool{"ok": true})
	})
	api("DELETE /api/instances/{id}/mods", true, func(w http.ResponseWriter, r *http.Request) {
		if err := s.L.RemoveMod(r.PathValue("id"), r.URL.Query().Get("name")); err != nil {
			fail(w, 400, err)
			return
		}
		writeJSON(w, 200, map[string]bool{"ok": true})
	})

	// The body is the pack file itself.
	api("POST /api/import", true, func(w http.ResponseWriter, r *http.Request) {
		tmp, err := os.CreateTemp("", "pioneers-pack-*.zip")
		if err != nil {
			fail(w, 500, err)
			return
		}
		defer os.Remove(tmp.Name())
		_, err = io.Copy(tmp, http.MaxBytesReader(w, r.Body, maxPackBytes))
		tmp.Close()
		if err != nil {
			fail(w, 400, err)
			return
		}
		in, t, err := s.L.ImportPack(r.Context(), tmp.Name(), strings.TrimSpace(r.URL.Query().Get("name")))
		if err != nil {
			fail(w, 400, err)
			return
		}
		v := s.view(in)
		v.TaskID = t.ID
		writeJSON(w, 201, v)
	})

	api("GET /api/presets", true, func(w http.ResponseWriter, r *http.Request) {
		writeJSON(w, 200, preset.List(s.L.PresetsDir()))
	})
	api("GET /api/instances/{id}/preset-items", true, func(w http.ResponseWriter, r *http.Request) {
		items, err := s.L.PresetCandidates(r.PathValue("id"))
		if err != nil {
			fail(w, 404, err)
			return
		}
		if items == nil {
			items = []preset.Item{}
		}
		writeJSON(w, 200, items)
	})
	api("POST /api/presets", true, func(w http.ResponseWriter, r *http.Request) {
		var req struct {
			Name     string        `json:"name"`
			Instance string        `json:"instance"`
			Items    []preset.Item `json:"items"`
		}
		if err := decode(r, &req); err != nil {
			fail(w, 400, err)
			return
		}
		p, err := s.L.SavePreset(req.Instance, req.Name, req.Items)
		if err != nil {
			fail(w, 400, err)
			return
		}
		writeJSON(w, 201, p)
	})
	api("POST /api/presets/apply", true, func(w http.ResponseWriter, r *http.Request) {
		var req struct{ Name, Instance string }
		if err := decode(r, &req); err != nil {
			fail(w, 400, err)
			return
		}
		applied, backup, err := s.L.ApplyPreset(req.Instance, req.Name)
		if err != nil {
			fail(w, 400, err)
			return
		}
		writeJSON(w, 200, map[string]any{"applied": applied, "backup": backup})
	})
	api("DELETE /api/presets", true, func(w http.ResponseWriter, r *http.Request) {
		if err := preset.Delete(s.L.PresetsDir(), r.URL.Query().Get("name")); err != nil {
			fail(w, 404, err)
			return
		}
		writeJSON(w, 200, map[string]bool{"ok": true})
	})
}
