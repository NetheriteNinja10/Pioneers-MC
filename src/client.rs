//! The "Pioneers client": a pinned set of mods an instance can opt into.
//! Versions or loaders with no entry in TARGETS get nothing.

use crate::core::{read_json, write_json, Cancel};
use crate::dl::{self, Item};
use crate::instance::Instance;
use crate::task::Reporter;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub struct Component {
    pub id: &'static str,
    pub file: &'static str,
    pub url: &'static str,
    pub sha1: &'static str,
    pub size: u64,
}

pub struct Target {
    pub mc: &'static str,
    pub loader: &'static str,
    pub components: &'static [Component],
}

include!("client_pins.rs");

/// Where the newest list of client components is published: a file in the mods repository, updated when a mod is
/// released, so that the client stays current without a new launcher. TARGETS above is what this launcher shipped with
/// and is used when the list cannot be had.
const MANIFEST_URL: &str = "https://raw.githubusercontent.com/NetheriteNinja10/Pioneers-MC-Mods/main/client-pins.json";
const MANIFEST_CACHE: &str = "client-pins.json";
const MANIFEST_FRESH: Duration = Duration::from_secs(600);
/// Only these hosts may serve a component, whatever the list says.
const HOSTS: [&str; 2] = ["github.com", "cdn.modrinth.com"];

#[derive(Deserialize)]
struct Manifest {
    version: u32,
    targets: Vec<ManifestTarget>,
}

#[derive(Deserialize)]
struct ManifestTarget {
    mc: String,
    loader: String,
    components: Vec<ManifestComponent>,
}

#[derive(Deserialize)]
struct ManifestComponent {
    id: String,
    file: String,
    url: String,
    sha1: String,
    size: u64,
}

fn host_allowed(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else { return false };
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    HOSTS.contains(&host)
}

/// The leaked copy is deliberate: a list is read at most every ten minutes and is a few kilobytes.
fn keep(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

/// Checks a published list and turns it into targets. Anything out of the ordinary rejects the whole list.
fn parse_manifest(bytes: &[u8]) -> Result<Vec<Target>> {
    let m: Manifest = serde_json::from_slice(bytes).context("bad client list")?;
    anyhow::ensure!(m.version == 1, "client list version {} is not understood", m.version);
    let mut out = Vec::new();
    for t in m.targets {
        anyhow::ensure!(!t.mc.is_empty() && !t.loader.is_empty(), "client list: target without a version or loader");
        let mut parts = Vec::new();
        for c in t.components {
            let ok = !c.id.is_empty()
                && c.id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"-_.".contains(&b))
                && plain_name(&c.file)
                && c.file.ends_with(".jar")
                && host_allowed(&c.url)
                && c.sha1.len() == 40
                && c.sha1.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
                && (1..=(200 << 20)).contains(&c.size);
            anyhow::ensure!(ok, "client list: bad component {} for {} {}", c.id, t.mc, t.loader);
            parts.push(Component { id: keep(c.id), file: keep(c.file), url: keep(c.url), sha1: keep(c.sha1), size: c.size });
        }
        let components: &'static [Component] = Box::leak(parts.into_boxed_slice());
        out.push(Target { mc: keep(t.mc), loader: keep(t.loader), components });
    }
    Ok(out)
}

/// The published list's targets, then the built-in ones it does not cover.
fn merged(live: Vec<Target>) -> &'static [Target] {
    let mut all = live;
    for t in TARGETS {
        if !all.iter().any(|a| a.mc == t.mc && a.loader == t.loader) {
            all.push(Target { mc: t.mc, loader: t.loader, components: t.components });
        }
    }
    Box::leak(all.into_boxed_slice())
}

static LIVE: Mutex<Option<(Instant, &'static [Target])>> = Mutex::new(None);

/// The newest targets: the published list when it can be had (or the copy kept from the last time), else the
/// built-in ones.
fn targets(http: &dl::Client, cache: &Path, rep: &dyn Reporter) -> &'static [Target] {
    let mut slot = LIVE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((at, t)) = *slot {
        if at.elapsed() < MANIFEST_FRESH {
            return t;
        }
    }
    let file = cache.join(MANIFEST_CACHE);
    let live = match http.get_bytes_quick(MANIFEST_URL, 1 << 20).and_then(|b| parse_manifest(&b).map(|t| (b, t))) {
        Ok((bytes, t)) => {
            let _ = fs::create_dir_all(cache).and_then(|_| fs::write(&file, bytes));
            Some(t)
        }
        Err(e) => {
            rep.log(format!("Pioneers client: could not get the latest list ({e:#}); using the last one"));
            fs::read(&file).ok().and_then(|b| parse_manifest(&b).ok())
        }
    };
    let all = live.map_or(TARGETS, merged);
    *slot = Some((Instant::now(), all));
    all
}

