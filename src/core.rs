//! Launcher-wide paths, configuration, endpoints and small file helpers.

use anyhow::{bail, Result};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::fs;
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// Release builds set PMC_VERSION from the tag.
pub fn version() -> &'static str {
    match option_env!("PMC_VERSION") {
        Some(v) if !v.is_empty() => v.trim_start_matches('v'),
        _ => env!("CARGO_PKG_VERSION"),
    }
}

/// Shared cancel flag for background work.
#[derive(Clone, Default)]
pub struct Cancel(Arc<AtomicBool>);

impl Cancel {
    pub fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst);
    }
    pub fn cancelled(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
    pub fn check(&self) -> Result<()> {
        if self.cancelled() {
            bail!("cancelled");
        }
        Ok(())
    }
}

/// On-disk layout. `data` mirrors a .minecraft directory and is shared by every
/// instance, so a library or asset is only downloaded once.
#[derive(Clone)]
pub struct Dirs {
    pub root: PathBuf,
    pub data: PathBuf,
    pub versions: PathBuf,
    pub libraries: PathBuf,
    pub assets: PathBuf,
    pub instances: PathBuf,
    pub java: PathBuf,
    pub cache: PathBuf,
}

impl Dirs {
    pub fn new(root: impl Into<PathBuf>) -> Dirs {
        let root: PathBuf = root.into();
        let root = std::path::absolute(&root).unwrap_or(root);
        let data = root.join("data");
        Dirs {
            versions: data.join("versions"),
            libraries: data.join("libraries"),
            assets: data.join("assets"),
            instances: root.join("instances"),
            java: root.join("java"),
            cache: root.join("cache"),
            data,
            root,
        }
    }

    pub fn ensure(&self) -> Result<()> {
        for p in [&self.root, &self.versions, &self.libraries, &self.assets, &self.instances, &self.java, &self.cache] {
            fs::create_dir_all(p)?;
        }
        Ok(())
    }
}

pub fn home_dir() -> PathBuf {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from).unwrap_or_default()
}

pub fn env_dir(name: &str) -> Option<PathBuf> {
    std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from)
}

/// $PIONEERS_HOME or the OS default data directory.
pub fn default_root() -> PathBuf {
    if let Some(v) = env_dir("PIONEERS_HOME") {
        return v;
    }
    let home = home_dir();
    if cfg!(windows) {
        env_dir("APPDATA").unwrap_or_else(|| home.join("AppData").join("Roaming")).join("PioneersMC")
    } else if cfg!(target_os = "macos") {
        home.join("Library/Application Support/PioneersMC")
    } else {
        env_dir("XDG_DATA_HOME").unwrap_or_else(|| home.join(".local/share")).join("pioneers-mc")
    }
}

/// Global launcher configuration (config.json).
#[derive(Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Config {
    pub username: String,
    #[serde(rename = "defaultMemoryMB")]
    pub default_memory_mb: u32,
    pub java_path: String,
    pub show_all_versions: bool,
    /// Play opens Mojang's launcher, which signs in with a Microsoft account.
    pub official_launcher: bool,
    #[serde(rename = "curseforgeKey", skip_serializing_if = "String::is_empty")]
    pub curseforge_key: String,
    /// Launcher window size: "40%" of the display, or pixels. Empty = 40%.
    pub window_width: String,
    pub window_height: String,
    /// Background image or GIF (a copy kept in the data directory).
    pub background: String,
    /// How much the background is darkened, 0-90 percent.
    pub background_dim: u8,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            username: "Player".into(),
            default_memory_mb: 2048,
            java_path: String::new(),
            show_all_versions: false,
            official_launcher: false,
            curseforge_key: String::new(),
            window_width: String::new(),
            window_height: String::new(),
            background: String::new(),
            background_dim: 45,
        }
    }
}

impl Config {
    pub fn load(d: &Dirs) -> Config {
        let mut c: Config = read_json(&d.root.join("config.json")).unwrap_or_default();
        if c.username.is_empty() {
            c.username = "Player".into();
        }
        if c.default_memory_mb < 512 {
            c.default_memory_mb = 2048;
        }
        c.background_dim = c.background_dim.min(90);
        c
    }

    pub fn save(&self, d: &Dirs) -> Result<()> {
        write_json(&d.root.join("config.json"), self)
    }
}

/// Every remote service, as a struct so tests can point them at a local server.
#[derive(Clone)]
pub struct Endpoints {
    pub version_manifest: String,
    pub assets_base: String,
    pub libraries_base: String,
    pub adoptium: String,
    pub fabric_meta: String,
    pub legacy_fabric_meta: String,
    pub babric_meta: String,
    pub forge_maven: String,
    pub forge_promos: String,
    pub neoforge_maven: String,
    pub modrinth_api: String,
    pub curseforge_api: String,
    pub github_api: String,
}

