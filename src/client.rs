//! The "Pioneers client": a pinned set of mods an instance can opt into.
//! Versions or loaders with no entry in TARGETS get nothing.

use crate::core::{read_json, write_json, Cancel};
use crate::dl::{self, Item};
use crate::task::Reporter;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;

pub struct Component {
    #[allow(dead_code)]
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

const STATE_FILE: &str = ".pioneers-client.json";

#[derive(Serialize, Deserialize, Default)]
struct State {
    files: Vec<String>,
}

fn plain_name(f: &str) -> bool {
    !f.is_empty() && f != "." && f != ".." && !f.contains(['/', '\\', ':'])
}

/// Removes only the mods the client installed.
pub fn remove(game: &Path) -> Result<()> {
    let mods = game.join("mods");
    let state = mods.join(STATE_FILE);
    let Ok(s) = read_json::<State>(&state) else { return Ok(()) };
    for f in s.files.iter().filter(|f| plain_name(f)) {
        let _ = fs::remove_file(mods.join(f));
    }
    match fs::remove_file(state) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
        _ => Ok(()),
    }
}

pub fn install(http: &dl::Client, cancel: &Cancel, game: &Path, mc: &str, loader: &str, rep: &dyn Reporter) -> Result<()> {
    install_from(TARGETS, http, cancel, game, mc, loader, rep)
}

fn install_from(
    targets: &[Target],
    http: &dl::Client,
    cancel: &Cancel,
    game: &Path,
    mc: &str,
    loader: &str,
    rep: &dyn Reporter,
) -> Result<()> {
    let Some(t) = targets.iter().find(|t| t.mc == mc && t.loader == loader && !t.components.is_empty()) else {
        remove(game)?;
        if targets.iter().any(|t| t.mc == mc) {
            let name = crate::loader::display(loader);
            rep.log(format!("Pioneers client: no build for Minecraft {mc} with {name} yet"));
        } else {
            rep.log(format!("Pioneers client: not available for Minecraft {mc}"));
        }
        return Ok(());
    };
    let mods = game.join("mods");
    fs::create_dir_all(&mods)?;
    let items: Vec<Item> =
        t.components.iter().map(|c| Item { url: c.url.into(), path: mods.join(c.file), sha1: c.sha1.into(), size: c.size }).collect();
    http.fetch(cancel, &items, &|p| rep.frac(p.files as f64 / p.total_files.max(1) as f64)).context("pioneers client")?;

    // Drop jars an earlier client version installed that are no longer wanted.
    let mut want: Vec<String> = t.components.iter().map(|c| c.file.to_string()).collect();
    if let Ok(old) = read_json::<State>(&mods.join(STATE_FILE)) {
        for f in old.files.iter().filter(|f| plain_name(f) && !want.contains(f)) {
            let _ = fs::remove_file(mods.join(f));
        }
    }
    want.sort();
    write_json(&mods.join(STATE_FILE), &State { files: want })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::{serve, temp};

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
        install_from(&[Target { mc: "9", loader: "fabric", components: v1 }], &http, &c, &game, "9", "fabric", &Quiet).unwrap();
        assert!(game.join("mods/b.jar").is_file());
        install_from(&[Target { mc: "9", loader: "fabric", components: v2 }], &http, &c, &game, "9", "fabric", &Quiet).unwrap();
        assert!(!game.join("mods/b.jar").exists() && game.join("mods/a.jar").is_file());
        remove(&game).unwrap();
        assert!(!game.join("mods/a.jar").exists() && game.join("mods/mine.jar").is_file());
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
