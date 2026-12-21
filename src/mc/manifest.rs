//! The version list, asset indexes and native extraction.

use super::library::NativeJar;
use crate::core::{safe_rel, Cancel};
use crate::dl::{Client, Item};
use anyhow::{Context, Result};
use serde::Deserialize;
use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::time::Duration;

#[derive(Deserialize, Clone, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct ManifestEntry {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub url: String,
    pub sha1: String,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Manifest {
    pub versions: Vec<ManifestEntry>,
}

impl Manifest {
    pub fn find(&self, id: &str) -> Option<&ManifestEntry> {
        self.versions.iter().find(|v| v.id == id)
    }
}

/// Uses a cache younger than ten minutes, and a stale one when offline.
pub fn load_manifest(client: &Client, cancel: &Cancel, url: &str, cache: &Path) -> Result<Manifest> {
    let fresh = fs::metadata(cache).and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|e| e < Duration::from_secs(600)));
    if fresh {
        if let Ok(m) = crate::core::read_json(cache) {
            return Ok(m);
        }
    }
    let fetched = client.get_bytes(cancel, url).and_then(|b| {
        let m: Manifest = serde_json::from_slice(&b)?;
        if let Some(d) = cache.parent() {
            fs::create_dir_all(d)?;
        }
        fs::write(cache, &b)?;
        Ok(m)
    });
    match fetched {
        Ok(m) => Ok(m),
        Err(e) => crate::core::read_json(cache).map_err(|_| e).context("cannot load Minecraft version list"),
    }
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct AssetObject {
    pub hash: String,
    pub size: u64,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct AssetIndex {
    pub objects: HashMap<String, AssetObject>,
    #[serde(rename = "virtual")]
    pub is_virtual: bool,
    pub map_to_resources: bool,
}

fn object_path(assets: &Path, hash: &str) -> Option<std::path::PathBuf> {
    let prefix = hash.get(..2)?;
    hash.bytes().all(|b| b.is_ascii_hexdigit()).then(|| assets.join("objects").join(prefix).join(hash))
}

impl AssetIndex {
    pub fn items(&self, assets: &Path, base: &str) -> Vec<Item> {
        self.objects
            .values()
            .filter_map(|o| {
                Some(Item {
                    path: object_path(assets, &o.hash)?,
                    url: format!("{base}{}/{}", &o.hash[..2], o.hash),
                    sha1: o.hash.clone(),
                    size: o.size,
                })
            })
            .collect()
    }

    /// Copies objects to their readable names (old versions need this).
    pub fn materialize(&self, assets: &Path, dest: &Path) -> Result<()> {
        for (name, o) in &self.objects {
            let (Ok(rel), Some(src)) = (safe_rel(name), object_path(assets, &o.hash)) else { continue };
            let out = dest.join(rel);
            if fs::metadata(&out).is_ok_and(|m| m.len() == o.size) {
                continue;
            }
            if let Some(d) = out.parent() {
                fs::create_dir_all(d)?;
            }
            fs::copy(src, out)?;
        }
        Ok(())
    }
}

/// Recreates `dir` and unpacks every native jar into it.
pub fn extract_natives(jars: &[NativeJar], dir: &Path) -> Result<()> {
    // A game still running, or one stuck while closing, keeps its libraries open and Windows will not delete
    // them. That must not stop the next launch: what can go goes, and an open file of the right size stays.
    let _ = fs::remove_dir_all(dir);
    fs::create_dir_all(dir)?;
    for j in jars {
        let mut zip = zip::ZipArchive::new(fs::File::open(&j.path)?).with_context(|| format!("natives {}", j.path.display()))?;
        for i in 0..zip.len() {
            let mut e = zip.by_index(i)?;
            if e.is_dir() || j.exclude.iter().any(|x| e.name().starts_with(x.as_str())) {
                continue;
            }
            let Ok(rel) = safe_rel(e.name()) else { continue };
            let out = dir.join(rel);
            if let Some(d) = out.parent() {
                fs::create_dir_all(d)?;
            }
            match fs::File::create(&out) {
                Ok(mut f) => {
                    std::io::copy(&mut e, &mut f)?;
                }
                Err(err) => {
                    if !fs::metadata(&out).is_ok_and(|m| m.len() == e.size()) {
                        return Err(err).with_context(|| format!("cannot write {}; is the game still running?", out.display()));
                    }
                }
            }
        }
    }
    Ok(())
}

#[cfg(all(test, windows))]
mod locked_natives {
    #[test]
    fn a_library_held_open_does_not_stop_the_next_launch() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = std::env::temp_dir().join(format!("pioneers-natives-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("held.dll"), b"x").unwrap();
        let held = std::fs::OpenOptions::new().read(true).share_mode(0).open(dir.join("held.dll")).unwrap();
        super::extract_natives(&[], &dir).unwrap();
        drop(held);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
