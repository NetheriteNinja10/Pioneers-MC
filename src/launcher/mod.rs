//! Ties it together: instances, preparing a launch and running the game.

mod extras;
mod jarmods;
mod logfmt;
mod migrate;
mod official;
mod run;
mod update;

use crate::core::{Cancel, Config, Dirs, Endpoints};
use crate::dl::{self, Item};
use crate::instance::{Instance, Store};
use crate::mc::{self, manifest, version::Version, Env};
use crate::task::{self, Reporter};
use crate::{client, import, javart, loader};
use anyhow::{anyhow, bail, Context, Result};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

pub struct Launcher {
    pub dirs: Dirs,
    pub ep: Endpoints,
    pub http: dl::Client,
    pub store: Store,
    pub java: javart::Manager,
    pub loaders: loader::Manager,
    pub tasks: task::Manager,
    pub env: Env,
    config: Mutex<Config>,
}

pub struct VersionInfo {
    pub id: String,
    pub kind: String,
}

/// What to execute.
pub struct Plan {
    pub java: PathBuf,
    pub args: Vec<String>,
    pub dir: PathBuf,
}

/// Splits a command line, honouring single and double quotes.
pub fn split_args(s: &str) -> Vec<String> {
    let (mut out, mut cur, mut quote, mut have) = (Vec::new(), String::new(), None, false);
    for c in s.chars() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => cur.push(c),
            None if c == '"' || c == '\'' => {
                quote = Some(c);
                have = true;
            }
            None if c == ' ' || c == '\t' => {
                if have {
                    out.push(std::mem::take(&mut cur));
                    have = false;
                }
            }
            None => {
                cur.push(c);
                have = true;
            }
        }
    }
    if have {
        out.push(cur);
    }
    out
}

/// Garbage collector flags for the game. ZGC tidies memory while the game keeps running, where the default stops it
/// for up to tens of milliseconds at a time. It needs spare memory and spare cores, so smaller setups keep the default,
/// and so does anyone who has picked a collector in their own Java arguments.
fn gc_args(java_major: u32, memory_mb: u32, threads: usize, chosen: &[String]) -> Vec<String> {
    let picked = chosen.iter().any(|a| a.starts_with("-XX:+Use") && a.ends_with("GC"));
    if picked || java_major < 21 || memory_mb < 4096 || threads < 8 {
        return Vec::new();
    }
    let mut args = vec!["-XX:+UseZGC".to_string()];
    // the generational form is asked for up to Java 23; later ones have no other
    if java_major < 24 {
        args.push("-XX:+ZGenerational".into());
    }
    args
}

impl Launcher {
    pub fn new(dirs: Dirs, ep: Endpoints) -> Result<Arc<Launcher>> {
        dirs.ensure()?;
        let http = dl::Client::new();
        Ok(Arc::new(Launcher {
            store: Store::new(dirs.instances.clone()),
            java: javart::Manager { dirs: dirs.clone(), ep: ep.clone(), http: http.clone(), lock: Mutex::default() },
            loaders: loader::Manager::new(dirs.clone(), ep.clone(), http.clone()),
            tasks: task::Manager::default(),
            env: Env::host(),
            config: Mutex::new(Config::load(&dirs)),
            http,
            dirs,
            ep,
        }))
    }

    pub fn config(&self) -> Config {
        self.config.lock().unwrap().clone()
    }

    pub fn set_config(&self, c: Config) -> Result<()> {
        if !mc::valid_username(&c.username) {
            bail!("username must be 1-16 letters, digits or underscores");
        }
        if c.default_memory_mb < 256 {
            bail!("default memory must be at least 256 MB");
        }
        if !c.java_path.is_empty() && !Path::new(&c.java_path).is_file() {
            bail!("Java path does not point to a file");
        }
        c.save(&self.dirs)?;
        *self.config.lock().unwrap() = c;
        Ok(())
    }

    pub fn manifest(&self, cancel: &Cancel) -> Result<manifest::Manifest> {
        manifest::load_manifest(&self.http, cancel, &self.ep.version_manifest, &self.dirs.cache.join("version_manifest_v2.json"))
    }

    pub fn versions(&self, cancel: &Cancel, all: bool) -> Result<Vec<VersionInfo>> {
        if !all {
            return Ok(mc::SUPPORTED.iter().map(|id| VersionInfo { id: id.to_string(), kind: String::new() }).collect());
        }
        Ok(self.manifest(cancel)?.versions.into_iter().map(|v| VersionInfo { id: v.id, kind: v.kind }).collect())
    }

