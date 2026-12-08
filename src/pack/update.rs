//! Modpack updates from a GitHub repository's releases.
//!
//! A release asset belongs to the pack "name" when it is called `name.zip`,
//! `name-<version>.zip` (or `.mrpack`), with `patch` in the part after the name
//! for patch files. So "pack-lite" never picks up "pack" and the reverse.
//!
//! A patch zip holds changed files at their place in the game folder
//! (`mods/x.jar`, `config/y/z.toml`), an optional `removed.txt` (one path per
//! line) and an optional `patch.json` for a new Minecraft or loader version.

use crate::core::{safe_rel, Cancel, account_data};
use anyhow::{bail, Context, Result};
use serde_json::Value;
use std::fs;
use std::io::Read;
use std::path::Path;

const MAX_ENTRY: u64 = 2 << 30;
const MAX_TOTAL: u64 = 12 << 30;
const REMOVED: &str = "removed.txt";
const PATCH_META: &str = "patch.json";

pub struct Asset {
    pub name: String,
    pub url: String,
    pub size: u64,
    /// Hex SHA-256 when GitHub provides one.
    pub sha256: String,
}

pub struct Release {
    pub tag: String,
    /// RFC 3339 in UTC, so text order is time order.
    pub published: String,
    pub assets: Vec<Asset>,
}

pub struct Step<'a> {
    pub release: &'a Release,
    pub asset: &'a Asset,
    pub patch: bool,
}

/// "owner/name" from a repository link or "owner/name".
pub fn parse_repo(input: &str) -> Result<String> {
    let mut s = input.trim();
    for prefix in ["https://", "http://", "www."] {
        s = s.strip_prefix(prefix).unwrap_or(s);
    }
    let linked = s.strip_prefix("github.com/");
    let parts: Vec<&str> = linked.unwrap_or(s).trim_end_matches('/').split('/').collect();
    let ok = |p: &str| !p.is_empty() && p != "." && p != ".." && p.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c));
    if parts.len() < 2 || (linked.is_none() && parts.len() != 2) {
        bail!("{input:?} is not a GitHub repository (use https://github.com/owner/name)");
    }
    let (owner, name) = (parts[0], parts[1].trim_end_matches(".git"));
    if !ok(owner) || !ok(name) {
        bail!("{input:?} is not a GitHub repository (use https://github.com/owner/name)");
    }
    Ok(format!("{owner}/{name}"))
}

/// Published releases, newest first. Drafts and pre-releases are skipped.
pub fn releases(json: &Value) -> Vec<Release> {
    let text = |v: &Value| v.as_str().unwrap_or("").to_string();
    let mut out: Vec<Release> = json
        .as_array()
        .into_iter()
        .flatten()
        .filter(|r| r["draft"] != true && r["prerelease"] != true)
        .map(|r| Release {
            tag: text(&r["tag_name"]),
            published: text(&r["published_at"]),
            assets: r["assets"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|a| Asset {
                    name: text(&a["name"]),
                    url: text(&a["browser_download_url"]),
                    size: a["size"].as_u64().unwrap_or(0),
                    sha256: a["digest"].as_str().and_then(|d| d.strip_prefix("sha256:")).unwrap_or("").to_string(),
                })
                .collect(),
        })
        .filter(|r| !r.tag.is_empty())
        .collect();
    out.sort_by(|a, b| b.published.cmp(&a.published));
    out
}

fn stem(asset: &str) -> Option<&str> {
    let lower = asset.to_ascii_lowercase();
    [".mrpack", ".zip"].iter().find(|ext| lower.ends_with(*ext)).map(|ext| &asset[..asset.len() - ext.len()])
}

/// Whether what follows a pack name is a version or "patch" rather than more name.
fn is_suffix(rest: &str) -> bool {
    let rest = rest.to_ascii_lowercase();
    let digits = rest.strip_prefix('v').unwrap_or(&rest);
    rest.starts_with("patch") || digits.starts_with(|c: char| c.is_ascii_digit())
}

const SEPARATORS: [char; 5] = ['-', '_', ' ', '.', '+'];

/// `Some(is_patch)` when the asset belongs to the pack.
fn classify(asset: &str, pack: &str) -> Option<bool> {
    let stem = stem(asset)?;
    if !stem.get(..pack.len())?.eq_ignore_ascii_case(pack) {
        return None;
    }
    let rest = &stem[pack.len()..];
    if rest.is_empty() {
        return Some(false);
    }
    let rest = rest.strip_prefix(SEPARATORS)?;
    is_suffix(rest).then(|| rest.split(SEPARATORS).any(|t| t.eq_ignore_ascii_case("patch")))
}

