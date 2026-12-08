//! Finding the instances of other launchers and copying their game files.
//! Account and sign-in files are never read or copied.

use crate::core::{Cancel, account_data};
use crate::sqlite;
use anyhow::{Context, Result};
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Default)]
pub struct Found {
    pub source: &'static str,
    pub name: String,
    /// A version id, or "latest-release" / "latest-snapshot".
    pub mc: String,
    /// "", a loader this launcher knows, or the name of one it does not.
    pub loader: String,
    pub loader_version: String,
    pub game: PathBuf,
    pub memory_mb: u32,
}

/// Where launchers keep their data on this system.
pub struct Places {
    pub data: Vec<PathBuf>,
    pub home: PathBuf,
}

impl Places {
    pub fn host() -> Places {
        let home = crate::core::home_dir();
        let var = |n: &str| std::env::var_os(n).filter(|v| !v.is_empty()).map(PathBuf::from);
        let data = if cfg!(windows) {
            vec![var("APPDATA").unwrap_or_else(|| home.join("AppData/Roaming"))]
        } else if cfg!(target_os = "macos") {
            vec![home.join("Library/Application Support")]
        } else {
            vec![
                var("XDG_DATA_HOME").unwrap_or_else(|| home.join(".local/share")),
                home.join(".var/app/org.prismlauncher.PrismLauncher/data"),
                home.join(".var/app/com.atlauncher.ATLauncher/data"),
                home.join(".var/app/com.modrinth.ModrinthApp/data"),
            ]
        };
        Places { data, home }
    }
}

fn json(path: &Path) -> Option<Value> {
    serde_json::from_slice(&fs::read(path).ok()?).ok()
}

fn text(v: &Value) -> String {
    v.as_str().unwrap_or("").to_string()
}

fn folders(dir: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
    out.sort();
    out
}

fn loader_kind(name: &str) -> String {
    match name.to_ascii_lowercase().replace([' ', '-', '_'], "").as_str() {
        "" | "vanilla" => String::new(),
        "fabric" | "legacyfabric" | "babric" => "fabric".into(),
        "forge" => "forge".into(),
        "neoforge" => "neoforge".into(),
        _ => name.to_string(),
    }
}

/// (Minecraft version, loader, loader version) of a vanilla launcher version id.
fn version_id(root: &Path, id: &str) -> (String, String, String) {
    let parent = json(&root.join("versions").join(id).join(format!("{id}.json"))).map(|v| text(&v["inheritsFrom"])).unwrap_or_default();
    let of = |mc: &str| if parent.is_empty() { mc.to_string() } else { parent.clone() };
    if let Some((loader, rest)) = [("fabric", "fabric-loader-"), ("quilt", "quilt-loader-")]
        .iter()
        .find_map(|(name, prefix)| Some((*name, id.strip_prefix(prefix)?)))
    {
        let (version, mc) = rest.split_once('-').unwrap_or((rest, ""));
        return (of(mc), loader.into(), version.into());
    }
    if let Some(version) = id.strip_prefix("neoforge-") {
        let mut parts = version.split(['.', '-']);
        let (a, b) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
        // NeoForge 21.1.x is for 1.21.1; from 26 on it uses the game's own numbers.
        let major: u32 = a.parse().unwrap_or(0);
        let mc = match (major >= 26, b) {
            (true, _) => format!("{a}.{b}"),
            (false, "0") => format!("1.{a}"),
            (false, _) => format!("1.{a}.{b}"),
        };
        return (of(&mc), "neoforge".into(), version.into());
    }
    if let Some((mc, rest)) = id.split_once("-forge") {
        return (of(mc), "forge".into(), rest.trim_start_matches('-').trim_start_matches(&format!("{mc}-")).into());
    }
    (of(id), String::new(), String::new())
}