    /// The builds of every loader that exists for a version.
    pub fn loader_options(&self, cancel: &Cancel, mcv: &str) -> Vec<(&'static str, Result<Vec<loader::Version>>)> {
        std::thread::scope(|s| {
            let handles: Vec<_> = loader::KINDS.iter().map(|k| (*k, s.spawn(move || self.loaders.list(cancel, k, mcv)))).collect();
            handles.into_iter().map(|(k, h)| (k, h.join().unwrap_or_else(|_| Err(anyhow!("lookup failed"))))).collect()
        })
    }

    pub fn new_instance(&self, cancel: &Cancel, mut i: Instance) -> Result<Instance> {
        if i.memory_mb == 0 {
            i.memory_mb = self.config().default_memory_mb;
        }
        i.client.get_or_insert(true);
        i.validate()?;
        if self.manifest(cancel)?.find(&i.mc_version).is_none() {
            bail!("unknown Minecraft version {:?}", i.mc_version);
        }
        if i.loader.is_empty() {
            i.loader_version.clear();
        } else {
            if !loader::KINDS.contains(&i.loader.as_str()) {
                bail!("unknown loader {:?}", i.loader);
            }
            let list = self.loaders.list(cancel, &i.loader, &i.mc_version)?;
            if list.is_empty() {
                bail!("{} is not available for Minecraft {}", loader::display(&i.loader), i.mc_version);
            }
            if i.loader_version.is_empty() {
                i.loader_version = list.iter().find(|v| v.recommended).unwrap_or(&list[0]).version.clone();
            } else if !list.iter().any(|v| v.version == i.loader_version) {
                bail!("{} {} is not available for Minecraft {}", loader::display(&i.loader), i.loader_version, i.mc_version);
            }
        }
        self.store.create(i)
    }

    fn ensure_vanilla(&self, cancel: &Cancel, id: &str, rep: &dyn Reporter) -> Result<Version> {
        let path = self.dirs.versions.join(id).join(format!("{id}.json"));
        let fetched = self.manifest(cancel).and_then(|m| {
            let e = m.find(id).ok_or_else(|| anyhow!("unknown Minecraft version {id:?}"))?;
            self.http.file(cancel, &Item { url: e.url.clone(), path: path.clone(), sha1: e.sha1.clone(), size: 0 })
        });
        if let Err(e) = fetched {
            if !path.is_file() {
                return Err(e);
            }
            rep.log(format!("Using the saved version file ({e:#})"));
        }
        mc::version::load_resolved(&self.dirs.versions, id)
    }

    fn java_for(&self, cancel: &Cancel, i: &Instance, major: u32, rep: &dyn Reporter) -> Result<PathBuf> {
        let configured = if i.java_path.is_empty() { self.config().java_path } else { i.java_path.clone() };
        if configured.is_empty() {
            self.java.ensure(cancel, major, rep)
        } else {
            Ok(configured.into())
        }
    }

    /// The client jar of a profile; loader profiles get a hard link named after
    /// themselves (NeoForge's -DignoreList matches that name).
    fn client_jar(&self, v: &Version) -> Result<PathBuf> {
        let jar_of = |id: &str| self.dirs.versions.join(id).join(format!("{id}.jar"));
        let base = jar_of(&v.jar_id);
        if !base.is_file() {
            bail!("Minecraft {} client jar is missing", v.jar_id);
        }
        if v.id == v.jar_id {
            return Ok(base);
        }
        let own = jar_of(&v.id);
        let size = std::fs::metadata(&base)?.len();
        if std::fs::metadata(&own).is_ok_and(|m| m.len() == size) {
            return Ok(own);
        }
        let _ = std::fs::remove_file(&own);
        if std::fs::hard_link(&base, &own).is_err() {
            std::fs::copy(&base, &own)?;
        }
        Ok(own)
    }

    /// Where the client of a linked Fabric instance is kept: beside it, so the
    /// other launcher's folder stays as it was.
    fn apart(&self, id: &str) -> PathBuf {
        self.store.dir.join(id).join("client")
    }

