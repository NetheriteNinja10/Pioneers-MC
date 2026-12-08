//! Modpack import, adding mods and presets.

use super::Launcher;
use crate::core::Cancel;
use crate::instance::Instance;
use crate::pack::{self, sites::Hit};
use crate::preset::{self, Item, Preset};
use crate::task::{Reporter, Task};
use anyhow::{anyhow, bail, Result};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub struct ModFile {
    pub name: String,
    pub size: u64,
    pub disabled: bool,
}

fn match_loader_version(list: &[crate::loader::Version], want: &str) -> Option<String> {
    list.iter()
        .find(|v| v.version == want || v.version.starts_with(&format!("{want}-")) || v.version.ends_with(&format!("-{want}")))
        .map(|v| v.version.clone())
}

impl Launcher {
    pub fn packs(&self) -> pack::Client {
        let env = std::env::var("PIONEERS_CURSEFORGE_KEY").unwrap_or_default();
        pack::Client {
            http: self.http.clone(),
            modrinth_api: self.ep.modrinth_api.clone(),
            curse_api: self.ep.curseforge_api.clone(),
            curse_key: if env.is_empty() { self.config().curseforge_key } else { env },
            allowed_hosts: Vec::new(),
        }
    }

    /// The loader build to use for a pack that asks for `want`. Fabric builds are
    /// interchangeable enough to fall back to the recommended one.
    pub(super) fn resolve_loader(&self, cancel: &Cancel, loader: &str, mc: &str, want: &str) -> Result<String> {
        if loader.is_empty() {
            return Ok(String::new());
        }
        let kind = crate::loader::display(loader);
        if !crate::loader::KINDS.contains(&loader) {
            bail!("{kind} is not supported");
        }
        let list = self.loaders.list(cancel, loader, mc)?;
        if list.is_empty() {
            bail!("{kind} is not available for Minecraft {mc}");
        }
        match match_loader_version(&list, want) {
            Some(v) => Ok(v),
            None if loader == "fabric" || want.is_empty() => {
                Ok(list.iter().find(|v| v.recommended).unwrap_or(&list[0]).version.clone())
            }
            None => bail!("{kind} {want} is not available for Minecraft {mc}"),
        }
    }

    /// Creates an instance from a pack file and installs it in the background.
    /// With `repo`, later starts follow that repository's releases.
    pub fn import_pack(self: &Arc<Self>, cancel: &Cancel, file: &Path, name: &str, repo: &str, pack_name: &str) -> Result<(Instance, Arc<Task>)> {
        let repo = if repo.trim().is_empty() { String::new() } else { crate::pack::update::parse_repo(repo)? };
        let p = pack::open(file)?;
        let name = [name.trim(), p.name.trim(), "Imported pack"].into_iter().find(|n| !n.is_empty()).unwrap_or("Imported pack");
        if !p.curse.is_empty() && self.packs().curse_key.is_empty() {
            bail!(pack::NO_CURSE_KEY);
        }
        let version = self.resolve_loader(cancel, &p.loader, &p.mc, &p.loader_version)?;
        let instance = self.new_instance(
            cancel,
            Instance {
                name: name.chars().take(64).collect(),
                mc_version: p.mc.clone(),
                loader: p.loader.clone(),
                loader_version: version,
                client: Some(false),
                repo,
                pack_name: pack_name.trim().to_string(),
                ..Instance::default()
            },
        )?;
        // The file may be temporary or moved while the task runs: keep a copy.
        let keep = self.store.dir.join(&instance.id).join("import.pack");
        fs::copy(file, &keep)?;
        let packs = self.packs();
        let game = self.store.game_dir(&instance.id);
        let (l, id) = (self.clone(), instance.id.clone());
        let pre = Box::new(move |cancel: &Cancel, rep: &dyn Reporter| {
            let result = pack::open(&keep).and_then(|p| p.install(&packs, cancel, &game, rep));
            let _ = fs::remove_file(&keep);
            result?;
            // Only the pack is in the new game folder: remember its files for updates.
            l.set_owned_files(&id, &pack::update::files_in(&game))
        });
        let (task, _) = self.start_with(&instance.id, false, Some(pre))?;
        Ok((instance, task))
    }

