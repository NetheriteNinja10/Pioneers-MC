//! Modpacks that follow a GitHub repository's releases.

use super::Launcher;
use crate::core::{read_json, safe_rel, write_json, Cancel};
use crate::dl::{self, Item};
use crate::instance::Instance;
use crate::pack::{self, update};
use crate::task::{Reporter, Task};
use anyhow::{anyhow, bail, Context, Result};
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// A downloaded and unpacked update, waiting to be moved into the game folder.
struct Staged {
    removed: Vec<String>,
    full: bool,
    mc: String,
    loader: String,
    loader_version: String,
    tag: String,
    date: String,
}

fn choose_pack(releases: &[update::Release], wanted: &str) -> Result<String> {
    if !wanted.trim().is_empty() {
        return Ok(wanted.trim().to_string());
    }
    let names = update::pack_names(releases);
    match names.as_slice() {
        [one] => Ok(one.clone()),
        [] => bail!("the repository has no release with a modpack (.mrpack or .zip) file"),
        _ => bail!("the releases hold several packs ({}): enter one as the pack name", names.join(", ")),
    }
}

impl Launcher {
    fn github_releases(&self, cancel: &Cancel, repo: &str) -> Result<Vec<update::Release>> {
        let url = format!("{}/repos/{repo}/releases?per_page=100", self.ep.github_api);
        let json: Value = self.http.get_json(cancel, &url).map_err(|e| match dl::status_of(&e) {
            Some(404) => anyhow!("{repo} was not found on GitHub (it must be public)"),
            Some(403 | 429) => anyhow!("GitHub is limiting requests from this address; try again later"),
            _ => e,
        })?;
        Ok(update::releases(&json))
    }

    /// Downloads a release file, or returns the copy already downloaded.
    fn asset(&self, cancel: &Cancel, repo: &str, step: &update::Step, rep: &dyn Reporter) -> Result<PathBuf> {
        let plain = |s: &str| s.chars().map(|c| if c.is_ascii_alphanumeric() || "-_.+ ".contains(c) { c } else { '_' }).collect::<String>();
        let name = safe_rel(&plain(&format!("{}-{}", step.release.tag, step.asset.name)))?;
        let path = self.dirs.cache.join("packs").join(plain(repo)).join(name);
        rep.stage(&format!("Downloading {}", step.asset.name));
        let item = Item { url: step.asset.url.clone(), path: path.clone(), sha1: String::new(), size: step.asset.size };
        self.http.fetch(cancel, &[item], &|p| rep.frac(p.bytes as f64 / p.total_bytes.max(1) as f64))?;
        if !step.asset.sha256.is_empty() {
            dl::verify_sha256(&path, &step.asset.sha256).inspect_err(|_| {
                let _ = fs::remove_file(&path);
            })?;
        }
        Ok(path)
    }

    fn owned_files(&self, id: &str) -> Vec<String> {
        read_json(&self.store.dir.join(id).join("pack-files.json")).unwrap_or_default()
    }

    pub(super) fn set_owned_files(&self, id: &str, files: &[String]) -> Result<()> {
        write_json(&self.store.dir.join(id).join("pack-files.json"), &files)
    }

    /// Everything that needs the network happens here, before the game folder changes.
    fn stage_update(&self, cancel: &Cancel, i: &mut Instance, stage: &Path, rep: &dyn Reporter) -> Result<Option<Staged>> {
        let releases = self.github_releases(cancel, &i.repo)?;
        i.pack_name = choose_pack(&releases, &i.pack_name)?;
        let steps = update::plan(&releases, &i.pack_name, &i.pack_tag, &i.pack_date)?;
        let Some(last) = steps.last() else {
            rep.log(format!("{} is up to date ({}).", i.pack_name, i.pack_tag));
            return Ok(None);
        };
        let from = if i.pack_tag.is_empty() { "not installed" } else { &i.pack_tag };
        rep.log(format!("Updating {}: {from} -> {}", i.pack_name, last.release.tag));
        let mut files = Vec::new();
        for step in &steps {
            files.push(self.asset(cancel, &i.repo, step, rep)?);
        }

        let mut s = Staged {
            removed: Vec::new(),
            full: false,
            mc: i.mc_version.clone(),
            loader: i.loader.clone(),
            loader_version: i.loader_version.clone(),
            tag: last.release.tag.clone(),
            date: last.release.published.clone(),
        };
        let _ = fs::remove_dir_all(stage);
        fs::create_dir_all(stage)?;
        for (step, file) in steps.iter().zip(&files) {
            if step.patch {
                rep.stage(&format!("Applying {}", step.asset.name));
                let p = update::patch(file, stage, cancel).with_context(|| step.asset.name.clone())?;
                s.removed.extend(p.removed);
                for (key, field) in [("minecraft", &mut s.mc), ("loader", &mut s.loader), ("loaderVersion", &mut s.loader_version)] {
                    if let Some(v) = p.meta[key].as_str() {
                        *field = v.to_string();
                    }
                }
            } else if pack::is_pack(file) {
                s.full = true;
                let p = pack::open(file)?;
                // Mods that did not change need no download.
                let game = self.store.game_dir(&i.id);
                for f in p.files.iter().filter(|f| !f.sha1.is_empty()) {
                    let have = Item { url: String::new(), path: game.join(&f.path), sha1: f.sha1.clone(), size: f.size };
                    if dl::exists(&have) {
                        let to = stage.join(&f.path);
                        fs::create_dir_all(to.parent().context("bad path")?)?;
                        fs::copy(&have.path, to)?;
                    }
                }
                p.install(&self.packs(), cancel, stage, rep)?;
                (s.mc, s.loader, s.loader_version) = (p.mc, p.loader, p.loader_version);
            } else {
                s.full = true;
                rep.stage(&format!("Unpacking {}", step.asset.name));
                update::extract(file, stage, &[], cancel)?;
            }
        }
        if (&s.mc, &s.loader, &s.loader_version) != (&i.mc_version, &i.loader, &i.loader_version) {
            s.loader_version = self.resolve_loader(cancel, &s.loader, &s.mc, &s.loader_version)?;
        }
        for f in files {
            let _ = fs::remove_file(f);
        }
        Ok(Some(s))
    }

