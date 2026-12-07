package launcher

import (
	"errors"
	"path/filepath"
	"time"

	"pioneers-mc/internal/preset"
)

// PresetsDir is where saved presets live.
func (l *Launcher) PresetsDir() string { return filepath.Join(l.Dirs.Root, "presets") }

// SavePreset saves chosen files of an instance under a name.
func (l *Launcher) SavePreset(instanceID, name string, items []preset.Item) (*preset.Preset, error) {
	if _, err := l.Store.Get(instanceID); err != nil {
		return nil, err
	}
	return preset.Save(l.PresetsDir(), l.Store.GameDir(instanceID), name, items)
}

// PresetCandidates lists the usual files worth saving that this instance has.
func (l *Launcher) PresetCandidates(instanceID string) ([]preset.Item, error) {
	if _, err := l.Store.Get(instanceID); err != nil {
		return nil, err
	}
	return preset.Common(l.Store.GameDir(instanceID)), nil
}

// ApplyPreset writes a preset into an instance. Replaced files are copied to
// <instance>/preset-backups/<time> first. The game must not be running.
func (l *Launcher) ApplyPreset(instanceID, name string) (applied []string, backup string, err error) {
	if _, err := l.Store.Get(instanceID); err != nil {
		return nil, "", err
	}
	if t := l.Tasks.ForInstance(instanceID); t != nil && t.Active() {
		return nil, "", errors.New("the instance is busy; wait for it or stop the game first")
	}
	backup = filepath.Join(l.Store.Dir, instanceID, "preset-backups", time.Now().Format("20060102-150405"))
	applied, err = preset.Apply(l.PresetsDir(), name, l.Store.GameDir(instanceID), backup)
	return applied, backup, err
}