    pub fn search_mods(&self, cancel: &Cancel, source: &str, query: &str, mc: &str, loader: &str) -> Result<Vec<Hit>> {
        match source {
            "curseforge" => self.packs().search_curse(cancel, query, mc, loader),
            "" | "modrinth" => self.packs().search_modrinth(cancel, query, mc, loader),
            s => bail!("unknown source {s:?}"),
        }
    }

    pub fn add_mod(&self, cancel: &Cancel, reference: &str, source: &str, id: &str, rep: &dyn Reporter) -> Result<Vec<String>> {
        let i = self.store.find(reference)?;
        let game = self.store.game_dir(&i.id);
        match source {
            "curseforge" => self.packs().install_curse(cancel, id, &i.mc_version, &i.loader, &game, rep),
            "" | "modrinth" => self.packs().install_modrinth(cancel, id, &i.mc_version, &i.loader, &game.join("mods"), rep),
            s => bail!("unknown source {s:?}"),
        }
    }

    pub fn list_mods(&self, id: &str) -> Vec<ModFile> {
        let mut out: Vec<ModFile> = fs::read_dir(self.store.game_dir(id).join("mods"))
            .map(|d| {
                d.flatten()
                    .filter_map(|e| {
                        let name = e.file_name().to_string_lossy().into_owned();
                        let disabled = name.ends_with(".jar.disabled");
                        let meta = e.metadata().ok()?;
                        (meta.is_file() && (disabled || name.ends_with(".jar"))).then_some(ModFile { name, size: meta.len(), disabled })
                    })
                    .collect()
            })
            .unwrap_or_default();
        out.sort_by_key(|m| m.name.to_lowercase());
        out
    }

    fn mod_path(&self, id: &str, name: &str) -> Result<PathBuf> {
        if name.is_empty() || name.starts_with('.') || name.contains(['/', '\\', ':']) {
            bail!("invalid mod file name");
        }
        Ok(self.store.game_dir(id).join("mods").join(name))
    }

    pub fn remove_mod(&self, id: &str, name: &str) -> Result<()> {
        fs::remove_file(self.mod_path(id, name)?).map_err(|e| anyhow!("cannot remove {name}: {e}"))
    }

    pub fn set_mod_enabled(&self, id: &str, name: &str, enabled: bool) -> Result<()> {
        let path = self.mod_path(id, name)?;
        let new = if enabled {
            name.strip_suffix(".disabled").map(str::to_string)
        } else {
            (!name.ends_with(".disabled")).then(|| format!("{name}.disabled"))
        };
        if let Some(new) = new {
            fs::rename(path, self.mod_path(id, &new)?)?;
        }
        Ok(())
    }

    pub fn presets_dir(&self) -> PathBuf {
        self.dirs.root.join("presets")
    }

    pub fn save_preset(&self, name: &str, reference: &str, items: &[Item]) -> Result<Preset> {
        let i = self.store.find(reference)?;
        preset::save(&self.presets_dir(), &self.store.game_dir(&i.id), name, items)
    }

    /// Returns what was applied and where the backup went.
    pub fn apply_preset(&self, name: &str, reference: &str) -> Result<(Vec<String>, PathBuf)> {
        let i = self.store.find(reference)?;
        if self.tasks.busy(&i.id) {
            bail!("the instance is busy; wait for it or stop the game first");
        }
        let backup = self.store.dir.join(&i.id).join("preset-backups").join(chrono::Local::now().format("%Y%m%d-%H%M%S").to_string());
        let applied = preset::apply(&self.presets_dir(), name, &self.store.game_dir(&i.id), &backup)?;
        Ok((applied, backup))
    }
}