/// The built-in targets as a client list: what the mods repository publishes as client-pins.json.
pub fn manifest_json() -> String {
    let targets: Vec<Value> = TARGETS
        .iter()
        .map(|t| {
            let components: Vec<Value> = t
                .components
                .iter()
                .map(|c| serde_json::json!({ "id": c.id, "file": c.file, "url": c.url, "sha1": c.sha1, "size": c.size }))
                .collect();
            serde_json::json!({ "mc": t.mc, "loader": t.loader, "components": components })
        })
        .collect();
    serde_json::to_string_pretty(&serde_json::json!({ "version": 1, "targets": targets })).unwrap_or_default()
}

/// Lists what the client put into a mods folder.
pub const STATE_FILE: &str = ".pioneers-client.json";
/// The same in another launcher's folder, so that nothing there that came from
/// somewhere else is ever taken for ours.
pub const LINKED_STATE_FILE: &str = ".pioneers-linked-client.json";

#[derive(Serialize, Deserialize, Default)]
struct State {
    files: Vec<String>,
}

fn plain_name(f: &str) -> bool {
    !f.is_empty() && f != "." && f != ".." && !f.contains(['/', '\\', ':'])
}

/// Removes only the mods the client installed.
pub fn remove(game: &Path, state_file: &str) -> Result<()> {
    let mods = game.join("mods");
    let state = mods.join(state_file);
    let Ok(s) = read_json::<State>(&state) else { return Ok(()) };
    for f in s.files.iter().filter(|f| plain_name(f)) {
        let _ = fs::remove_file(mods.join(f));
    }
    match fs::remove_file(state) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
        _ => Ok(()),
    }
}

/// The jars the client has in `game`.
pub fn installed(game: &Path, state_file: &str) -> Vec<PathBuf> {
    let mods = game.join("mods");
    let state = read_json::<State>(&mods.join(state_file)).unwrap_or_default();
    state.files.iter().filter(|f| plain_name(f)).map(|f| mods.join(f)).filter(|p| p.is_file()).collect()
}

/// The ids and versions of the mods a jar says it holds.
fn mods_in(jar: &Path) -> Vec<(String, String)> {
    let Ok(Ok(mut zip)) = fs::File::open(jar).map(zip::ZipArchive::new) else { return Vec::new() };
    let mut read = |name: &str| {
        let mut text = String::new();
        zip.by_name(name).ok()?.take(1 << 20).read_to_string(&mut text).ok()?;
        Some(text)
    };
    // Some mods put real line breaks inside strings, which JSON does not allow.
    let json = |text: String| serde_json::from_str::<Value>(&text.replace(|c: char| c.is_control(), " ")).unwrap_or_default();
    let named = |v: &Value| Some((v["id"].as_str()?.to_string(), v["version"].as_str().unwrap_or("").to_string()));
    if let Some(text) = read("fabric.mod.json") {
        return named(&json(text)).into_iter().collect();
    }
    if let Some(text) = read("quilt.mod.json") {
        return named(&json(text)["quilt_loader"]).into_iter().collect();
    }
    let Some(toml) = read("META-INF/neoforge.mods.toml").or_else(|| read("META-INF/mods.toml")) else { return Vec::new() };
    let mut out: Vec<(String, String)> = Vec::new();
    let mut inside = false;
    for line in toml.lines().map(str::trim) {
        if line.starts_with('[') {
            inside = line.starts_with("[[mods]]");
            if inside {
                out.push(Default::default());
            }
            continue;
        }
        let Some((key, value)) = line.split_once('=').filter(|_| inside) else { continue };
        let value = value.trim().split(['"', '\'']).nth(1).unwrap_or("").to_string();
        match (key.trim(), out.last_mut()) {
            ("modId", Some(m)) => m.0 = value,
            ("version", Some(m)) => m.1 = value,
            _ => {}
        }
    }
    out.retain(|m| !m.0.is_empty());
    out
}

