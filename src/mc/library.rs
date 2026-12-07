//! Library selection: classpath, natives and what to download.

use super::rules::{allowed, Env, Rule};
use super::version::{Download, Version};
use crate::dl::Item;
use serde::Deserialize;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

#[derive(Deserialize, Clone, Default)]
#[serde(default)]
pub struct Downloads {
    pub artifact: Option<Download>,
    pub classifiers: HashMap<String, Download>,
}

#[derive(Deserialize, Clone, Default)]
#[serde(default)]
pub struct Extract {
    pub exclude: Vec<String>,
}

#[derive(Deserialize, Clone, Default)]
#[serde(default)]
pub struct Library {
    pub name: String,
    pub downloads: Option<Downloads>,
    pub url: String,
    pub sha1: String,
    pub size: u64,
    pub rules: Vec<Rule>,
    pub natives: HashMap<String, String>,
    pub extract: Option<Extract>,
}

/// group:artifact:version[:classifier][@ext] to a repository path.
pub fn maven_path(name: &str) -> String {
    let (name, ext) = name.rsplit_once('@').unwrap_or((name, "jar"));
    let p: Vec<&str> = name.split(':').collect();
    if p.len() < 3 {
        return name.to_string();
    }
    let mut file = format!("{}-{}", p[1], p[2]);
    if p.len() > 3 {
        file = format!("{file}-{}", p[3]);
    }
    format!("{}/{}/{}/{file}.{ext}", p[0].replace('.', "/"), p[1], p[2])
}

/// The same library at different versions collides, which is how a loader
/// replaces a vanilla dependency.
fn dedupe_key(name: &str) -> String {
    let name = name.rsplit_once('@').map_or(name, |(n, _)| n);
    let p: Vec<&str> = name.split(':').collect();
    if p.len() < 3 {
        return name.to_string();
    }
    match p.get(3) {
        Some(c) => format!("{}:{}:{c}", p[0], p[1]),
        None => format!("{}:{}", p[0], p[1]),
    }
}

fn with_classifier(name: &str, classifier: &str) -> String {
    match name.rsplit_once('@') {
        Some((n, e)) => format!("{n}:{classifier}@{e}"),
        None => format!("{name}:{classifier}"),
    }
}

impl Library {
    fn maven_download(&self, path: String, sha1: &str, size: u64, fallback: &str) -> Download {
        let mut base = if self.url.is_empty() { fallback.to_string() } else { self.url.clone() };
        if !base.ends_with('/') {
            base.push('/');
        }
        Download { id: String::new(), url: format!("{base}{path}"), path, sha1: sha1.into(), size }
    }
}

pub struct NativeJar {
    pub path: PathBuf,
    pub exclude: Vec<String>,
}

#[derive(Default)]
pub struct Libs {
    pub classpath: Vec<PathBuf>,
    pub natives: Vec<NativeJar>,
    pub items: Vec<Item>,
}

fn add(items: &mut Vec<Item>, dir: &Path, d: &Download) -> PathBuf {
    let mut path = dir.to_path_buf();
    path.extend(d.path.split('/').filter(|s| !s.is_empty() && *s != ".."));
    items.push(Item { url: d.url.clone(), path: path.clone(), sha1: d.sha1.clone(), size: d.size });
    path
}

impl Version {
    /// Picks the libraries for `env`; earlier entries win.
    pub fn resolve_libraries(&self, env: &Env, dir: &Path, fallback: &str) -> Libs {
        let mut out = Libs::default();
        let mut seen = HashSet::new();
        let arch = if env.arch == "x86" { "32" } else { "64" };
        let present: HashSet<String> = self.libraries.iter().filter(|l| allowed(&l.rules, env)).map(|l| dedupe_key(&l.name)).collect();
        for l in &self.libraries {
            if !allowed(&l.rules, env) {
                continue;
            }
            let key = dedupe_key(&l.name);
            // The all-in-one ASM jar holds the same classes as the split jars,
            // and Fabric Loader aborts when both are present.
            let superseded = key == "org.ow2.asm:asm-all" && present.contains("org.ow2.asm:asm");
            if superseded || !seen.insert(key) {
                continue;
            }
            // A library with only a "natives" map and no downloads block has no
            // plain jar, just the per-OS one below.
            let main = match &l.downloads {
                Some(d) => d.artifact.clone().map(|mut a| {
                    if a.path.is_empty() {
                        a.path = maven_path(&l.name);
                    }
                    a
                }),
                None if l.natives.is_empty() => Some(l.maven_download(maven_path(&l.name), &l.sha1, l.size, fallback)),
                None => None,
            };
            if let Some(m) = main {
                let p = add(&mut out.items, dir, &m);
                out.classpath.push(p);
            }
            if let Some(cls) = l.natives.get(&env.os) {
                let cls = cls.replace("${arch}", arch);
                let native = match &l.downloads {
                    Some(d) => d.classifiers.get(&cls).cloned().map(|mut n| {
                        if n.path.is_empty() {
                            n.path = maven_path(&with_classifier(&l.name, &cls));
                        }
                        n
                    }),
                    None => Some(l.maven_download(maven_path(&with_classifier(&l.name, &cls)), "", 0, fallback)),
                };
                if let Some(n) = native {
                    let path = add(&mut out.items, dir, &n);
                    out.natives.push(NativeJar { path, exclude: l.extract.as_ref().map_or_else(Vec::new, |e| e.exclude.clone()) });
                }
            }
        }
        out
    }
}
