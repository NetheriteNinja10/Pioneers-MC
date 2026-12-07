//! Downloads the right Java runtime (Eclipse Temurin) on demand.

use crate::core::{command, safe_rel, Cancel, Dirs, Endpoints};
use crate::dl::{self, Client, Item};
use crate::task::Reporter;
use anyhow::{anyhow, bail, Context, Result};
use serde::Deserialize;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

pub struct Manager {
    pub dirs: Dirs,
    pub ep: Endpoints,
    pub http: Client,
    /// One install at a time.
    pub lock: Mutex<()>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Asset {
    binary: Binary,
}
#[derive(Deserialize, Default)]
#[serde(default)]
struct Binary {
    package: Package,
}
#[derive(Deserialize, Default)]
#[serde(default)]
struct Package {
    link: String,
    name: String,
    checksum: String,
    size: u64,
}

fn platform() -> (&'static str, &'static [&'static str]) {
    let os = match std::env::consts::OS {
        "windows" => "windows",
        "macos" => "mac",
        _ => "linux",
    };
    let arch: &[&str] = match std::env::consts::ARCH {
        "aarch64" if os != "linux" => &["aarch64", "x64"],
        "aarch64" => &["aarch64"],
        "x86" => &["x32"],
        "arm" => &["arm"],
        _ => &["x64"],
    };
    (os, arch)
}

/// Finds bin/java below `dir` (archives nest it differently per OS).
fn find_java(dir: &Path, depth: u32) -> Option<PathBuf> {
    let name = if cfg!(windows) { "java.exe" } else { "java" };
    for e in fs::read_dir(dir).ok()?.flatten() {
        let p = e.path();
        if p.is_dir() {
            if depth < 5 {
                if let Some(j) = find_java(&p, depth + 1) {
                    return Some(j);
                }
            }
        } else if e.file_name() == name && p.parent().and_then(|d| d.file_name()).is_some_and(|n| n == "bin") {
            return Some(p);
        }
    }
    None
}

fn strip_top(name: &str) -> Option<&str> {
    let name = name.trim_start_matches("./");
    name.split_once('/').map(|(_, rest)| rest).filter(|r| !r.trim_end_matches('/').is_empty())
}

fn untar_gz(archive: &Path, dest: &Path) -> Result<()> {
    let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(fs::File::open(archive)?));
    for entry in tar.entries()? {
        let mut e = entry?;
        let name = e.path()?.to_string_lossy().replace('\\', "/");
        let Some(rel) = strip_top(&name).and_then(|r| safe_rel(r).ok()) else { continue };
        let out = dest.join(&rel);
        let kind = e.header().entry_type();
        if kind.is_dir() {
            fs::create_dir_all(&out)?;
            continue;
        }
        if let Some(d) = out.parent() {
            fs::create_dir_all(d)?;
        }
        if kind.is_symlink() {
            // Only links that stay inside the destination.
            #[cfg(unix)]
            if let Some(target) = e.link_name()? {
                let joined = rel.parent().unwrap_or(Path::new("")).join(&target);
                if !target.is_absolute() && safe_rel(&joined.to_string_lossy()).is_ok() {
                    let _ = std::os::unix::fs::symlink(&target, &out);
                }
            }
        } else if kind.is_file() {
            e.unpack(&out)?;
        }
    }
    Ok(())
}

fn unzip(archive: &Path, dest: &Path) -> Result<()> {
    let mut zip = zip::ZipArchive::new(fs::File::open(archive)?)?;
    for i in 0..zip.len() {
        let mut e = zip.by_index(i)?;
        let Some(rel) = strip_top(e.name()).and_then(|r| safe_rel(r).ok()) else { continue };
        let out = dest.join(rel);
        if e.is_dir() {
            fs::create_dir_all(&out)?;
            continue;
        }
        if let Some(d) = out.parent() {
            fs::create_dir_all(d)?;
        }
        std::io::copy(&mut e, &mut fs::File::create(&out)?)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&out, fs::Permissions::from_mode(0o755))?;
        }
    }
    Ok(())
}

impl Manager {
    fn dir_for(&self, major: u32, arch: &str) -> PathBuf {
        self.dirs.java.join(format!("jre-{major}-{}-{arch}", platform().0))
    }

    fn lookup(&self, cancel: &Cancel, major: u32, arch: &str) -> Result<Option<Asset>> {
        let url = format!("{}/v3/assets/latest/{major}/hotspot?architecture={arch}&image_type=jre&os={}", self.ep.adoptium, platform().0);
        match self.http.get_json::<Vec<Asset>>(cancel, &url) {
            Ok(a) => Ok(a.into_iter().next()),
            Err(e) if matches!(dl::status_of(&e), Some(400 | 404)) => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// Returns a java executable of the wanted major version, installing one if needed.
    pub fn ensure(&self, cancel: &Cancel, major: u32, rep: &dyn Reporter) -> Result<PathBuf> {
        let _one = self.lock.lock().unwrap();
        let arches = platform().1;
        for arch in arches {
            if let Some(j) = find_java(&self.dir_for(major, arch), 0) {
                return Ok(j);
            }
        }
        for arch in arches {
            let Some(asset) = self.lookup(cancel, major, arch)? else { continue };
            let p = asset.binary.package;
            let name = safe_rel(&p.name).context("Java download name")?;
            let archive = self.dirs.cache.join("java").join(name);
            rep.stage(&format!("Downloading Java {major}"));
            let item = Item { url: p.link, path: archive.clone(), sha1: String::new(), size: p.size };
            self.http.fetch(cancel, &[item], &|pr| {
                if pr.total_bytes > 0 {
                    rep.frac(pr.bytes as f64 / pr.total_bytes as f64);
                }
            })?;
            if !p.checksum.is_empty() {
                if let Err(e) = dl::verify_sha256(&archive, &p.checksum) {
                    let _ = fs::remove_file(&archive);
                    return Err(e);
                }
            }
            rep.stage(&format!("Installing Java {major}"));
            let dir = self.dir_for(major, arch);
            let staging = dir.with_extension("installing");
            let _ = fs::remove_dir_all(&staging);
            fs::create_dir_all(&staging)?;
            if archive.extension().is_some_and(|e| e == "zip") {
                unzip(&archive, &staging)?;
            } else {
                untar_gz(&archive, &staging)?;
            }
            let _ = fs::remove_dir_all(&dir);
            fs::rename(&staging, &dir)?;
            let _ = fs::remove_file(&archive);
            let java = find_java(&dir, 0).ok_or_else(|| anyhow!("the Java archive has no bin/java"))?;
            let ok = command(&java).arg("-version").output().is_ok_and(|o| o.status.success());
            if !ok {
                let _ = fs::remove_dir_all(&dir);
                bail!("the downloaded Java {major} does not run on this system");
            }
            return Ok(java);
        }
        bail!("no Java {major} runtime is available for this system")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_the_top_folder_and_finds_java() {
        assert_eq!(strip_top("jdk-21/bin/java"), Some("bin/java"));
        assert_eq!(strip_top("jdk-21/"), None);
        let d = crate::testutil::temp("java");
        let bin = d.join("Contents/Home/bin");
        fs::create_dir_all(&bin).unwrap();
        let exe = bin.join(if cfg!(windows) { "java.exe" } else { "java" });
        fs::write(&exe, "x").unwrap();
        assert_eq!(find_java(&d, 0), Some(exe));
    }
}