fn vanilla(root: &Path, out: &mut Vec<Found>) {
    let Some(j) = json(&root.join("launcher_profiles.json")) else { return };
    for p in j["profiles"].as_object().into_iter().flatten().map(|(_, p)| p) {
        let (id, kind, mut name) = (text(&p["lastVersionId"]), text(&p["type"]), text(&p["name"]));
        if id.is_empty() || (kind == "latest-snapshot" && name.is_empty()) {
            continue;
        }
        if name.is_empty() {
            name = if kind == "latest-release" { "Latest release".into() } else { id.clone() };
        }
        let game = p["gameDir"].as_str().filter(|d| !d.is_empty()).map_or_else(|| root.to_path_buf(), PathBuf::from);
        let (mc, loader, loader_version) = version_id(root, &id);
        let memory_mb = text(&p["javaArgs"])
            .split_whitespace()
            .find_map(|a| a.strip_prefix("-Xmx"))
            .and_then(|m| match m.split_at(m.len().checked_sub(1)?) {
                (n, "G" | "g") => n.parse::<u32>().ok()?.checked_mul(1024),
                (n, "M" | "m") => n.parse().ok(),
                _ => None,
            })
            .unwrap_or(0);
        out.push(Found { source: "Vanilla launcher", name, mc, loader, loader_version, game, memory_mb });
    }
}

fn ini(path: &Path, key: &str) -> String {
    let all = fs::read_to_string(path).unwrap_or_default();
    all.lines().find_map(|l| l.trim().strip_prefix(key)?.strip_prefix('=')).unwrap_or("").trim().to_string()
}

fn prism(root: &Path, out: &mut Vec<Found>) {
    let configured = ini(&root.join("prismlauncher.cfg"), "InstanceDir");
    let instances = root.join(if configured.is_empty() { "instances" } else { &configured });
    for dir in folders(&instances) {
        let Some(pack) = json(&dir.join("mmc-pack.json")) else { continue };
        let cfg = dir.join("instance.cfg");
        let mut f = Found { source: "Prism Launcher", name: ini(&cfg, "name"), ..Found::default() };
        if f.name.is_empty() {
            f.name = dir.file_name().unwrap_or_default().to_string_lossy().into_owned();
        }
        for c in pack["components"].as_array().into_iter().flatten() {
            let version = text(&c["version"]);
            let loader = match text(&c["uid"]).as_str() {
                "net.minecraft" => {
                    f.mc = version;
                    continue;
                }
                "net.fabricmc.fabric-loader" => "fabric",
                "net.minecraftforge" => "forge",
                "net.neoforged" => "neoforge",
                "org.quiltmc.quilt-loader" => "quilt",
                _ => continue,
            };
            (f.loader, f.loader_version) = (loader.into(), version);
        }
        f.game = [".minecraft", "minecraft"].iter().map(|n| dir.join(n)).find(|p| p.is_dir()).unwrap_or_else(|| dir.join(".minecraft"));
        if ini(&cfg, "OverrideMemory") == "true" {
            f.memory_mb = ini(&cfg, "MaxMemAlloc").parse().unwrap_or(0);
        }
        out.push(f);
    }
}

fn atlauncher(root: &Path, out: &mut Vec<Found>) {
    for dir in folders(&root.join("instances")) {
        let Some(j) = json(&dir.join("instance.json")) else { continue };
        let l = &j["launcher"];
        out.push(Found {
            source: "ATLauncher",
            name: text(&l["name"]),
            mc: text(&j["id"]),
            loader: loader_kind(&text(&l["loaderVersion"]["type"])),
            loader_version: text(&l["loaderVersion"]["version"]),
            memory_mb: l["maximumMemory"].as_u64().unwrap_or(0) as u32,
            game: dir,
        });
    }
}

fn curseforge(root: &Path, out: &mut Vec<Found>) {
    for dir in folders(&root.join("Instances")) {
        let Some(j) = json(&dir.join("minecraftinstance.json")) else { continue };
        let mc = text(&j["gameVersion"]);
        // "forge-47.4.10", "fabric-0.17.3-1.21.10", "neoforge-21.1.248"
        let full = text(&j["baseModLoader"]["name"]);
        let (kind, version) = full.split_once('-').unwrap_or((&full, ""));
        let version = version.strip_suffix(&format!("-{mc}")).unwrap_or(version);
        out.push(Found {
            source: "CurseForge",
            name: text(&j["name"]),
            loader: loader_kind(kind),
            loader_version: version.into(),
            memory_mb: if j["isMemoryOverride"] == true { j["allocatedMemory"].as_u64().unwrap_or(0) as u32 } else { 0 },
            mc,
            game: dir,
        });
    }
}