/// The mods an instance brings itself, apart from the files named.
fn own_mods(game: &Path, ours: &[String]) -> HashMap<String, String> {
    fs::read_dir(game.join("mods"))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            name.to_ascii_lowercase().ends_with(".jar") && !ours.contains(&name)
        })
        .flat_map(|e| mods_in(&e.path()))
        .collect()
}

/// The id a component's jar declares, where it is not the component's name.
fn mod_id(component: &str) -> &str {
    match component {
        "ferrite-core" => "ferritecore",
        "pioneers-renderer" => "pioneers_renderer",
        "pioneers-utility" => "pioneers_utility",
        "pioneers-beta" => "pioneers_beta",
        "account-switcher" => "ias",
        "c2me-fabric" | "c2me-neoforge" => "c2me",
        other => other,
    }
}

/// "0.8.13" of "sodium-fabric-0.8.13+mc1.21.1.jar" or "0.8.13+mc1.21.1".
fn release(name: &str) -> &str {
    let from = name.split('-').find(|part| part.starts_with(|c: char| c.is_ascii_digit())).unwrap_or(name);
    from.split('+').next().unwrap_or(from)
}

/// Mods that are the same one under another name: Roxy runs Voxy where Voxy itself has no build.
fn same_mod(id: &str) -> &[&str] {
    match id {
        "voxy" => &["roxy"],
        _ => &[],
    }
}

/// Mods that reach into Sodium and so need the very Sodium the client pins.
fn needs_our_sodium(id: &str) -> bool {
    matches!(id, "pioneers_renderer" | "meshelium" | "voxy")
}

/// Why a component stays out of an instance that has `own`, if it does.
fn clash(c: &Component, all: &[Component], own: &HashMap<String, String>) -> Option<String> {
    let id = mod_id(c.id);
    if let Some(theirs) = std::iter::once(id).chain(same_mod(id).iter().copied()).find(|i| own.contains_key(*i)) {
        return Some(format!("the instance has its own {theirs}"));
    }
    let replacements: &[&str] = match id {
        "sodium" => &["embeddium", "rubidium", "optifine", "optifabric"],
        "lithium" => &["canary", "radium"],
        "pioneers_renderer" => &["embeddium", "rubidium", "optifine", "optifabric", "iris", "oculus", "nvidium"],
        "meshelium" => &["embeddium", "rubidium", "optifine", "optifabric", "iris", "oculus", "nvidium"],
        "voxy" => &["distanthorizons"],
        _ => &[],
    };
    if let Some(other) = replacements.iter().find(|r| own.contains_key(**r)) {
        return Some(format!("it does not go with {other}"));
    }
    // These reach into Sodium, so they need the Sodium they were made for.
    let ours = all.iter().find(|c| c.id == "sodium").map(|c| release(c.file));
    match (needs_our_sodium(id), own.get("sodium"), ours) {
        (true, Some(theirs), Some(ours)) if release(theirs) != ours => {
            Some(format!("it needs Sodium {ours} and the instance has {theirs}"))
        }
        _ => None,
    }
}

/// Meshelium only draws on Vulkan, which Minecraft 26.3 uses only when asked to.
/// Asks for it unless the options already say what the player wants. The game
/// drops the settings of an options file that does not say which version wrote
/// it, so a file is only made or added to when the version is known.
fn prefer_vulkan(game: &Path, data_version: Option<u32>) -> Result<()> {
    const KEY: &str = "preferredGraphicsBackend";
    let file = game.join("options.txt");
    let mut text = fs::read_to_string(&file).unwrap_or_default();
    if text.lines().any(|l| l.starts_with(KEY)) {
        return Ok(());
    }
    if text.is_empty() {
        let Some(v) = data_version else { return Ok(()) };
        text = format!("version:{v}\n");
    } else if !text.lines().any(|l| l.starts_with("version:")) {
        return Ok(());
    }
    if !text.ends_with('\n') {
        text.push('\n');
    }
    text.push_str(&format!("{KEY}:\"vulkan\"\n"));
    fs::write(file, text)?;
    Ok(())
}

/// The account switcher saves its sign-ins in the game folder, and another
/// launcher's export or share of that folder would take them along.
fn unwelcome(c: &Component, place: &Place) -> Option<String> {
    (place.shared && c.id == "account-switcher").then(|| "it would save sign-ins in the other launcher's folder".into())
}

