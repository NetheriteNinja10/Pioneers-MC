//! Searching and installing mods from Modrinth and CurseForge.

use super::{text, Client, NO_CURSE_KEY};
use crate::core::{safe_rel, Cancel};
use crate::dl::{encode, Item};
use crate::task::Reporter;
use anyhow::{anyhow, bail, Result};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

#[derive(Clone)]
pub struct Hit {
    pub id: String,
    pub title: String,
    pub description: String,
    pub author: String,
    pub downloads: u64,
}

fn curse_loader(loader: &str) -> u32 {
    match loader {
        "forge" => 1,
        "fabric" => 4,
        "neoforge" => 6,
        _ => 0,
    }
}

fn curse_sha1(f: &Value) -> String {
    f["hashes"].as_array().into_iter().flatten().find(|h| h["algo"] == 1).map_or_else(String::new, |h| text(&h["value"]))
}

fn plain(name: &str) -> Result<PathBuf> {
    if name.contains(['/', '\\']) {
        bail!("unsafe file name {name:?}");
    }
    safe_rel(name)
}

impl Client {
    pub fn search_modrinth(&self, cancel: &Cancel, query: &str, mc: &str, loader: &str) -> Result<Vec<Hit>> {
        let mut facets = vec![json!(["project_type:mod"])];
        if !mc.is_empty() {
            facets.push(json!([format!("versions:{mc}")]));
        }
        if !loader.is_empty() {
            facets.push(json!([format!("categories:{loader}")]));
        }
        let url =
            format!("{}/v2/search?limit=20&query={}&facets={}", self.modrinth_api, encode(query), encode(&Value::from(facets).to_string()));
        let r: Value = self.http.get_json(cancel, &url)?;
        Ok(r["hits"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|h| Hit {
                id: text(&h["project_id"]),
                title: text(&h["title"]),
                description: text(&h["description"]),
                author: text(&h["author"]),
                downloads: h["downloads"].as_u64().unwrap_or(0),
            })
            .collect())
    }

    /// Installs a project and its required dependencies into `mods`.
    pub fn install_modrinth(
        &self,
        cancel: &Cancel,
        project: &str,
        mc: &str,
        loader: &str,
        mods: &Path,
        rep: &dyn Reporter,
    ) -> Result<Vec<String>> {
        if loader.is_empty() {
            bail!("mods need a mod loader: create the instance with Fabric, Forge or NeoForge");
        }
        let mut seen = HashSet::new();
        let mut done = Vec::new();
        self.modrinth_one(cancel, project, mc, loader, mods, rep, 0, &mut seen, &mut done)?;
        Ok(done)
    }

    #[allow(clippy::too_many_arguments)]
    fn modrinth_one(
        &self,
        cancel: &Cancel,
        project: &str,
        mc: &str,
        loader: &str,
        mods: &Path,
        rep: &dyn Reporter,
        depth: u32,
        seen: &mut HashSet<String>,
        done: &mut Vec<String>,
    ) -> Result<()> {
        if depth > 4 || !seen.insert(project.to_string()) {
            return Ok(());
        }
        let url = format!(
            "{}/v2/project/{}/version?loaders={}&game_versions={}",
            self.modrinth_api,
            encode(project),
            encode(&json!([loader]).to_string()),
            encode(&json!([mc]).to_string())
        );
        let versions: Vec<Value> = self.http.get_json(cancel, &url)?;
        let v = versions
            .iter()
            .find(|v| v["version_type"] == "release")
            .or(versions.first())
            .ok_or_else(|| anyhow!("{project} has no version for Minecraft {mc} with {loader}"))?;
        let files = v["files"].as_array().cloned().unwrap_or_default();
        let f = files.iter().find(|f| f["primary"] == true).or(files.first()).ok_or_else(|| anyhow!("{project} has no file"))?;
        let name = text(&f["filename"]);
        let item = Item {
            url: text(&f["url"]),
            path: mods.join(plain(&name)?),
            sha1: text(&f["hashes"]["sha1"]),
            size: f["size"].as_u64().unwrap_or(0),
        };
        self.http.file(cancel, &item)?;
        rep.log(format!("Installed {name}"));
        done.push(name);
        for d in v["dependencies"].as_array().into_iter().flatten() {
            if d["dependency_type"] == "required" {
                if let Some(p) = d["project_id"].as_str() {
                    self.modrinth_one(cancel, p, mc, loader, mods, rep, depth + 1, seen, done)?;
                }
            }
        }
        Ok(())
    }

    fn curse(&self, cancel: &Cancel, path: &str, post: Option<&Value>) -> Result<Value> {
        if self.curse_key.is_empty() {
            bail!(NO_CURSE_KEY);
        }
        let url = format!("{}{path}", self.curse_api);
        let headers = [("x-api-key", self.curse_key.as_str()), ("accept", "application/json")];
        let (status, body) = match post {
            Some(v) => self.http.post_json(&url, &headers, v.to_string().as_bytes())?,
            None => match self.http.get_bytes_with(cancel, &url, &headers) {
                Ok(b) => (200, b),
                Err(e) => match crate::dl::status_of(&e) {
                    Some(s) => (s, Vec::new()),
                    None => return Err(e),
                },
            },
        };
        match status {
            200 => Ok(serde_json::from_slice(&body)?),
            401 | 403 => bail!("CurseForge rejected the API key"),
            s => bail!("CurseForge: HTTP {s}"),
        }
    }

