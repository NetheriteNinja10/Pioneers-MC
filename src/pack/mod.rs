//! Modrinth (.mrpack) and CurseForge (.zip) modpacks, and adding single mods.

pub mod sites;
pub mod update;

#[cfg(test)]
mod tests;

use crate::core::{safe_rel, Cancel, account_data};
use crate::dl::{self, Item};
use crate::task::Reporter;
use anyhow::{anyhow, bail, Context, Result};
use serde_json::Value;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

/// Hosts the .mrpack format allows downloads from.
pub const DEFAULT_ALLOWED_HOSTS: [&str; 4] = ["cdn.modrinth.com", "github.com", "raw.githubusercontent.com", "gitlab.com"];
const MAX_META: u64 = 32 << 20;
const MAX_ENTRY: u64 = 2 << 30;
pub const NO_CURSE_KEY: &str = "CurseForge needs an API key: add one in Settings (free from console.curseforge.com)";

#[derive(Clone)]
pub struct Client {
    pub http: dl::Client,
    pub modrinth_api: String,
    pub curse_api: String,
    pub curse_key: String,
    /// Empty means DEFAULT_ALLOWED_HOSTS.
    pub allowed_hosts: Vec<String>,
}

pub struct File {
    pub path: PathBuf,
    pub urls: Vec<String>,
    pub sha1: String,
    pub size: u64,
}

pub struct Pack {
    pub name: String,
    pub mc: String,
    /// "", "fabric", "forge" or "neoforge".
    pub loader: String,
    pub loader_version: String,
    pub files: Vec<File>,
    /// CurseForge (projectID, fileID) pairs.
    pub curse: Vec<(u64, u64)>,
    overrides: Vec<String>,
    archive: PathBuf,
}

fn read_meta(zip: &mut zip::ZipArchive<fs::File>, name: &str) -> Result<Option<Value>> {
    let Ok(entry) = zip.by_name(name) else { return Ok(None) };
    let mut b = Vec::new();
    entry.take(MAX_META + 1).read_to_end(&mut b)?;
    if b.len() as u64 > MAX_META {
        bail!("{name} is too large");
    }
    Ok(Some(serde_json::from_slice(&b).with_context(|| format!("bad {name}"))?))
}

fn text(v: &Value) -> String {
    v.as_str().unwrap_or("").to_string()
}

/// Whether the file is a Modrinth or CurseForge pack rather than a plain zip.
pub fn is_pack(path: &Path) -> bool {
    let zip = fs::File::open(path).ok().and_then(|f| zip::ZipArchive::new(f).ok());
    zip.is_some_and(|z| z.index_for_name("modrinth.index.json").is_some() || z.index_for_name("manifest.json").is_some())
}

