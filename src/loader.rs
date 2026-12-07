//! Fabric, Forge and NeoForge: version lists and installation.

use crate::core::{command, safe_rel, Cancel, Dirs, Endpoints};
use crate::dl::{self, Client, Item};
use crate::mc::library::maven_path;
use crate::task::Reporter;
use anyhow::{anyhow, bail, Result};
use serde::Deserialize;
use serde_json::Value;
use std::collections::{HashMap, HashSet, VecDeque};
use std::fs;
use std::io::{BufRead, BufReader, Read};
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::mpsc;
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub const KINDS: [&str; 3] = ["fabric", "forge", "neoforge"];

pub fn display(kind: &str) -> &str {
    match kind {
        "fabric" => "Fabric",
        "forge" => "Forge",
        "neoforge" => "NeoForge",
        "" => "Vanilla",
        other => other,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Version {
    pub version: String,
    pub stable: bool,
    pub recommended: bool,
}

pub struct Manager {
    pub dirs: Dirs,
    pub ep: Endpoints,
    pub http: Client,
    cache: Mutex<HashMap<String, (Instant, Vec<u8>)>>,
    /// Installers share one libraries directory, so one at a time.
    install: Mutex<()>,
}

/// Newest first by numeric parts; a release beats its pre-release.
fn compare(a: &str, b: &str) -> std::cmp::Ordering {
    let split = |s: &str| -> (Vec<u64>, bool) {
        let (head, tail) = s.split_once('-').map_or((s, false), |(h, _)| (h, true));
        let nums = head.split('.').map(|p| p.chars().take_while(char::is_ascii_digit).collect::<String>().parse().unwrap_or(0)).collect();
        (nums, tail)
    };
    let (x, xpre) = split(a);
    let (y, ypre) = split(b);
    for i in 0..x.len().max(y.len()) {
        let o = x.get(i).unwrap_or(&0).cmp(y.get(i).unwrap_or(&0));
        if o.is_ne() {
            return o;
        }
    }
    ypre.cmp(&xpre)
}

/// 1.21.1 -> "21.1.", 1.21 -> "21.0.", 26.3 -> "26.3.".
pub fn neoforge_prefix(mc: &str) -> String {
    match mc.strip_prefix("1.") {
        Some(rest) if rest.contains('.') => format!("{rest}."),
        Some(rest) => format!("{rest}.0."),
        None => format!("{mc}."),
    }
}

fn mark_recommended(list: &mut [Version]) {
    let i = list.iter().position(|v| v.stable).unwrap_or(0);
    if let Some(v) = list.get_mut(i) {
        v.recommended = true;
    }
}

impl Manager {
    pub fn new(dirs: Dirs, ep: Endpoints, http: Client) -> Manager {
        Manager { dirs, ep, http, cache: Mutex::default(), install: Mutex::default() }
    }

    fn cached(&self, cancel: &Cancel, url: &str) -> Result<Vec<u8>> {
        if let Some((at, b)) = self.cache.lock().unwrap().get(url) {
            if at.elapsed() < Duration::from_secs(600) {
                return Ok(b.clone());
            }
        }
        let b = self.http.get_bytes(cancel, url)?;
        self.cache.lock().unwrap().insert(url.to_string(), (Instant::now(), b.clone()));
        Ok(b)
    }

    /// Drops cached version lists (they are only needed while choosing).
    pub fn forget(&self) {
        self.cache.lock().unwrap().clear();
    }

    fn fabric_bases(&self) -> Vec<String> {
        [&self.ep.fabric_meta, &self.ep.legacy_fabric_meta, &self.ep.babric_meta].into_iter().filter(|b| !b.is_empty()).cloned().collect()
    }

    pub fn list(&self, cancel: &Cancel, kind: &str, mc: &str) -> Result<Vec<Version>> {
        match kind {
            "fabric" => self.list_fabric(cancel, mc),
            "forge" => self.list_forge(cancel, mc),
            "neoforge" => self.list_neoforge(cancel, mc),
            _ => bail!("unknown loader {kind:?}"),
        }
    }

    fn list_fabric(&self, cancel: &Cancel, mc: &str) -> Result<Vec<Version>> {
        #[derive(Deserialize)]
        struct L {
            version: String,
            #[serde(default)]
            stable: bool,
        }
        #[derive(Deserialize)]
        struct E {
            loader: L,
        }
        let mut last = None;
        for base in self.fabric_bases() {
            let url = format!("{base}/v2/versions/loader/{}", dl::encode(mc));
            let found = self.cached(cancel, &url).and_then(|b| Ok(serde_json::from_slice::<Vec<E>>(&b)?));
            match found {
                Ok(list) if !list.is_empty() => {
                    let mut out: Vec<Version> = list
                        .into_iter()
                        .map(|e| Version { version: e.loader.version, stable: e.loader.stable, recommended: false })
                        .collect();
                    mark_recommended(&mut out);
                    return Ok(out);
                }
                Ok(_) => {}
                Err(e) if dl::status_of(&e).is_some_and(|s| (400..500).contains(&s)) => {}
                Err(e) => last = Some(e),
            }
        }
        match last {
            Some(e) => Err(e),
            None => Ok(Vec::new()),
        }
    }

    fn list_forge(&self, cancel: &Cancel, mc: &str) -> Result<Vec<Version>> {
        let url = format!("{}/net/minecraftforge/forge/maven-metadata.xml", self.ep.forge_maven);
        let xml = String::from_utf8_lossy(&self.cached(cancel, &url)?).into_owned();
        let prefix = format!("{mc}-");
        let mut versions: Vec<&str> = xml
            .split("<version>")
            .skip(1)
            .filter_map(|p| p.split_once("</version>"))
            .filter_map(|(v, _)| v.trim().strip_prefix(&prefix))
            .collect();
        versions.sort_by(|a, b| compare(b, a));
        let mut out: Vec<Version> =
            versions.into_iter().map(|v| Version { version: v.to_string(), stable: true, recommended: false }).collect();
        if out.is_empty() {
            return Ok(out);
        }
        // Forge's own recommendation, when the promotions file is reachable.
        if let Ok(b) = self.cached(cancel, &self.ep.forge_promos) {
            let promos: Value = serde_json::from_slice(&b).unwrap_or_default();
            let want = ["recommended", "latest"].iter().find_map(|k| promos["promos"][format!("{mc}-{k}")].as_str());
            if let Some(want) = want {
                if let Some(v) = out.iter_mut().find(|v| v.version == want || v.version.starts_with(&format!("{want}-"))) {
                    v.recommended = true;
                }
            }
        }
        Ok(out)
    }

    fn list_neoforge(&self, cancel: &Cancel, mc: &str) -> Result<Vec<Version>> {
        #[derive(Deserialize)]
        struct R {
            versions: Vec<String>,
        }
        let url = format!("{}/api/maven/versions/releases/net/neoforged/neoforge", self.ep.neoforge_maven);
        let all: R = serde_json::from_slice(&self.cached(cancel, &url)?)?;
        let prefix = neoforge_prefix(mc);
        let mut versions: Vec<String> = all.versions.into_iter().filter(|v| v.starts_with(&prefix)).collect();
        versions.sort_by(|a, b| compare(b, a));
        let mut out: Vec<Version> =
            versions.into_iter().map(|v| Version { stable: !v.contains('-'), version: v, recommended: false }).collect();
        mark_recommended(&mut out);
        Ok(out)
    }

    fn profile_path(&self, id: &str) -> PathBuf {
        self.dirs.versions.join(id).join(format!("{id}.json"))
    }

    /// Installs the loader (once) and returns the version id to launch.
    pub fn install(
        &self,
        cancel: &Cancel,
        kind: &str,
        mc: &str,
        version: &str,
        java: &std::path::Path,
        rep: &dyn Reporter,
    ) -> Result<String> {
        let _one = self.install.lock().unwrap();
        let mut ver = version.to_string();
        if ver.is_empty() {
            let list = self.list(cancel, kind, mc)?;
            ver = list
                .iter()
                .find(|v| v.recommended)
                .or(list.first())
                .map(|v| v.version.clone())
                .ok_or_else(|| anyhow!("{} is not available for Minecraft {mc}", display(kind)))?;
        }
        let marker = self.dirs.cache.join("loaders").join(format!("{kind}_{mc}_{ver}.id").replace(['/', '\\'], "_"));
        if let Ok(id) = fs::read_to_string(&marker) {
            let id = id.trim().to_string();
            if !id.is_empty() && self.profile_path(&id).is_file() {
                return Ok(id);
            }
        }
        rep.stage(&format!("Installing {} {ver} for Minecraft {mc}", display(kind)));
        let id = match kind {
            "fabric" => self.install_fabric(cancel, mc, &ver, rep)?,
            "forge" => {
                let name = format!("forge-{mc}-{ver}-installer.jar");
                let url = format!("{}/net/minecraftforge/forge/{mc}-{ver}/{name}", self.ep.forge_maven);
                self.run_installer(cancel, &url, &name, &ver, java, rep)?
            }
            "neoforge" => {
                let name = format!("neoforge-{ver}-installer.jar");
                let url = format!("{}/releases/net/neoforged/neoforge/{ver}/{name}", self.ep.neoforge_maven);
                self.run_installer(cancel, &url, &name, &ver, java, rep)?
            }
            _ => bail!("unknown loader {kind:?}"),
        };
        fs::create_dir_all(marker.parent().unwrap())?;
        fs::write(marker, &id)?;
        Ok(id)
    }

    fn install_fabric(&self, cancel: &Cancel, mc: &str, ver: &str, rep: &dyn Reporter) -> Result<String> {
        for base in self.fabric_bases() {
            let url = format!("{base}/v2/versions/loader/{}/{}/profile/json", dl::encode(mc), dl::encode(ver));
            let b = match self.http.get_bytes(cancel, &url) {
                Ok(b) => b,
                Err(e) if dl::status_of(&e).is_some_and(|s| (400..500).contains(&s)) => continue,
                Err(e) => return Err(e),
            };
            let v: Value = serde_json::from_slice(&b)?;
            let id = v["id"].as_str().unwrap_or("");
            if id.is_empty() || safe_rel(id).is_err() || id.contains(['/', '\\']) {
                bail!("fabric profile from {base} is invalid");
            }
            let path = self.profile_path(id);
            fs::create_dir_all(path.parent().unwrap())?;
            fs::write(path, &b)?;
            rep.log(format!("Installed {id}"));
            return Ok(id.to_string());
        }
        bail!("Fabric loader {ver} is not available for Minecraft {mc}")
    }

    fn version_dirs(&self) -> HashSet<String> {
        fs::read_dir(&self.dirs.versions)
            .map(|d| d.flatten().filter(|e| e.path().is_dir()).map(|e| e.file_name().to_string_lossy().into_owned()).collect())
            .unwrap_or_default()
    }

    fn run_installer(
        &self,
        cancel: &Cancel,
        url: &str,
        name: &str,
        ver: &str,
        java: &std::path::Path,
        rep: &dyn Reporter,
    ) -> Result<String> {
        if java.as_os_str().is_empty() {
            bail!("a Java runtime is required to run the installer");
        }
        let jar = self.dirs.cache.join("installers").join(safe_rel(name)?);
        self.http.file(cancel, &Item { url: url.into(), path: jar.clone(), ..Item::default() })?;
        if let Some(id) = self.install_legacy(&jar, rep)? {
            return Ok(id);
        }
        // The official installers refuse to run without this file.
        let profiles = self.dirs.data.join("launcher_profiles.json");
        if !profiles.exists() {
            fs::write(&profiles, r#"{"profiles":{},"settings":{},"version":3}"#)?;
        }
        let before = self.version_dirs();
        let mut child = command(java)
            .arg("-jar")
            .arg(&jar)
            .arg("--installClient")
            .arg(&self.dirs.data)
            .current_dir(&self.dirs.data)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        let (tx, rx) = mpsc::channel::<String>();
        let streams: [Option<Box<dyn Read + Send>>; 2] = [
            child.stdout.take().map(|s| Box::new(s) as Box<dyn Read + Send>),
            child.stderr.take().map(|s| Box::new(s) as Box<dyn Read + Send>),
        ];
        for s in streams.into_iter().flatten() {
            let tx = tx.clone();
            std::thread::spawn(move || {
                for line in BufReader::new(s).split(b'\n').map_while(Result::ok) {
                    if tx.send(String::from_utf8_lossy(&line).trim_end().to_string()).is_err() {
                        break;
                    }
                }
            });
        }
        drop(tx);
        let mut tail: VecDeque<String> = VecDeque::new();
        let mut take = |line: String| {
            rep.log(format!("[installer] {line}"));
            tail.push_back(line);
            if tail.len() > 15 {
                tail.pop_front();
            }
        };
        let status = loop {
            match rx.recv_timeout(Duration::from_millis(200)) {
                Ok(line) => take(line),
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => std::thread::sleep(Duration::from_millis(100)),
            }
            if cancel.cancelled() {
                let _ = child.kill();
                let _ = child.wait();
                bail!("cancelled");
            }
            if let Some(s) = child.try_wait()? {
                while let Ok(line) = rx.recv_timeout(Duration::from_secs(1)) {
                    take(line);
                }
                break s;
            }
        };
        if !status.success() {
            bail!("{name} failed: {status}\n{}", Vec::from(tail).join("\n"));
        }
        let new: Vec<String> = self.version_dirs().difference(&before).cloned().collect();
        let inherits = |id: &String| {
            crate::core::read_json::<Value>(&self.profile_path(id)).is_ok_and(|v| v["inheritsFrom"].as_str().is_some_and(|s| !s.is_empty()))
        };
        new.iter()
            .find(|id| inherits(id))
            .or(new.first())
            .cloned()
            .or_else(|| self.version_dirs().into_iter().find(|id| id.contains(ver) && self.profile_path(id).is_file()))
            .ok_or_else(|| anyhow!("installer finished but no new version appeared"))
    }

    /// Pre-2017 Forge installers have no headless mode: apply their profile directly.
    fn install_legacy(&self, jar: &std::path::Path, rep: &dyn Reporter) -> Result<Option<String>> {
        let mut zip = zip::ZipArchive::new(fs::File::open(jar)?)?;
        let profile: Value = {
            let Ok(entry) = zip.by_name("install_profile.json") else { return Ok(None) };
            serde_json::from_reader(entry.take(8 << 20))?
        };
        let (info, install) = (&profile["versionInfo"], &profile["install"]);
        let (Some(path), Some(id)) = (install["path"].as_str(), info["id"].as_str()) else { return Ok(None) };
        if id.contains(['/', '\\']) {
            bail!("invalid version id in installer");
        }
        safe_rel(id)?;
        rep.log(format!("Legacy Forge installer: installing {id} directly"));
        crate::core::write_json(&self.profile_path(id), info)?;
        let file = install["filePath"].as_str().unwrap_or("");
        if !file.is_empty() {
            let out = self.dirs.libraries.join(safe_rel(&maven_path(path))?);
            fs::create_dir_all(out.parent().unwrap())?;
            let mut entry = zip.by_name(file)?;
            std::io::copy(&mut entry, &mut fs::File::create(out)?)?;
        }
        Ok(Some(id.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::{serve, temp};

    #[test]
    fn ordering_and_prefixes() {
        let mut v = vec!["47.1.9", "47.10.0", "47.2.0-beta", "47.2.0"];
        v.sort_by(|a, b| compare(b, a));
        assert_eq!(v, ["47.10.0", "47.2.0", "47.2.0-beta", "47.1.9"]);
        assert_eq!(neoforge_prefix("1.21.1"), "21.1.");
        assert_eq!(neoforge_prefix("1.21"), "21.0.");
        assert_eq!(neoforge_prefix("26.3"), "26.3.");
    }

    #[test]
    fn lists_and_installs_from_a_mock() {
        let srv = serve(|path| {
            let body = if path.ends_with("/profile/json") {
                r#"{"id":"fabric-loader-9-1.0","inheritsFrom":"1.0"}"#
            } else if path.starts_with("/v2/versions/loader/") {
                r#"[{"loader":{"version":"10","stable":false}},{"loader":{"version":"9","stable":true}}]"#
            } else if path.ends_with("maven-metadata.xml") {
                "<metadata><versioning><versions><version>1.8.9-11.15.1.2318-1.8.9</version><version>1.8.9-11.15.1.1902-1.8.9</version><version>1.9-1</version></versions></versioning></metadata>"
            } else {
                r#"{"promos":{"1.8.9-recommended":"11.15.1.1902"}}"#
            };
            (200, body.as_bytes().to_vec())
        });
        let ep = Endpoints {
            fabric_meta: srv.url.clone(),
            legacy_fabric_meta: String::new(),
            babric_meta: String::new(),
            forge_maven: srv.url.clone(),
            forge_promos: format!("{}/promos", srv.url),
            ..Endpoints::default()
        };
        let m = Manager::new(Dirs::new(temp("loader")), ep, Client::new());
        let c = Cancel::default();
        let fabric = m.list(&c, "fabric", "1.0").unwrap();
        assert!(fabric[1].recommended && !fabric[0].recommended);
        let forge = m.list(&c, "forge", "1.8.9").unwrap();
        assert_eq!(forge.len(), 2);
        assert_eq!(forge.iter().find(|v| v.recommended).unwrap().version, "11.15.1.1902-1.8.9");
        struct Quiet;
        impl Reporter for Quiet {
            fn stage(&self, _: &str) {}
            fn frac(&self, _: f64) {}
            fn log(&self, _: String) {}
        }
        let id = m.install(&c, "fabric", "1.0", "", std::path::Path::new(""), &Quiet).unwrap();
        assert_eq!(id, "fabric-loader-9-1.0");
        assert!(m.profile_path(&id).is_file());
    }
}
