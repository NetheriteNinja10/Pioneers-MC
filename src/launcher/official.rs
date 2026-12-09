//! Hands an instance to Mojang's Minecraft Launcher, which does the signing in.
//! Pioneers puts the loader's files in its folder and adds a profile pointing at
//! the instance; it never opens the account files.

use super::Launcher;
use crate::core::{command, read_json, safe_rel, write_json};
use crate::instance::Instance;
use crate::mc;
use crate::task::Reporter;
use anyhow::{bail, Context, Result};
use chrono::{SecondsFormat, Utc};
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

/// Points the hand-off at another folder, and leaves the real launcher closed.
const FOLDER_VAR: &str = "PIONEERS_MINECRAFT_DIR";
/// The Microsoft Store build of the launcher keeps its own profile list.
const PROFILE_FILES: [&str; 2] = ["launcher_profiles.json", "launcher_profiles_microsoft_store.json"];

fn folder() -> PathBuf {
    let var = |n: &str| std::env::var_os(n).filter(|v| !v.is_empty()).map(PathBuf::from);
    if let Some(d) = var(FOLDER_VAR) {
        return d;
    }
    let home = var("HOME").or_else(|| var("USERPROFILE")).unwrap_or_default();
    if cfg!(windows) {
        var("APPDATA").unwrap_or_else(|| home.join("AppData/Roaming")).join(".minecraft")
    } else if cfg!(target_os = "macos") {
        home.join("Library/Application Support/minecraft")
    } else {
        home.join(".minecraft")
    }
}

fn profile_files(dir: &Path) -> Vec<PathBuf> {
    PROFILE_FILES.iter().map(|n| dir.join(n)).filter(|p| p.is_file()).collect()
}

fn key(id: &str) -> String {
    format!("pioneers-{id}")
}

/// Why an instance can only be started by Pioneers itself.
pub(super) fn unsupported(game: &Path, i: &Instance) -> Option<&'static str> {
    if fs::read_dir(game.join("jarmods")).is_ok_and(|mut d| d.next().is_some()) {
        Some("it uses jarmods")
    } else if !i.loader.is_empty() && i.mc_version.starts_with(['a', 'b']) {
        Some("mod loaders for beta versions need Pioneers")
    } else {
        None
    }
}

/// Copies a file that is not there yet. Nothing of the other launcher's is replaced.
fn add_file(from: &Path, to: &Path) -> Result<()> {
    if to.exists() || !from.is_file() {
        return Ok(());
    }
    fs::create_dir_all(to.parent().context("bad path")?)?;
    let tmp = to.with_extension("pioneers-tmp");
    fs::copy(from, &tmp).and_then(|_| fs::rename(&tmp, to)).with_context(|| format!("copying to {}", to.display()))
}

fn add_tree(from: &Path, to: &Path) -> Result<()> {
    for e in fs::read_dir(from).into_iter().flatten().flatten() {
        let target = to.join(e.file_name());
        match e.file_type() {
            Ok(t) if t.is_dir() => add_tree(&e.path(), &target)?,
            Ok(t) if t.is_file() => add_file(&e.path(), &target)?,
            _ => {}
        }
    }
    Ok(())
}

/// The profile, keeping when it was first made.
fn profile(l: &Launcher, i: &Instance, old: Option<&Value>) -> Value {
    let now = Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
    let mut args = format!("-Xmx{}M", i.memory_mb);
    if !i.jvm_args.trim().is_empty() {
        args = format!("{args} {}", i.jvm_args.trim());
    }
    if i.mc_version.starts_with(['a', 'b']) {
        args.push_str(" -Djava.util.Arrays.useLegacyMergeSort=true");
    }
    let mut p = json!({
        "name": format!("{} (Pioneers)", i.name),
        "type": "custom",
        "icon": "Crafting_Table",
        "created": old.and_then(|o| o["created"].as_str()).unwrap_or(&now),
        "lastUsed": now,
        "lastVersionId": if i.version_id.is_empty() { &i.mc_version } else { &i.version_id },
        "gameDir": l.store.game_dir(&i.id).to_string_lossy(),
        "javaArgs": args,
    });
    // The other launcher brings the right Java itself; only pass on a chosen one.
    let java = if i.java_path.is_empty() { l.config().java_path } else { i.java_path.clone() };
    if !java.is_empty() {
        p["javaDir"] = json!(java);
    }
    if i.width > 0 && i.height > 0 {
        p["resolution"] = json!({ "width": i.width, "height": i.height });
    }
    p
}