pub fn open(path: &Path) -> Result<Pack> {
    let mut zip = zip::ZipArchive::new(fs::File::open(path)?).context("not a modpack file")?;
    let mut p = Pack {
        name: String::new(),
        mc: String::new(),
        loader: String::new(),
        loader_version: String::new(),
        files: Vec::new(),
        curse: Vec::new(),
        overrides: Vec::new(),
        archive: path.to_path_buf(),
    };
    if let Some(m) = read_meta(&mut zip, "modrinth.index.json")? {
        p.name = text(&m["name"]);
        let deps = &m["dependencies"];
        p.mc = text(&deps["minecraft"]);
        for (key, loader) in [("fabric-loader", "fabric"), ("forge", "forge"), ("neoforge", "neoforge")] {
            if let Some(v) = deps[key].as_str() {
                (p.loader, p.loader_version) = (loader.into(), v.into());
            }
        }
        if deps["quilt-loader"].is_string() {
            bail!("Quilt modpacks are not supported");
        }
        p.overrides = vec!["overrides/".into(), "client-overrides/".into()];
        for f in m["files"].as_array().into_iter().flatten() {
            if f["env"]["client"] == "unsupported" {
                continue;
            }
            p.files.push(File {
                path: safe_rel(f["path"].as_str().unwrap_or(""))?,
                urls: f["downloads"].as_array().into_iter().flatten().filter_map(|u| u.as_str().map(str::to_string)).collect(),
                sha1: text(&f["hashes"]["sha1"]),
                size: f["fileSize"].as_u64().unwrap_or(0),
            });
        }
    } else if let Some(m) = read_meta(&mut zip, "manifest.json")? {
        p.name = text(&m["name"]);
        p.mc = text(&m["minecraft"]["version"]);
        let loaders = m["minecraft"]["modLoaders"].as_array().cloned().unwrap_or_default();
        let chosen = loaders.iter().find(|l| l["primary"] == true).or(loaders.first());
        if let Some(id) = chosen.and_then(|l| l["id"].as_str()) {
            let (kind, version) = id.split_once('-').ok_or_else(|| anyhow!("unknown mod loader {id:?}"))?;
            if !crate::loader::KINDS.contains(&kind) {
                bail!("unsupported mod loader {kind:?}");
            }
            (p.loader, p.loader_version) = (kind.into(), version.into());
        }
        let overrides = m["overrides"].as_str().filter(|s| !s.is_empty()).unwrap_or("overrides");
        p.overrides = vec![format!("{}/", overrides.trim_end_matches('/'))];
        for f in m["files"].as_array().into_iter().flatten() {
            if let (Some(project), Some(file)) = (f["projectID"].as_u64(), f["fileID"].as_u64()) {
                p.curse.push((project, file));
            }
        }
    } else {
        bail!("not a Modrinth or CurseForge modpack (no modrinth.index.json or manifest.json)");
    }
    if p.mc.is_empty() {
        bail!("the modpack does not say which Minecraft version it needs");
    }
    Ok(p)
}

fn host_of(url: &str) -> &str {
    let rest = url.split_once("://").map_or("", |(_, r)| r);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host = authority.rsplit('@').next().unwrap_or("");
    host.split(':').next().unwrap_or("")
}

impl Pack {
    /// Downloads the pack's files into `game` and unpacks its overrides.
    pub fn install(&self, c: &Client, cancel: &Cancel, game: &Path, rep: &dyn Reporter) -> Result<()> {
        let mut items = Vec::new();
        for f in &self.files {
            let allowed = |u: &&String| {
                let h = host_of(u);
                if c.allowed_hosts.is_empty() {
                    DEFAULT_ALLOWED_HOSTS.contains(&h)
                } else {
                    c.allowed_hosts.iter().any(|a| a == h)
                }
            };
            let url = f.urls.iter().find(allowed).ok_or_else(|| anyhow!("{}: no download from an allowed host", f.path.display()))?;
            items.push(Item { url: url.clone(), path: game.join(&f.path), sha1: f.sha1.clone(), size: f.size });
        }
        if !self.curse.is_empty() {
            items.extend(c.curse_items(cancel, &self.curse, game, rep)?);
        }
        rep.stage(&format!("Downloading {} modpack files", items.len()));
        c.http.fetch(cancel, &items, &|p| rep.frac(p.files as f64 / p.total_files.max(1) as f64))?;

        rep.stage("Unpacking modpack settings");
        let mut zip = zip::ZipArchive::new(fs::File::open(&self.archive)?)?;
        // Later prefixes win (client-overrides over overrides).
        for prefix in &self.overrides {
            for i in 0..zip.len() {
                cancel.check()?;
                let mut e = zip.by_index(i)?;
                if e.is_dir() {
                    continue;
                }
                let Some(rest) = e.name().strip_prefix(prefix.as_str()) else { continue };
                if account_data(rest) {
                    continue;
                }
                let out = game.join(safe_rel(rest)?);
                fs::create_dir_all(out.parent().unwrap())?;
                let n = std::io::copy(&mut (&mut e).take(MAX_ENTRY + 1), &mut fs::File::create(&out)?)?;
                if n > MAX_ENTRY {
                    bail!("{}: file is too large", out.display());
                }
            }
        }
        Ok(())
    }
}