/// Where the client goes and whose mods it has to get along with.
pub struct Place<'a> {
    /// The folder whose `mods` the client is written to.
    pub into: &'a Path,
    /// The game folder; its own mods are not doubled.
    pub game: &'a Path,
    pub state_file: &'a str,
    /// The game folder is another launcher's.
    pub shared: bool,
    /// The data version of the game's jar, which an options file has to name.
    pub data_version: Option<u32>,
}

/// The data version a Minecraft jar says it is, e.g. 5023.
pub fn data_version(jar: &Path) -> Option<u32> {
    let mut zip = zip::ZipArchive::new(fs::File::open(jar).ok()?).ok()?;
    let mut text = String::new();
    zip.by_name("version.json").ok()?.take(1 << 16).read_to_string(&mut text).ok()?;
    serde_json::from_str::<Value>(&text).ok()?["world_version"].as_u64()?.try_into().ok()
}

/// The loader a list names a build by. The beta 1.7.3 build is listed under Babric's own name: launchers
/// from before it would take a "fabric" one and start it on the Java 8 the game asks for.
fn listed_loader<'a>(mc: &str, loader: &'a str) -> &'a str {
    if mc == "b1.7.3" && loader == "fabric" {
        "babric"
    } else {
        loader
    }
}

/// The Java an instance runs on: what its version asks for, or what the client's mods need.
pub fn java_needed(i: &Instance, version: u32) -> u32 {
    if i.use_client() && i.mc_version == "b1.7.3" && i.loader == "fabric" {
        version.max(21)
    } else {
        version
    }
}

pub fn install(
    http: &dl::Client,
    cache: &Path,
    cancel: &Cancel,
    place: &Place,
    mc: &str,
    loader: &str,
    rep: &dyn Reporter,
) -> Result<()> {
    install_from(targets(http, cache, rep), http, cancel, place, mc, loader, rep)
}

