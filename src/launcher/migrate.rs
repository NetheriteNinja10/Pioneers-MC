//! Instances of other launchers: copied here, or run where they are. Their
//! account and sign-in files are never read.

use super::Launcher;
use crate::core::Cancel;
use crate::import::{self, Found};
use crate::instance::Instance;
use crate::task::{Reporter, Task};
use anyhow::{anyhow, bail, Result};
use std::path::{self, Path};
use std::sync::Arc;

/// What another launcher's instance runs, as it tells it.
fn signature(f: &Found) -> String {
    format!("{}|{}|{}", f.mc, f.loader, f.loader_version)
}

/// The entry of `found` that a linked instance came from.
fn matching<'a>(i: &Instance, found: &'a [Found]) -> Option<&'a Found> {
    let here: Vec<&Found> = found
        .iter()
        .filter(|f| f.source == i.source && path::absolute(&f.game).is_ok_and(|g| g == Path::new(&i.external_dir)))
        .collect();
    // Renamed there: with one instance in that folder it is still the same one.
    here.iter().find(|f| f.name == i.source_name).copied().or_else(|| (here.len() == 1).then(|| here[0]))
}

impl Launcher {
    /// The Minecraft and loader versions another launcher's instance runs.
    fn versions_of(&self, cancel: &Cancel, found: &Found) -> Result<(String, String)> {
        if !found.loader.is_empty() && !crate::loader::KINDS.contains(&found.loader.as_str()) {
            bail!("{} instances are not supported", found.loader);
        }
        let mc = match found.mc.as_str() {
            id @ ("latest-release" | "latest-snapshot") => {
                let kind = if id == "latest-release" { "release" } else { "snapshot" };
                let versions = self.versions(cancel, true)?;
                versions.iter().find(|v| v.kind == kind).map(|v| v.id.clone()).ok_or_else(|| anyhow!("no {kind} found"))?
            }
            id => id.to_string(),
        };
        // The other launcher may have a loader build that is no longer listed.
        let loader_version = self
            .resolve_loader(cancel, &found.loader, &mc, &found.loader_version)
            .or_else(|_| self.resolve_loader(cancel, &found.loader, &mc, ""))?;
        Ok((mc, loader_version))
    }

    /// The instance another launcher's would be here.
    fn draft(&self, cancel: &Cancel, found: &Found, client: bool) -> Result<Instance> {
        let (mc, loader_version) = self.versions_of(cancel, found)?;
        let name: String = found.name.trim().chars().take(64).collect();
        Ok(Instance {
            name: if name.is_empty() { format!("Imported {mc}") } else { name },
            mc_version: mc,
            loader: found.loader.clone(),
            loader_version,
            memory_mb: if found.memory_mb >= 512 { found.memory_mb } else { 0 },
            client: Some(client),
            ..Instance::default()
        })
    }

    /// Adds another launcher's instance to be run where it is: its folder is
    /// the game folder, so worlds and mods stay shared and nothing is copied.
    pub fn link(&self, cancel: &Cancel, found: &Found, client: bool) -> Result<Instance> {
        let game = path::absolute(&found.game)?;
        if !game.is_dir() {
            bail!("{} is not there", game.display());
        }
        if game.starts_with(path::absolute(&self.store.dir)?) {
            bail!("that is one of Pioneers' own instances");
        }
        let dir = game.to_string_lossy().into_owned();
        if let Some(have) = self.store.list().into_iter().find(|i| i.external_dir == dir && i.source_name == found.name) {
            return Ok(have);
        }
        let mut draft = self.draft(cancel, found, client)?;
        draft.external_dir = dir;
        draft.source = found.source.to_string();
        draft.source_name = found.name.clone();
        draft.source_version = signature(found);
        self.new_instance(cancel, draft)
    }

    /// Brings a linked instance up to what the other launcher runs it with now.
    pub(super) fn follow(&self, cancel: &Cancel, i: &mut Instance, found: &[Found], rep: &dyn Reporter) -> Result<()> {
        if !i.linked() {
            return Ok(());
        }
        if !Path::new(&i.external_dir).is_dir() {
            bail!("the folder of this {} instance is gone: {}", i.source, i.external_dir);
        }
        // Not listed (a database that cannot be read just now): keep what is known.
        let Some(f) = matching(i, found) else { return Ok(()) };
        let latest = f.mc.starts_with("latest-");
        if signature(f) == i.source_version && !latest {
            return Ok(());
        }
        let (mc, loader_version) = match self.versions_of(cancel, f) {
            Ok(v) => v,
            // "The latest" cannot be looked up offline; play what was played.
            Err(_) if latest && signature(f) == i.source_version => return Ok(()),
            Err(e) => return Err(e),
        };
        if (&mc, &f.loader, &loader_version) != (&i.mc_version, &i.loader, &i.loader_version) {
            rep.log(format!("{} now runs this with Minecraft {mc}", i.source));
            i.mc_version = mc;
            i.loader = f.loader.clone();
            i.loader_version = loader_version;
            i.version_id.clear();
        }
        i.source_version = signature(f);
        self.store.save(i)
    }

    /// Creates the instance and copies the other one's files in the background.
    /// The original is left as it is.
    pub fn migrate(self: &Arc<Self>, cancel: &Cancel, found: &Found, client: bool) -> Result<(Instance, Arc<Task>)> {
        let draft = self.draft(cancel, found, client)?;
        let instance = self.new_instance(cancel, draft)?;
        let (from, game) = (found.game.clone(), self.store.game_dir(&instance.id));
        let pre = Box::new(move |cancel: &Cancel, rep: &dyn Reporter| {
            rep.stage("Copying game files");
            let n = import::copy_game(&from, &game, cancel, &|f| rep.frac(f))?;
            rep.log(format!("Copied {n} files from {}", from.display()));
            Ok(())
        });
        let (task, _) = self.start_with(&instance.id, false, Some(pre))?;
        Ok((instance, task))
    }
}