    /// Puts the Pioneers client in place, or takes it out again.
    pub(crate) fn install_client(&self, cancel: &Cancel, i: &Instance, rep: &dyn Reporter) -> Result<()> {
        let game = self.store.game_dir(&i.id);
        let apart = self.apart(&i.id);
        let separate = i.linked() && i.loader == "fabric";
        let state = if i.linked() { client::LINKED_STATE_FILE } else { client::STATE_FILE };
        let into = if separate { &apart } else { &game };
        if !i.use_client() || separate {
            client::remove(&game, state)?;
        }
        if !i.use_client() || !separate {
            client::remove(&apart, client::STATE_FILE)?;
        }
        if i.use_client() {
            rep.stage("Installing Pioneers client");
            let state_file = if separate { client::STATE_FILE } else { state };
            let jar = self.dirs.versions.join(&i.mc_version).join(format!("{}.jar", i.mc_version));
            let place = client::Place { into, game: &game, state_file, shared: i.linked(), data_version: client::data_version(&jar) };
            client::install(&self.http, &self.dirs.cache, cancel, &place, &i.mc_version, &i.loader, rep)?;
        }
        Ok(())
    }

    /// Has Fabric load the client mods that are kept apart.
    pub(crate) fn add_mods_arg(&self, i: &Instance) -> Option<String> {
        if !i.linked() || i.loader != "fabric" {
            return None;
        }
        let jars = client::installed(&self.apart(&i.id), client::STATE_FILE);
        let list = std::env::join_paths(jars).ok()?.into_string().ok()?;
        (!list.is_empty()).then(|| format!("-Dfabric.addMods={list}"))
    }