fn install_from(
    targets: &[Target],
    http: &dl::Client,
    cancel: &Cancel,
    place: &Place,
    mc: &str,
    loader: &str,
    rep: &dyn Reporter,
) -> Result<()> {
    let listed = listed_loader(mc, loader);
    let Some(t) = targets.iter().find(|t| t.mc == mc && t.loader == listed && !t.components.is_empty()) else {
        remove(place.into, place.state_file)?;
        if targets.iter().any(|t| t.mc == mc) {
            let name = crate::loader::display(loader);
            rep.log(format!("Pioneers client: no build for Minecraft {mc} with {name} yet"));
        } else {
            rep.log(format!("Pioneers client: not available for Minecraft {mc}"));
        }
        return Ok(());
    };
    let mods = place.into.join("mods");
    fs::create_dir_all(&mods)?;
    let old = read_json::<State>(&mods.join(place.state_file)).unwrap_or_default();
    // In a folder of its own the client's files are not among the instance's.
    let ours = if place.into == place.game { &old.files[..] } else { &[] };
    let own = own_mods(place.game, ours);
    let wanted: Vec<&Component> = t
        .components
        .iter()
        .filter(|c| match clash(c, t.components, &own).or_else(|| unwelcome(c, place)) {
            None => true,
            Some(why) => {
                rep.log(format!("Pioneers client: left out {}: {why}", c.id));
                false
            }
        })
        .collect();
    let items: Vec<Item> =
        wanted.iter().map(|c| Item { url: c.url.into(), path: mods.join(c.file), sha1: c.sha1.into(), size: c.size }).collect();
    http.fetch(cancel, &items, &|p| rep.frac(p.files as f64 / p.total_files.max(1) as f64)).context("pioneers client")?;

    // Drop jars an earlier client version installed that are no longer wanted.
    let mut want: Vec<String> = wanted.iter().map(|c| c.file.to_string()).collect();
    for f in old.files.iter().filter(|f| plain_name(f) && !want.contains(f)) {
        let _ = fs::remove_file(mods.join(f));
    }
    want.sort();
    write_json(&mods.join(place.state_file), &State { files: want })?;
    if wanted.iter().any(|c| c.id == "meshelium") {
        if place.shared {
            rep.log("Pioneers client: Meshelium needs Prefer Vulkan under Video Settings, Graphics Backend".into());
        } else {
            prefer_vulkan(place.game, place.data_version)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::{serve, temp};

    #[test]
    fn the_built_in_list_is_a_valid_published_list() {
        let parsed = parse_manifest(manifest_json().as_bytes()).unwrap();
        assert_eq!(parsed.len(), TARGETS.len());
        for (a, b) in parsed.iter().zip(TARGETS) {
            assert_eq!((a.mc, a.loader, a.components.len()), (b.mc, b.loader, b.components.len()));
        }
    }

    #[test]
    fn a_published_list_is_checked_before_it_is_believed() {
        let good = r#"{"version":1,"targets":[{"mc":"1.21.1","loader":"fabric","components":[{"id":"x","file":"x.jar",
            "url":"https://github.com/a/b/releases/download/t/x.jar","sha1":"0123456789abcdef0123456789abcdef01234567","size":5}]}]}"#;
        assert_eq!(parse_manifest(good.as_bytes()).unwrap()[0].components[0].file, "x.jar");
        let bad = [
            good.replace("\"version\":1", "\"version\":2"),
            good.replace("https://github.com", "http://github.com"),
            good.replace("https://github.com", "https://evil.example"),
            good.replace("https://github.com", "https://github.com.evil.example"),
            good.replace("https://github.com/a", "https://github.com@evil.example/a"),
            good.replace("x.jar\",", "../x.jar\","),
            good.replace("0123456789abcdef0123456789abcdef01234567", "ABC"),
            good.replace("\"size\":5", "\"size\":0"),
            good.replace("\"id\":\"x\"", "\"id\":\"X y\""),
            "not json".to_string(),
        ];
        for b in bad {
            assert!(parse_manifest(b.as_bytes()).is_err(), "accepted {b}");
        }
    }

    #[test]
    fn built_in_targets_fill_in_what_a_published_list_leaves_out() {
        let live = vec![Target { mc: "1.21.1", loader: "fabric", components: &[] }];
        let all = merged(live);
        assert!(all[0].components.is_empty());
        assert!(all.iter().any(|t| t.mc == "1.21.11" && t.loader == "fabric"));
        assert_eq!(all.iter().filter(|t| t.mc == "1.21.1" && t.loader == "fabric").count(), 1);
    }

    struct Quiet;
    impl Reporter for Quiet {
        fn stage(&self, _: &str) {}
        fn frac(&self, _: f64) {}
        fn log(&self, _: String) {}
    }

    fn leak(s: String) -> &'static str {
        Box::leak(s.into_boxed_str())
    }

    #[test]
    fn installs_updates_and_removes_only_its_own_mods() {
        let srv = serve(|p| (200, p.as_bytes().to_vec()));
        let comp = |name: &str| Component { id: "x", file: leak(name.into()), url: leak(format!("{}/{name}", srv.url)), sha1: "", size: 0 };
        let v1: &'static [Component] = Box::leak(vec![comp("a.jar"), comp("b.jar")].into_boxed_slice());
        let v2: &'static [Component] = Box::leak(vec![comp("a.jar")].into_boxed_slice());
        let (http, c, game) = (dl::Client::new(), Cancel::default(), temp("client"));
        fs::create_dir_all(game.join("mods")).unwrap();
        fs::write(game.join("mods/mine.jar"), "keep").unwrap();
        let place = Place { into: &game, game: &game, state_file: STATE_FILE, shared: false, data_version: None };
        install_from(&[Target { mc: "9", loader: "fabric", components: v1 }], &http, &c, &place, "9", "fabric", &Quiet).unwrap();
        assert!(game.join("mods/b.jar").is_file());
        install_from(&[Target { mc: "9", loader: "fabric", components: v2 }], &http, &c, &place, "9", "fabric", &Quiet).unwrap();
        assert!(!game.join("mods/b.jar").exists() && game.join("mods/a.jar").is_file());
        remove(&game, STATE_FILE).unwrap();
        assert!(!game.join("mods/a.jar").exists() && game.join("mods/mine.jar").is_file());
    }

    fn jar(path: &Path, entry: &str, content: &str) {
        let mut zip = zip::ZipWriter::new(fs::File::create(path).unwrap());
        zip.start_file(entry, zip::write::SimpleFileOptions::default()).unwrap();
        std::io::Write::write_all(&mut zip, content.as_bytes()).unwrap();
        zip.finish().unwrap();
    }

    #[test]
    fn leaves_out_what_the_instance_already_has() {
        let srv = serve(|p| (200, p.as_bytes().to_vec()));
        let comp = |id: &'static str, name: &str| Component { id, file: leak(name.into()), url: leak(format!("{}/{name}", srv.url)), sha1: "", size: 0 };
        let parts: &'static [Component] = Box::leak(
            vec![
                comp("sodium", "sodium-fabric-0.8.13+mc9.jar"),
                comp("pioneers-renderer", "renderer.jar"),
                comp("ferrite-core", "ferrite.jar"),
                comp("pioneers-utility", "utility.jar"),
                comp("account-switcher", "switcher.jar"),
            ]
            .into_boxed_slice(),
        );
        let targets = [Target { mc: "9", loader: "fabric", components: parts }];
        let (http, c, game, apart) = (dl::Client::new(), Cancel::default(), temp("clash"), temp("clash-client"));
        fs::create_dir_all(game.join("mods")).unwrap();
        jar(&game.join("mods/theirs-sodium.jar"), "fabric.mod.json", "{\"id\":\"sodium\",\"version\":\"0.6.0+mc9\",\n\"description\":\"two\nlines\"}");
        jar(&game.join("mods/theirs-ferrite.jar"), "META-INF/neoforge.mods.toml", "[[mods]]\nmodId = \"ferritecore\"\nversion=\"7\"\n");
        let place = Place { into: &apart, game: &game, state_file: STATE_FILE, shared: true, data_version: None };
        install_from(&targets, &http, &c, &place, "9", "fabric", &Quiet).unwrap();
        // their Sodium is another one: ours and the renderer made for it stay out
        let got: Vec<_> = installed(&apart, STATE_FILE).iter().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect();
        assert_eq!(got, ["utility.jar"]);
        assert_eq!(fs::read_dir(game.join("mods")).unwrap().count(), 2, "the instance's folder is not touched");

        // the very Sodium the renderer was made for is fine to build on
        jar(&game.join("mods/theirs-sodium.jar"), "fabric.mod.json", "{\"id\":\"sodium\",\"version\":\"0.8.13+mc9\"}");
        install_from(&targets, &http, &c, &place, "9", "fabric", &Quiet).unwrap();
        assert!(apart.join("mods/renderer.jar").is_file() && !apart.join("mods/sodium-fabric-0.8.13+mc9.jar").exists());
    }

    #[test]
    fn voxy_by_any_name_and_meshelium_stay_clear_of_the_instances_own() {
        let srv = serve(|p| (200, p.as_bytes().to_vec()));
        let comp = |id: &'static str, name: &str| Component { id, file: leak(name.into()), url: leak(format!("{}/{name}", srv.url)), sha1: "", size: 0 };
        let parts: &'static [Component] = Box::leak(
            vec![comp("sodium", "sodium-fabric-0.8.12+mc9.jar"), comp("voxy", "voxy.jar"), comp("meshelium", "meshelium.jar"), comp("lithium", "lithium.jar")]
                .into_boxed_slice(),
        );
        let targets = [Target { mc: "9", loader: "fabric", components: parts }];
        let (http, c, game, apart) = (dl::Client::new(), Cancel::default(), temp("voxy"), temp("voxy-client"));
        fs::create_dir_all(game.join("mods")).unwrap();
        let place = Place { into: &apart, game: &game, state_file: STATE_FILE, shared: true, data_version: None };
        let names = || -> Vec<String> {
            let mut v: Vec<_> = installed(&apart, STATE_FILE).iter().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect();
            v.sort();
            v
        };

        install_from(&targets, &http, &c, &place, "9", "fabric", &Quiet).unwrap();
        assert_eq!(names(), ["lithium.jar", "meshelium.jar", "sodium-fabric-0.8.12+mc9.jar", "voxy.jar"]);

        // Roxy is Voxy on a game Voxy has no build for: a second Voxy would only fight it
        jar(&game.join("mods/roxy.jar"), "META-INF/neoforge.mods.toml", "[[mods]]\nmodId = \"roxy\"\nversion=\"0.4.2\"\n");
        install_from(&targets, &http, &c, &place, "9", "fabric", &Quiet).unwrap();
        assert_eq!(names(), ["lithium.jar", "meshelium.jar", "sodium-fabric-0.8.12+mc9.jar"]);
        fs::remove_file(game.join("mods/roxy.jar")).unwrap();

        // another LOD mod, and another renderer, keep ours out
        jar(&game.join("mods/dh.jar"), "fabric.mod.json", "{\"id\":\"distanthorizons\",\"version\":\"2\"}");
        jar(&game.join("mods/nv.jar"), "fabric.mod.json", "{\"id\":\"nvidium\",\"version\":\"1\"}");
        install_from(&targets, &http, &c, &place, "9", "fabric", &Quiet).unwrap();
        assert_eq!(names(), ["lithium.jar", "sodium-fabric-0.8.12+mc9.jar"]);
        fs::remove_file(game.join("mods/dh.jar")).unwrap();
        fs::remove_file(game.join("mods/nv.jar")).unwrap();

        // a Sodium of another release: both need the one the client pins
        jar(&game.join("mods/sodium.jar"), "fabric.mod.json", "{\"id\":\"sodium\",\"version\":\"0.8.14+mc9\"}");
        install_from(&targets, &http, &c, &place, "9", "fabric", &Quiet).unwrap();
        assert_eq!(names(), ["lithium.jar"]);
    }

    #[test]
    fn asks_for_vulkan_only_when_the_player_has_not_chosen() {
        let dir = temp("vulkan");
        let read = || fs::read_to_string(dir.join("options.txt")).unwrap();
        // no file and no way to tell which version it should say: leave it to the game
        prefer_vulkan(&dir, None).unwrap();
        assert!(!dir.join("options.txt").exists());
        prefer_vulkan(&dir, Some(5023)).unwrap();
        assert_eq!(read(), "version:5023\npreferredGraphicsBackend:\"vulkan\"\n");
        // what the player chose stays
        fs::write(dir.join("options.txt"), "version:5023\nfov:0.5\npreferredGraphicsBackend:\"opengl\"\n").unwrap();
        prefer_vulkan(&dir, Some(5023)).unwrap();
        assert_eq!(read(), "version:5023\nfov:0.5\npreferredGraphicsBackend:\"opengl\"\n");
        // a file of the game's own gets the line added
        fs::write(dir.join("options.txt"), "version:5023\nfov:0.5").unwrap();
        prefer_vulkan(&dir, Some(5023)).unwrap();
        assert_eq!(read(), "version:5023\nfov:0.5\npreferredGraphicsBackend:\"vulkan\"\n");
        // one that names no version would lose the line
        fs::write(dir.join("options.txt"), "fov:0.5\n").unwrap();
        prefer_vulkan(&dir, Some(5023)).unwrap();
        assert_eq!(read(), "fov:0.5\n");
    }

    #[test]
    fn reads_the_data_version_of_a_game_jar() {
        let dir = temp("dataversion");
        jar(&dir.join("game.jar"), "version.json", "{\"id\":\"26.3\",\"world_version\":5023}");
        assert_eq!(data_version(&dir.join("game.jar")), Some(5023));
        assert_eq!(data_version(&dir.join("missing.jar")), None);
    }

    #[test]
    fn component_names_map_to_mod_ids() {
        assert_eq!(release("sodium-fabric-0.8.13+mc1.21.1.jar"), "0.8.13");
        assert_eq!(release("0.8.13+mc1.21.1"), "0.8.13");
        assert_eq!(mod_id("account-switcher"), "ias");
        assert_eq!(mod_id("c2me-neoforge"), "c2me");
    }

    #[test]
    fn the_beta_build_is_listed_under_babric_and_needs_a_newer_java() {
        assert_eq!(listed_loader("b1.7.3", "fabric"), "babric");
        assert_eq!(listed_loader("1.21.1", "fabric"), "fabric");
        let mut i = Instance { mc_version: "b1.7.3".into(), loader: "fabric".into(), client: Some(true), ..Default::default() };
        assert_eq!(java_needed(&i, 8), 21);
        i.client = Some(false);
        assert_eq!(java_needed(&i, 8), 8);
    }

    #[test]
    fn pins_are_well_formed() {
        for t in TARGETS {
            for c in t.components {
                assert!(plain_name(c.file) && c.url.starts_with("https://") && c.sha1.len() == 40 && c.size > 0, "{}", c.file);
            }
        }
    }

    /// Set PMC_LIVE=1 to download every pinned file and check it.
    #[test]
    fn live_pins() {
        if std::env::var_os("PMC_LIVE").is_none() {
            return;
        }
        let (http, c, d) = (dl::Client::new(), Cancel::default(), temp("live"));
        for t in TARGETS {
            for comp in t.components {
                let item = Item { url: comp.url.into(), path: d.join(comp.file), sha1: comp.sha1.into(), size: comp.size };
                http.file(&c, &item).unwrap_or_else(|e| panic!("{}: {e:#}", comp.file));
            }
        }
    }
}
