//! Named sets of files (keybinds, options, configs) to move between instances.

use crate::core::{copy_tree, read_json, safe_rel, write_json};
use anyhow::{anyhow, bail, Context, Result};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

pub const COPY: &str = "copy"; // a whole file or folder
pub const KEYS: &str = "keys"; // the key_* lines of options.txt only
const MAX_BYTES: u64 = 256 << 20;

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Item {
    pub path: String,
    pub mode: String,
}

impl Item {
    pub fn new(path: &str, mode: &str) -> Item {
        Item { path: path.into(), mode: mode.into() }
    }
    pub fn label(&self) -> String {
        if self.mode == KEYS {
            format!("{} (keybinds)", self.path)
        } else {
            self.path.clone()
        }
    }
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Preset {
    pub name: String,
    pub created: DateTime<Utc>,
    pub items: Vec<Item>,
}

fn dir_of(root: &Path, name: &str) -> Result<PathBuf> {
    let mut slug = String::new();
    for c in name.to_lowercase().chars() {
        if c.is_ascii_alphanumeric() {
            slug.push(c);
        } else if !slug.ends_with('-') {
            slug.push('-');
        }
    }
    let slug = slug.trim_matches('-');
    if slug.is_empty() || name.len() > 64 {
        bail!("preset name must be 1-64 characters with letters or digits");
    }
    Ok(root.join(slug))
}

/// The usual things worth saving that exist in this game folder.
pub fn common(game: &Path) -> Vec<Item> {
    [
        Item::new("options.txt", KEYS),
        Item::new("options.txt", COPY),
        Item::new("optionsof.txt", COPY),
        Item::new("optionsshaders.txt", COPY),
        Item::new("servers.dat", COPY),
        Item::new("config", COPY),
    ]
    .into_iter()
    .filter(|i| game.join(&i.path).exists())
    .collect()
}

fn validate(items: &[Item]) -> Result<()> {
    if items.is_empty() {
        bail!("choose at least one file to save");
    }
    for i in items {
        match i.mode.as_str() {
            COPY => {}
            KEYS if i.path == "options.txt" => {}
            KEYS => bail!("keys-only mode works on options.txt"),
            m => bail!("unknown preset mode {m:?}"),
        }
        safe_rel(&i.path)?;
    }
    Ok(())
}

fn stored(dir: &Path, i: &Item) -> Result<PathBuf> {
    Ok(if i.mode == KEYS { dir.join("keys/options.txt") } else { dir.join("files").join(safe_rel(&i.path)?) })
}

fn read_lines(p: &Path) -> Result<Vec<String>> {
    Ok(String::from_utf8_lossy(&fs::read(p)?).lines().map(str::to_string).collect())
}

fn key_name(line: &str) -> &str {
    line.split_once(':').map_or(line, |(k, _)| k)
}

fn write_lines(p: &Path, lines: &[String]) -> Result<()> {
    if let Some(d) = p.parent() {
        fs::create_dir_all(d)?;
    }
    fs::write(p, lines.join("\n") + "\n")?;
    Ok(())
}

/// Replaces the keybind lines of `dst` with those of `src`, keeping the rest.
fn merge_keys(src: &Path, dst: &Path) -> Result<()> {
    let mut keys: Vec<Option<String>> = read_lines(src)?.into_iter().filter(|l| l.starts_with("key_")).map(Some).collect();
    let mut out = if dst.exists() { read_lines(dst)? } else { Vec::new() };
    for line in out.iter_mut().filter(|l| l.starts_with("key_")) {
        let found = keys.iter_mut().find(|k| k.as_deref().is_some_and(|k| key_name(k) == key_name(line)));
        if let Some(new) = found.and_then(Option::take) {
            *line = new;
        }
    }
    out.extend(keys.into_iter().flatten());
    write_lines(dst, &out)
}

pub fn save(root: &Path, game: &Path, name: &str, items: &[Item]) -> Result<Preset> {
    validate(items)?;
    let dir = dir_of(root, name)?;
    let tmp = dir.with_extension("tmp");
    let _ = fs::remove_dir_all(&tmp);
    let mut kept = Vec::new();
    let mut total = 0;
    let result = (|| -> Result<()> {
        for i in items {
            let src = game.join(safe_rel(&i.path)?);
            if !src.exists() {
                continue;
            }
            let dst = stored(&tmp, i)?;
            if i.mode == KEYS {
                let keys: Vec<String> = read_lines(&src)?.into_iter().filter(|l| l.starts_with("key_")).collect();
                if keys.is_empty() {
                    continue;
                }
                write_lines(&dst, &keys)?;
            } else {
                copy_tree(&src, &dst, &mut total, MAX_BYTES).context("preset is too large (max 256 MB); choose fewer folders")?;
            }
            kept.push(i.clone());
        }
        if kept.is_empty() {
            bail!("none of the chosen files exist in this instance yet (start the game once first)");
        }
        Ok(())
    })();
    let preset = Preset { name: name.to_string(), created: Utc::now(), items: kept };
    let finish = result.and_then(|()| {
        write_json(&tmp.join("preset.json"), &preset)?;
        let _ = fs::remove_dir_all(&dir);
        fs::rename(&tmp, &dir)?;
        Ok(())
    });
    if finish.is_err() {
        let _ = fs::remove_dir_all(&tmp);
    }
    finish.map(|()| preset)
}

/// Newest first.
pub fn list(root: &Path) -> Vec<Preset> {
    let mut out: Vec<Preset> = fs::read_dir(root)
        .map(|d| {
            d.flatten()
                .filter(|e| e.path().extension().is_none_or(|x| x != "tmp"))
                .filter_map(|e| read_json(&e.path().join("preset.json")).ok())
                .collect()
        })
        .unwrap_or_default();
    out.sort_by_key(|p| std::cmp::Reverse(p.created));
    out
}

pub fn delete(root: &Path, name: &str) -> Result<()> {
    let dir = dir_of(root, name)?;
    if !dir.join("preset.json").is_file() {
        bail!("no preset {name:?}");
    }
    fs::remove_dir_all(dir)?;
    Ok(())
}

/// Applies a preset, backing up whatever it replaces. Returns what was applied.
pub fn apply(root: &Path, name: &str, game: &Path, backup: &Path) -> Result<Vec<String>> {
    let dir = dir_of(root, name)?;
    let p: Preset = read_json(&dir.join("preset.json")).map_err(|_| anyhow!("no preset {name:?}"))?;
    validate(&p.items).context("preset is damaged")?;
    let mut applied = Vec::new();
    let mut total = 0;
    for i in &p.items {
        let rel = safe_rel(&i.path)?;
        let (src, dst) = (stored(&dir, i)?, game.join(&rel));
        if dst.exists() && !backup.join(&rel).exists() {
            copy_tree(&dst, &backup.join(&rel), &mut 0, u64::MAX)?;
        }
        if i.mode == KEYS {
            merge_keys(&src, &dst)?;
        } else {
            copy_tree(&src, &dst, &mut total, u64::MAX)?;
        }
        applied.push(i.label());
    }
    Ok(applied)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keybinds_merge_and_files_copy_with_backup() {
        let d = crate::testutil::temp("preset");
        let (root, a, b, backup) = (d.join("presets"), d.join("a"), d.join("b"), d.join("backup"));
        fs::create_dir_all(a.join("config")).unwrap();
        fs::create_dir_all(&b).unwrap();
        fs::write(a.join("options.txt"), "fov:1\nkey_jump:K\nkey_new:N\n").unwrap();
        fs::write(a.join("config/m.toml"), "x=1").unwrap();
        fs::write(b.join("options.txt"), "fov:90\r\nkey_jump:J\r\nkey_other:O\r\n").unwrap();
        let items = [Item::new("options.txt", KEYS), Item::new("config", COPY), Item::new("missing", COPY)];
        let p = save(&root, &a, "My Server", &items).unwrap();
        assert_eq!(p.items.len(), 2);
        assert_eq!(list(&root)[0].name, "My Server");
        let applied = apply(&root, "my server", &b, &backup).unwrap();
        assert_eq!(applied, ["options.txt (keybinds)", "config"]);
        assert_eq!(fs::read_to_string(b.join("options.txt")).unwrap(), "fov:90\nkey_jump:K\nkey_other:O\nkey_new:N\n");
        assert!(b.join("config/m.toml").is_file());
        assert!(fs::read_to_string(backup.join("options.txt")).unwrap().contains("key_jump:J"));
        delete(&root, "My Server").unwrap();
        assert!(list(&root).is_empty());
        assert!(save(&root, &a, "x", &[Item::new("../../etc", COPY)]).is_err());
    }
}