    /// Brings a GitHub modpack to the newest release. A failed check or download
    /// leaves the installed version, which is then started as it is.
    pub(super) fn update_pack(&self, cancel: &Cancel, i: &mut Instance, rep: &dyn Reporter) -> Result<()> {
        if i.repo.is_empty() {
            return Ok(());
        }
        rep.stage("Checking for modpack updates");
        let owned = self.owned_files(&i.id);
        let nothing_yet = i.pack_tag.is_empty() && owned.is_empty() && self.list_mods(&i.id).is_empty();
        let stage = self.dirs.cache.join("updates").join(&i.id);
        let name_before = i.pack_name.clone();
        let result = self.stage_update(cancel, i, &stage, rep).and_then(|s| match s {
            Some(s) => self.commit_update(i, &stage, owned, s, rep),
            None => {
                if i.pack_name != name_before {
                    self.store.save(i)?;
                }
                Ok(())
            }
        });
        let _ = fs::remove_dir_all(&stage);
        match result {
            Err(e) if !nothing_yet && !cancel.cancelled() => {
                rep.log(format!("Could not update the modpack, keeping the installed one: {e:#}"));
                Ok(())
            }
            other => other.context("modpack update"),
        }
    }

    fn commit_update(&self, i: &mut Instance, stage: &Path, mut owned: Vec<String>, s: Staged, rep: &dyn Reporter) -> Result<()> {
        rep.stage("Installing the update");
        let game = self.store.game_dir(&i.id);
        // An instance linked to a repository by hand: its old mods would clash.
        if s.full && owned.is_empty() {
            owned = self.list_mods(&i.id).iter().map(|m| format!("mods/{}", m.name.trim_end_matches(".disabled"))).collect();
        }
        let backup = self.store.dir.join(&i.id).join("pack-backups").join(chrono::Local::now().format("%Y%m%d-%H%M%S").to_string());
        fs::create_dir_all(&game)?;
        let now = update::commit(&game, stage, &backup, &owned, &s.removed, s.full)?;
        self.set_owned_files(&i.id, &now)?;
        if backup.exists() {
            rep.log(format!("Files the update replaced or removed are in {}", backup.display()));
        }
        (i.mc_version, i.loader, i.loader_version) = (s.mc, s.loader, s.loader_version);
        (i.pack_tag, i.pack_date) = (s.tag, s.date);
        i.version_id.clear();
        self.store.save(i)
    }

    /// Creates an instance from the newest release and installs it in the background.
    pub fn new_from_repo(self: &Arc<Self>, cancel: &Cancel, link: &str, mut wanted: Instance) -> Result<(Instance, Arc<Task>)> {
        let repo = update::parse_repo(link)?;
        let releases = self.github_releases(cancel, &repo)?;
        let pack_name = choose_pack(&releases, &wanted.pack_name)?;
        let steps = update::plan(&releases, &pack_name, "", "")?;
        let first = steps.first().context("the repository has no release for this pack")?;
        struct Silent;
        impl Reporter for Silent {
            fn stage(&self, _: &str) {}
            fn frac(&self, _: f64) {}
            fn log(&self, _: String) {}
        }
        let file = self.asset(cancel, &repo, first, &Silent)?;
        if !pack::is_pack(&file) {
            bail!(
                "{} is a plain zip, which does not say its Minecraft version: create the instance yourself, then add the repository in its Instance tab",
                first.asset.name
            );
        }
        let p = pack::open(&file)?;
        if wanted.name.trim().is_empty() {
            wanted.name = if p.name.trim().is_empty() { pack_name.clone() } else { p.name.trim().chars().take(64).collect() };
        }
        wanted.loader_version = self.resolve_loader(cancel, &p.loader, &p.mc, &p.loader_version)?;
        (wanted.mc_version, wanted.loader) = (p.mc, p.loader);
        (wanted.repo, wanted.pack_name) = (repo, pack_name);
        let instance = self.new_instance(cancel, wanted)?;
        let (task, _) = self.start(&instance.id, false)?;
        Ok((instance, task))
    }
}
