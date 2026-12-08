//! Making an instance here out of another launcher's.

use super::Launcher;
use crate::core::Cancel;
use crate::import::{self, Found};
use crate::instance::Instance;
use crate::task::{Reporter, Task};
use anyhow::{anyhow, bail, Result};
use std::sync::Arc;

impl Launcher {
    /// Creates the instance and copies the other one's files in the background.
    /// The original is left as it is.
    pub fn migrate(self: &Arc<Self>, cancel: &Cancel, found: &Found) -> Result<(Instance, Arc<Task>)> {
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
        let name: String = found.name.trim().chars().take(64).collect();
        let instance = self.new_instance(
            cancel,
            Instance {
                name: if name.is_empty() { format!("Imported {mc}") } else { name },
                mc_version: mc,
                loader: found.loader.clone(),
                loader_version,
                memory_mb: if found.memory_mb >= 512 { found.memory_mb } else { 0 },
                client: Some(false),
                ..Instance::default()
            },
        )?;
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