    /// Downloads and installs everything, then builds the command line.
    pub fn prepare(&self, cancel: &Cancel, i: &mut Instance, rep: &dyn Reporter) -> Result<Plan> {
        // A linked instance runs what the other launcher says it runs now.
        let others = if i.linked() && !cfg!(test) { import::find(&import::Places::host()) } else { Vec::new() };
        self.follow(cancel, i, &others, rep)?;
        let game = self.store.game_dir(&i.id);
        if !i.linked() {
            for d in [&game, &game.join("jarmods")] {
                std::fs::create_dir_all(d)?;
            }
        }
        let progress = |p: dl::Progress| {
            if p.total_bytes > 0 {
                rep.frac(p.bytes as f64 / p.total_bytes as f64);
            } else {
                rep.frac(p.files as f64 / p.total_files.max(1) as f64);
            }
        };

        rep.stage(&format!("Checking Minecraft {}", i.mc_version));
        let vanilla = self.ensure_vanilla(cancel, &i.mc_version, rep)?;
        if let Some(c) = vanilla.downloads.get("client") {
            let jar = self.dirs.versions.join(&i.mc_version).join(format!("{}.jar", i.mc_version));
            rep.stage(&format!("Downloading Minecraft {}", i.mc_version));
            self.http.fetch(cancel, &[Item { url: c.url.clone(), path: jar, sha1: c.sha1.clone(), size: c.size }], &progress)?;
        }

        let mut java = self.java_for(cancel, i, vanilla.java_major(), rep)?;

        let mut version_id = i.mc_version.clone();
        if !i.loader.is_empty() {
            version_id = self.loaders.install(cancel, &i.loader, &i.mc_version, &i.loader_version, &java, rep)?;
        }
        self.install_client(cancel, i, rep)?;
        if i.version_id != version_id {
            i.version_id = version_id.clone();
            let _ = self.store.save(i);
        }
        let v = mc::version::load_resolved(&self.dirs.versions, &version_id)?;
        let major = client::java_needed(i, v.java_major());
        if major != vanilla.java_major() {
            java = self.java_for(cancel, i, major, rep)?;
        }
        rep.log(format!("Java: {}", java.display()));

        let libs = v.resolve_libraries(&self.env, &self.dirs.libraries, &self.ep.libraries_base);
        rep.stage("Downloading libraries");
        self.http.fetch(cancel, &libs.items, &progress)?;

        let mut assets_root = self.dirs.assets.clone();
        let mut game_assets = self.dirs.assets.clone();
        if let Some(idx) = &v.asset_index {
            rep.stage("Downloading assets");
            let file = self.dirs.assets.join("indexes").join(format!("{}.json", idx.id));
            self.http.file(cancel, &Item { url: idx.url.clone(), path: file.clone(), sha1: idx.sha1.clone(), size: idx.size })?;
            let index: manifest::AssetIndex = crate::core::read_json(&file).context("asset index")?;
            self.http.fetch(cancel, &index.items(&self.dirs.assets, &self.ep.assets_base), &progress)?;
            let readable = if index.map_to_resources {
                Some(game.join("resources"))
            } else if index.is_virtual {
                Some(self.dirs.assets.join("virtual").join(&idx.id))
            } else {
                None
            };
            if let Some(dir) = readable {
                index.materialize(&self.dirs.assets, &dir)?;
                (assets_root, game_assets) = (dir.clone(), dir);
            }
        }

        // Mojang's logging config also fixes Log4Shell on old versions.
        let mut log_arg = String::new();
        if let Some(lc) = v.logging.as_ref().and_then(|l| l.client.as_ref()).filter(|l| !l.file.url.is_empty()) {
            let f = self.dirs.assets.join("log_configs").join(&lc.file.id);
            self.http.file(cancel, &Item { url: lc.file.url.clone(), path: f.clone(), sha1: lc.file.sha1.clone(), size: lc.file.size })?;
            log_arg = lc.argument.replace("${path}", &f.to_string_lossy());
        }

        rep.stage("Preparing natives");
        let natives = self.store.natives_dir(&i.id);
        manifest::extract_natives(&libs.natives, &natives)?;

        let mut jar = self.client_jar(&v)?;
        jar =
            jarmods::modded_jar(&game.join("jarmods"), &self.store.dir.join(&i.id).join("jarmods-cache"), &jar, rep).context("jarmods")?;

        let separator = if cfg!(windows) { ";" } else { ":" };
        let path = |p: &Path| p.to_string_lossy().into_owned();
        let classpath = libs.classpath.iter().chain(std::iter::once(&jar)).map(|p| path(p)).collect::<Vec<_>>().join(separator);
        let user = if i.username.is_empty() { self.config().username } else { i.username.clone() };
        let uuid = mc::offline_uuid(&user);
        let user_type = if v.arguments.is_some() && v.minecraft_arguments.is_empty() { "msa" } else { "legacy" };
        let custom = i.width > 0 && i.height > 0;
        let mut env = self.env.clone();
        env.features = HashMap::from([("has_custom_resolution".to_string(), custom)]);
        let assets_name = v.asset_index.as_ref().map_or_else(|| v.assets.clone(), |a| a.id.clone());
        let vars: HashMap<&str, String> = HashMap::from([
            ("auth_player_name", user),
            ("auth_session", format!("token:0:{uuid}")),
            ("auth_uuid", uuid),
            ("auth_access_token", "0".into()),
            ("auth_xuid", "0".into()),
            ("clientid", "0".into()),
            ("user_type", user_type.into()),
            ("user_properties", "{}".into()),
            ("version_name", v.id.clone()),
            ("version_type", v.kind.clone()),
            ("game_directory", path(&game)),
            ("assets_root", path(&assets_root)),
            ("game_assets", path(&game_assets)),
            ("assets_index_name", assets_name),
            ("natives_directory", path(&natives)),
            ("launcher_name", "PioneersMC".into()),
            ("launcher_version", crate::core::version().into()),
            ("library_directory", path(&self.dirs.libraries)),
            ("classpath_separator", separator.into()),
            ("classpath", classpath),
            ("resolution_width", i.width.to_string()),
            ("resolution_height", i.height.to_string()),
        ]);

        let mut args = vec![format!("-Xmx{}M", i.memory_mb)];
        let chosen = split_args(&i.jvm_args);
        // only for the Java the launcher fetched itself: another one might not know these flags and not start
        if i.java_path.is_empty() && self.config().java_path.is_empty() {
            let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
            args.extend(gc_args(major, i.memory_mb, threads, &chosen));
        }
        args.extend(chosen);
        args.extend(self.add_mods_arg(i));
        if i.mc_version.starts_with(['a', 'b']) {
            args.push("-Djava.util.Arrays.useLegacyMergeSort=true".into());
        }
        args.extend(v.jvm_args(&env, &vars));
        if !log_arg.is_empty() {
            args.push(log_arg);
        }
        args.push(v.main_class.clone());
        args.extend(v.game_args(&env, &vars));
        // Legacy profiles take the window size by hand.
        if custom && v.arguments.as_ref().is_none_or(|a| a.game.is_empty()) {
            args.extend(["--width".into(), i.width.to_string(), "--height".into(), i.height.to_string()]);
        }
        Ok(Plan { java, args, dir: game })
    }
}

#[cfg(test)]
mod tests;
