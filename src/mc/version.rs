//! versions/<id>/<id>.json, including inheritsFrom.

use super::library::Library;
use super::rules::{expand, substitute, Arg, Env};
use anyhow::{bail, Context, Result};
use serde::Deserialize;
use std::collections::HashMap;
use std::path::Path;

#[derive(Deserialize, Clone, Default)]
#[serde(default)]
pub struct Download {
    pub id: String,
    pub path: String,
    pub url: String,
    pub sha1: String,
    pub size: u64,
}

#[derive(Deserialize, Clone, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct JavaVersion {
    pub major_version: u32,
}

#[derive(Deserialize, Clone, Default)]
#[serde(default)]
pub struct LogConfig {
    pub argument: String,
    pub file: Download,
}

#[derive(Deserialize, Clone, Default)]
#[serde(default)]
pub struct Logging {
    pub client: Option<LogConfig>,
}

#[derive(Deserialize, Clone, Default)]
#[serde(default)]
pub struct Arguments {
    pub game: Vec<Arg>,
    pub jvm: Vec<Arg>,
}

#[derive(Deserialize, Clone, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct Version {
    pub id: String,
    pub inherits_from: String,
    pub jar: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub main_class: String,
    pub arguments: Option<Arguments>,
    pub minecraft_arguments: String,
    pub asset_index: Option<Download>,
    pub assets: String,
    pub downloads: HashMap<String, Download>,
    pub libraries: Vec<Library>,
    pub java_version: Option<JavaVersion>,
    pub logging: Option<Logging>,
    /// The version whose jar is the game client (root of the chain).
    #[serde(skip)]
    pub jar_id: String,
}

/// Reads a profile and folds in everything it inherits from.
pub fn load_resolved(versions: &Path, id: &str) -> Result<Version> {
    load(versions, id, 0)
}

fn load(dir: &Path, id: &str, depth: u32) -> Result<Version> {
    if depth > 8 {
        bail!("version {id}: inheritsFrom chain too deep");
    }
    let b = std::fs::read(dir.join(id).join(format!("{id}.json"))).with_context(|| format!("version {id} is not installed"))?;
    let mut v: Version = serde_json::from_slice(&b).with_context(|| format!("version {id}"))?;
    if v.id.is_empty() {
        v.id = id.to_string();
    }
    if v.inherits_from.is_empty() {
        v.jar_id = if v.jar.is_empty() { v.id.clone() } else { v.jar.clone() };
        return Ok(v);
    }
    let parent = load(dir, &v.inherits_from.clone(), depth + 1)?;
    Ok(merge(parent, v))
}

fn concat<T: Clone>(a: &[T], b: &[T]) -> Vec<T> {
    a.iter().chain(b).cloned().collect()
}

fn merge(p: Version, c: Version) -> Version {
    let pick = |c: &str, p: &str| if c.is_empty() { p.to_string() } else { c.to_string() };
    let mut out = c.clone();
    out.jar_id = p.jar_id.clone();
    out.inherits_from.clear();
    out.main_class = pick(&c.main_class, &p.main_class);
    out.kind = pick(&c.kind, &p.kind);
    out.assets = pick(&c.assets, &p.assets);
    out.asset_index = c.asset_index.clone().or(p.asset_index.clone());
    out.logging = c.logging.clone().or(p.logging.clone());
    if let Some(pj) = &p.java_version {
        if out.java_version.as_ref().is_none_or(|j| pj.major_version > j.major_version) {
            out.java_version = Some(pj.clone());
        }
    }
    out.downloads = p.downloads.clone();
    out.downloads.extend(c.downloads.clone());
    // Child libraries first so they win when de-duplicated.
    out.libraries = concat(&c.libraries, &p.libraries);

    // Modern parents and children concatenate (parent first). A legacy parent
    // (string) is replaced when the child supplies its own game arguments
    // (Babric) and kept when it only adds JVM flags.
    let (pa, ca) = (p.arguments, c.arguments);
    let parent_has_game = pa.as_ref().is_some_and(|a| !a.game.is_empty());
    let child_has_game = ca.as_ref().is_some_and(|a| !a.game.is_empty());
    if !c.minecraft_arguments.is_empty() {
        out.minecraft_arguments = c.minecraft_arguments;
        out.arguments = match (pa, ca) {
            (Some(p), Some(c)) => Some(Arguments { jvm: concat(&p.jvm, &c.jvm), game: c.game }),
            (_, c) => c,
        };
    } else if child_has_game && !p.minecraft_arguments.is_empty() && !parent_has_game {
        out.minecraft_arguments = String::new();
        let c = ca.unwrap_or_default();
        let jvm = pa.map_or_else(|| c.jvm.clone(), |p| concat(&p.jvm, &c.jvm));
        out.arguments = Some(Arguments { jvm, game: c.game });
    } else {
        out.minecraft_arguments = p.minecraft_arguments;
        out.arguments = match (pa, ca) {
            (None, c) => c,
            (p, None) => p,
            (Some(p), Some(c)) => Some(Arguments { game: concat(&p.game, &c.game), jvm: concat(&p.jvm, &c.jvm) }),
        };
    }
    out
}

impl Version {
    /// Versions older than 1.17 omit javaVersion and run on Java 8.
    pub fn java_major(&self) -> u32 {
        match &self.java_version {
            Some(j) if j.major_version > 0 => j.major_version,
            _ => 8,
        }
    }

    pub fn game_args(&self, e: &Env, vars: &HashMap<&str, String>) -> Vec<String> {
        match &self.arguments {
            Some(a) if !a.game.is_empty() => expand(&a.game, e, vars),
            _ => self.minecraft_arguments.split_whitespace().map(|f| substitute(f, vars)).collect(),
        }
    }

    /// JVM arguments, guaranteeing a classpath and natives path.
    pub fn jvm_args(&self, e: &Env, vars: &HashMap<&str, String>) -> Vec<String> {
        let mut out = self.arguments.as_ref().map_or_else(Vec::new, |a| expand(&a.jvm, e, vars));
        let has_cp = out.iter().any(|a| a == "-cp" || a == "-classpath");
        let has_lib = out.iter().any(|a| a.starts_with("-Djava.library.path="));
        if !has_lib {
            out.push(format!("-Djava.library.path={}", vars.get("natives_directory").cloned().unwrap_or_default()));
        }
        if !has_cp {
            out.push("-cp".into());
            out.push(vars.get("classpath").cloned().unwrap_or_default());
        }
        out
    }
}