fn name_of(asset: &str) -> Option<&str> {
    let stem = stem(asset)?;
    let cut = stem.char_indices().find(|(i, c)| SEPARATORS.contains(c) && is_suffix(&stem[i + 1..])).map_or(stem.len(), |(i, _)| i);
    (cut > 0).then(|| &stem[..cut])
}

/// The packs offered by the newest release that has any.
pub fn pack_names(releases: &[Release]) -> Vec<String> {
    for r in releases {
        let mut names: Vec<String> = r.assets.iter().filter_map(|a| name_of(&a.name).map(str::to_string)).collect();
        names.sort_by_key(|n| n.to_ascii_lowercase());
        names.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
        if !names.is_empty() {
            return names;
        }
    }
    Vec::new()
}

/// What to download to get from the installed release to the newest one, in
/// order. Empty means up to date. `releases` must be newest first.
pub fn plan<'a>(releases: &'a [Release], pack: &str, tag: &str, date: &str) -> Result<Vec<Step<'a>>> {
    let of = |r: &'a Release, patch: bool| r.assets.iter().find(|a| classify(&a.name, pack) == Some(patch));
    let step = |release: &'a Release, patch: bool| of(release, patch).map(|asset| Step { release, asset, patch });
    let ours: Vec<&Release> = releases.iter().filter(|r| of(r, false).is_some() || of(r, true).is_some()).collect();
    let Some(latest) = ours.first() else {
        let names = pack_names(releases);
        let found = if names.is_empty() { "none".to_string() } else { names.join(", ") };
        bail!("no release has a pack called {pack:?} (packs found: {found})");
    };
    if latest.tag == tag || (!date.is_empty() && latest.published.as_str() <= date) {
        return Ok(Vec::new());
    }
    if !date.is_empty() {
        let newer = ours.iter().rev().filter(|r| r.published.as_str() > date);
        if let Some(patches) = newer.map(|r| step(r, true)).collect::<Option<Vec<_>>>() {
            return Ok(patches);
        }
    }
    let Some(full) = ours.iter().position(|r| of(r, false).is_some()) else {
        bail!("the releases only have patches for {pack:?}; a full pack file is needed");
    };
    let mut out: Vec<Step> = step(ours[full], false).into_iter().collect();
    for r in ours[..full].iter().rev() {
        out.extend(step(r, true));
    }
    Ok(out)
}

/// Writes the archive's files under `dest`, leaving out the names in `skip`.
pub fn extract(zip: &Path, dest: &Path, skip: &[&str], cancel: &Cancel) -> Result<()> {
    let mut zip = zip::ZipArchive::new(fs::File::open(zip)?).context("not a zip file")?;
    let mut total = 0;
    for i in 0..zip.len() {
        cancel.check()?;
        let mut e = zip.by_index(i)?;
        if e.is_dir() || skip.contains(&e.name()) || account_data(e.name()) {
            continue;
        }
        let out = dest.join(safe_rel(e.name())?);
        fs::create_dir_all(out.parent().context("bad path")?)?;
        let n = std::io::copy(&mut (&mut e).take(MAX_ENTRY + 1), &mut fs::File::create(&out)?)?;
        total += n;
        if n > MAX_ENTRY || total > MAX_TOTAL {
            bail!("{}: the archive is too large", out.display());
        }
    }
    Ok(())
}

fn entry_text(zip: &mut zip::ZipArchive<fs::File>, name: &str) -> Result<String> {
    let mut s = String::new();
    if let Ok(e) = zip.by_name(name) {
        e.take(4 << 20).read_to_string(&mut s)?;
    }
    Ok(s)
}

pub struct Patch {
    pub removed: Vec<String>,
    /// Parsed patch.json, or null.
    pub meta: Value,
}

/// Applies a patch to the staging folder and reports what it removes.
pub fn patch(file: &Path, stage: &Path, cancel: &Cancel) -> Result<Patch> {
    let mut zip = zip::ZipArchive::new(fs::File::open(file)?).context("not a patch file")?;
    let mut removed = Vec::new();
    for line in entry_text(&mut zip, REMOVED)?.trim_start_matches('\u{feff}').lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let rel = slashed(&safe_rel(line)?);
        let at = stage.join(&rel);
        if at.is_dir() {
            fs::remove_dir_all(&at)?;
        } else {
            let _ = fs::remove_file(&at);
        }
        removed.push(rel);
    }
    let meta = entry_text(&mut zip, PATCH_META)?;
    let meta = if meta.trim().is_empty() { Value::Null } else { serde_json::from_str(&meta).context("bad patch.json")? };
    drop(zip);
    extract(file, stage, &[REMOVED, PATCH_META], cancel)?;
    Ok(Patch { removed, meta })
}