/// Installs a prepared instance into the launcher folder `dir`.
fn install(l: &Launcher, i: &Instance, dir: &Path) -> Result<()> {
    let lists = profile_files(dir);
    if lists.is_empty() {
        bail!("the Minecraft Launcher has not been set up. Install it, open it once and sign in, then press Play again");
    }

    // The loader's own version files; the launcher downloads Minecraft itself.
    let mut id = if i.version_id.is_empty() { i.mc_version.clone() } else { i.version_id.clone() };
    for _ in 0..8 {
        if id == i.mc_version {
            break;
        }
        let rel = safe_rel(&id)?.join(format!("{id}.json"));
        let from = l.dirs.versions.join(&rel);
        let v: Value = read_json(&from).with_context(|| format!("version {id}"))?;
        add_file(&from, &dir.join("versions").join(rel))?;
        id = v["inheritsFrom"].as_str().unwrap_or(&i.mc_version).to_string();
    }

    if !i.loader.is_empty() {
        let version_id = if i.version_id.is_empty() { &i.mc_version } else { &i.version_id };
        let v = mc::version::load_resolved(&l.dirs.versions, version_id)?;
        let libs = v.resolve_libraries(&l.env, &l.dirs.libraries, &l.ep.libraries_base);
        let target = dir.join("libraries");
        for path in libs.classpath.iter().chain(libs.items.iter().map(|item| &item.path)) {
            if let Ok(rel) = path.strip_prefix(&l.dirs.libraries) {
                add_file(path, &target.join(rel))?;
            }
        }
        // Forge and NeoForge also need what their installers built, which no list names.
        if i.loader != "fabric" {
            for sub in ["net/minecraft", "net/minecraftforge", "net/neoforged"] {
                add_tree(&l.dirs.libraries.join(sub), &target.join(sub))?;
            }
        }
    }

    // Client mods kept beside a linked instance are named in a version of its
    // own: the profile's arguments are split at spaces, a version's are not.
    let mut version_id = None;
    if let Some(arg) = l.add_mods_arg(i) {
        let base = if i.version_id.is_empty() { &i.mc_version } else { &i.version_id };
        let mut v: Value = read_json(&l.dirs.versions.join(safe_rel(base)?).join(format!("{base}.json")))?;
        let id = key(&i.id);
        v["id"] = json!(id);
        if !v["arguments"]["jvm"].is_array() {
            v["arguments"]["jvm"] = json!([]);
        }
        v["arguments"]["jvm"].as_array_mut().context("bad version file")?.push(json!(arg));
        write_json(&dir.join("versions").join(&id).join(format!("{id}.json")), &v)?;
        version_id = Some(id);
    }

    for file in lists {
        let mut all: Value = read_json(&file).with_context(|| format!("reading {}", file.display()))?;
        if !all.is_object() {
            bail!("{} is not in the expected format", file.display());
        }
        if !all["profiles"].is_object() {
            all["profiles"] = json!({});
        }
        let k = key(&i.id);
        let mut made = profile(l, i, all["profiles"].get(&k));
        if let Some(id) = &version_id {
            made["lastVersionId"] = json!(id);
        }
        all["profiles"][k] = made;
        write_json(&file, &all)?;
    }
    Ok(())
}

/// Starts Mojang's launcher; false when it was not found.
fn open() -> bool {
    if std::env::var_os(FOLDER_VAR).is_some() {
        return false;
    }
    if cfg!(windows) {
        let var = |n: &str| PathBuf::from(std::env::var_os(n).unwrap_or_default());
        const STORE: &str = "Microsoft.4297127D64EC6_8wekyb3d8bbwe";
        let classic = var("ProgramFiles(x86)").join("Minecraft Launcher/MinecraftLauncher.exe");
        if var("LOCALAPPDATA").join("Packages").join(STORE).is_dir() {
            command(Path::new("explorer.exe")).arg(format!("shell:AppsFolder\\{STORE}!Minecraft")).spawn().is_ok()
        } else {
            classic.is_file() && command(&classic).spawn().is_ok()
        }
    } else if cfg!(target_os = "macos") {
        command(Path::new("open")).args(["-a", "Minecraft"]).status().is_ok_and(|s| s.success())
    } else {
        command(Path::new("minecraft-launcher")).spawn().is_ok()
    }
}