/// The Modrinth App keeps its instances in app.db. Current versions use the
/// `instances` tables, older ones `profiles`.
fn modrinth(root: &Path, out: &mut Vec<Found>) -> Result<()> {
    let db = sqlite::Database::open(&root.join("app.db"))?;
    // The folders can be moved in the app's settings.
    let custom = db.table("settings")?.and_then(|s| s.first().map(|r| r.get("custom_dir").map_or("", |v| v.text()).to_string()));
    let profiles = custom.filter(|c| !c.is_empty()).map_or_else(|| root.to_path_buf(), PathBuf::from).join("profiles");
    let get = |r: &sqlite::Row, k: &str| r.get(k).map_or("", |v| v.text()).to_string();
    let mut add = |r: &sqlite::Row, version: &sqlite::Row, loader: &str, loader_version: &str| {
        let memory_mb = match r.get("override_mc_memory_max") {
            Some(sqlite::Value::Int(n)) => *n as u32,
            _ => 0,
        };
        out.push(Found {
            source: "Modrinth App",
            name: get(r, "name"),
            mc: get(version, "game_version"),
            loader: loader_kind(&get(version, loader)),
            loader_version: get(version, loader_version),
            game: profiles.join(get(r, "path")),
            memory_mb,
        });
    };
    if let (Some(instances), Some(sets)) = (db.table("instances")?, db.table("instance_content_sets")?) {
        for i in &instances {
            let applied = get(i, "applied_content_set_id");
            let set = sets.iter().find(|s| get(s, "id") == applied).or_else(|| sets.iter().find(|s| get(s, "instance_id") == get(i, "id")));
            if let Some(set) = set {
                add(i, set, "loader", "loader_version");
            }
        }
    } else {
        for p in db.table("profiles")?.context("no instance table")?.iter() {
            add(p, p, "mod_loader", "mod_loader_version");
        }
    }
    Ok(())
}

/// Every instance of every supported launcher whose game folder exists.
pub fn find(places: &Places) -> Vec<Found> {
    let mut out = Vec::new();
    if cfg!(any(windows, target_os = "macos")) {
        for d in &places.data {
            vanilla(&d.join(if cfg!(windows) { ".minecraft" } else { "minecraft" }), &mut out);
        }
    } else {
        vanilla(&places.home.join(".minecraft"), &mut out);
    }
    for d in &places.data {
        prism(&d.join("PrismLauncher"), &mut out);
        atlauncher(&d.join("ATLauncher"), &mut out);
        for name in ["ModrinthApp", "com.modrinth.theseus"] {
            if d.join(name).join("app.db").is_file() {
                // A database this reader cannot follow just yields nothing.
                let _ = modrinth(&d.join(name), &mut out);
            }
        }
    }
    atlauncher(&places.home.join("ATLauncher"), &mut out);
    for base in ["curseforge", "Documents/curseforge"] {
        curseforge(&places.home.join(base).join("minecraft"), &mut out);
    }
    out.retain(|f| f.game.is_dir() && !f.mc.is_empty());
    out
}

/// Launcher bookkeeping, shared downloads and logs that are not part of an instance.
fn skipped(name: &str) -> bool {
    const SKIP: [&str; 20] = [
        "versions",
        "libraries",
        "assets",
        "runtime",
        "natives",
        "bin",
        "logs",
        "crash-reports",
        "webcache",
        "webcache2",
        "nmp-cache",
        "quickplay",
        "downloads",
        "cache",
        "disabledmods",
        "instance.json",
        "minecraftinstance.json",
        "profile.json",
        "mmc-pack.json",
        "treatment_tags.json",
    ];
    let name = name.to_ascii_lowercase();
    SKIP.contains(&name.as_str()) || ["launcher_", "launcher.", "clientid", ".curseclient"].iter().any(|p| name.starts_with(p))
}

fn files(from: &Path, to: PathBuf, top: bool, out: &mut Vec<(PathBuf, PathBuf, u64)>) {
    for e in fs::read_dir(from).into_iter().flatten().flatten() {
        let name = e.file_name();
        if account_data(&name.to_string_lossy()) || (top && skipped(&name.to_string_lossy())) {
            continue;
        }
        // Links are not followed.
        match e.metadata() {
            Ok(m) if m.is_dir() => files(&e.path(), to.join(name), false, out),
            Ok(m) if m.is_file() => out.push((e.path(), to.join(name), m.len())),
            _ => {}
        }
    }
}