fn slashed(p: &Path) -> String {
    p.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/")
}

/// Every file under `dir` as a relative path with forward slashes.
pub fn files_in(dir: &Path) -> Vec<String> {
    fn walk(root: &Path, dir: &Path, out: &mut Vec<String>) {
        for e in fs::read_dir(dir).into_iter().flatten().flatten() {
            match e.file_type() {
                Ok(t) if t.is_dir() => walk(root, &e.path(), out),
                Ok(t) if t.is_file() => out.extend(e.path().strip_prefix(root).ok().map(slashed)),
                _ => {}
            }
        }
    }
    let mut out = Vec::new();
    walk(dir, dir, &mut out);
    out.sort();
    out
}

fn under(path: &str, dir: &str) -> bool {
    path == dir || path.strip_prefix(dir).is_some_and(|r| r.starts_with('/'))
}

/// The player's own data, which an update never takes away or overwrites.
fn players(rel: &str) -> bool {
    let first = rel.split('/').next().unwrap_or("");
    first.eq_ignore_ascii_case("saves") || ["options.txt", "servers.dat"].iter().any(|n| rel.eq_ignore_ascii_case(n))
}

fn move_file(from: &Path, to: &Path) -> Result<()> {
    fs::create_dir_all(to.parent().context("bad path")?)?;
    if fs::rename(from, to).is_err() {
        let mut total = 0;
        crate::core::copy_tree(from, to, &mut total, u64::MAX)?;
        if from.is_dir() {
            fs::remove_dir_all(from)?;
        } else {
            fs::remove_file(from)?;
        }
    }
    Ok(())
}

fn set_aside(game: &Path, backup: &Path, rel: &str) -> Result<()> {
    let from = game.join(rel);
    if !from.exists() {
        return Ok(());
    }
    let to = backup.join(rel);
    if to.exists() {
        // Already saved by an earlier attempt: that copy is the original.
        if from.is_dir() {
            fs::remove_dir_all(from)?;
        } else {
            fs::remove_file(from)?;
        }
        return Ok(());
    }
    move_file(&from, &to)
}