    pub fn search_curse(&self, cancel: &Cancel, query: &str, mc: &str, loader: &str) -> Result<Vec<Hit>> {
        let mut path = format!(
            "/v1/mods/search?gameId=432&classId=6&pageSize=20&sortField=2&sortOrder=desc&searchFilter={}&gameVersion={}",
            encode(query),
            encode(mc)
        );
        if curse_loader(loader) > 0 {
            path += &format!("&modLoaderType={}", curse_loader(loader));
        }
        let r = self.curse(cancel, &path, None)?;
        Ok(r["data"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|m| Hit {
                id: m["id"].as_u64().unwrap_or(0).to_string(),
                title: text(&m["name"]),
                description: text(&m["summary"]),
                author: text(&m["authors"][0]["name"]),
                downloads: m["downloadCount"].as_f64().unwrap_or(0.0) as u64,
            })
            .collect())
    }

    fn curse_dest(game: &Path, name: &str) -> Result<PathBuf> {
        let dir = if name.to_ascii_lowercase().ends_with(".zip") { "resourcepacks" } else { "mods" };
        Ok(game.join(dir).join(plain(name)?))
    }

    /// Resolves a CurseForge pack's file list. Files whose authors forbid
    /// third-party downloads are reported and skipped.
    pub(super) fn curse_items(&self, cancel: &Cancel, refs: &[(u64, u64)], game: &Path, rep: &dyn Reporter) -> Result<Vec<Item>> {
        let mut out = Vec::new();
        for chunk in refs.chunks(200) {
            cancel.check()?;
            let ids: Vec<u64> = chunk.iter().map(|r| r.1).collect();
            let r = self.curse(cancel, "/v1/mods/files", Some(&json!({ "fileIds": ids })))?;
            for f in r["data"].as_array().into_iter().flatten() {
                let name = text(&f["fileName"]);
                let url = text(&f["downloadUrl"]);
                if url.is_empty() {
                    rep.log(format!(
                        "SKIPPED {name}: its author only allows downloads from CurseForge. Get it from https://www.curseforge.com/projects/{} and put it in the mods folder.",
                        f["modId"]
                    ));
                    continue;
                }
                out.push(Item {
                    url,
                    path: Self::curse_dest(game, &name)?,
                    sha1: curse_sha1(f),
                    size: f["fileLength"].as_u64().unwrap_or(0),
                });
            }
        }
        Ok(out)
    }

    pub fn install_curse(&self, cancel: &Cancel, id: &str, mc: &str, loader: &str, game: &Path, rep: &dyn Reporter) -> Result<Vec<String>> {
        if curse_loader(loader) == 0 {
            bail!("mods need a mod loader: create the instance with Fabric, Forge or NeoForge");
        }
        let id: u64 = id.parse().map_err(|_| anyhow!("CurseForge ids are numbers, got {id:?}"))?;
        let mut queue = vec![(id, 0u32)];
        let mut seen = HashSet::new();
        let mut done = Vec::new();
        while let Some((project, depth)) = queue.pop() {
            if depth > 4 || !seen.insert(project) {
                continue;
            }
            let path = format!("/v1/mods/{project}/files?pageSize=50&gameVersion={}&modLoaderType={}", encode(mc), curse_loader(loader));
            let r = self.curse(cancel, &path, None)?;
            let files = r["data"].as_array().cloned().unwrap_or_default();
            let newest =
                |only_release: bool| files.iter().filter(|f| !only_release || f["releaseType"] == 1).max_by_key(|f| text(&f["fileDate"]));
            let f = newest(true)
                .or_else(|| newest(false))
                .ok_or_else(|| anyhow!("project {project} has no file for Minecraft {mc} with {loader}"))?;
            let name = text(&f["fileName"]);
            let url = text(&f["downloadUrl"]);
            if url.is_empty() {
                rep.log(format!("SKIPPED {name}: download it from https://www.curseforge.com/projects/{project}"));
                if depth == 0 {
                    bail!("{name}: its author only allows downloads from CurseForge's website");
                }
                continue;
            }
            let item = Item { url, path: Self::curse_dest(game, &name)?, sha1: curse_sha1(f), size: f["fileLength"].as_u64().unwrap_or(0) };
            self.http.file(cancel, &item)?;
            rep.log(format!("Installed {name}"));
            done.push(name);
            for d in f["dependencies"].as_array().into_iter().flatten() {
                if d["relationType"] == 3 {
                    if let Some(m) = d["modId"].as_u64() {
                        queue.push((m, depth + 1));
                    }
                }
            }
        }
        Ok(done)
    }
}