pub(super) fn hand_over(l: &Launcher, i: &Instance, rep: &dyn Reporter) -> Result<()> {
    rep.stage("Handing over to the Minecraft Launcher");
    install(l, i, &folder())?;
    rep.log(format!("Added the profile \"{} (Pioneers)\" to the Minecraft Launcher.", i.name));
    if open() {
        rep.log("Choose that profile there and press Play. If it was already open, close it and open it again.".into());
    } else {
        rep.log("Open the Minecraft Launcher, choose that profile and press Play.".into());
    }
    Ok(())
}

/// Takes a deleted instance's profile out again.
fn forget_in(dir: &Path, id: &str) -> Result<()> {
    let _ = fs::remove_dir_all(dir.join("versions").join(key(id)));
    for file in profile_files(dir) {
        let mut all: Value = read_json(&file)?;
        if all["profiles"].as_object_mut().and_then(|p| p.remove(&key(id))).is_some() {
            write_json(&file, &all)?;
        }
    }
    Ok(())
}

pub(super) fn forget(id: &str) {
    // The instance is gone either way; a leftover profile is only untidy.
    let _ = forget_in(&folder(), id);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::temp;

    #[test]
    fn adds_a_profile_and_loader_files_without_replacing_anything() {
        let root = temp("official");
        let l = Launcher::new(crate::core::Dirs::new(root.join("home")), Default::default()).unwrap();
        let mc_dir = root.join("minecraft");
        let write = |p: PathBuf, body: &str| {
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, body).unwrap();
        };
        let i: Instance = serde_json::from_value(json!({
            "id": "pack", "name": "Pack", "mcVersion": "1.21.1", "loader": "neoforge",
            "versionId": "neoforge-21.1.1", "memoryMB": 3000, "jvmArgs": "-Dx=1"
        }))
        .unwrap();

        // Without the other launcher's profile list nothing is written.
        assert!(install(&l, &i, &mc_dir).is_err());
        assert!(!mc_dir.exists());

        write(l.dirs.versions.join("1.21.1/1.21.1.json"), r#"{"id":"1.21.1","libraries":[]}"#);
        write(
            l.dirs.versions.join("neoforge-21.1.1/neoforge-21.1.1.json"),
            r#"{"id":"neoforge-21.1.1","inheritsFrom":"1.21.1","libraries":[{"name":"a:b:1"}]}"#,
        );
        write(l.dirs.libraries.join("a/b/1/b-1.jar"), "new");
        write(l.dirs.libraries.join("net/neoforged/neoforge/21.1.1/neoforge-21.1.1-client.jar"), "built");
        write(mc_dir.join("libraries/a/b/1/b-1.jar"), "theirs");
        write(mc_dir.join("launcher_profiles.json"), r#"{"profiles":{"mine":{"name":"Mine"}},"version":3}"#);

        install(&l, &i, &mc_dir).unwrap();
        assert!(mc_dir.join("versions/neoforge-21.1.1/neoforge-21.1.1.json").is_file());
        assert!(!mc_dir.join("versions/1.21.1").exists());
        assert_eq!(fs::read_to_string(mc_dir.join("libraries/a/b/1/b-1.jar")).unwrap(), "theirs");
        assert!(mc_dir.join("libraries/net/neoforged/neoforge/21.1.1/neoforge-21.1.1-client.jar").is_file());

        let read = || read_json::<Value>(&mc_dir.join("launcher_profiles.json")).unwrap();
        let made = read()["profiles"]["pioneers-pack"].clone();
        assert_eq!(made["lastVersionId"], "neoforge-21.1.1");
        assert_eq!(made["javaArgs"], "-Xmx3000M -Dx=1");
        assert!(made["gameDir"].as_str().unwrap().contains("pack"));
        assert_eq!(read()["profiles"]["mine"]["name"], "Mine");
        assert_eq!(read()["version"], 3);

        forget_in(&mc_dir, "pack").unwrap();
        assert!(read()["profiles"].get("pioneers-pack").is_none());
        assert_eq!(read()["profiles"]["mine"]["name"], "Mine");
    }
}
