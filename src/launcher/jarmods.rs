//! Merges an instance's jarmods folder into a copy of the game jar.

use crate::core::{hex, safe_rel};
use crate::task::Reporter;
use anyhow::{anyhow, Result};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

struct Source {
    path: PathBuf,
    /// None for a .zip/.jar whose entries are overlaid.
    rel: Option<String>,
}

fn walk(root: &Path, dir: &Path, out: &mut Vec<Source>) -> Result<()> {
    let entries = match fs::read_dir(dir) {
        Ok(e) => e,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e.into()),
    };
    for e in entries {
        let e = e?;
        let (path, name) = (e.path(), e.file_name().to_string_lossy().into_owned());
        if name.starts_with('.') {
            continue;
        }
        let kind = e.file_type()?;
        if kind.is_dir() {
            walk(root, &path, out)?;
        } else if kind.is_file() {
            let lower = name.to_ascii_lowercase();
            let archive = dir == root && (lower.ends_with(".zip") || lower.ends_with(".jar"));
            let rel = (!archive).then(|| path.strip_prefix(root).unwrap_or(&path).to_string_lossy().replace('\\', "/"));
            out.push(Source { path, rel });
        }
    }
    Ok(())
}

/// Archives first (by name), then loose files, which therefore win.
fn sources(dir: &Path) -> Result<Vec<Source>> {
    let mut out = Vec::new();
    walk(dir, dir, &mut out)?;
    out.sort_by(|a, b| (a.rel.is_some(), &a.rel, &a.path).cmp(&(b.rel.is_some(), &b.rel, &b.path)));
    Ok(out)
}

fn is_signature(name: &str) -> bool {
    let n = name.to_ascii_uppercase();
    n.starts_with("META-INF/") && [".SF", ".RSA", ".DSA", ".EC"].iter().any(|s| n.ends_with(s))
}

/// The jar to launch: `base` itself, or a cached patched copy under `cache_root`.
/// The copy keeps the base file name, which NeoForge matches on.
pub fn modded_jar(dir: &Path, cache_root: &Path, base: &Path, rep: &dyn Reporter) -> Result<PathBuf> {
    let src = sources(dir)?;
    if src.is_empty() {
        return Ok(base.to_path_buf());
    }
    let name = base.file_name().ok_or_else(|| anyhow!("bad game jar path"))?;
    let mut h = Sha256::new();
    h.update(name.to_string_lossy().as_bytes());
    h.update(fs::metadata(base)?.len().to_le_bytes());
    for s in &src {
        let m = fs::metadata(&s.path)?;
        let nanos = m.modified()?.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos());
        h.update(s.path.to_string_lossy().as_bytes());
        h.update([0]);
        h.update(s.rel.as_deref().unwrap_or("").as_bytes());
        h.update([0]);
        h.update(m.len().to_le_bytes());
        h.update(nanos.to_le_bytes());
    }
    let out = cache_root.join(&hex(&h.finalize())[..16]).join(name);
    if out.is_file() {
        return Ok(out);
    }
    rep.stage("Patching the game jar with jarmods");
    rep.log(format!("jarmods: merging {} item(s) into {}", src.len(), name.to_string_lossy()));
    let _ = fs::remove_dir_all(cache_root);
    fs::create_dir_all(out.parent().unwrap())?;
    let tmp = out.with_extension("tmp");
    build(base, &src, &tmp)?;
    fs::rename(&tmp, &out)?;
    Ok(out)
}

/// Where an output entry comes from: (source archive index, entry index) or a file.
enum From {
    Entry(usize, usize),
    File(PathBuf),
}

fn add(map: &mut HashMap<String, From>, order: &mut Vec<String>, name: String, from: From) {
    if map.insert(name.clone(), from).is_none() {
        order.push(name);
    }
}

/// Streams entries one at a time: unchanged ones are copied without
/// recompressing, so memory stays flat however large the jar is.
fn build(base: &Path, src: &[Source], out: &Path) -> Result<()> {
    let mut archives = Vec::new();
    let mut map = HashMap::new();
    let mut order = Vec::new();
    let paths = std::iter::once(base).chain(src.iter().filter(|s| s.rel.is_none()).map(|s| s.path.as_path()));
    for (a, path) in paths.enumerate() {
        let mut zip = zip::ZipArchive::new(fs::File::open(path)?)?;
        for i in 0..zip.len() {
            let e = zip.by_index_raw(i)?;
            if e.is_dir() {
                continue;
            }
            let name = e.name().to_string();
            if a > 0 && safe_rel(&name).is_err() {
                return Err(anyhow!("unsafe entry {name:?}"));
            }
            if !is_signature(&name) {
                add(&mut map, &mut order, name, From::Entry(a, i));
            }
        }
        archives.push(zip);
    }
    for s in src {
        if let Some(rel) = &s.rel {
            safe_rel(rel)?;
            if !is_signature(rel) {
                add(&mut map, &mut order, rel.clone(), From::File(s.path.clone()));
            }
        }
    }
    let mut zip = zip::ZipWriter::new(std::io::BufWriter::new(fs::File::create(out)?));
    for name in order {
        match &map[&name] {
            From::Entry(a, i) => zip.raw_copy_file(archives[*a].by_index_raw(*i)?)?,
            From::File(p) => {
                zip.start_file(name.as_str(), zip::write::SimpleFileOptions::default())?;
                std::io::copy(&mut fs::File::open(p)?.take(2 << 30), &mut zip)?;
            }
        }
    }
    zip.finish()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    struct Quiet;
    impl Reporter for Quiet {
        fn stage(&self, _: &str) {}
        fn frac(&self, _: f64) {}
        fn log(&self, _: String) {}
    }

    fn zipfile(path: &Path, files: &[(&str, &str)]) {
        let mut z = zip::ZipWriter::new(fs::File::create(path).unwrap());
        for (n, c) in files {
            z.start_file(*n, zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(c.as_bytes()).unwrap();
        }
        z.finish().unwrap();
    }

    fn read(path: &Path, name: &str) -> Option<String> {
        let mut z = zip::ZipArchive::new(fs::File::open(path).unwrap()).unwrap();
        let mut s = String::new();
        z.by_name(name).ok()?.read_to_string(&mut s).unwrap();
        Some(s)
    }

    #[test]
    fn overlays_archives_then_loose_files() {
        let d = crate::testutil::temp("jarmods");
        let (mods, cache, base) = (d.join("jarmods"), d.join("cache"), d.join("1.8.9.jar"));
        zipfile(&base, &[("a.class", "base"), ("b.class", "base"), ("META-INF/MOJANG.SF", "sig")]);
        assert_eq!(modded_jar(&mods, &cache, &base, &Quiet).unwrap(), base);
        fs::create_dir_all(&mods).unwrap();
        zipfile(&mods.join("01.zip"), &[("a.class", "zip"), ("c.class", "zip")]);
        fs::write(mods.join("c.class"), "loose").unwrap();
        let out = modded_jar(&mods, &cache, &base, &Quiet).unwrap();
        assert_eq!(out.file_name(), base.file_name());
        assert_eq!(read(&out, "a.class").unwrap(), "zip");
        assert_eq!(read(&out, "b.class").unwrap(), "base");
        assert_eq!(read(&out, "c.class").unwrap(), "loose");
        assert!(read(&out, "META-INF/MOJANG.SF").is_none());
        assert_eq!(modded_jar(&mods, &cache, &base, &Quiet).unwrap(), out);
        zipfile(&mods.join("02.zip"), &[("../evil", "x")]);
        assert!(modded_jar(&mods, &cache, &base, &Quiet).is_err());
    }
}