/// Copies an instance's own files into an empty game folder.
pub fn copy_game(from: &Path, to: &Path, cancel: &Cancel, progress: &dyn Fn(f64)) -> Result<usize> {
    let mut list = Vec::new();
    files(from, to.to_path_buf(), true, &mut list);
    // ATLauncher keeps switched-off mods apart; here they stay in mods.
    for e in fs::read_dir(from.join("disabledmods")).into_iter().flatten().flatten() {
        if let Ok(m) = e.metadata() {
            if m.is_file() {
                let name = format!("{}.disabled", e.file_name().to_string_lossy());
                list.push((e.path(), to.join("mods").join(name), m.len()));
            }
        }
    }
    let total: u64 = list.iter().map(|f| f.2).sum();
    let (mut done, mut shown) = (0u64, 0u64);
    for (source, dest, size) in &list {
        cancel.check()?;
        fs::create_dir_all(dest.parent().context("bad path")?)?;
        fs::copy(source, dest).with_context(|| format!("copying {}", source.display()))?;
        done += size;
        if done - shown > total / 200 {
            shown = done;
            progress(done as f64 / total.max(1) as f64);
        }
    }
    Ok(list.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(path: PathBuf, body: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, body).unwrap();
    }

    #[test]
    fn version_ids() {
        let none = Path::new("nowhere");
        let t = |id| version_id(none, id);
        let s = |a: &str, b: &str, c: &str| (a.to_string(), b.to_string(), c.to_string());
        assert_eq!(t("1.21.1"), s("1.21.1", "", ""));
        assert_eq!(t("fabric-loader-0.16.5-1.21.1"), s("1.21.1", "fabric", "0.16.5"));
        assert_eq!(t("1.20.1-forge-47.4.10"), s("1.20.1", "forge", "47.4.10"));
        assert_eq!(t("1.8.9-forge1.8.9-11.15.1.2318-1.8.9"), s("1.8.9", "forge", "11.15.1.2318-1.8.9"));
        assert_eq!(t("neoforge-21.1.77"), s("1.21.1", "neoforge", "21.1.77"));
        assert_eq!(t("neoforge-21.0.5"), s("1.21", "neoforge", "21.0.5"));
        assert_eq!(t("neoforge-26.3.0.4"), s("26.3", "neoforge", "26.3.0.4"));
    }

    #[test]
    fn finds_other_launchers_and_copies_only_game_files() {
        let d = crate::testutil::temp("import");
        let places = Places { data: vec![d.join("data")], home: d.join("home") };
        let prism = d.join("data/PrismLauncher/instances/one");
        write(prism.join("instance.cfg"), "[General]\nname=My Prism\nOverrideMemory=true\nMaxMemAlloc=3000\n");
        write(
            prism.join("mmc-pack.json"),
            r#"{"components":[{"uid":"net.minecraft","version":"1.21.1"},{"uid":"net.neoforged","version":"21.1.5"}]}"#,
        );
        write(prism.join(".minecraft/mods/a.jar"), "a");
        let curse = d.join("home/curseforge/minecraft/Instances/two");
        write(curse.join("minecraftinstance.json"), r#"{"name":"Two","gameVersion":"1.21.10","baseModLoader":{"name":"fabric-0.17.3-1.21.10"}}"#);
        let atl = d.join("data/ATLauncher/instances/three");
        write(atl.join("instance.json"), r#"{"id":"1.20.1","launcher":{"name":"Three","loaderVersion":{"type":"Forge","version":"47.4.10"}}}"#);

        let found = find(&places);
        let line = |f: &Found| format!("{}|{}|{}|{}|{}", f.name, f.mc, f.loader, f.loader_version, f.memory_mb);
        assert_eq!(
            found.iter().map(line).collect::<Vec<_>>(),
            ["My Prism|1.21.1|neoforge|21.1.5|3000", "Three|1.20.1|forge|47.4.10|0", "Two|1.21.10|fabric|0.17.3|0"]
        );

        for (rel, body) in [("mods/b.jar", "b"), ("disabledmods/c.jar", "c"), ("launcher_accounts.json", "secret"), ("logs/x.log", "x")] {
            write(atl.join(rel), body);
        }
        let out = d.join("copy");
        copy_game(&atl, &out, &Cancel::default(), &|_| {}).unwrap();
        assert_eq!(crate::pack::update::files_in(&out), ["mods/b.jar", "mods/c.jar.disabled"]);
    }
}