/// Moves the staged update into the game folder. Everything it removes or
/// replaces goes to `backup`. Returns the new list of files the pack owns.
///
/// `owned` is what the pack installed before, `removed` what patches delete, and
/// `full` says the staged files are the whole pack.
pub fn commit(game: &Path, stage: &Path, backup: &Path, owned: &[String], removed: &[String], full: bool) -> Result<Vec<String>> {
    let staged = files_in(stage);
    let worlds: Vec<String> =
        fs::read_dir(game.join("saves")).into_iter().flatten().flatten().map(|e| format!("saves/{}", e.file_name().to_string_lossy())).collect();

    let mut gone: Vec<String> = removed.to_vec();
    if full {
        gone.extend(owned.iter().filter(|o| staged.binary_search(o).is_err()).cloned());
    }
    for rel in gone.iter().filter(|r| !players(r)) {
        set_aside(game, backup, rel)?;
        set_aside(game, backup, &format!("{rel}.disabled"))?;
    }
    for rel in &staged {
        if worlds.iter().any(|w| under(rel, w)) || (players(rel) && game.join(rel).exists()) {
            continue;
        }
        // A mod the player switched off stays off.
        let off = format!("{rel}.disabled");
        let to = if game.join(&off).exists() { off } else { rel.clone() };
        if !players(rel) {
            set_aside(game, backup, &to)?;
        }
        move_file(&stage.join(rel), &game.join(&to))?;
    }

    let mut now: Vec<String> =
        if full { Vec::new() } else { owned.iter().filter(|o| !removed.iter().any(|r| under(o, r))).cloned().collect() };
    now.extend(staged);
    now.sort();
    now.dedup();
    Ok(now)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::io::Write;

    fn release(tag: &str, day: u32, assets: &[&str]) -> Value {
        json!({"tag_name": tag, "published_at": format!("2026-01-{day:02}T00:00:00Z"),
            "assets": assets.iter().map(|a| json!({"name": a, "browser_download_url": format!("https://x/{a}")})).collect::<Vec<_>>()})
    }

    fn names(steps: Vec<Step>) -> Vec<String> {
        steps.iter().map(|s| s.asset.name.clone()).collect()
    }

    #[test]
    fn repositories_and_names() {
        for link in ["https://github.com/Me/My-Pack", "github.com/Me/My-Pack.git", "Me/My-Pack", "https://github.com/Me/My-Pack/releases/"] {
            assert_eq!(parse_repo(link).unwrap(), "Me/My-Pack", "{link}");
        }
        for bad in ["", "justname", "https://gitlab.com/a/b", "a/b/c", "../x"] {
            assert!(parse_repo(bad).is_err(), "{bad}");
        }
        assert_eq!(classify("modpackA-lite-1.2.mrpack", "modpackA-lite"), Some(false));
        assert_eq!(classify("modpackA-lite-v3-patch.zip", "modpacka-lite"), Some(true));
        assert_eq!(classify("modpackA-lite-patch.zip", "modpackA-lite"), Some(true));
        assert_eq!(classify("modpackA-lite-1.2.zip", "modpackA"), None);
        assert_eq!(classify("modpackA-1.2.zip", "modpackA-lite"), None);
        assert_eq!(name_of("modpackA-lite-1.2.0-patch.zip"), Some("modpackA-lite"));
        assert_eq!(name_of("notes.txt"), None);
    }

    #[test]
    fn patches_when_possible_otherwise_the_full_pack() {
        let all = releases(&json!([
            release("v1", 1, &["a-1.zip", "a-lite-1.zip"]),
            release("v3", 3, &["a-3.zip", "a-3-patch.zip", "a-lite-3.zip"]),
            release("v2", 2, &["a-2.zip", "a-2-patch.zip"]),
        ]));
        assert_eq!(pack_names(&all), ["a", "a-lite"]);
        assert!(plan(&all, "a", "v3", "2026-01-03T00:00:00Z").unwrap().is_empty());
        assert_eq!(names(plan(&all, "a", "v1", "2026-01-01T00:00:00Z").unwrap()), ["a-2-patch.zip", "a-3-patch.zip"]);
        // Never installed, or no patch: the newest full pack.
        assert_eq!(names(plan(&all, "a", "", "").unwrap()), ["a-3.zip"]);
        assert_eq!(names(plan(&all, "a-lite", "v1", "2026-01-01T00:00:00Z").unwrap()), ["a-lite-3.zip"]);
        assert!(plan(&all, "b", "", "").is_err());
        // A release with only a patch follows the last full pack.
        let patched = releases(&json!([release("v2", 2, &["a-2-patch.zip"]), release("v1", 1, &["a-1.zip"])]));
        assert_eq!(names(plan(&patched, "a", "", "").unwrap()), ["a-1.zip", "a-2-patch.zip"]);
    }

    fn zip_of(path: &Path, files: &[(&str, &str)]) {
        let mut z = zip::ZipWriter::new(fs::File::create(path).unwrap());
        for (name, body) in files {
            z.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(body.as_bytes()).unwrap();
        }
        z.finish().unwrap();
    }

    #[test]
    fn patch_removes_adds_and_keeps_the_players_files() {
        let d = crate::testutil::temp("update");
        let (game, stage, backup, file) = (d.join("game"), d.join("stage"), d.join("backup"), d.join("p.zip"));
        for (rel, body) in [("mods/old.jar", "old"), ("mods/mine.jar", "mine"), ("options.txt", "mine"), ("saves/w/level.dat", "mine")] {
            fs::create_dir_all(game.join(rel).parent().unwrap()).unwrap();
            fs::write(game.join(rel), body).unwrap();
        }
        zip_of(
            &file,
            &[
                (REMOVED, "# gone\nmods/old.jar\nsaves\n"),
                ("mods/new.jar", "new"),
                ("config/deep/x.toml", "x"),
                ("options.txt", "pack"),
                ("saves/w/region.mca", "pack"),
            ],
        );
        let p = patch(&file, &stage, &Cancel::default()).unwrap();
        let owned = commit(&game, &stage, &backup, &["mods/old.jar".into()], &p.removed, false).unwrap();
        let read = |r: &str| fs::read_to_string(game.join(r)).unwrap_or_default();
        assert_eq!(read("mods/new.jar"), "new");
        assert_eq!(read("config/deep/x.toml"), "x");
        assert_eq!(read("mods/mine.jar"), "mine");
        assert_eq!(read("options.txt"), "mine");
        assert_eq!(read("saves/w/level.dat"), "mine");
        assert!(!game.join("saves/w/region.mca").exists());
        assert!(!game.join("mods/old.jar").exists());
        assert_eq!(fs::read_to_string(backup.join("mods/old.jar")).unwrap(), "old");
        assert!(owned.contains(&"mods/new.jar".to_string()) && !owned.contains(&"mods/old.jar".to_string()));

        zip_of(&file, &[(REMOVED, "../outside\n")]);
        assert!(patch(&file, &stage, &Cancel::default()).is_err());
    }
}