impl Default for Endpoints {
    fn default() -> Self {
        Endpoints {
            version_manifest: "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json".into(),
            assets_base: "https://resources.download.minecraft.net/".into(),
            libraries_base: "https://libraries.minecraft.net/".into(),
            adoptium: "https://api.adoptium.net".into(),
            fabric_meta: "https://meta.fabricmc.net".into(),
            legacy_fabric_meta: "https://meta.legacyfabric.net".into(),
            babric_meta: "https://meta.babric.glass-launcher.net".into(),
            forge_maven: "https://maven.minecraftforge.net".into(),
            forge_promos: "https://files.minecraftforge.net/net/minecraftforge/forge/promotions_slim.json".into(),
            neoforge_maven: "https://maven.neoforged.net".into(),
            modrinth_api: "https://api.modrinth.com".into(),
            curseforge_api: "https://api.curseforge.com".into(),
            github_api: "https://api.github.com".into(),
        }
    }
}

pub fn read_json<T: DeserializeOwned>(path: &Path) -> Result<T> {
    Ok(serde_json::from_slice(&fs::read(path)?)?)
}

/// Writes atomically (temp file + rename).
pub fn write_json<T: Serialize>(path: &Path, v: &T) -> Result<()> {
    let b = serde_json::to_vec_pretty(v)?;
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    fs::write(&tmp, b)?;
    fs::rename(&tmp, path)?;
    Ok(())
}

/// Turns an untrusted relative path into a safe one, or fails. Rejects absolute
/// paths, drive letters and anything that climbs out of the destination.
pub fn safe_rel(p: &str) -> Result<PathBuf> {
    let norm = p.replace('\\', "/");
    if norm.is_empty() || norm.starts_with('/') || norm.contains(':') || norm.contains('\0') {
        bail!("unsafe path {p:?}");
    }
    let mut parts: Vec<&str> = Vec::new();
    for seg in norm.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                if parts.pop().is_none() {
                    bail!("unsafe path {p:?}");
                }
            }
            s => parts.push(s),
        }
    }
    if parts.is_empty() {
        bail!("unsafe path {p:?}");
    }
    let out: PathBuf = parts.iter().collect();
    debug_assert!(out.components().all(|c| matches!(c, Component::Normal(_))));
    Ok(out)
}

/// Whether a path holds an account switcher's sign-ins (In-Game Account
/// Switcher keeps them in the game folder). They are never shared or imported.
pub fn account_data(rel: &str) -> bool {
    rel.split(['/', '\\']).any(|part| {
        let part = part.to_ascii_lowercase();
        part.starts_with("_ias_accounts") || part == "ias.json"
    })
}

pub fn remove_account_data(dir: &Path) {
    for e in fs::read_dir(dir).into_iter().flatten().flatten() {
        let folder = e.file_type().is_ok_and(|t| t.is_dir());
        if account_data(&e.file_name().to_string_lossy()) {
            let _ = if folder { fs::remove_dir_all(e.path()) } else { fs::remove_file(e.path()) };
        } else if folder {
            remove_account_data(&e.path());
        }
    }
}

/// Copies regular files and directories; symlinks are skipped.
/// Returns the number of bytes copied and stops once `limit` is exceeded.
pub fn copy_tree(src: &Path, dst: &Path, total: &mut u64, limit: u64) -> Result<()> {
    let meta = fs::symlink_metadata(src)?;
    if meta.is_dir() {
        fs::create_dir_all(dst)?;
        for e in fs::read_dir(src)? {
            let e = e?;
            copy_tree(&e.path(), &dst.join(e.file_name()), total, limit)?;
        }
    } else if meta.is_file() {
        if let Some(dir) = dst.parent() {
            fs::create_dir_all(dir)?;
        }
        *total += fs::copy(src, dst)?;
        if *total > limit {
            bail!("too large");
        }
    }
    Ok(())
}

pub fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// Hex digest of a file, read in small chunks.
pub fn file_hash<D: sha2::Digest>(path: &Path) -> Option<String> {
    let mut f = fs::File::open(path).ok()?;
    let mut h = D::new();
    let mut buf = [0u8; 32 * 1024];
    loop {
        match f.read(&mut buf).ok()? {
            0 => break,
            n => h.update(&buf[..n]),
        }
    }
    Some(hex(&h.finalize()))
}

/// A child process that never opens a console window on Windows.
pub fn command(program: impl AsRef<std::ffi::OsStr>) -> std::process::Command {
    #[allow(unused_mut)]
    let mut c = std::process::Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    c
}

/// Opens a folder or URL with the system's default handler.
pub fn open_path(p: impl AsRef<std::ffi::OsStr>) -> Result<()> {
    let program = if cfg!(windows) {
        "explorer"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    std::process::Command::new(program).arg(p.as_ref()).spawn()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn safe_rel_rejects_escapes() {
        for bad in ["", "/etc/passwd", "../x", "a/../../x", "C:/x", r"a\..\..\x", ".."] {
            assert!(safe_rel(bad).is_err(), "{bad} accepted");
        }
        assert_eq!(safe_rel("mods/a.jar").unwrap(), PathBuf::from("mods").join("a.jar"));
    }

    #[test]
    fn config_reads_the_old_format_and_defaults_new_fields() {
        let c: Config =
            serde_json::from_str(r#"{"username":"Steve","defaultMemoryMB":4096,"javaPath":"","showAllVersions":true}"#).unwrap();
        assert_eq!((c.username.as_str(), c.default_memory_mb, c.show_all_versions), ("Steve", 4096, true));
        assert!(c.window_width.is_empty() && c.background.is_empty());
    }
}
